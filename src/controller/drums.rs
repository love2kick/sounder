//! Drum machine functions: kits, pad samples, pad preview, the mutes and the
//! solos of the pads, and the step view.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sounder_dsp::drums::{self, NOTE, PADS, PadMutes, mute_param, pad_param, solo_param};
use sounder_model::{
    InstrumentKind, MidiClip, Note, SamplerSample, SlotClip, SlotModel, StepSettings,
    TimelineContent, TrackId,
};

use sounder_engine::Command;

use super::{ClipRef, Controller, NoticeKind};
use crate::importer::ImportKind;
use crate::kit::{self, Kit};

/// Which clips of a track have notes for a drum pad.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PadUse {
    /// No clip.
    #[default]
    None,
    /// Only clips that are not open in the editor.
    Other,
    /// The clip that is open in the editor.
    Open,
}

impl Controller {
    /// Tell for each pad of the drum machine of a track which clips of the
    /// Session view and of the arrangement have notes for it. `open` is the
    /// clip of the editor: it can be a clip of another track.
    ///
    /// It reads all notes of the track: keep the result until the project
    /// changes.
    pub fn pad_use(&self, track: TrackId, open: Option<ClipRef>) -> [PadUse; PADS] {
        let mut pads = [PadUse::None; PADS];
        let (Some(notes), Some(model)) = (self.pad_notes(track), self.project.track(track)) else {
            return pads;
        };
        let mut mark = |clip: ClipRef, pitch: u8| {
            let kind = if open == Some(clip) {
                PadUse::Open
            } else {
                PadUse::Other
            };
            // The lowest pad plays a note that two pads have.
            if let Some(pad) = notes.iter().position(|&note| note == pitch)
                && pads[pad] != PadUse::Open
            {
                pads[pad] = kind;
            }
        };
        for (scene, slot) in model.slots.iter().enumerate() {
            if let Some(midi) = slot.as_ref().and_then(|slot| slot.clip.midi()) {
                for note in midi.notes() {
                    mark(ClipRef::Slot(track, scene), note.pitch);
                }
            }
        }
        for clip in &model.clips {
            if let TimelineContent::Midi(midi) = &clip.content {
                for note in midi.clip.notes().iter().filter(|n| midi.reaches(n.start)) {
                    mark(ClipRef::Timeline(clip.id), note.pitch);
                }
            }
        }
        pads
    }

    /// Give the MIDI note of each pad of the drum machine of a track, or `None`
    /// if the track has no drum machine.
    pub fn pad_notes(&self, track: TrackId) -> Option<[u8; PADS]> {
        let instrument = self.project.track(track)?.instrument.as_ref()?;
        if instrument.kind != InstrumentKind::Drums {
            return None;
        }
        Some(std::array::from_fn(|pad| {
            let note = instrument.params.get(pad_param(pad, NOTE)).copied();
            note.map_or(drums::FIRST_NOTE + pad as u8, |n| {
                n.round().clamp(0.0, 127.0) as u8
            })
        }))
    }

    /// Give the note repeat step of a track in ticks, or `None` if the repeat is off.
    pub fn note_repeat(&self, track: TrackId) -> Option<f64> {
        self.note_repeat
            .filter(|&(id, _)| id == track)
            .map(|(_, rate)| rate)
    }

    /// Turn the note repeat of a MIDI track on with a step length in ticks,
    /// or off (`None`). Only one track repeats: the repeat of another track
    /// stops. The setting is not part of the project and has no undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track.
    pub fn set_note_repeat(&mut self, track: TrackId, rate: Option<f64>) -> Result<(), String> {
        self.midi_track(track)?;
        if let Some((old, _)) = self.note_repeat.take() {
            self.send(Command::NoteRepeat(old, 0.0));
        }
        if let Some(rate) = rate.filter(|r| *r >= 1.0) {
            self.note_repeat = Some((track, rate));
            self.send(Command::NoteRepeat(track, rate));
        }
        Ok(())
    }

