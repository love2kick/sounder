//! The snap grid: where a click, a drag and a new clip go.

use sounder_core::time::{TICKS_PER_QUARTER, TempoTimeline, TimeSignature};
use sounder_model::{MIN_CLIP_TICKS, Quantization};

use super::ArrangementUi;

/// The stretch factors that hold the edge of a clip in an Alt+drag.
const STRETCH_FACTORS: [f64; 6] = [0.5, 2.0 / 3.0, 0.75, 1.0, 1.5, 2.0];

/// The distance in points from a stretch factor where it holds the edge.
const STRETCH_HOLD: f32 = 8.0;

/// Give `tick` on the grid `snap` (the nearest step), or `tick` without
/// snap. With a tempo map, the grid follows its time signature changes.
pub(super) fn snap_tick(
    map: Option<&TempoTimeline>,
    snap: Quantization,
    signature: TimeSignature,
    tick: f64,
) -> f64 {
    match (map, snap.ticks(signature)) {
        (_, None) => tick.round(),
        (Some(map), Some(_)) => snap.snap(map, tick),
        (None, Some(step)) => (tick / step).round() * step,
    }
    .max(0.0)
}

impl ArrangementUi {
    /// Give `tick` on the snap grid (the nearest step), or `tick` without snap.
    pub(super) fn snapped(&self, tick: f64, signature: TimeSignature) -> f64 {
        snap_tick(self.tempo_map.as_deref(), self.snap, signature, tick)
    }

    /// The length of a new MIDI clip of a double-click: one bar, or two bars
    /// when the snap is one bar or more.
    pub(super) fn new_clip_length(&self, signature: TimeSignature) -> f64 {
        let bar = f64::from(signature.ticks_per_bar());
        match self.snap.ticks(signature) {
            Some(step) if step >= bar => 2.0 * bar,
            _ => bar,
        }
    }

    /// Give the start and the length of the clip that a Draw mode drag from
    /// `from` to `to` (snapped ticks) makes: at least one snap step.
    pub(super) fn drawn_clip(&self, from: f64, to: f64, signature: TimeSignature) -> (f64, f64) {
        let step = self
            .snap
            .ticks(signature)
            .unwrap_or(f64::from(TICKS_PER_QUARTER));
        let (start, end) = (from.min(to), from.max(to));
        (start, (end - start).max(step))
    }

    /// Give the new end of a clip for a stretch of `length` ticks from `start`
    /// to `raw` (not snapped): a factor of [`STRETCH_FACTORS`] near the pointer,
    /// else the snap grid.
    pub(super) fn stretch_end(
        &self,
        start: f64,
        length: f64,
        raw: f64,
        signature: TimeSignature,
    ) -> f64 {
        let hold = f64::from(STRETCH_HOLD) / self.points_per_tick();
        STRETCH_FACTORS
            .iter()
            .map(|factor| start + length * factor)
            .filter(|end| (end - raw).abs() <= hold)
            .min_by(|a, b| (a - raw).abs().total_cmp(&(b - raw).abs()))
            .unwrap_or_else(|| self.snapped(raw, signature))
            .max(start + MIN_CLIP_TICKS)
    }

    /// Give the range from `start` to `end` (ticks) on the snap grid, at
    /// least one grid step long.
    pub(super) fn loop_on_grid(
        &self,
        start: f64,
        end: f64,
        signature: TimeSignature,
    ) -> (f64, f64) {
        let step = self.snap.ticks(signature).unwrap_or(1.0);
        let start = self.snapped(start, signature);
        (start, self.snapped(end, signature).max(start + step))
    }
}

#[cfg(test)]
mod tests;
