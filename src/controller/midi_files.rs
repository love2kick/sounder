//! Standard MIDI files: import into slots, onto the timeline and into new
//! tracks, and export of clips and of the arrangement.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sounder_engine::{InstrumentKind, TrackId};
use sounder_model::{MidiArrangementClip, SlotClip, SlotModel, TimelineContent};

use super::{ClipRef, Controller, InstrumentChoice, NewTrack, NoticeKind, file_name};
use crate::midi_file::{self, MidiFile};

impl Controller {
    /// Put a MIDI file into a clip slot of a MIDI track. The slot gets the file name.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot does not exist, the track is not a MIDI
    /// track, or the file cannot be read.
    pub fn load_midi_into_slot(
        &mut self,
        path: &Path,
        track: TrackId,
        scene: usize,
    ) -> Result<(), String> {
        self.check_slot(track, scene)?;
        self.require_midi_track(track)?;
        let file = midi_file::load(path)?;
        self.checkpoint("Load MIDI file", None);
        self.import_notice(path, &file);
        let slot = SlotModel::new(
            clip_name(path, &file),
            None,
            SlotClip::Midi(Arc::new(file.clip)),
        );
        let _ = self.project.set_slot(track, scene, Some(slot));
        self.rebuild_graph();
        Ok(())
    }

    /// Put a MIDI file on the timeline of a MIDI track at `start` ticks.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track or the file cannot be read.
    pub fn add_midi_clip_from_file(
        &mut self,
        track: TrackId,
        path: &Path,
        start: f64,
    ) -> Result<(), String> {
        self.require_midi_track(track)?;
        let file = midi_file::load(path)?;
        self.checkpoint("Load MIDI file", None);
        self.place_midi_file(track, path, file, start);
        Ok(())
    }

    /// Make a new MIDI track with the synth and put a MIDI file on its timeline at the start. Give its ID.
    ///
    /// # Errors
    ///
    /// Gives a message if the file cannot be read.
    pub fn load_midi_track(&mut self, path: &Path) -> Result<TrackId, String> {
        let file = midi_file::load(path)?;
        let track = self.add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
            None,
        )?;
        let name = clip_name(path, &file);
        if let Some(model) = self.project.track_mut(track) {
            model.name = name;
        }
        if let Some(tempo) = file.tempo {
            self.notice(
                NoticeKind::Info,
                format!(
                    "{} has the tempo {tempo:.1} BPM. The project tempo does not change.",
                    file_name(path)
                ),
            );
        }
        self.place_midi_file(track, path, file, 0.0);
        Ok(track)
    }

    /// Tell the user how many notes a MIDI file gave.
    fn import_notice(&mut self, path: &Path, file: &MidiFile) {
        let notes = file.clip.notes().len();
        let unit = if notes == 1 { "note" } else { "notes" };
        self.notice(
            NoticeKind::Info,
            format!("Imported {notes} {unit} from {}.", file_name(path)),
        );
    }

    fn place_midi_file(&mut self, track: TrackId, path: &Path, file: MidiFile, start: f64) {
        self.import_notice(path, &file);
        let name = clip_name(path, &file);
        let length = file.clip.length();
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip: Arc::new(file.clip),
            start: start.max(0.0),
            length,
            offset: 0.0,
        });
        self.project.add_clip(track, name, None, content);
        self.rebuild_graph();
    }

    /// Write a MIDI clip as a standard MIDI file with the project tempo. Give
    /// the path: a path without the `.mid` extension gets it.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip or the file cannot be written.
    pub fn export_midi_clip(&mut self, clip: ClipRef, path: &Path) -> Result<PathBuf, String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let name = path
            .file_stem()
            .map_or_else(|| "Clip".to_owned(), |s| s.to_string_lossy().into_owned());
        let bytes = midi_file::write(
            &midi,
            self.settings.tempo,
            self.settings.time_signature,
            &name,
        );
        let path = if midi_file::is_midi_file(path) {
            path.to_owned()
        } else {
            path.with_extension("mid")
        };
        std::fs::write(&path, bytes)
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        self.notice(NoticeKind::Info, format!("Saved {}.", path.display()));
        Ok(path)
    }

    /// Write the arrangement as a standard MIDI file of type 1: the tempo map
    /// and the time signatures, then one track for each MIDI track with its
    /// timeline clips (loops repeat as they play). Give the path: a path
    /// without the `.mid` extension gets it.
    ///
    /// # Errors
    ///
    /// Gives a message if the arrangement has no MIDI clips or the file cannot be written.
    pub fn export_arrangement_midi(&mut self, path: &Path) -> Result<PathBuf, String> {
        let tempo = self.settings.tempo;
        let end = self.project.arrangement_end(tempo);
        let merged: Vec<(String, sounder_model::MidiClip)> = self
            .project
            .tracks()
            .iter()
            .filter(|t| t.is_midi())
            .filter(|t| {
                t.clips
                    .iter()
                    .any(|c| matches!(c.content, TimelineContent::Midi(_)))
            })
            .map(|t| {
                let clip = crate::audio_edit::merge_midi(&t.clips, 0.0, end, tempo);
                (t.name.clone(), clip)
            })
            .collect();
        if merged.is_empty() {
            return Err(
                "The arrangement has no MIDI clips. Put MIDI clips on the timeline first.".into(),
            );
        }
        let song = self.project.song();
        let mut tempos = song.tempo_steps();
        if tempos.first().is_none_or(|(tick, _)| *tick > 0.0) {
            tempos.insert(0, (0.0, tempo));
        }
        let mut signatures = song.signature_steps();
        if signatures.first().is_none_or(|(tick, _)| *tick > 0.0) {
            signatures.insert(0, (0.0, self.settings.time_signature));
        }
        let tracks: Vec<midi_file::SongTrack<'_>> = merged
            .iter()
            .map(|(name, clip)| midi_file::SongTrack { name, clip })
            .collect();
        let bytes = midi_file::write_song(&tempos, &signatures, &tracks, self.project_name());
        let path = if midi_file::is_midi_file(path) {
            path.to_owned()
        } else {
            path.with_extension("mid")
        };
        std::fs::write(&path, bytes)
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        self.notice(NoticeKind::Info, format!("Saved {}.", path.display()));
        Ok(path)
    }

    pub(super) fn require_midi_track(&self, track: TrackId) -> Result<(), String> {
        if self.project.track(track).is_some_and(|t| t.is_midi()) {
            Ok(())
        } else {
            Err(format!("Track {track} is not a MIDI track."))
        }
    }
}