    /// Play a pad of the drum machine of a track, or end it (velocity 0).
    pub fn preview_pad(&mut self, track: TrackId, pad: usize, velocity: u8) {
        if let Some(note) = self
            .pad_notes(track)
            .and_then(|notes| notes.get(pad).copied())
        {
            // A pad plays like the MIDI input: it repeats, and the keys track or an armed track records it.
            self.send(Command::PadNote(track, note.min(127), velocity.min(127)));
        }
    }

    /// Give the mutes and the solos of the pads of the drum machine of a
    /// track, or `None` if the track has no drum machine.
    pub fn pad_mutes(&self, track: TrackId) -> Option<PadMutes> {
        self.pad_notes(track)?;
        let instrument = self.project.track(track)?.instrument.as_ref()?;
        Some(PadMutes::of(&instrument.params))
    }

    /// Turn the mute of a drum pad (from 0) on or off. One undo step. The hit
    /// that sounds fades out, and the graph does not change.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no drum machine or the pad does not exist.
    pub fn set_pad_mute(&mut self, track: TrackId, pad: usize, on: bool) -> Result<(), String> {
        let label = if on { "Mute pad" } else { "Unmute pad" };
        self.set_pad_switches(track, label, Some(pad), |mutes| mutes.muted[pad] = on)
    }

    /// Turn the solo of a drum pad (from 0) on or off: with a solo, only the
    /// pads with a solo play. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no drum machine or the pad does not exist.
    pub fn set_pad_solo(&mut self, track: TrackId, pad: usize, on: bool) -> Result<(), String> {
        let label = if on { "Solo pad" } else { "Unsolo pad" };
        self.set_pad_switches(track, label, Some(pad), |mutes| mutes.soloed[pad] = on)
    }

    /// Turn off all mutes and solos of the pads of a drum machine. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no drum machine.
    pub fn clear_pad_mutes(&mut self, track: TrackId) -> Result<(), String> {
        self.set_pad_switches(track, "Clear pad mutes", None, |mutes| {
            *mutes = PadMutes::default();
        })
    }

    /// Change the mutes and the solos of the pads of a track with `change` in
    /// one undo step `label`. No undo step if nothing changes. `pad` must exist.
    fn set_pad_switches(
        &mut self,
        track: TrackId,
        label: &str,
        pad: Option<usize>,
        change: impl FnOnce(&mut PadMutes),
    ) -> Result<(), String> {
        if pad.is_some_and(|pad| pad >= PADS) {
            return Err(format!("Pads are 1 to {PADS}."));
        }
        let old = self
            .pad_mutes(track)
            .ok_or_else(|| format!("Track {track} has no drum machine."))?;
        let mut new = old;
        change(&mut new);
        if new == old {
            return Ok(());
        }
        self.checkpoint(label, None);
        for pad in 0..PADS {
            for (param, was, on) in [
                (mute_param(pad), old.muted[pad], new.muted[pad]),
                (solo_param(pad), old.soloed[pad], new.soloed[pad]),
            ] {
                if was != on {
                    self.apply_instrument_param(track, param, f32::from(u8::from(on)))?;
                }
            }
        }
        Ok(())
    }

    /// Load a kit file into the drum machine of a track. One undo step.
    /// A kit has no mutes and no solos: all pads of the new kit play.
    ///
    /// The parameters change at once. The samples load in the background.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no drum machine, the file is not a
    /// kit, or the audio output does not run.
    pub fn load_kit(&mut self, track: TrackId, path: &Path) -> Result<(), String> {
        self.pad_notes(track)
            .ok_or_else(|| format!("Track {track} has no drum machine."))?;
        let kit = kit::read_kit(path)?;
        self.checkpoint("Load kit", None);
        let infos = drums::params();
        let Some(instrument) = self
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
        else {
            return Ok(());
        };
        // An older kit has no value for the newer parameters.
        let value = |index: usize| {
            let kept = !drums::is_pad_mute(index);
            kit.params.get(index).copied().filter(|_| kept)
        };
        instrument.params = infos
            .iter()
            .enumerate()
            .map(|(index, info)| info.clamp(value(index).unwrap_or(info.default)))
            .collect();
        let files = self.put_kit_samples(track, kit.samples);
        self.rebuild_graph();
        self.import_kit_samples(track, files);
        Ok(())
    }

