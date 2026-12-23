//! Audio clip edits: gain, transpose, reverse, fades, crossfades, warp
//! markers and modes, tempo detection, consolidate, slicing, drum
//! conversion, and take lanes.

use std::path::PathBuf;
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::level::db_to_gain;
use sounder_engine::TrackId;
use sounder_model::{
    AudioTimelineClip, ClipId, ClipSource, ExternalInput, InstrumentKind, MIN_CLIP_TICKS,
    MidiArrangementClip, TimelineClip, TimelineContent, WarpMarker, WarpMode, frames_per_tick,
};

use super::mixing::{chrono_stamp, sanitize};
use super::tracks::{InstrumentChoice, NewTrack};
use super::{Controller, NoticeKind};
use crate::audio_edit::{self, SliceMode};
use crate::importer::{ClipPlacement, ImportKind};

/// The largest transpose of a clip in semitones, in both directions.
pub const MAX_TRANSPOSE: f32 = 48.0;

/// The longest clip fade in milliseconds.
pub const MAX_FADE_MS: f32 = 10_000.0;

impl Controller {
    /// Give the audio of an audio clip: the clip, its track and its source buffer in memory.
    fn memory_audio(
        &self,
        id: ClipId,
    ) -> Result<(TrackId, &AudioTimelineClip, Arc<AudioBuffer>), String> {
        let (track, clip) = self
            .project
            .clip(id)
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
        let TimelineContent::Audio(audio) = &clip.content else {
            return Err("This edit is for audio clips only.".into());
        };
        let ClipSource::Memory(buffer) = &audio.clip.source else {
            return Err("This edit needs a clip in memory. This clip streams from disk.".into());
        };
        Ok((track, audio, Arc::clone(buffer)))
    }

    /// Change the audio part of a clip with an undo step.
    fn edit_audio(
        &mut self,
        id: ClipId,
        label: &str,
        change: impl FnOnce(&mut AudioTimelineClip, f64),
    ) -> Result<(), String> {
        let (_, clip) = self
            .project
            .clip(id)
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
        if !matches!(clip.content, TimelineContent::Audio(_)) {
            return Err("This edit is for audio clips only.".into());
        }
        self.edit_clip(id, label, |clip, tempo| {
            if let TimelineContent::Audio(audio) = &mut clip.content {
                change(audio, tempo);
            }
        })?;
        self.refresh_warp();
        Ok(())
    }

    /// Set the gain of an audio clip in dB.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip.
    pub fn set_clip_gain(&mut self, id: ClipId, db: f32) -> Result<(), String> {
        let gain = db_to_gain(db.clamp(-70.0, 24.0));
        self.edit_audio(id, "Clip gain", |audio, _| audio.clip.params.gain = gain)
    }

    /// Set the transpose of an audio clip in semitones. A value other than 0
    /// starts a render in a worker thread.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip in memory.
    pub fn set_clip_transpose(&mut self, id: ClipId, semitones: f32) -> Result<(), String> {
        self.memory_audio(id)?;
        let semitones = semitones.clamp(-MAX_TRANSPOSE, MAX_TRANSPOSE);
        self.edit_audio(id, "Transpose clip", |audio, _| audio.transpose = semitones)
    }

    /// Play an audio clip backwards, or forwards again.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip in memory.
    pub fn set_clip_reverse(&mut self, id: ClipId, on: bool) -> Result<(), String> {
        self.memory_audio(id)?;
        self.edit_audio(id, "Reverse clip", |audio, _| {
            audio.clip.params.reverse = on
        })
    }

    /// Set the fades at the start and the end of an audio clip in milliseconds.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip.
    pub fn set_clip_fades(
        &mut self,
        id: ClipId,
        fade_in_ms: f32,
        fade_out_ms: f32,
    ) -> Result<(), String> {
        let frames = |ms: f32, rate: u32| {
            (ms.clamp(0.0, MAX_FADE_MS) / 1_000.0 * rate as f32).round() as u32
        };
        self.edit_audio(id, "Clip fades", |audio, _| {
            let rate = audio.clip.sample_rate;
            audio.clip.params.fade_in = frames(fade_in_ms, rate);
            audio.clip.params.fade_out = frames(fade_out_ms, rate);
        })
    }