/// Give the clip name for a MIDI file: its track name, or the file name without extension.
fn clip_name(path: &Path, file: &MidiFile) -> String {
    file.name.clone().unwrap_or_else(|| {
        path.file_stem()
            .map_or_else(|| "MIDI".to_owned(), |s| s.to_string_lossy().into_owned())
    })
}

#[cfg(test)]
mod tests {
    use sounder_core::time::TimeSignature;
    use sounder_model::{MidiClip, Note};

    use super::*;
    use crate::controller::offline_controller;

    #[test]
    fn midi_file_goes_into_slot_timeline_and_back_out() {
        let dir = std::env::temp_dir().join(format!("sounder-test-midi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("riff.mid");
        let note = Note {
            start: 480.0,
            length: 240.0,
            pitch: 67,
            velocity: 80,
            chance: sounder_model::FULL_CHANCE,
            ..Default::default()
        };
        let clip = MidiClip::new(vec![note], 3_840.0, true);
        std::fs::write(
            &path,
            midi_file::write(&clip, 120.0, TimeSignature::default(), "Riff"),
        )
        .unwrap();

        let mut controller = offline_controller();
        controller.add_scene("one");
        let track = controller.load_midi_track(&path).unwrap();
        let model = controller.project().track(track).unwrap();
        assert!(model.is_midi());
        assert_eq!(model.name, "Riff");
        assert_eq!(model.clips.len(), 1);

        controller.load_midi_into_slot(&path, track, 0).unwrap();
        let slot = controller.project().slot(track, 0).unwrap();
        assert_eq!(slot.clip.midi().unwrap().notes(), [note]);

        let audio = controller
            .add_track(crate::controller::NewTrack::Audio, None)
            .unwrap();
        assert!(controller.load_midi_into_slot(&path, audio, 0).is_err());

        let out = controller
            .export_midi_clip(ClipRef::Slot(track, 0), &dir.join("copy"))
            .unwrap();
        assert_eq!(out.extension().unwrap(), "mid");
        assert_eq!(midi_file::load(&out).unwrap().clip.notes(), [note]);
    }

    #[test]
    fn the_arrangement_goes_out_as_one_track_for_each_midi_track_with_the_tempo_map() {
        let dir = std::env::temp_dir().join(format!("sounder-test-song-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut controller = offline_controller();
        assert!(
            controller
                .export_arrangement_midi(&dir.join("empty"))
                .is_err()
        );
        let note = |start: f64, pitch: u8| Note {
            start,
            length: 240.0,
            pitch,
            velocity: 90,
            chance: sounder_model::FULL_CHANCE,
            ..Default::default()
        };
        // A looped one-bar clip over two bars, and a clip on a second track.
        for (name, pitch, length) in [("Bass", 36, 7_680.0), ("Lead", 72, 3_840.0)] {
            let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
            controller.rename_track(track, name).unwrap();
            let clip = Arc::new(MidiClip::new(vec![note(0.0, pitch)], 3_840.0, true));
            controller.project.add_clip(
                track,
                name.to_owned(),
                None,
                TimelineContent::Midi(MidiArrangementClip {
                    clip,
                    start: 3_840.0,
                    length,
                    offset: 0.0,
                }),
            );
        }
        controller
            .project
            .song_mut()
            .tempo
            .push(sounder_model::TempoPoint {
                tick: 7_680.0,
                tempo: 90.0,
                ramp: false,
            });
        let out = controller
            .export_arrangement_midi(&dir.join("song"))
            .unwrap();
        let bytes = std::fs::read(&out).unwrap();
        let smf = midly::Smf::parse(&bytes).unwrap();
        assert_eq!(smf.header.format, midly::Format::Parallel);
        assert_eq!(smf.tracks.len(), 3);
        let tempos: Vec<u32> = smf.tracks[0]
            .iter()
            .filter_map(|e| match e.kind {
                midly::TrackEventKind::Meta(midly::MetaMessage::Tempo(t)) => Some(t.as_int()),
                _ => None,
            })
            .collect();
        assert_eq!(tempos, [500_000, 666_667]);
        // The file reads back as one clip with all notes at their song ticks.
        let starts: Vec<(f64, u8)> = midi_file::load(&out)
            .unwrap()
            .clip
            .notes()
            .iter()
            .map(|n| (n.start, n.pitch))
            .collect();
        assert_eq!(starts, [(3_840.0, 36), (3_840.0, 72), (7_680.0, 36)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
