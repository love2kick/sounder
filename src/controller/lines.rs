//! The length of the lines of the grid (scenes) and of their clips.
//!
//! A line is as long as its longest clip, or as the user set it. The length
//! is the length of a new clip and of a recording. It cuts no clip.

use sounder_engine::TrackId;
use sounder_model::{AudioTimelineClip, LineGrid, MAX_LINE_BARS, SceneModel};

use super::{ClipRef, Controller};

/// The largest part of a bar that a loop can be away from whole bars and still
/// gets whole bars at its load. A cut or a tempo in a file name is rarely exact.
const LOOP_TOLERANCE: f64 = 0.04;

/// Check a length of a line, a new clip or a recording in bars.
pub(super) fn check_line_bars(bars: u32) -> Result<(), String> {
    if (1..=MAX_LINE_BARS).contains(&bars) {
        Ok(())
    } else {
        Err(format!("A length must be 1 to {MAX_LINE_BARS} bars."))
    }
}

/// Give the original tempo that makes a loop whole bars of `bar` ticks long, if
/// it is near them at `tempo`. If not, give `tempo`.
pub(super) fn whole_bar_tempo(clip: &AudioTimelineClip, tempo: f64, bar: f64) -> f64 {
    let bars = AudioTimelineClip {
        warp: Some(tempo),
        ..clip.clone()
    }
    .content_ticks(tempo)
        / bar;
    let whole = bars.round();
    if whole >= 1.0 && (bars - whole).abs() <= LOOP_TOLERANCE {
        tempo * whole / bars
    } else {
        tempo
    }
}

impl Controller {
    /// The ticks of one bar of a line: of its time signature, or that of the song.
    pub fn line_bar_ticks(&self, scene: usize) -> f64 {
        let own = (self.project.scenes().get(scene)).and_then(SceneModel::time_signature);
        f64::from(own.unwrap_or(self.settings.time_signature).ticks_per_bar())
    }

    /// The length in bars of the clip in a slot, or `None` for an empty slot. A
    /// sample without warp has its own speed: its length depends on the tempo of
    /// the line.
    pub fn slot_bars(&self, track: TrackId, scene: usize) -> Option<f64> {
        let slot = self.project.slot(track, scene)?;
        let settings = &self.settings;
        let (tempo, _) = (self.project).line_time(scene, settings.tempo, settings.time_signature);
        Some(slot.clip.length_ticks(tempo) / self.line_bar_ticks(scene))
    }

    /// The bars from one repeat of the clip in a slot to the next, or `None` for a clip without
    /// repeats on the grid of its line.
    pub fn slot_repeat_step(&self, track: TrackId, scene: usize) -> Option<f64> {
        let slot = self.project.slot(track, scene)?;
        slot.line?;
        let settings = &self.settings;
        let (tempo, _) = (self.project).line_time(scene, settings.tempo, settings.time_signature);
        let grid = self.line_grid(scene);
        Some(slot.repeat_plan(tempo, &grid)?.step() / grid.bar)
    }

    /// The length of a line in bars (see [`SceneModel::length_bars`]). A row
    /// without a scene has the length of an empty line.
    pub fn line_bars(&self, scene: usize) -> u32 {
        let settings = &self.settings;
        (self.project).line_bars(scene, settings.tempo, settings.time_signature)
    }

    /// The grid of the clips in a line: its length, its bar and its beat.
    pub fn line_grid(&self, scene: usize) -> LineGrid {
        let settings = &self.settings;
        (self.project)
            .line_place(scene, 0.0, settings.tempo, settings.time_signature)
            .grid
    }

    /// Set the length of a line in bars, or give it the length of its longest
    /// clip (`None`). The clips do not change.
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist or the length is out of range.
    pub fn set_scene_bars(&mut self, scene: usize, bars: Option<u32>) -> Result<(), String> {
        bars.map_or(Ok(()), check_line_bars)?;
        self.change_scene(scene, "Line length", |s| s.bars = bars)
    }

    /// Set the length of the clip in a slot in bars of its line. A MIDI clip gets longer
    /// or shorter, an audio clip gets warp and another speed. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot is empty or the length is not possible.
    pub fn set_slot_bars(&mut self, track: TrackId, scene: usize, bars: u32) -> Result<(), String> {
        check_line_bars(bars)?;
        let clip = ClipRef::Slot(track, scene);
        let ticks = f64::from(bars) * self.line_bar_ticks(scene);
        if self.slot_mut(track, scene)?.clip.midi().is_some() {
            self.set_midi_clip_length(clip, ticks)
        } else {
            let bar = f64::from(self.settings.time_signature.ticks_per_bar());
            self.set_warp_bars(clip, ticks / bar).map(|_| ())
        }
    }

    /// The bar that a slot recording of a track plays now (from 1) and its
    /// length in bars, or `None` for the length of a recording without one.
    /// Gives `None` if the track does not record into a slot.
    pub fn slot_record_bars(&self, track: TrackId) -> Option<(u32, Option<u32>)> {
        let ticks = self.slot_record_length(track)?;
        let lane = self.session.get(&track)?;
        let bar = self.line_bar_ticks(lane.recording?);
        let length = lane.record_length.map(|l| (l / bar).round() as u32);
        let now = (ticks / bar) as u32 + 1;
        Some((length.map_or(now, |length| now.min(length)), length))
    }
}

#[cfg(test)]
mod tests;