    /// Set the crossfade at the loop seam of an audio clip in milliseconds.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip.
    pub fn set_seam_fade(&mut self, id: ClipId, ms: f32) -> Result<(), String> {
        self.edit_audio(id, "Loop seam fade", |audio, _| {
            let rate = audio.clip.sample_rate as f32;
            audio.clip.params.seam_fade = (ms.clamp(0.0, 1_000.0) / 1_000.0 * rate).round() as u32;
        })
    }

    /// Make a crossfade of `ticks` between an audio clip and the next audio
    /// clip on its track.
    ///
    /// Clips that touch get longer into each other by half the length each,
    /// as far as their content goes. Clips that overlap crossfade over the
    /// overlap. The end of the first clip fades out while the start of the
    /// second fades in.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip, or if no audio clip
    /// starts within the crossfade length after its end.
    pub fn crossfade_next(&mut self, id: ClipId, ticks: f64) -> Result<(), String> {
        let tempo = self.settings.tempo;
        let (track, clip) = self
            .project
            .clip(id)
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
        if !matches!(clip.content, TimelineContent::Audio(_)) {
            return Err("A crossfade is for audio clips only.".into());
        }
        let (start, end) = (clip.start(), clip.end(tempo));
        let next = self
            .project
            .track(track)
            .into_iter()
            .flat_map(|t| &t.clips)
            .filter(|c| c.id != id && matches!(c.content, TimelineContent::Audio(_)))
            .filter(|c| c.start() > start && c.start() <= end + ticks.max(1.0))
            .min_by(|a, b| a.start().total_cmp(&b.start()))
            .map(|c| c.id)
            .ok_or("No audio clip starts directly after this clip.")?;
        self.checkpoint("Crossfade", None);
        let half = ticks.max(MIN_CLIP_TICKS) / 2.0;
        let boundary = self
            .project
            .clip(next)
            .map_or(end, |(_, c)| c.start())
            .min(end);
        if (end - boundary).abs() < 1.0 {
            self.project
                .change_clip(id, |c| c.trim_end(boundary + half, tempo));
            self.project
                .change_clip(next, |c| c.trim_start(boundary - half, tempo));
        }
        let overlap = match (self.project.clip(id), self.project.clip(next)) {
            (Some((_, a)), Some((_, b))) => (a.end(tempo) - b.start()).max(0.0),
            _ => 0.0,
        };
        let set_fade = |clip: &mut TimelineClip, out: bool| {
            if let TimelineContent::Audio(audio) = &mut clip.content {
                let frames =
                    (overlap * frames_per_tick(audio.clip.sample_rate, tempo)).round() as u32;
                if out {
                    audio.clip.params.fade_out = frames;
                } else {
                    audio.clip.params.fade_in = frames;
                }
            }
        };
        self.project.change_clip(id, |c| set_fade(c, true));
        self.project.change_clip(next, |c| set_fade(c, false));
        self.rebuild_graph();
        Ok(())
    }

    // --- Warp ---

    /// Set the warp mode of an audio clip.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip.
    pub fn set_warp_mode(&mut self, id: ClipId, mode: WarpMode) -> Result<(), String> {
        self.edit_audio(id, "Warp mode", |audio, _| audio.warp_mode = mode)
    }

