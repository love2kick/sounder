//! The edits of an audio clip in a slot: warp, transpose, reverse and fades.

use sounder_engine::TrackId;
use sounder_model::{AudioTimelineClip, ClipSource, SlotClip, WARP_TEMPO_RANGE};

use super::warp::clip_warp_tempo;
use crate::controller::{Controller, NoticeKind};

impl Controller {
    /// Give the audio clip of a slot.
    pub(super) fn slot_audio(
        &self,
        track: TrackId,
        scene: usize,
    ) -> Result<&AudioTimelineClip, String> {
        let slot = self
            .project
            .slot(track, scene)
            .ok_or_else(|| format!("Slot {} of track {track} is empty.", scene + 1))?;
        slot.clip
            .audio()
            .ok_or_else(|| "Warp is for audio clips only.".to_owned())
    }

    /// Change the audio clip of a slot with an undo step, then start the
    /// renders and send the new render graph.
    fn edit_slot_audio(
        &mut self,
        track: TrackId,
        scene: usize,
        label: &str,
        merge: Option<&str>,
        change: impl FnOnce(&mut AudioTimelineClip),
    ) -> Result<(), String> {
        self.slot_audio(track, scene)?;
        self.checkpoint(label, merge);
        if let Some(slot) = self.project.slot_mut(track, scene)
            && let SlotClip::Audio(audio) = &mut slot.clip
        {
            // The render stays until a new one comes: `render_key` tells if
            // the change needs one (D79).
            change(audio);
        }
        self.refresh_warp();
        self.rebuild_graph();
        Ok(())
    }

    /// Check that the audio clip of a slot is in memory: transpose and
    /// reverse need a render, and a clip that streams from disk has none (D78).
    fn slot_in_memory(&self, track: TrackId, scene: usize) -> Result<(), String> {
        match self.slot_audio(track, scene)?.clip.source {
            ClipSource::Memory(_) => Ok(()),
            ClipSource::Stream(_) => {
                Err("This edit needs a clip in memory, not a streamed clip.".into())
            }
        }
    }

    /// Set the original tempo of the audio clip of a slot in BPM, or turn
    /// warp off (`None`). One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip in memory, or the tempo is not valid.
    pub fn set_slot_warp(
        &mut self,
        track: TrackId,
        scene: usize,
        bpm: Option<f64>,
    ) -> Result<(), String> {
        let old = self.slot_audio(track, scene)?.warp;
        if let Some(bpm) = bpm
            && !WARP_TEMPO_RANGE.contains(&bpm)
        {
            return Err("The original tempo must be 20 to 999 BPM.".into());
        }
        let merge = (old.is_some() && bpm.is_some()).then(|| format!("warp slot {track} {scene}"));
        self.edit_slot_audio(track, scene, "Warp", merge.as_deref(), |audio| {
            audio.warp = bpm
        })
    }

    /// Turn warp on for the audio clip of a slot with the original tempo of
    /// the audio (see [`Controller::turn_warp_on`]). Give the tempo.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip.
    pub fn turn_slot_warp_on(&mut self, track: TrackId, scene: usize) -> Result<f64, String> {
        let audio = self.slot_audio(track, scene)?;
        let slot = self.project.slot(track, scene);
        let name = slot
            .and_then(|s| s.file.as_ref())
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .or(slot.map(|s| s.name.as_str()))
            .unwrap_or_default();
        let found = clip_warp_tempo(name, audio, self.settings.tempo);
        self.set_slot_warp(track, scene, Some(found.bpm()))?;
        self.notice(NoticeKind::Info, found.message());
        Ok(found.bpm())
    }

    /// Set the warp mode of the audio clip of a slot. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip.
    pub fn set_slot_warp_mode(
        &mut self,
        track: TrackId,
        scene: usize,
        mode: sounder_core::warp::WarpMode,
    ) -> Result<(), String> {
        self.edit_slot_audio(track, scene, "Warp mode", None, |audio| {
            audio.warp_mode = mode
        })
    }

    /// Set the transpose of the audio clip of a slot in semitones. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip.
    pub fn set_slot_transpose(
        &mut self,
        track: TrackId,
        scene: usize,
        semitones: f32,
    ) -> Result<(), String> {
        self.slot_in_memory(track, scene)?;
        let semitones = semitones.round().clamp(
            -crate::controller::edits::MAX_TRANSPOSE,
            crate::controller::edits::MAX_TRANSPOSE,
        );
        self.edit_slot_audio(track, scene, "Clip transpose", None, |audio| {
            audio.transpose = semitones
        })
    }

    /// Play the audio clip of a slot backwards (`true`) or forwards. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip.
    pub fn set_slot_reverse(
        &mut self,
        track: TrackId,
        scene: usize,
        on: bool,
    ) -> Result<(), String> {
        self.slot_in_memory(track, scene)?;
        self.edit_slot_audio(track, scene, "Clip reverse", None, |audio| {
            audio.clip.params.reverse = on
        })
    }

    /// Set the fades of the audio clip of a slot in milliseconds. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip.
    pub fn set_slot_fades(
        &mut self,
        track: TrackId,
        scene: usize,
        fade_in_ms: f32,
        fade_out_ms: f32,
    ) -> Result<(), String> {
        let rate = self.slot_audio(track, scene)?.clip.sample_rate as f32;
        let frames = |ms: f32| {
            (ms.clamp(0.0, crate::controller::edits::MAX_FADE_MS) / 1_000.0 * rate).round() as u32
        };
        let (fade_in, fade_out) = (frames(fade_in_ms), frames(fade_out_ms));
        self.edit_slot_audio(track, scene, "Clip fades", None, |audio| {
            audio.clip.params.fade_in = fade_in;
            audio.clip.params.fade_out = fade_out;
        })
    }
}
