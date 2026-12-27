//! The peaks of a limiter or a clipper for the window: the sound before the cut
//! and the output, at the same frames.

use super::level_db;
use crate::trace::TracePoint;

/// The peaks since the last point of the trace, as linear values.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct CutPeaks {
    before: f32,
    after: f32,
}

impl CutPeaks {
    /// Add a frame before the cut and the same frame after it.
    #[inline]
    pub(super) fn add(&mut self, before: (f32, f32), after: (f32, f32)) {
        self.before = self.before.max(before.0.abs()).max(before.1.abs());
        self.after = self.after.max(after.0.abs()).max(after.1.abs());
    }

    /// Give the point for a time of `seconds` and start again. The reduction
    /// is the part of the highest peak that is gone.
    pub(super) fn take(&mut self, seconds: f32) -> TracePoint {
        let peaks = std::mem::take(self);
        let (level, output) = (level_db(peaks.before), level_db(peaks.after));
        TracePoint {
            seconds,
            level,
            output,
            reduction: (output - level).min(0.0),
            ..TracePoint::SILENCE
        }
    }
}