    /// Add a warp marker at the source frame `frame` of a warped clip, at its
    /// current beat position. Give the marker index.
    ///
    /// # Errors
    ///
    /// Gives a message if warp is off, the frame is outside the source, or a
    /// marker is already at that frame.
    pub fn add_warp_marker(&mut self, id: ClipId, frame: u64) -> Result<usize, String> {
        let tempo = self.settings.tempo;
        let (_, audio, buffer) = self.memory_audio(id)?;
        if audio.warp.is_none() {
            return Err("Turn warp on first.".into());
        }
        if frame == 0 || frame >= buffer.frames() as u64 {
            return Err("The marker must be inside the audio.".into());
        }
        if audio.markers.iter().any(|m| m.frame == frame) {
            return Err("A marker is already at this place.".into());
        }
        let marker = WarpMarker {
            frame,
            tick: audio.tick_of(frame as f64, tempo),
        };
        let index = audio.markers.partition_point(|m| m.frame < frame);
        self.edit_audio(id, "Add warp marker", |audio, _| {
            audio.markers.insert(index, marker);
        })?;
        Ok(index)
    }

    /// Move warp marker `index` of a clip to `tick` ticks from the first
    /// source frame. The audio between the markers plays faster or slower.
    ///
    /// The tick stays between the ticks of the markers on each side.
    ///
    /// # Errors
    ///
    /// Gives a message if the marker does not exist.
    pub fn move_warp_marker(&mut self, id: ClipId, index: usize, tick: f64) -> Result<(), String> {
        let (_, audio, _) = self.memory_audio(id)?;
        if index >= audio.markers.len() {
            return Err(format!("The clip has no warp marker {}.", index + 1));
        }
        let low = index.checked_sub(1).map_or(0.0, |i| audio.markers[i].tick) + 1.0;
        let high = audio.markers.get(index + 1).map_or(f64::MAX, |m| m.tick) - 1.0;
        let tick = tick.clamp(low, high.max(low));
        self.edit_audio(id, "Move warp marker", |audio, _| {
            audio.markers[index].tick = tick
        })
    }

    /// Remove warp marker `index` of a clip.
    ///
    /// # Errors
    ///
    /// Gives a message if the marker does not exist.
    pub fn remove_warp_marker(&mut self, id: ClipId, index: usize) -> Result<(), String> {
        let (_, audio, _) = self.memory_audio(id)?;
        if index >= audio.markers.len() {
            return Err(format!("The clip has no warp marker {}.", index + 1));
        }
        self.edit_audio(id, "Remove warp marker", |audio, _| {
            audio.markers.remove(index);
        })
    }

    /// Find the tempo of an audio clip and turn warp on with it. Give the tempo.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip in memory or has no clear beat.
    pub fn detect_tempo(&mut self, id: ClipId) -> Result<f64, String> {
        let (_, _, buffer) = self.memory_audio(id)?;
        let bpm = sounder_dsp::onset::tempo(&buffer).ok_or("The clip has no clear beat.")?;
        let bpm = (bpm * 100.0).round() / 100.0;
        self.set_warp(id, Some(bpm))?;
        Ok(bpm)
    }

    /// Put the transients of an audio clip on the grid with warp markers.
    ///
    /// Each transient moves by `strength` (0 to 1) of its distance to the
    /// nearest step of `grid` ticks. The grid starts at the content start. A
    /// clip without warp gets warp with the tempo of the audio first (see
    /// [`Controller::turn_warp_on`]). One undo step. Give the number of
    /// markers.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip in memory, the grid
    /// is not valid, or the clip has no transients.
    pub fn quantize_audio(
        &mut self,
        id: ClipId,
        grid: f64,
        strength: f32,
    ) -> Result<usize, String> {
        if !(grid.is_finite() && grid >= 1.0) || !strength.is_finite() {
            return Err(
                "Quantize audio needs a grid of at least 1 tick and a strength of 0 to 100 %."
                    .into(),
            );
        }
        let name = self
            .project
            .clip(id)
            .map(|(_, clip)| {
                clip.file
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
                    .unwrap_or(&clip.name)
                    .to_owned()
            })
            .unwrap_or_default();
        let (_, audio, _) = self.memory_audio(id)?;
        let mut warped = audio.clone();
        if warped.warp.is_none() {
            let found = super::timeline::clip_warp_tempo(&name, &warped, self.settings.tempo);
            warped.warp = Some(found.bpm());
        }
        let transients = self.clip_transients(id);
        let markers = audio_edit::quantize_markers(
            &warped,
            &transients,
            grid,
            f64::from(strength.clamp(0.0, 1.0)),
        );
        if markers.is_empty() {
            return Err("The clip has no hits to quantize. Try a clip with clear hits.".into());
        }
        let count = markers.len();
        let bpm = warped.warp;
        self.edit_audio(id, "Quantize audio", |audio, _| {
            audio.warp = bpm;
            audio.markers = markers;
        })?;
        self.notice(
            NoticeKind::Info,
            format!("Quantize audio: {count} hits on the grid. Ctrl+Z takes it back."),
        );
        Ok(count)
    }

