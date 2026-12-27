//! The short history of a dynamics device for the window: how loud its
//! detector was and how much the gain went down.
//!
//! A filter and an effect with an LFO have their state here too: where their LFO and their
//! envelope move them.
//!
//! The engine asks a device for its points only while a panel shows them
//! (see [`crate::Device::set_traced`]).

use crate::effects::FLOOR_DB;
use crate::pan::constant_power_pan;

mod bank;
mod stereo;
pub use bank::{BANK_BANDS, BankLevels, SmallLevel};
pub use stereo::{
    STEREO_BANDS, STEREO_POINTS, SidePowers, SoundPoints, StereoParts, stereo_band_hz,
    stereo_band_range,
};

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

/// The most grains of a [`TracePoint`].
pub const TRACE_GRAINS: usize = 8;

/// A grain that plays now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grain {
    /// The time in seconds after the dry sound at which the sound of the grain starts.
    pub delay: f32,
    /// The length in seconds.
    pub length: f32,
    /// The part of the length that is over, from 0 to 1.
    pub age: f32,
    /// The speed: 2 is an octave up. A grain that plays backward has a speed under 0.
    pub speed: f32,
    /// The pan from -1 (left) to 1 (right).
    pub pan: f32,
}

impl Grain {
    /// Give the gain of the window of the grain now: 0 at its ends, 1 in its middle.
    pub fn level(&self) -> f32 {
        (std::f32::consts::PI * self.age).sin().powi(2)
    }

    /// Give the pitch in semitones: 0 is the pitch of the input.
    pub fn semitones(&self) -> f32 {
        12.0 * self.speed.abs().max(1e-6).log2()
    }

    /// Give the gains of the left and of the right side.
    pub fn sides(&self) -> [f32; 2] {
        constant_power_pan(self.pan).into()
    }

    /// Tell if the grain plays backward.
    pub fn is_reversed(&self) -> bool {
        self.speed < 0.0
    }
}

/// Where a time shaper reads its buffer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReadHead {
    /// The place in the pattern, from 0 to 1.
    pub place: f32,
    /// How far back the sound is, as a part of the pattern length.
    pub back: f32,
}

/// The repeats that play now. All times are in quarter notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunningRepeat {
    /// The length of the recorded part.
    pub grid: f32,
    /// The time from the start of the recorded part to the end of the last repeat, or infinity
    /// for Hold.
    pub gate: f32,
    /// The time since the start of the recorded part.
    pub elapsed: f32,
}

/// The state of a beat repeat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepeatState {
    /// The place in the interval in quarter notes, without the offset.
    pub place: f32,
    /// The random value of the last interval, from 0 to 1: repeats play if it is under the
    /// chance. `None` before the first interval.
    pub draw: Option<f32>,
    /// The repeats that play, or `None`.
    pub running: Option<RunningRepeat>,
}

/// What a device plays that can repeat its input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Playback {
    /// The input, or a device without a buffer.
    Input,
    /// The buffer of a time shaper.
    Read(ReadHead),
    /// The repeats of a beat repeat.
    Repeat(RepeatState),
}

/// The parts of the sound of a device with many parts. Only one kind of device has each of them,
/// so they share their room in a point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SoundParts {
    /// A device without such parts.
    None,
    /// The grains of a grain delay at the end of the time.
    Grains([Option<Grain>; TRACE_GRAINS]),
    /// The levels of the bands of a vocoder.
    Bank(BankLevels),
    /// The stereo picture of a utility.
    Stereo(StereoParts),
}

impl SoundParts {
    fn join(&mut self, next: Self) {
        match (self, next) {
            (Self::Bank(bank), Self::Bank(next)) => bank.join(next),
            (Self::Stereo(stereo), Self::Stereo(next)) => stereo.join(&next),
            (parts, next) => *parts = next,
        }
    }
}