    /// Give the drum machine of a track the samples of a kit: a pad keeps
    /// no old sample. The samples have no audio yet: give the files to
    /// [`Self::import_kit_samples`] after the graph build.
    pub(super) fn put_kit_samples(
        &mut self,
        track: TrackId,
        samples: Vec<Option<PathBuf>>,
    ) -> Vec<(usize, PathBuf)> {
        let rate = self.import_rate();
        let Some(instrument) = self
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
        else {
            return Vec::new();
        };
        instrument.samples = vec![None; PADS];
        let files: Vec<(usize, PathBuf)> = samples
            .into_iter()
            .take(PADS)
            .enumerate()
            .filter_map(|(pad, file)| file.map(|file| (pad, file)))
            .collect();
        for (pad, file) in &files {
            instrument.set_sample(
                *pad,
                Some(SamplerSample {
                    buffer: Arc::new(sounder_core::buffer::AudioBuffer::new(rate, Vec::new())),
                    file: Some(file.clone()),
                    warp: None,
                    render: None,
                }),
            );
        }
        files
    }

    /// Load the pad samples `files` of a track in the background (off the audio thread).
    pub(super) fn import_kit_samples(&mut self, track: TrackId, files: Vec<(usize, PathBuf)>) {
        let rate = self.import_rate();
        for (pad, file) in files {
            self.importer
                .start(file, ImportKind::ReloadSample(track, pad), rate);
        }
    }

    /// Give the pad samples of the drum machine of a track as a kit gives
    /// them, or `None` if the track has no drum machine.
    pub(super) fn pad_samples(&self, track: TrackId) -> Option<Vec<Option<PathBuf>>> {
        self.pad_notes(track)?;
        let instrument = self.project.track(track)?.instrument.as_ref()?;
        Some(
            (0..PADS)
                .map(|pad| instrument.sample(pad).and_then(|s| s.file.clone()))
                .collect(),
        )
    }

    /// Save the drum machine of a track as a kit file, without the mutes and
    /// the solos of the pads.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no drum machine or the file cannot be written.
    pub fn save_kit(&mut self, track: TrackId, path: &Path) -> Result<(), String> {
        self.pad_notes(track)
            .ok_or_else(|| format!("Track {track} has no drum machine."))?;
        let instrument = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .ok_or_else(|| format!("Track {track} has no drum machine."))?;
        let kit = Kit {
            // The mutes keep their places with the value 0, so the index of
            // each value is the index of its parameter.
            params: (instrument.params.iter().enumerate())
                .map(|(index, value)| {
                    if drums::is_pad_mute(index) {
                        0.0
                    } else {
                        *value
                    }
                })
                .collect(),
            samples: self.pad_samples(track).unwrap_or_default(),
        };
        kit::write_kit(path, &kit)?;
        self.notice(
            NoticeKind::Info,
            format!("Saved the kit {}", path.display()),
        );
        Ok(())
    }

