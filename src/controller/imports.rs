//! The imports of audio files: their start, and what their result does to the project.

use std::path::PathBuf;

use sounder_engine::{ClipParams, ClipSource};
use sounder_io::import::ImportedAudio;
use sounder_model::{
    AudioTimelineClip, ClipModel, ClipRepeat, SlotClip, SlotModel, TimelineClip, TimelineContent,
};

use super::{Controller, NoticeKind, Try, file_name, lines};
use crate::importer::{ImportDone, ImportKind};

impl Controller {
    /// Set the length in seconds above which new imports stream from disk.
    pub fn set_stream_threshold(&mut self, seconds: f64) {
        self.importer.set_stream_threshold(seconds);
    }

    /// The number of imports in progress.
    pub fn pending_imports(&self) -> usize {
        self.importer.pending()
    }

    /// Start the import of an audio file into a new track. A MIDI file makes
    /// a new MIDI track at once (see [`Controller::load_midi_track`]).
    ///
    /// # Errors
    ///
    /// Gives a message if a MIDI file cannot be read.
    pub fn load(&mut self, path: PathBuf) -> Result<(), String> {
        if crate::midi_file::is_midi_file(&path) {
            return self.load_midi_track(&path).map(|_| ());
        }
        let rate = self.import_rate();
        self.importer.start(path, ImportKind::NewTrack, rate);
        Ok(())
    }

    /// Make the clip model for imported audio, or give a notice and `None`.
    fn import_clip(&mut self, audio: &ImportedAudio, path: &std::path::Path) -> Option<ClipModel> {
        match self.importer.clip(audio, None) {
            Ok(clip) => Some(clip),
            Err(error) => {
                self.notice(
                    NoticeKind::Error,
                    format!("Cannot open the stream of {}: {error}", path.display()),
                );
                None
            }
        }
    }

