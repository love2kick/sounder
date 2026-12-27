//! The short history of a dynamics device for the window: how loud its
//! detector was and how much the gain went down.
//!
//! A filter and an effect with an LFO have their state here too: where their LFO and their
//! envelope move them.
//!
//! The engine asks a device for its points only while a panel shows them
//! (see [`crate::Device::set_traced`]).

use crate::effects::FLOOR_DB;

/// The number of bands of a [`TracePoint`]: the bands of the multiband compressor.
pub const TRACE_BANDS: usize = 3;

/// The level and the gain change of one band over a short time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandLevel {
    /// The highest level of the detector in dB, at least -120 dB.
    pub level: f32,
    /// The gain change in dB that is the farthest from 0: under 0 is quieter, over 0 is louder.
    pub change: f32,
}

impl BandLevel {
    /// A time without a sound and without a gain change.
    pub const SILENCE: Self = Self {
        level: FLOOR_DB,
        change: 0.0,
    };

    /// Add the levels of the time after this one.
    #[inline]
    pub fn join(&mut self, next: Self) {
        self.level = self.level.max(next.level);
        if next.change.abs() > self.change.abs() {
            self.change = next.change;
        }
    }
}

/// The state of a gate, from the least to the most open one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GateState {
    /// The sound is down by the range, or on its way there.
    Closed,
    /// The level is under the closing level, and the hold time runs.
    Hold,
    /// The sound goes through.
    Open,
}

/// The movement of a device now: its LFO and its envelope, and the filter that they move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Movement {
    /// The cutoff of the left and of the right side in Hz: of a filter, or the
    /// frequency of the stages of a phaser. 0 is a device without a filter.
    pub cutoff: [f32; 2],
    /// The LFO of the left and of the right side, from -1 to 1.
    pub lfo: [f32; 2],
    /// The place of the left side in the cycle of the LFO, from 0 to 1.
    pub phase: f32,
    /// The place in the cycle of the second, faster LFO of an ensemble, from 0 to 1.
    pub fast_phase: f32,
    /// The envelope of the input, from 0 to 1.
    pub envelope: f32,
}

impl Movement {
    /// The state of a device without a movement.
    pub const NONE: Self = Self {
        cutoff: [0.0; 2],
        lfo: [0.0; 2],
        phase: 0.0,
        fast_phase: 0.0,
        envelope: 0.0,
    };
}

/// The levels of a dynamics device, or the movement of a filter or an LFO effect, over a short time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TracePoint {
    /// The length of the time in seconds.
    pub seconds: f32,
    /// The highest level of the detector in dB, at least -120 dB.
    pub level: f32,
    /// The largest gain reduction in dB: 0 or less.
    pub reduction: f32,
    /// The highest level in dB after the cut of a limiter or a clipper: `level`
    /// is the same sound before the cut. Other devices leave it silent.
    pub output: f32,
    /// The most open state of a gate. Other devices leave it closed.
    pub gate: GateState,
    /// The levels of the bands. A device without bands leaves them silent.
    pub bands: [BandLevel; TRACE_BANDS],
    /// The movement at the end of the time. A device without an LFO and a filter has none.
    pub movement: Movement,
}

impl TracePoint {
    /// A time without a length, without a sound and without a reduction.
    pub const SILENCE: Self = Self {
        seconds: 0.0,
        level: FLOOR_DB,
        reduction: 0.0,
        output: FLOOR_DB,
        gate: GateState::Closed,
        bands: [BandLevel::SILENCE; TRACE_BANDS],
        movement: Movement::NONE,
    };

    /// Add the time after this point to it.
    pub fn join(&mut self, next: Self) {
        self.seconds += next.seconds;
        self.level = self.level.max(next.level);
        self.reduction = self.reduction.min(next.reduction);
        self.output = self.output.max(next.output);
        self.gate = self.gate.max(next.gate);
        for (band, next) in self.bands.iter_mut().zip(next.bands) {
            band.join(next);
        }
        self.movement = next.movement;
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
            output: level,
            gate: if level > -30.0 {
                GateState::Hold
            } else {
                GateState::Closed
            },
            bands: [(level, reduction), (level, -reduction), (-120.0, 0.0)]
                .map(|(level, change)| BandLevel { level, change }),
            movement: Movement {
                phase: seconds,
                ..Movement::NONE
            },
        };
        let mut joined = TracePoint::SILENCE;
        joined.join(point(0.25, -20.0, -1.0));
        joined.join(point(0.5, -30.0, -4.0));
        // The movement is the newest one.
        assert_eq!(joined.movement.phase, 0.5);
        joined.movement.phase = 0.75;
        assert_eq!(joined, point(0.75, -20.0, -4.0));
        // The largest change stays, up or down.
        joined.join(point(0.25, -40.0, -2.0));
        assert_eq!(joined.bands, point(0.0, -20.0, -4.0).bands);
    }
}