/// The input and the output of a modulator over a short time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulatorTrace {
    /// The highest level of the input of an envelope follower after its gain, or 0.
    pub input: f32,
    /// The lowest output, from -1 to 1.
    pub low: f32,
    /// The highest output, from -1 to 1.
    pub high: f32,
}

impl ModulatorTrace {
    /// Give the state of one frame.
    pub fn of(output: f32, input: f32) -> Self {
        Self {
            input,
            low: output,
            high: output,
        }
    }

    /// Give the extremes of this time and the `next` one.
    #[inline]
    pub fn joined(self, next: Self) -> Self {
        Self {
            input: self.input.max(next.input),
            low: self.low.min(next.low),
            high: self.high.max(next.high),
        }
    }
}

/// The levels of a dynamics device, the movement of a filter or an LFO effect, or the grains of a
/// grain delay, over a short time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TracePoint {
    /// The length of the time in seconds.
    pub seconds: f32,
    /// The highest level of the detector in dB, at least -120 dB.
    pub level: f32,
    /// The largest gain reduction in dB: 0 or less.
    pub reduction: f32,
    /// The highest level in dB after the cut of a limiter or a clipper: `level`
    /// is the same sound before the cut. For a vocoder it is the level of the carrier, and
    /// `level` the one of the modulator. For a gate it is the level of the side-chain before its
    /// filter. Other devices leave it silent.
    pub output: f32,
    /// The most open state of a gate. Other devices leave it closed.
    pub gate: GateState,
    /// The levels of the bands, or of the lines of a filter delay. A device without them leaves
    /// them silent.
    pub bands: [BandLevel; TRACE_BANDS],
    /// The movement at the end of the time. A device without an LFO and a filter has none.
    pub movement: Movement,
    /// The grains of a grain delay, the bands of a vocoder, or the stereo picture of a utility.
    pub parts: SoundParts,
    /// What a time shaper or a beat repeat plays at the end of the time.
    pub playback: Playback,
    /// The input and the output of a modulator. Other devices have none.
    pub modulator: Option<ModulatorTrace>,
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
        parts: SoundParts::None,
        playback: Playback::Input,
        modulator: None,
    };

    /// Give the grains at the end of the time. Only a grain delay has them.
    pub fn grains(&self) -> [Option<Grain>; TRACE_GRAINS] {
        match self.parts {
            SoundParts::Grains(grains) => grains,
            _ => [None; TRACE_GRAINS],
        }
    }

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
        self.parts.join(next.parts);
        self.playback = next.playback;
        self.modulator = match (self.modulator, next.modulator) {
            (Some(now), Some(next)) => Some(now.joined(next)),
            (now, next) => next.or(now),
        };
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
            ..TracePoint::SILENCE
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
        // The grains are the newest ones.
        let grain = Grain {
            delay: 0.1,
            length: 0.05,
            age: 0.25,
            speed: -2.0,
            pan: 0.0,
        };
        let mut next = point(0.1, -40.0, 0.0);
        let mut grains = [None; TRACE_GRAINS];
        grains[2] = Some(grain);
        next.parts = SoundParts::Grains(grains);
        next.playback = Playback::Read(ReadHead {
            place: 0.5,
            back: 0.25,
        });
        joined.join(next);
        assert_eq!(joined.playback, next.playback);
        assert_eq!(joined.grains(), grains);
        assert!((grain.level() - 0.5).abs() < 1e-6);
        assert_eq!((grain.semitones(), grain.is_reversed()), (12.0, true));
        assert_eq!(grain.sides(), [1.0; 2]);
        // The output of a modulator has the extremes. A time without one adds nothing.
        for (output, input) in [(0.5, 0.2), (-0.25, 0.1)] {
            joined.join(TracePoint {
                modulator: Some(ModulatorTrace::of(output, input)),
                ..TracePoint::SILENCE
            });
        }
        joined.join(TracePoint::SILENCE);
        let wanted = ModulatorTrace {
            input: 0.2,
            low: -0.25,
            high: 0.5,
        };
        assert_eq!(joined.modulator, Some(wanted));
    }
}