    /// Copy a drum pad onto another pad: all parameters except the note, with the
    /// mute, the solo and the sample. The pads can be on different tracks. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if a track has no drum machine or a pad does not exist.
    pub fn copy_pad(
        &mut self,
        (from_track, from): (TrackId, usize),
        (to_track, to): (TrackId, usize),
    ) -> Result<(), String> {
        if from >= PADS || to >= PADS {
            return Err(format!("Pads are 1 to {PADS}."));
        }
        let source = self
            .pad_notes(from_track)
            .and(self.project.track(from_track))
            .and_then(|t| t.instrument.as_ref())
            .ok_or_else(|| format!("Track {from_track} has no drum machine."))?;
        let infos = drums::params();
        let copied: Vec<(usize, f32)> = (0..drums::PAD_PARAMS)
            .filter(|param| *param != NOTE)
            .map(|param| (pad_param(from, param), pad_param(to, param)))
            .chain([
                (mute_param(from), mute_param(to)),
                (solo_param(from), solo_param(to)),
            ])
            .map(|(from, to)| {
                let value = source.params.get(from).copied();
                (to, value.unwrap_or(infos[from].default))
            })
            .collect();
        let sample = source.sample(from).cloned();
        self.pad_notes(to_track)
            .ok_or_else(|| format!("Track {to_track} has no drum machine."))?;
        self.checkpoint("Copy pad", None);
        if let Some(instrument) = self
            .project
            .track_mut(to_track)
            .and_then(|t| t.instrument.as_mut())
        {
            for (index, value) in copied {
                if let Some(slot) = instrument.params.get_mut(index) {
                    *slot = value;
                }
            }
            instrument.set_sample(to, sample);
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Put an empty looped MIDI clip into a slot of a MIDI track. It is `bars` bars long,
    /// or as long as its line (`None`). One undo step.
    ///
    /// A clip on a drum machine track gets step view settings of 1/16 notes.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track, the slot does not exist
    /// or the length is not a correct length of a line.
    pub fn insert_midi_clip(
        &mut self,
        track: TrackId,
        scene: usize,
        bars: Option<u32>,
    ) -> Result<(), String> {
        self.require_midi_track(track)?;
        let bars = bars.unwrap_or_else(|| self.line_bars(scene));
        super::lines::check_line_bars(bars)?;
        let bar = self.line_bar_ticks(scene);
        let length = f64::from(bars) * bar;
        let mut clip = MidiClip::new(Vec::new(), length, true);
        if self.pad_notes(track).is_some() {
            clip = clip.with_steps(Vec::new(), length, StepSettings::new(bar / 16.0));
        }
        self.checkpoint("Insert MIDI clip", None);
        let slot = SlotModel::new("MIDI clip", None, SlotClip::Midi(Arc::new(clip)));
        if self.project.set_slot(track, scene, Some(slot)).is_none() {
            return Err(format!("Slot {} does not exist.", scene + 1));
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Give the step view settings of a MIDI clip on a drum track: the clip
    /// settings, or 1/16 steps if the step view did not edit the clip yet.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip on a drum track.
    pub fn step_settings(&self, clip: ClipRef) -> Result<(StepSettings, [u8; PADS]), String> {
        let (track, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let notes = self
            .pad_notes(track)
            .ok_or_else(|| format!("Track {track} has no drum machine."))?;
        let settings = midi.steps().cloned().unwrap_or_else(|| {
            StepSettings::new(f64::from(sounder_core::time::TICKS_PER_QUARTER) / 4.0)
        });
        Ok((settings, notes))
    }

    /// Set step `index` of pad `pad` in a MIDI clip on a drum track, or clear
    /// it (`velocity` 0). One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip on a drum track, or the step does not exist.
    pub fn set_step(
        &mut self,
        clip: ClipRef,
        pad: usize,
        index: usize,
        velocity: u8,
    ) -> Result<(), String> {
        let (settings, pitches) = self.step_settings(clip)?;
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let count = settings.count(midi.length());
        if index >= count {
            return Err(format!("The clip has {count} steps."));
        }
        let step = (velocity > 0).then(|| sounder_model::Step {
            velocity,
            ..sounder_model::Step::default()
        });
        let pitch = pitches.get(pad).copied().ok_or("Pads are 1 to 16.")?;
        let notes = settings.write(midi.notes(), pitch, index, step, midi.length());
        let length = midi.length();
        self.set_steps(clip, notes, length, settings, "Set step")
    }

    /// Replace the notes, the length and the step view settings of a MIDI clip.
    /// The edit is one undo step named `label`.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn set_steps(
        &mut self,
        clip: ClipRef,
        notes: Vec<Note>,
        length: f64,
        steps: StepSettings,
        label: &str,
    ) -> Result<(), String> {
        let (_, old) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        self.replace_midi_clip(clip, old.with_steps(notes, length, steps), label);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack};

    /// D-3: the use of the pads comes from all clips of the track, only from
    /// the part of a clip that plays, and only for a drum machine.
    #[test]
    fn pad_use_reads_the_clips_of_the_track() {
        let mut controller = crate::controller::offline_controller();
        let kind = |kind| NewTrack::Midi(Some(InstrumentChoice::Builtin(kind)));
        let track = controller
            .add_track(kind(InstrumentKind::Drums), None)
            .unwrap();
        let synth = controller
            .add_track(kind(InstrumentKind::Synth), None)
            .unwrap();
        controller.add_scene("one");
        controller.insert_midi_clip(track, 0, Some(1)).unwrap();
        let slot = ClipRef::Slot(track, 0);
        let hit = |start: f64, pad: u8| Note::new(start, 120.0, drums::FIRST_NOTE + pad, 100);
        let notes = vec![hit(0.0, 0), hit(960.0, 1), hit(0.0, 40)];
        controller.set_notes(slot, notes, "Notes").unwrap();
        let song = controller
            .insert_timeline_midi_clip(track, 0.0, 3_840.0)
            .unwrap();
        let clip = ClipRef::Timeline(song);
        let notes = vec![hit(0.0, 0), hit(2_880.0, 2)];
        controller.set_notes(clip, notes, "Notes").unwrap();

        let used = |controller: &Controller, open| controller.pad_use(track, open)[..4].to_vec();
        use PadUse::{None as No, Open, Other};
        assert_eq!(used(&controller, Some(slot)), [Open, Open, Other, No]);
        assert_eq!(used(&controller, Some(clip)), [Open, Other, Open, No]);
        assert_eq!(used(&controller, None), [Other, Other, Other, No]);
        let gone = ClipRef::Slot(synth, 0);
        assert_eq!(used(&controller, Some(gone)), [Other, Other, Other, No]);
        controller.trim_clip_end(song, 1_920.0).unwrap();
        assert_eq!(used(&controller, None), [Other, Other, No, No]);
        assert_eq!(controller.pad_use(synth, None), [No; PADS]);
        assert_eq!(controller.pad_lights(synth).lit, [false; PADS]);
    }

    /// D-2: the clip that a track plays, for the line of the clip editor.
    #[test]
    fn the_playing_clip_is_of_the_grid_or_of_the_arrangement() {
        use sounder_engine::{LaneStatus, Source};
        let mut controller = crate::controller::offline_controller();
        let drums = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Drums)));
        let track = controller.add_track(drums, None).unwrap();
        controller.add_scene("one");
        controller.insert_midi_clip(track, 0, Some(1)).unwrap();
        let song = controller
            .insert_timeline_midi_clip(track, 3_840.0, 3_840.0)
            .unwrap();
        assert_eq!(controller.playing_midi_clip(track), None, "nothing plays");
        let lane = |playing: Option<usize>, arrangement| LaneStatus {
            playing,
            arrangement,
            ..LaneStatus::default()
        };
        controller.report_lane_for_tests(track, lane(None, true));
        for (position, clip) in [(0.0, None), (4_000.0, Some(ClipRef::Timeline(song)))] {
            controller.settings.position = position;
            controller.report_source_for_tests(Source::Arrangement, true, position);
            assert_eq!(controller.playing_midi_clip(track), clip);
        }
        controller.report_lane_for_tests(track, lane(Some(0), false));
        controller.report_source_for_tests(Source::Grid, true, 4_000.0);
        let slot = Some(ClipRef::Slot(track, 0));
        assert_eq!(controller.playing_midi_clip(track), slot);
        controller.report_lane_for_tests(track, lane(None, false));
        assert_eq!(controller.playing_midi_clip(track), None);
    }

    #[test]
    fn drum_track_has_pad_notes_and_steps_edit_clip() {
        let mut controller = crate::controller::offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let track = controller
            .add_track(NewTrack::Midi(Some(drums)), None)
            .unwrap();
        let notes = controller.pad_notes(track).unwrap();
        assert_eq!(notes[0], 36);
        assert_eq!(notes[15], 51);
        controller.add_scene("one");
        controller.insert_midi_clip(track, 0, Some(1)).unwrap();
        let clip = ClipRef::Slot(track, 0);
        let (_, midi) = controller.midi_clip(clip).unwrap();
        assert_eq!(midi.steps().map(|s| s.count(midi.length())), Some(16));
        let settings = StepSettings::new(240.0);
        let step = sounder_model::Step::default();
        let written = settings.write(&[], 36, 2, Some(step), 3_840.0);
        controller
            .set_steps(clip, written, 3_840.0, settings.clone(), "Set step")
            .unwrap();
        let (_, midi) = controller.midi_clip(clip).unwrap();
        assert_eq!(midi.steps(), Some(&settings));
        assert_eq!(midi.notes()[0].start, 480.0);
        controller.undo().unwrap();
        let (_, midi) = controller.midi_clip(clip).unwrap();
        assert!(midi.notes().is_empty());
        assert!(
            controller
                .load_kit(track, Path::new("/no/such.sounderkit"))
                .is_err()
        );
    }

    #[test]
    fn factory_kit_presets_load_the_kit_samples_and_a_saved_preset_keeps_them() {
        let mut controller = crate::controller::offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let track = controller
            .add_track(NewTrack::Midi(Some(drums)), None)
            .unwrap();
        let owner = sounder_plugin::Owner::Instrument(track);
        let root = crate::presets::factory_root().unwrap();
        for name in ["Industrial", "Hardcore", "Electro", "Acoustic-ish"] {
            let preset = root.join(format!("builtin.drums/{name} kit.sounderpreset"));
            controller.load_preset(owner, &preset).unwrap();
            let kit = kit::read_kit(
                &Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("demo/kits/{}.sounderkit", name.to_lowercase())),
            )
            .unwrap();
            let samples = controller.pad_samples(track).unwrap();
            assert_eq!(samples, kit.samples, "{name}");
            assert!(samples.iter().flatten().all(|f| f.is_file()), "{name}");
            let instrument = controller.project.track(track).unwrap().instrument.as_ref();
            assert_eq!(instrument.unwrap().params[..PADS], kit.params[..PADS]);
        }
        // A preset state keeps the samples with paths relative to the preset folder.
        let state = controller.preset_state(owner).unwrap();
        let user = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/test-drum-preset-{}", std::process::id()));
        let preset = sounder_model::PluginPreset {
            plugin_id: "builtin.drums".into(),
            name: "Mine".into(),
            state: Some(state),
            rack: None,
            tags: Vec::new(),
        };
        let path = crate::presets::save(&user, &preset).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let saved = sounder_model::PluginPreset::from_ron(&text).unwrap();
        let saved = String::from_utf8(saved.state.unwrap()).unwrap();
        assert!(
            saved.contains("padsample 1 ../../../demo/audio/drums/"),
            "{saved}"
        );
        let kept = controller.pad_samples(track);
        controller.undo().unwrap();
        assert_ne!(controller.pad_samples(track), kept);
        controller.load_preset(owner, &path).unwrap();
        assert_eq!(controller.pad_samples(track), kept);
        std::fs::remove_dir_all(user).unwrap();
    }

