//! The short history of a dynamics device for the window: how loud its
//! detector was and how much the gain went down.
//!
//! The engine asks a device for its points only while a panel shows them
//! (see [`crate::Device::set_traced`]).

use crate::effects::FLOOR_DB;

/// The levels of a dynamics device over a short time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TracePoint {
    /// The length of the time in seconds.
    pub seconds: f32,
    /// The highest level of the detector in dB, at least -120 dB.
    pub level: f32,
    /// The largest gain reduction in dB: 0 or less.
    pub reduction: f32,
}

impl TracePoint {
    /// A time without a length, without a sound and without a reduction.
    pub const SILENCE: Self = Self {
        seconds: 0.0,
        level: FLOOR_DB,
        reduction: 0.0,
    };

    /// Add the time after this point to it.
    pub fn join(&mut self, next: Self) {
        self.seconds += next.seconds;
        self.level = self.level.max(next.level);
        self.reduction = self.reduction.min(next.reduction);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_joined_point_has_both_times_and_the_extreme_levels() {
        let point = |seconds, level, reduction| TracePoint {
            seconds,
            level,
            reduction,
        };
        let mut joined = TracePoint::SILENCE;
        joined.join(point(0.25, -20.0, -1.0));
        joined.join(point(0.5, -30.0, -4.0));
        assert_eq!(joined, point(0.75, -20.0, -4.0));
    }
}
