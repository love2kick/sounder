//! The imports of audio files: their start, and what their result does to the project.

use std::path::{Path, PathBuf};

use sounder_engine::{ClipParams, ClipSource, TrackId};
use sounder_io::import::{ImportedAudio, ImportedSource};
use sounder_model::{
    AudioTimelineClip, ClipModel, ClipRepeat, SlotClip, SlotModel, TimelineClip, TimelineContent,
};

use super::{Controller, NoticeKind, Try, file_name, lines};
use crate::importer::{ClipPlacement, ImportDone, ImportKind};
use crate::preview_level::PreviewLevel;

/// An imported file for the timeline or for the clip slots.
pub(super) struct Loaded {
    pub(super) path: PathBuf,
    /// The file name for people.
    pub(super) name: String,
    /// The length in frames at the sample rate of the clip.
    pub(super) frames: u64,
    pub(super) clip: ClipModel,
    /// The tempo of a loop in BPM, or `None`.
    pub(super) loop_tempo: Option<f64>,
}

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
    fn import_clip(&mut self, audio: &ImportedAudio, path: &Path) -> Option<ClipModel> {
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
        let kind = match kind {
            ImportKind::Reference => return self.finish_reference(path, result, reference),
            ImportKind::Try { ticket, .. } => {
                return self.finish_try_load(ticket, result, (level, before_level));
            }
            kind => kind,
        };
        let audio = match result {
            Ok(audio) => audio,
            Err(error) => return self.import_failed(&kind, path, &error.to_string()),
        };
        self.stop_try_for(&kind);
        match kind {
            ImportKind::Sample(track, index) => {
                self.end_try_of_sample(track, index);
                self.set_sample(track, index, path, audio, true);
            }
            ImportKind::ReloadSample(track, index) => {
                self.set_sample(track, index, path, audio, false);
            }
            ImportKind::Impulse => self.set_impulse_audio(&path, audio),
            ImportKind::Preview => self.preview_import(&path, audio, level),
            kind => self.place_import(kind, path, &audio, loop_tempo),
        }
    }

    /// Tell the user that a file did not load. A file of the project goes into the list of the
    /// missing files.
    fn import_failed(&mut self, kind: &ImportKind, path: PathBuf, error: &str) {
        if matches!(kind, ImportKind::Render { .. }) {
            self.render_import_done();
        }
        let of_project = matches!(
            kind,
            ImportKind::Open
                | ImportKind::Sample(..)
                | ImportKind::ReloadSample(..)
                | ImportKind::Impulse
        );
        let file = path.display();
        let text = if of_project {
            format!("Missing file {file}: {error}. Its clips are silent. Relink it or skip it.")
        } else {
            format!("Cannot load {file}: {error}")
        };
        self.notice(NoticeKind::Error, text);
        if of_project {
            self.add_missing(path);
        }
    }

    /// Stop the try of a sound if the import makes its own undo step: audio that a person
    /// loaded before the try must not keep the try.
    fn stop_try_for(&mut self, kind: &ImportKind) {
        let on_try = self.trying().map(Try::track);
        let has_step = match kind {
            ImportKind::NewTrack
            | ImportKind::Place { .. }
            | ImportKind::Slot { .. }
            | ImportKind::Render { .. } => true,
            ImportKind::Sample(track, _) => Some(*track) != on_try,
            _ => false,
        };
        if has_step {
            self.stop_try();
        }
    }

    /// Play a file of the browser.
    fn preview_import(&mut self, path: &Path, audio: ImportedAudio, level: Option<PreviewLevel>) {
        let sound = match audio.source {
            ImportedSource::Memory(buffer) => level.map(|level| (buffer, level)),
            ImportedSource::Stream(_) => None,
        };
        self.play_preview(path, sound);
    }

    /// Put imported audio into the timeline or the clip slots, then give the engine the change.
    fn place_import(
        &mut self,
        kind: ImportKind,
        path: PathBuf,
        audio: &ImportedAudio,
        loop_tempo: Option<f64>,
    ) {
        let Some(clip) = self.import_clip(audio, &path) else {
            return;
        };
        let clip_rate = clip.sample_rate;
        let file = Loaded {
            name: file_name(&path),
            path: path.clone(),
            frames: audio.frames,
            clip,
            loop_tempo,
        };
        let reload = match kind {
            ImportKind::NewTrack => Some(self.import_new_track(file)),
            ImportKind::Place {
                track,
                placements,
                replace,
                takes,
            } => self.import_to_timeline(file, track, &placements, (replace, takes)),
            ImportKind::ReloadClips => Some(self.reload_clips(&file)),
            ImportKind::Slot {
                track,
                scene,
                looped,
            } => self.import_to_slot(file, (track, scene), looped),
            ImportKind::ReloadSlot(track, scene) => Some(self.reload_slot(&file, track, scene)),
            ImportKind::Open => {
                self.fill_opened_audio(&path, &file.clip, file.frames);
                Some(ImportKind::Open)
            }
            ImportKind::Render {
                track,
                slot,
                regions,
            } => {
                let slot = slot.map(|(scene, looped, template)| (scene, looped, *template.0));
                let reload = match &slot {
                    None => ImportKind::ReloadClips,
                    Some((scene, ..)) => ImportKind::ReloadSlot(track, *scene),
                };
                self.place_rendered_audio(track, slot, &regions, file);
                Some(reload)
            }
            ImportKind::Sample(..)
            | ImportKind::ReloadSample(..)
            | ImportKind::Preview
            | ImportKind::Reference
            | ImportKind::Try { .. }
            | ImportKind::Impulse => None,
        };
        if let Some(reload) = reload {
            self.play_import(path, reload, clip_rate);
        }
    }

    /// Give the engine the new audio with the sample rate `clip_rate`, or start the import
    /// `reload` if the sample rate of the output changed during the import.
    fn play_import(&mut self, path: PathBuf, reload: ImportKind, clip_rate: u32) {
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

    /// Make a new track with the file. Give the import for a new sample rate.
    fn import_new_track(&mut self, file: Loaded) -> ImportKind {
        let storage = match file.clip.source {
            ClipSource::Stream(_) => "streams from disk",
            _ => "in memory",
        };
        let name = file.name;
        let seconds = file.frames as f64 / f64::from(file.clip.sample_rate);
        self.checkpoint(&format!("Load {name}"), None);
        let warp = self.new_loop_warp(&name, file.loop_tempo);
        let id = self
            .project
            .add_audio_track(name.clone(), Some(file.path), file.clip);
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

    /// Put clips of the file onto the timeline of `track`. `replace` and `takes` are those of
    /// [`ImportKind::Place`]. Give the import for a new sample rate, or `None` if the user
    /// removed the track during the import.
    fn import_to_timeline(
        &mut self,
        file: Loaded,
        track: TrackId,
        placements: &[ClipPlacement],
        (replace, takes): (bool, bool),
    ) -> Option<ImportKind> {
        self.project.track(track)?;
        self.checkpoint(&format!("Add {}", file.name), None);
        let tempo = self.settings.tempo;
        let warp = self.new_loop_warp(&file.name, file.loop_tempo);
        for (index, placement) in placements.iter().enumerate() {
            let mut audio_clip = AudioTimelineClip::new(ClipModel {
                params: placement.params(file.frames, file.clip.sample_rate),
                ..file.clip.clone()
            });
            if let Some((bpm, mode)) = warp {
                (audio_clip.warp, audio_clip.warp_mode) = (Some(bpm), mode);
            }
            let clip = TimelineClip {
                color: None,
                id: self.project.new_clip_id(),
                name: file.name.clone(),
                file: Some(file.path.clone()),
                content: TimelineContent::Audio(audio_clip),
                envelopes: Vec::new(),
            };
            if takes {
                self.project.add_take(track, std::slice::from_ref(&clip));
                // Only the last pass of a loop recording plays.
                if index + 1 < placements.len() {
                    continue;
                }
            }
            if replace {
                let (start, end) = (clip.start(), clip.end(tempo));
                let map = self.tempo_timeline_48k();
                self.project.clear_range(track, start, end, &map);
            }
            self.project.insert_clip(track, clip);
        }
        if warp.is_some() {
            self.refresh_warp();
        }
        Some(ImportKind::ReloadClips)
    }

    /// Put the file into the clip slot (track, scene index). Give the import for a new sample
    /// rate, or `None` if the user removed the slot during the import.
    fn import_to_slot(
        &mut self,
        file: Loaded,
        (track, scene): (TrackId, usize),
        looped: bool,
    ) -> Option<ImportKind> {
        self.check_slot(track, scene).ok()?;
        let warp = self.new_loop_warp(&file.name, file.loop_tempo);
        // A slot is narrow: its name has no file extension.
        let slot_name =
            (file.path.file_stem()).map_or(file.name, |stem| stem.to_string_lossy().into_owned());
        let mut slot_clip = AudioTimelineClip::new(ClipModel {
            params: ClipParams {
                looped,
                ..ClipParams::full(file.frames, 0.0, file.clip.sample_rate as f32)
            },
            ..file.clip
        });
        if let Some((bpm, mode)) = warp {
            let bpm = lines::whole_bar_tempo(&slot_clip, bpm, self.line_bar_ticks(scene));
            (slot_clip.warp, slot_clip.warp_mode) = (Some(bpm), mode);
        }
        let mut slot = SlotModel::new(slot_name, Some(file.path), SlotClip::Audio(slot_clip));
        if looped {
            slot.set_repeat(ClipRepeat::Fill);
        }
        self.checkpoint("Load into slot", None);
        let _ = self.project.set_slot(track, scene, Some(slot));
        if warp.is_some() {
            self.refresh_warp();
        }
        Some(ImportKind::ReloadSlot(track, scene))
    }

    /// Replace the audio of the timeline clips of the file that have another sample rate.
    fn reload_clips(&mut self, file: &Loaded) -> ImportKind {
        self.apply_everywhere(|project| {
            for clip in project.clips_mut() {
                if clip.file.as_ref() == Some(&file.path)
                    && let TimelineContent::Audio(old) = &mut clip.content
                {
                    file.reload(old);
                }
            }
        });
        ImportKind::ReloadClips
    }

    /// Replace the audio of a clip slot of the file that has another sample rate.
    fn reload_slot(&mut self, file: &Loaded, track: TrackId, scene: usize) -> ImportKind {
        self.apply_everywhere(|project| {
            if let Some(slot) = project.slot_mut(track, scene)
                && slot.file.as_ref() == Some(&file.path)
                && let SlotClip::Audio(old) = &mut slot.clip
            {
                file.reload(old);
            }
        });
        ImportKind::ReloadSlot(track, scene)
    }
}

impl Loaded {
    /// Give a clip of this file the new audio if it has another sample rate.
    fn reload(&self, old: &mut AudioTimelineClip) {
        let (old_rate, new_rate) = (old.clip.sample_rate, self.clip.sample_rate);
        if old_rate != new_rate {
            let ratio = f64::from(new_rate) / f64::from(old_rate);
            old.reload_at_rate(self.clip.clone(), ratio, self.frames);
        }
    }
}
