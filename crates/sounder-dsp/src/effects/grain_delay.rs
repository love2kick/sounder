//! A grain delay: a delay line that two overlapping grains read with a pitch shift.
//!
//! "Frequency" sets the number of grains in each second. Each grain reads
//! the delay line from a start point at the delay time plus a random
//! "Spray", and moves through it at the pitch ratio. Two grains half a grain
//! apart, each with a Hann window, add up to a constant level. The feedback
//! sends the grains back into the delay line.

use std::f32::consts::{LN_2, PI};

use super::{FractionalDelay, Ramps, flush_tiny, mix, sync_seconds};
use crate::device::Device;
use crate::effects::echo::SYNC_STEPS;
use crate::param::{ParamInfo, Unit};

/// The parameter index of the tempo sync step.
pub const SYNC: usize = 0;
/// The parameter index of the free delay time (used when the sync is off).
pub const TIME: usize = 1;
/// The parameter index of the random part of the start point.
pub const SPRAY: usize = 2;
/// The parameter index of the grain rate.
pub const FREQUENCY: usize = 3;
/// The parameter index of the pitch shift.
pub const PITCH: usize = 4;
/// The parameter index of the feedback.
pub const FEEDBACK: usize = 5;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 6;

/// The parameters of the grain delay.
pub static PARAMS: [ParamInfo; 7] = [
    ParamInfo::stepped("Sync", SYNC_STEPS, 0),
    ParamInfo::log("Time", 0.001, 1.0, 0.1, Unit::Seconds),
    ParamInfo::linear("Spray", 0.0, 0.2, 0.01, Unit::Seconds),
    ParamInfo::log("Frequency", 2.0, 100.0, 20.0, Unit::Hertz),
    ParamInfo::linear("Pitch", -24.0, 24.0, 0.0, Unit::Semitones),
    ParamInfo::linear("Feedback", 0.0, 0.95, 0.3, Unit::Percent),
    ParamInfo::linear("Mix", 0.0, 1.0, 0.5, Unit::Percent),
];

/// The longest delay in seconds: a synced delay of one bar at 60 BPM.
const MAX_DELAY_SECONDS: f32 = 4.0;
/// The largest pitch ratio (24 semitones up).
const MAX_RATIO: f32 = 4.0;

/// One grain: its start delay and its position in frames.
#[derive(Debug, Clone, Copy, Default)]
struct Grain {
    start: f32,
    position: f32,
}

/// The grain delay.
#[derive(Debug, Clone)]
pub struct GrainDelay {
    rate: f32,
    ramps: Ramps<7>,
    bpm: f64,
    line: FractionalDelay,
    /// The two grains, half a grain apart.
    grains: [Grain; 2],
    /// The part of the current grain length that has passed, for grain 0.
    phase: f32,
    feedback: (f32, f32),
    seed: u32,
}

impl GrainDelay {
    /// Make a grain delay for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        // The longest grain is half a second (2 Hz). Pitch up reads ahead by (ratio - 1) grains.
        let longest = MAX_DELAY_SECONDS + PARAMS[SPRAY].max + 0.5 * (MAX_RATIO - 1.0);
        let mut device = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            bpm: 120.0,
            line: FractionalDelay::new((longest * rate) as usize + 4),
            grains: [Grain::default(); 2],
            phase: 0.0,
            feedback: (0.0, 0.0),
            seed: 0x1F2E_3D4C,
        };
        let start = device.start_frames();
        device.grains = [Grain {
            start,
            position: 0.0,
        }; 2];
        device
    }

    /// Give a random value from 0 to 1 (xorshift).
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }

    /// Give the start delay of a new grain in frames: the delay time and the spray.
    fn start_frames(&mut self) -> f32 {
        let seconds = sync_seconds(self.ramps.get(SYNC), self.bpm)
            .unwrap_or(self.ramps.get(TIME))
            .min(MAX_DELAY_SECONDS);
        let spray = self.ramps.get(SPRAY) * self.random();
        (seconds + spray) * self.rate
    }
}

impl Device for GrainDelay {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let ratio = (self.ramps.get(PITCH) / 12.0 * LN_2).exp();
        let length = self.rate / self.ramps.get(FREQUENCY);
        let mut wet = (0.0, 0.0);
        for (index, grain) in self.grains.iter().enumerate() {
            let phase = (self.phase + 0.5 * index as f32).fract();
            // The read point moves at the pitch ratio, the write point at 1.
            let delay = grain.start - (ratio - 1.0) * grain.position;
            let (l, r) = self.line.read(delay.max(1.0));
            let window = (PI * phase).sin().powi(2);
            wet.0 += l * window;
            wet.1 += r * window;
        }
        let feedback = self.ramps.get(FEEDBACK);
        self.line.write(
            left + feedback * self.feedback.0,
            right + feedback * self.feedback.1,
        );
        self.feedback = (flush_tiny(wet.0), flush_tiny(wet.1));

        let step = 1.0 / length;
        for index in 0..2 {
            let before = (self.phase + 0.5 * index as f32).fract();
            if before + step >= 1.0 {
                let start = self.start_frames();
                self.grains[index] = Grain {
                    start,
                    position: 0.0,
                };
            } else {
                self.grains[index].position += 1.0;
            }
        }
        self.phase = (self.phase + step).fract();
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn set_tempo(&mut self, bpm: f64) {
        if bpm > 0.0 {
            self.bpm = bpm;
        }
    }

    fn reset(&mut self) {
        self.line.clear();
        self.feedback = (0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{has_subnormal, rms, zero_crossing_pitch};
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn device(changes: &[(usize, f32)]) -> GrainDelay {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        GrainDelay::new(RATE, &params)
    }

    #[test]
    fn signal_comes_out_after_the_delay_time() {
        let mut d = device(&[(SPRAY, 0.0), (FEEDBACK, 0.0), (MIX, 1.0), (TIME, 0.1)]);
        let out: Vec<f32> = (0..9_600)
            .map(|n| {
                let x = if n < 2_400 { 0.5 } else { 0.0 };
                d.process(x, x).0
            })
            .collect();
        assert!(rms(&out[..4_000]) < 1e-6, "nothing before the delay time");
        assert!(rms(&out[5_000..7_000]) > 0.3);
    }

    #[test]
    fn pitch_up_an_octave_doubles_the_frequency() {
        let mut d = device(&[(SPRAY, 0.0), (FEEDBACK, 0.0), (MIX, 1.0), (PITCH, 12.0)]);
        let out: Vec<f32> = (0..48_000)
            .map(|n| {
                let x = 0.5 * (std::f32::consts::TAU * 220.0 * n as f32 / RATE).sin();
                d.process(x, x).0
            })
            .collect();
        let pitch = zero_crossing_pitch(&out[24_000..], RATE).unwrap();
        assert!((pitch - 440.0).abs() < 25.0, "{pitch}");
        assert!(!has_subnormal(&out));
    }

    #[test]
    fn synced_time_follows_the_tempo() {
        let mut d = device(&[(SYNC, 4.0)]);
        d.set_tempo(60.0);
        assert!((d.start_frames() - RATE).abs() < RATE * 0.011);
    }
}