    /// Use the result of an import: make a new track, put clips on a track or
    /// into a slot, or replace audio after a sample rate change.
    pub(super) fn handle_import(&mut self, done: ImportDone) {
        let ImportDone {
            kind,
            path,
            result,
            loop_tempo,
            level,
            before_level,
            reference,
        } = done;
        if kind == ImportKind::Reference {
            self.finish_reference(path, result, reference);
            return;
        }
        if let ImportKind::Try { ticket, .. } = kind {
            self.finish_try_load(ticket, result, (level, before_level));
            return;
        }
        let audio = match result {
            Ok(audio) => audio,
            Err(error) => {
                if matches!(kind, ImportKind::Render { .. }) {
                    self.render_import_done();
                }
                if matches!(
                    kind,
                    ImportKind::Open
                        | ImportKind::Sample(..)
                        | ImportKind::ReloadSample(..)
                        | ImportKind::Impulse
                ) {
                    self.notice(
                        NoticeKind::Error,
                        format!(
                            "Missing file {}: {error}. Its clips are silent. Relink it or skip it.",
                            path.display()
                        ),
                    );
                    self.add_missing(path);
                } else {
                    self.notice(
                        NoticeKind::Error,
                        format!("Cannot load {}: {error}", path.display()),
                    );
                }
                return;
            }
        };
        // Audio that a person loaded before the try makes its own undo step. It
        // must not keep the try.
        let on_try = self.trying().map(Try::track);
        if matches!(
            kind,
            ImportKind::NewTrack
                | ImportKind::Place { .. }
                | ImportKind::Slot { .. }
                | ImportKind::Render { .. }
        ) || matches!(kind, ImportKind::Sample(track, _) if Some(track) != on_try)
        {
            self.stop_try();
        }
        if let ImportKind::Sample(track, index) | ImportKind::ReloadSample(track, index) = kind {
            let user = matches!(kind, ImportKind::Sample(..));
            if user {
                self.end_try_of_sample(track, index);
            }
            self.set_sample(track, index, path, audio, user);
            return;
        }
        if let ImportKind::Impulse = kind {
            self.set_impulse_audio(&path, audio);
            return;
        }
        if let ImportKind::Preview = kind {
            let sound = match audio.source {
                sounder_io::import::ImportedSource::Memory(buffer) => level.map(|l| (buffer, l)),
                sounder_io::import::ImportedSource::Stream(_) => None,
            };
            self.play_preview(&path, sound);
            return;
        }
        let Some(clip) = self.import_clip(&audio, &path) else {
            return;
        };
        let clip_rate = clip.sample_rate;
        let name = file_name(&path);

        // The import to start again if the sample rate changed during this import.
        let reload = match kind {
            ImportKind::NewTrack => {
                let storage = if matches!(clip.source, ClipSource::Stream(_)) {
                    "streams from disk"
                } else {
                    "in memory"
                };
                let seconds = audio.frames as f64 / f64::from(audio.sample_rate);
                self.checkpoint(&format!("Load {name}"), None);
                let warp = self.new_loop_warp(&name, loop_tempo);
                let id = self
                    .project
                    .add_audio_track(name.clone(), Some(path.clone()), clip);
                if let Some(warp) = warp
                    && let Some(clip) = self.project.track(id).and_then(|t| t.clips.first())
                {
                    let clip = clip.id;
                    self.project.change_clip(clip, |clip| {
                        if let TimelineContent::Audio(audio) = &mut clip.content {
                            (audio.warp, audio.warp_mode) = (Some(warp.0), warp.1);
                        }
                    });
                    self.refresh_warp();
                }
                self.notice(
                    NoticeKind::Info,
                    format!("Track {id}: {name} ({seconds:.1} s, {storage})."),
                );
                ImportKind::ReloadClips
            }
            ImportKind::Place {
                track,
                placements,
                replace,
                takes,
            } => {
                if self.project.track(track).is_none() {
                    // The user removed the track during the import.
                    return;
                }
                self.checkpoint(&format!("Add {name}"), None);
                let tempo = self.settings.tempo;
                let count = placements.len();
                let warp = self.new_loop_warp(&name, loop_tempo);
                for (index, placement) in placements.iter().enumerate() {
                    let mut audio_clip = AudioTimelineClip::new(ClipModel {
                        params: placement.params(audio.frames, audio.sample_rate),
                        ..clip.clone()
                    });
                    if let Some((bpm, mode)) = warp {
                        (audio_clip.warp, audio_clip.warp_mode) = (Some(bpm), mode);
                    }
                    let content = TimelineContent::Audio(audio_clip);
                    let timeline_clip = TimelineClip {
                        color: None,
                        id: self.project.new_clip_id(),
                        name: name.clone(),
                        file: Some(path.clone()),
                        content,
                        envelopes: Vec::new(),
                    };
                    if takes {
                        self.project
                            .add_take(track, std::slice::from_ref(&timeline_clip));
                        // Only the last pass of a loop recording plays.
                        if index + 1 < count {
                            continue;
                        }
                    }
                    if replace {
                        let (start, end) = (timeline_clip.start(), timeline_clip.end(tempo));
                        let map = self.tempo_timeline_48k();
                        self.project.clear_range(track, start, end, &map);
                    }
                    self.project.insert_clip(track, timeline_clip);
                }
                if warp.is_some() {
                    self.refresh_warp();
                }
                ImportKind::ReloadClips
            }
            ImportKind::ReloadClips => {
                let frames = audio.frames;
                self.apply_everywhere(|project| {
                    for timeline_clip in project.clips_mut() {
                        if timeline_clip.file.as_ref() != Some(&path) {
                            continue;
                        }
                        let TimelineContent::Audio(old) = &mut timeline_clip.content else {
                            continue;
                        };
                        if old.clip.sample_rate == clip_rate {
                            continue;
                        }
                        let ratio = f64::from(clip_rate) / f64::from(old.clip.sample_rate);
                        old.reload_at_rate(clip.clone(), ratio, frames);
                    }
                });
                ImportKind::ReloadClips
            }
            ImportKind::Slot {
                track,
                scene,
                looped,
            } => {
                if self.check_slot(track, scene).is_err() {
                    return;
                }
                let warp = self.new_loop_warp(&name, loop_tempo);
                // A slot is narrow: its name has no file extension.
                let slot_name = path
                    .file_stem()
                    .map_or(name, |stem| stem.to_string_lossy().into_owned());
                let mut slot_clip = AudioTimelineClip::new(ClipModel {
                    params: ClipParams {
                        looped,
                        ..ClipParams::full(audio.frames, 0.0, audio.sample_rate as f32)
                    },
                    ..clip
                });
                if let Some((bpm, mode)) = warp {
                    let bpm = lines::whole_bar_tempo(&slot_clip, bpm, self.line_bar_ticks(scene));
                    (slot_clip.warp, slot_clip.warp_mode) = (Some(bpm), mode);
                }
                let mut slot =
                    SlotModel::new(slot_name, Some(path.clone()), SlotClip::Audio(slot_clip));
                if looped {
                    slot.set_repeat(ClipRepeat::Fill);
                }
                self.checkpoint("Load into slot", None);
                let _ = self.project.set_slot(track, scene, Some(slot));
                if warp.is_some() {
                    self.refresh_warp();
                }
                ImportKind::ReloadSlot(track, scene)
            }
            ImportKind::ReloadSlot(track, scene) => {
                let frames = audio.frames;
                self.apply_everywhere(|project| {
                    if let Some(slot) = project.slot_mut(track, scene)
                        && slot.file.as_ref() == Some(&path)
                        && let SlotClip::Audio(old) = &mut slot.clip
                        && old.clip.sample_rate != clip_rate
                    {
                        let ratio = f64::from(clip_rate) / f64::from(old.clip.sample_rate);
                        old.reload_at_rate(clip.clone(), ratio, frames);
                    }
                });
                ImportKind::ReloadSlot(track, scene)
            }
            ImportKind::Open => {
                self.fill_opened_audio(&path, &clip, audio.frames);
                ImportKind::Open
            }
            ImportKind::Render {
                track,
                slot,
                regions,
            } => {
                let frames = audio.frames;
                let reload = match &slot {
                    None => ImportKind::ReloadClips,
                    Some((scene, ..)) => ImportKind::ReloadSlot(track, *scene),
                };
                self.place_rendered_audio(
                    track,
                    slot.map(|(scene, looped, template)| (scene, looped, *template.0)),
                    &regions,
                    path.clone(),
                    clip,
                    frames,
                );
                reload
            }
            ImportKind::Sample(..)
            | ImportKind::ReloadSample(..)
            | ImportKind::Preview
            | ImportKind::Reference
            | ImportKind::Try { .. }
            | ImportKind::Impulse => return,
        };

        match self.sample_rate() {
            Some(rate) if rate != clip_rate => self.importer.start(path, reload, rate),
            Some(_) => {
                self.rebuild_graph();
                self.refresh_warp();
            }
            // The next engine gets the clip in `start_audio`.
            None => {}
        }
    }
}