    #[test]
    fn note_repeat_is_on_for_one_midi_track() {
        let mut controller = crate::controller::offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let first = controller
            .add_track(NewTrack::Midi(Some(drums.clone())), None)
            .unwrap();
        let second = controller
            .add_track(NewTrack::Midi(Some(drums)), None)
            .unwrap();
        let audio = controller.add_track(NewTrack::Audio, None).unwrap();
        assert!(controller.set_note_repeat(audio, Some(240.0)).is_err());
        controller.set_note_repeat(first, Some(240.0)).unwrap();
        assert_eq!(controller.note_repeat(first), Some(240.0));
        controller.set_note_repeat(second, Some(120.0)).unwrap();
        assert_eq!(controller.note_repeat(first), None);
        assert_eq!(controller.note_repeat(second), Some(120.0));
        controller.set_note_repeat(second, None).unwrap();
        assert_eq!(controller.note_repeat(second), None);
    }

    fn drum_controller() -> (Controller, TrackId) {
        let mut controller = crate::controller::offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let track = controller
            .add_track(NewTrack::Midi(Some(drums)), None)
            .unwrap();
        (controller, track)
    }

    /// D-1, D-3: a mute, a solo and "Clear all" are one undo step each, and no
    /// one builds the graph again.
    #[test]
    fn pad_mutes_are_one_undo_step_each_without_a_new_graph() {
        let (mut c, track) = drum_controller();
        let depth = c.history_depth();
        c.sent.clear();
        c.set_pad_mute(track, 2, true).unwrap();
        c.set_pad_solo(track, 4, true).unwrap();
        c.set_pad_solo(track, 5, true).unwrap();
        c.set_pad_solo(track, 5, true).unwrap();
        assert_eq!(c.history_depth(), depth + 3, "the same state is no step");
        assert_eq!(c.sent.len(), 3, "{:?}", c.sent);
        assert!(c.sent.iter().all(|s| s.starts_with("SetInstrumentParam")));
        let mutes = c.pad_mutes(track).unwrap();
        assert!(mutes.muted[2] && mutes.soloed[4] && mutes.soloed[5]);
        c.clear_pad_mutes(track).unwrap();
        assert!(!c.pad_mutes(track).unwrap().any());
        assert_eq!(c.undo().unwrap(), "Clear pad mutes");
        assert_eq!(c.pad_mutes(track), Some(mutes));
        assert_eq!(c.undo().unwrap(), "Solo pad");
        assert!(!c.pad_mutes(track).unwrap().soloed[5]);
        assert!(c.set_pad_mute(track, PADS, true).is_err());
        let audio = c.add_track(NewTrack::Audio, None).unwrap();
        assert!(c.set_pad_mute(audio, 0, true).is_err());
        assert!(c.clear_pad_mutes(audio).is_err());
        assert_eq!(c.pad_mutes(audio), None);
    }