    /// Give the transients of an audio clip in source frames, for the display.
    ///
    /// The result stays in a cache for each source buffer. Gives an empty list
    /// for a clip that is not an audio clip in memory.
    pub fn clip_transients(&self, id: ClipId) -> Arc<Vec<u64>> {
        let Ok((_, _, buffer)) = self.memory_audio(id) else {
            return Arc::default();
        };
        let key = Arc::as_ptr(&buffer) as usize;
        let mut cache = self.edits.transients.borrow_mut();
        if let Some((_, found)) = cache.iter().find(|(k, _)| *k == key) {
            return Arc::clone(found);
        }
        let found = Arc::new(sounder_dsp::onset::transients(
            &buffer,
            crate::warp_render::BEATS_SENSITIVITY,
        ));
        if cache.len() >= TRANSIENT_CACHE {
            cache.remove(0);
        }
        cache.push((key, Arc::clone(&found)));
        found
    }

    // --- Consolidate, slice and convert ---

    /// Join the clips of a track from `start` to `end` ticks into one clip (Ctrl+J).
    ///
    /// MIDI clips become one MIDI clip at once. Audio clips become a new
    /// audio file in the `Renders` folder; the new clip replaces the range
    /// when the import of the file is ready.
    ///
    /// # Errors
    ///
    /// Gives a message if the range is empty, the track has no clips in it,
    /// or the file cannot be written.
    pub fn consolidate(&mut self, track: TrackId, start: f64, end: f64) -> Result<(), String> {
        let tempo = self.settings.tempo;
        if end - start < MIN_CLIP_TICKS {
            return Err("The range is too short.".into());
        }
        let model = self
            .project
            .track(track)
            .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
        let clips: Vec<TimelineClip> = model
            .clips
            .iter()
            .filter(|c| c.start() < end && c.end(tempo) > start)
            .cloned()
            .collect();
        if clips.is_empty() {
            return Err("The track has no clips in the range.".into());
        }
        if model.is_midi() {
            let merged = audio_edit::merge_midi(&clips, start, end, tempo);
            self.checkpoint("Consolidate", None);
            let map = self.tempo_timeline_48k();
            self.project.clear_range(track, start, end, &map);
            let content = TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::new(merged),
                start,
                length: end - start,
                offset: 0.0,
            });
            self.project
                .add_clip(track, clips[0].name.clone(), None, content);
            self.rebuild_graph();
            return Ok(());
        }
        let rate = self
            .sample_rate()
            .ok_or("The audio output does not run. Try again later.")?;
        let buffer = audio_edit::render_range(&clips, start, end, rate, tempo);
        let path = self.edit_file(&format!("{}-consolidated", clips[0].name))?;
        audio_edit::write_wav(&path, &buffer)
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        let placement = ClipPlacement {
            start,
            loop_length: None,
            skip_seconds: 0.0,
            max_seconds: None,
        };
        self.importer.start(
            path,
            ImportKind::Place {
                track,
                placements: vec![placement],
                replace: true,
                takes: false,
            },
            rate,
        );
        Ok(())
    }

    /// Cut an audio clip into slices on a new drum machine track: each slice
    /// is the sample of one pad, and a MIDI clip at the place of the audio
    /// clip plays the slices in their order. Give the new track.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip in memory, or a file
    /// cannot be written.
    pub fn slice_clip(&mut self, id: ClipId, mode: SliceMode) -> Result<TrackId, String> {
        let tempo = self.settings.tempo;
        let (source_track, audio, buffer) = self.memory_audio(id)?;
        let audio = audio.clone();
        let (name, start, length) = self
            .project
            .clip(id)
            .map(|(_, c)| (c.name.clone(), c.start(), c.length(tempo)))
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
        let points = audio_edit::slice_points(&audio, &buffer, mode, tempo);
        let parts = audio_edit::slices(&buffer, &points, audio.clip.params.source_end);
        let mut files: Vec<PathBuf> = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let path = self.edit_file(&format!("{name}-slice-{:02}", index + 1))?;
            audio_edit::write_wav(&path, part)
                .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
            files.push(path);
        }
        let midi = audio_edit::slice_clip(&audio, &points, length, tempo);
        let track =
            self.add_drum_track(source_track, &format!("{name} slices"), midi, start, length)?;
        for (pad, file) in files.into_iter().enumerate() {
            self.load_sample(track, pad, file)?;
        }
        self.notice(
            NoticeKind::Info,
            format!("Track {track}: {} slices of {name}.", parts.len()),
        );
        Ok(track)
    }

    /// Find the drum hits of an audio clip and put them as a MIDI clip on a
    /// new drum machine track (kick, snare and hi-hat notes). Give the new track.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip in memory or has no drum hits.
    pub fn drums_to_midi(&mut self, id: ClipId) -> Result<TrackId, String> {
        let tempo = self.settings.tempo;
        let (source_track, audio, buffer) = self.memory_audio(id)?;
        let audio = audio.clone();
        let (name, start, length) = self
            .project
            .clip(id)
            .map(|(_, c)| (c.name.clone(), c.start(), c.length(tempo)))
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
        let midi = audio_edit::drum_clip(&audio, &buffer, length, tempo);
        if midi.notes().is_empty() {
            return Err("The clip has no drum hits.".into());
        }
        let count = midi.notes().len();
        let track =
            self.add_drum_track(source_track, &format!("{name} drums"), midi, start, length)?;
        self.notice(
            NoticeKind::Info,
            format!("Track {track}: {count} drum hits."),
        );
        Ok(track)
    }

    /// Add a drum machine track after `after` with a MIDI clip at `start` ticks.
    fn add_drum_track(
        &mut self,
        after: TrackId,
        name: &str,
        midi: sounder_model::MidiClip,
        start: f64,
        length: f64,
    ) -> Result<TrackId, String> {
        let track = self.add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Drums))),
            Some(after),
        )?;
        if let Some(model) = self.project.track_mut(track) {
            model.name = name.to_owned();
        }
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip: Arc::new(midi),
            start,
            length,
            offset: 0.0,
        });
        self.project.add_clip(track, name, None, content);
        self.rebuild_graph();
        Ok(track)
    }

    /// Give a new file path in the `Renders` folder for an edit, and make the folder.
    pub(super) fn edit_file(&self, name: &str) -> Result<PathBuf, String> {
        let folder = self.render_folder();
        std::fs::create_dir_all(&folder)
            .map_err(|e| format!("Cannot make {}: {e}", folder.display()))?;
        Ok(folder.join(format!("{}-{}.wav", sanitize(name), chrono_stamp())))
    }

    // --- Takes and recording ---

    /// Set the channels of the audio input device that an audio track records.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not an audio track.
    pub fn set_external_input(
        &mut self,
        track: TrackId,
        input: ExternalInput,
    ) -> Result<(), String> {
        if !self.project.track(track).is_some_and(|t| !t.is_midi()) {
            return Err(format!("Track {track} is not an audio track."));
        }
        self.checkpoint("Input channels", None);
        if let Some(model) = self.project.track_mut(track) {
            model.routing.external = input;
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Copy the part of take lane `lane` of a track from `start` to `end`
    /// ticks to the main lane.
    ///
    /// # Errors
    ///
    /// Gives a message if the track or the lane does not exist.
    pub fn comp_take(
        &mut self,
        track: TrackId,
        lane: usize,
        start: f64,
        end: f64,
    ) -> Result<(), String> {
        if !self
            .project
            .track(track)
            .is_some_and(|t| lane < t.takes.len())
        {
            return Err(format!("Track {track} has no take {}.", lane + 1));
        }
        self.checkpoint("Comp take", None);
        let map = self.tempo_timeline_48k();
        self.project.comp(track, lane, start, end, &map);
        self.rebuild_graph();
        self.refresh_warp();
        Ok(())
    }

    /// Remove take lane `lane` of a track.
    ///
    /// # Errors
    ///
    /// Gives a message if the lane does not exist.
    pub fn remove_take(&mut self, track: TrackId, lane: usize) -> Result<(), String> {
        if !self
            .project
            .track(track)
            .is_some_and(|t| lane < t.takes.len())
        {
            return Err(format!("Track {track} has no take {}.", lane + 1));
        }
        self.checkpoint("Remove take", None);
        self.project.remove_take(track, lane);
        Ok(())
    }
}

/// The number of source buffers whose transients the cache keeps.
const TRANSIENT_CACHE: usize = 16;

/// The edit state of the controller.
#[derive(Default)]
pub(super) struct EditState {
    /// The transients of recent source buffers, by buffer address.
    transients: std::cell::RefCell<Vec<(usize, Arc<Vec<u64>>)>>,
}

#[cfg(test)]
mod tests {
    use sounder_core::time::TICKS_PER_QUARTER;
    use sounder_io::import::ImportOptions;
    use sounder_model::{ClipModel, ClipParams, WarpMode};

    use super::*;
    use crate::controller::{ClipRef, offline_controller};

    /// One quarter note at 120 BPM and 48 kHz in frames.
    const QUARTER: i64 = 24_000;

    /// The offsets of the clicks from their beats in frames: a loose drummer.
    const LOOSE: [i64; 8] = [0, 1_500, -1_200, 900, -700, 1_300, -1_000, 600];

    /// Add a track with two bars of clicks, each one a little off its beat,
    /// with warp at 120 BPM in the Beats mode. Give the clip.
    fn loose_clicks(controller: &mut Controller) -> ClipId {
        let frames = 8 * QUARTER as usize;
        let mut samples = vec![0.0_f32; frames];
        for (beat, offset) in LOOSE.iter().enumerate() {
            let at = (beat as i64 * QUARTER + offset) as usize;
            for (i, sample) in samples[at..at + 200].iter_mut().enumerate() {
                *sample = 0.9 * (-(i as f32) / 40.0).exp();
            }
        }
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![samples]))),
            sample_rate: 48_000,
            params: ClipParams::full(frames as u64, 0.0, 48_000.0),
        };
        let track = controller.project.add_audio_track("clicks", None, clip);
        let id = controller.project.track(track).unwrap().clips[0].id;
        controller.set_warp(id, Some(120.0)).unwrap();
        controller.set_warp_mode(id, WarpMode::Beats).unwrap();
        id
    }

    /// Render the project offline at 120 BPM and give the click positions in frames.
    fn rendered_clicks(controller: &Controller) -> Vec<i64> {
        let options = ImportOptions {
            sample_rate: 48_000,
            cache_dir: std::env::temp_dir().join("sounder-test-quantize-audio"),
            stream_threshold: u64::MAX,
        };
        let (memory, warnings) =
            crate::project_io::memory_project(controller.project(), 120.0, 48_000, &options);
        assert!(warnings.is_empty(), "{warnings:?}");
        let settings = sounder_engine::EngineSettings {
            tempo: 120.0,
            ..sounder_engine::EngineSettings::default()
        };
        let render = sounder_engine::RenderSettings {
            sample_rate: 48_000,
            start: 0.0,
            end: f64::from(8 * TICKS_PER_QUARTER),
            tail_seconds: 0.0,
            limiter: false,
            workers: 0,
        };
        let mut left = Vec::new();
        sounder_engine::render(
            &memory,
            &settings,
            &render,
            |block| {
                left.extend(block.iter().step_by(2));
                Ok::<_, ()>(())
            },
            |_| {},
        )
        .unwrap();
        let buffer = AudioBuffer::new(48_000, vec![left]);
        sounder_dsp::onset::transients(&buffer, 0.5)
            .into_iter()
            .map(|frame| frame as i64)
            .collect()
    }

    /// Give the click nearest to `expected`, in frames from it.
    fn error_near(clicks: &[i64], expected: i64) -> i64 {
        clicks
            .iter()
            .map(|c| c - expected)
            .min_by_key(|d| d.abs())
            .unwrap()
    }

    #[test]
    fn quantize_audio_puts_loose_clicks_on_the_grid() {
        let mut c = offline_controller();
        let id = loose_clicks(&mut c);
        let before = rendered_clicks(&c);
        assert!(error_near(&before, QUARTER).abs() > 1_000, "{before:?}");
        let quarter = f64::from(TICKS_PER_QUARTER);
        let steps = c.history.len();
        assert_eq!(c.quantize_audio(id, quarter, 1.0), Ok(7));
        assert_eq!(c.history.len(), steps + 1, "one undo step");
        let after = rendered_clicks(&c);
        for beat in 1..8 {
            let error = error_near(&after, beat * QUARTER);
            // 5 ms: the transient finder and the slices of the Beats mode.
            assert!(
                error.abs() < 240,
                "beat {beat}: {error} frames off, {after:?}"
            );
        }
    }

    #[test]
    fn quantize_audio_at_half_strength_moves_the_clicks_half_way() {
        let mut c = offline_controller();
        let id = loose_clicks(&mut c);
        let quarter = f64::from(TICKS_PER_QUARTER);
        c.quantize_audio(id, quarter, 0.5).unwrap();
        let after = rendered_clicks(&c);
        for (beat, offset) in LOOSE.iter().enumerate().skip(1) {
            let expected = beat as i64 * QUARTER + offset / 2;
            let error = error_near(&after, expected);
            assert!(
                error.abs() < 240,
                "beat {beat}: {error} frames off, {after:?}"
            );
        }
    }

    #[test]
    fn quantize_audio_turns_warp_on_and_undo_takes_it_back() {
        let mut c = offline_controller();
        let id = loose_clicks(&mut c);
        c.set_warp(id, None).unwrap();
        let quarter = f64::from(TICKS_PER_QUARTER);
        c.quantize_audio(id, quarter / 4.0, 1.0).unwrap();
        let audio = |c: &Controller| match &c.project().clip(id).unwrap().1.content {
            TimelineContent::Audio(audio) => audio.clone(),
            TimelineContent::Midi(_) => unreachable!(),
        };
        assert!(audio(&c).warp.is_some());
        assert!(!audio(&c).markers.is_empty());
        c.undo().unwrap();
        assert_eq!(audio(&c).warp, None);
        assert!(audio(&c).markers.is_empty());
        assert!(c.quantize_audio(id, 0.0, 1.0).is_err());
        assert!(c.quantize_audio(id, quarter, f32::NAN).is_err());
    }

    #[test]
    fn bars_set_the_tempo_of_the_clip_length() {
        let mut c = offline_controller();
        let id = loose_clicks(&mut c);
        // Four seconds are two bars at 120 BPM, or one bar at 60 BPM.
        assert_eq!(c.set_warp_bars(ClipRef::Timeline(id), 2.0), Ok(120.0));
        assert_eq!(c.set_warp_bars(ClipRef::Timeline(id), 1.0), Ok(60.0));
        assert!(c.set_warp_bars(ClipRef::Timeline(id), 1_000.0).is_err());
        assert!(c.set_warp_bars(ClipRef::Timeline(id), -1.0).is_err());
    }
}
