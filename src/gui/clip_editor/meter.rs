//! The time signatures over a clip.

use sounder_core::time::{TempoTimeline, TimeSignature};

/// The time signatures over a clip, in ticks from the clip start.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Meter {
    /// Each part: its first tick, the tick of its bar origin and its time
    /// signature. The first part starts at 0. Empty: the project time
    /// signature from tick 0.
    pub(super) parts: Vec<(f64, f64, TimeSignature)>,
}

impl Meter {
    /// The time signatures of `timeline` over a clip from `start` for `length` ticks.
    pub(super) fn of(timeline: &TempoTimeline, start: f64, length: f64) -> Self {
        let first = timeline.state_at(start);
        let parts = std::iter::once((0.0, first.bar_origin - start, first.signature))
            .chain(
                timeline
                    .changes()
                    .iter()
                    .filter(|c| c.tick > start && c.tick < start + length)
                    .filter(|c| c.state.bar_origin == c.tick)
                    .map(|c| (c.tick - start, c.tick - start, c.state.signature)),
            )
            .collect();
        Self { parts }
    }

    /// The bar origin and the time signature at `tick`, or `None` without parts.
    pub(super) fn at(&self, tick: f64) -> Option<(f64, TimeSignature)> {
        self.parts
            .iter()
            .take_while(|p| p.0 <= tick)
            .last()
            .or(self.parts.first())
            .map(|p| (p.1, p.2))
    }

    /// The tick of the next time signature change after `tick`.
    pub(super) fn next_change(&self, tick: f64) -> Option<f64> {
        self.parts.iter().map(|p| p.0).find(|&from| from > tick)
    }
}