    /// D-4: a copied pad and a track preset keep the mutes. A kit, a preset
    /// and a new instrument start with all pads on.
    #[test]
    fn pad_mutes_go_with_the_pad_and_not_with_a_kit() {
        let (mut c, track) = drum_controller();
        c.set_pad_mute(track, 1, true).unwrap();
        c.set_pad_solo(track, 1, true).unwrap();
        c.copy_pad((track, 1), (track, 7)).unwrap();
        let mutes = c.pad_mutes(track).unwrap();
        assert!(mutes.muted[7] && mutes.soloed[7]);
        assert_eq!(c.pad_notes(track).unwrap()[7], 43, "the note stays");
        let preset = c.project().track_preset(track).unwrap();
        let instrument = preset.tracks()[0].instrument.as_ref().unwrap();
        assert_eq!(PadMutes::of(&instrument.params), mutes);

        let folder = std::env::temp_dir().join(format!("sounder-mutes-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("mine.sounderkit");
        c.save_kit(track, &path).unwrap();
        let saved = kit::read_kit(&path).unwrap().params;
        assert!(!PadMutes::of(&saved).any(), "a kit has no mutes");
        c.load_kit(track, &path).unwrap();
        assert!(!c.pad_mutes(track).unwrap().any());
        c.undo().unwrap();
        assert_eq!(c.pad_mutes(track), Some(mutes));
        let state = c
            .preset_state(sounder_plugin::Owner::Instrument(track))
            .unwrap();
        let state = String::from_utf8(state).unwrap();
        assert!(state.contains("Pad 2 Tune = ") && state.contains("Volume = "));
        assert!(!state.contains("Mute") && !state.contains("Solo"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Phase 163: a kit, a preset, a copied pad, MIDI learn, automation and
    /// undo have the end and the pitch envelope of a pad.
    #[test]
    fn the_end_and_the_pitch_envelope_are_everywhere() {
        use sounder_dsp::drums::{END, PITCH_AMOUNT, PITCH_TIME, VOLUME};
        use sounder_model::{AutomationTarget, LearnTarget};
        let (mut c, track) = drum_controller();
        let new = [(END, 0.5), (PITCH_AMOUNT, -12.0), (PITCH_TIME, 0.25)];
        let read = |c: &Controller, pad: usize| {
            let instrument = c.project().track(track).unwrap().instrument.as_ref();
            new.map(|(param, _)| instrument.unwrap().params[pad_param(pad, param)])
        };
        for (param, value) in new {
            c.set_instrument_param(track, pad_param(2, param), value)
                .unwrap();
        }
        c.copy_pad((track, 2), (track, 9)).unwrap();
        assert_eq!(read(&c, 9), [0.5, -12.0, 0.25]);
        c.undo().unwrap();
        assert_eq!(read(&c, 9), [1.0, 0.0, 0.1]);

        let folder = std::env::temp_dir().join(format!("sounder-ends-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("mine.sounderkit");
        c.save_kit(track, &path).unwrap();
        let state = c
            .preset_state(sounder_plugin::Owner::Instrument(track))
            .unwrap();
        let state = String::from_utf8(state).unwrap();
        assert!(state.contains("Pad 3 End = 0.5"), "{state}");
        assert!(state.contains("Pad 3 Pitch envelope = -12"));
        for (param, _) in new {
            let default = drums::params()[pad_param(2, param)].default;
            c.set_instrument_param(track, pad_param(2, param), default)
                .unwrap();
        }
        c.load_kit(track, &path).unwrap();
        assert_eq!(read(&c, 2), [0.5, -12.0, 0.25]);
        // A kit of an older version has none of them.
        let mut kit = kit::read_kit(&path).unwrap();
        kit.params.truncate(VOLUME + 1);
        kit::write_kit(&path, &kit).unwrap();
        c.load_kit(track, &path).unwrap();
        assert_eq!(read(&c, 2), [1.0, 0.0, 0.1]);
        std::fs::remove_dir_all(folder).unwrap();

        let end = pad_param(2, END);
        c.apply_control(LearnTarget::Instrument(track, end), 0);
        assert_eq!(read(&c, 2)[0], 0.0);
        let info = c
            .target_info(track, AutomationTarget::Instrument(end))
            .unwrap();
        assert!(info.label.param.ends_with("Pad 3 End"), "{info:?}");
        assert_eq!(info.scale.format(1.0), "100 %");
    }

    /// D-4: the mutes are parameters, so MIDI learn, a computer key and
    /// automation work, and a lane shows On and Off.
    #[test]
    fn midi_learn_and_automation_reach_a_pad_mute() {
        use sounder_model::{AutomationTarget, LearnTarget};
        let (mut c, track) = drum_controller();
        let target = LearnTarget::Instrument(track, mute_param(3));
        for (value, on) in [(127, true), (0, false), (64, true)] {
            c.apply_control(target, value);
            assert_eq!(c.pad_mutes(track).unwrap().muted[3], on, "{value}");
        }
        let info = c
            .target_info(track, AutomationTarget::Instrument(mute_param(3)))
            .unwrap();
        assert!(info.label.param.ends_with("Pad 4 Mute"), "{info:?}");
        assert_eq!(info.scale.format(1.0), "On");
        assert_eq!(info.scale.format(0.0), "Off");
    }
}
