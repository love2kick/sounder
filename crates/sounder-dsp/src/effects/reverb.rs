//! An algorithmic reverb (Freeverb by Jezar at Dreampoint, public domain).
//!
//! Each side has 8 parallel comb filters with damping in the feedback and 4
//! allpass filters in series. The right side has slightly longer filters,
//! which gives the stereo width.

use super::{FractionalDelay, Ramps, flush_tiny, mix};
use crate::delay::wrap_next;
use crate::device::Device;
use crate::param::{ParamInfo, Unit};

/// The parameter index of the room size.
pub const SIZE: usize = 0;
/// The parameter index of the high frequency damping.
pub const DAMPING: usize = 1;
/// The parameter index of the stereo width.
pub const WIDTH: usize = 2;
/// The parameter index of the pre-delay.
pub const PRE_DELAY: usize = 3;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 4;

/// The parameters of the reverb.
pub static PARAMS: [ParamInfo; 5] = [
    ParamInfo::linear("Size", 0.0, 1.0, 0.7, Unit::None),
    ParamInfo::linear("Damping", 0.0, 1.0, 0.5, Unit::None),
    ParamInfo::linear("Width", 0.0, 1.0, 1.0, Unit::None),
    ParamInfo::linear("Pre-delay", 0.0, 0.2, 0.01, Unit::Seconds),
    ParamInfo::linear("Mix", 0.0, 1.0, 0.3, Unit::None),
];

/// The comb filter lengths in frames at 44.1 kHz.
const COMB_LENGTHS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];

/// The allpass filter lengths in frames at 44.1 kHz.
const ALLPASS_LENGTHS: [usize; 4] = [556, 441, 341, 225];

/// The extra length of the right side filters in frames at 44.1 kHz.
const STEREO_SPREAD: usize = 23;

/// The input gain of the filters. The original values of Freeverb.
const INPUT_GAIN: f32 = 0.015;
/// The output gain of the wet signal.
const WET_GAIN: f32 = 3.0;
/// The comb feedback at size 0.
const FEEDBACK_MIN: f32 = 0.7;
/// The added comb feedback at size 1.
const FEEDBACK_RANGE: f32 = 0.28;
/// The damping at damping 1.
const DAMPING_MAX: f32 = 0.4;
/// The allpass feedback.
const ALLPASS_FEEDBACK: f32 = 0.5;

/// A comb filter with a low-pass filter (damping) in the feedback.
#[derive(Debug, Clone)]
struct Comb {
    buffer: Box<[f32]>,
    index: usize,
    filter: f32,
}

impl Comb {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length.max(1)].into_boxed_slice(),
            index: 0,
            filter: 0.0,
        }
    }

    fn process(&mut self, input: f32, feedback: f32, damping: f32) -> f32 {
        let output = self.buffer[self.index];
        // A long tail decays into subnormal numbers, which are slow: flush them to 0.
        self.filter = flush_tiny(output * (1.0 - damping) + self.filter * damping);
        self.buffer[self.index] = flush_tiny(input + self.filter * feedback);
        self.index = wrap_next(self.index, self.buffer.len());
        output
    }

    fn clear(&mut self) {
        self.buffer.fill(0.0);
        self.filter = 0.0;
    }
}

/// A Schroeder allpass filter.
#[derive(Debug, Clone)]
struct Allpass {
    buffer: Box<[f32]>,
    index: usize,
}

impl Allpass {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length.max(1)].into_boxed_slice(),
            index: 0,
        }
    }

    fn process(&mut self, input: f32) -> f32 {
        let delayed = self.buffer[self.index];
        let output = delayed - input;
        self.buffer[self.index] = flush_tiny(input + delayed * ALLPASS_FEEDBACK);
        self.index = wrap_next(self.index, self.buffer.len());
        output
    }

    fn clear(&mut self) {
        self.buffer.fill(0.0);
    }
}

/// The filters of one side.
#[derive(Debug, Clone)]
struct Side {
    combs: [Comb; 8],
    allpasses: [Allpass; 4],
}

impl Side {
    fn new(scale: f32, spread: usize) -> Self {
        let length = |frames: usize| ((frames + spread) as f32 * scale) as usize;
        Self {
            combs: COMB_LENGTHS.map(|frames| Comb::new(length(frames))),
            allpasses: ALLPASS_LENGTHS.map(|frames| Allpass::new(length(frames))),
        }
    }

    fn process(&mut self, input: f32, feedback: f32, damping: f32) -> f32 {
        let mut sum = 0.0;
        for comb in &mut self.combs {
            sum += comb.process(input, feedback, damping);
        }
        for allpass in &mut self.allpasses {
            sum = allpass.process(sum);
        }
        sum
    }

    fn clear(&mut self) {
        self.combs.iter_mut().for_each(Comb::clear);
        self.allpasses.iter_mut().for_each(Allpass::clear);
    }
}

/// The reverb.
#[derive(Debug, Clone)]
pub struct Reverb {
    rate: f32,
    ramps: Ramps<5>,
    pre_delay: FractionalDelay,
    left: Side,
    right: Side,
}

impl Reverb {
    /// Make a reverb for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let scale = rate / 44_100.0;
        Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            pre_delay: FractionalDelay::new((PARAMS[PRE_DELAY].max * rate) as usize + 2),
            left: Side::new(scale, 0),
            right: Side::new(scale, STEREO_SPREAD),
        }
    }
}

impl Device for Reverb {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let r = &self.ramps;
        let feedback = FEEDBACK_MIN + FEEDBACK_RANGE * r.get(SIZE);
        let damping = DAMPING_MAX * r.get(DAMPING);
        let width = r.get(WIDTH);

        let delayed = self.pre_delay.read(r.get(PRE_DELAY) * self.rate);
        self.pre_delay.write(left, right);
        let input = (delayed.0 + delayed.1) * INPUT_GAIN;
        let out_left = self.left.process(input, feedback, damping);
        let out_right = self.right.process(input, feedback, damping);

        let wet1 = WET_GAIN * (width / 2.0 + 0.5);
        let wet2 = WET_GAIN * ((1.0 - width) / 2.0);
        let wet = (
            out_left * wet1 + out_right * wet2,
            out_right * wet1 + out_left * wet2,
        );
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn reset(&mut self) {
        self.pre_delay.clear();
        self.left.clear();
        self.right.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn wet_reverb() -> Reverb {
        let mut values = defaults(&PARAMS);
        values[MIX] = 1.0;
        values[PRE_DELAY] = 0.0;
        Reverb::new(RATE, &values)
    }

    /// Give the energy of the left output in each 0.1 s window after one impulse.
    fn decay(reverb: &mut Reverb, windows: usize) -> Vec<f32> {
        (0..windows)
            .map(|w| {
                (0..4_800)
                    .map(|n| {
                        let input = if w == 0 && n == 0 { 1.0 } else { 0.0 };
                        reverb.process(input, input).0.powi(2)
                    })
                    .sum()
            })
            .collect()
    }

    #[test]
    fn impulse_gives_decaying_tail() {
        let mut reverb = wet_reverb();
        let energy = decay(&mut reverb, 30);
        assert!(energy[1] > 0.0);
        assert!(energy[29] < energy[2] * 0.1, "{energy:?}");
        assert!(energy.iter().all(|e| e.is_finite()));
    }

    #[test]
    fn bigger_room_rings_longer() {
        let mut small = wet_reverb();
        small.set_param(SIZE, 0.1);
        let mut large = wet_reverb();
        large.set_param(SIZE, 0.95);
        let small_tail: f32 = decay(&mut small, 20)[10..].iter().sum();
        let large_tail: f32 = decay(&mut large, 20)[10..].iter().sum();
        assert!(large_tail > small_tail * 2.0);
    }

    #[test]
    fn dry_signal_passes_at_zero_mix() {
        let mut values = defaults(&PARAMS);
        values[MIX] = 0.0;
        let mut reverb = Reverb::new(RATE, &values);
        assert_eq!(reverb.process(0.5, -0.5), (0.5, -0.5));
    }

    #[test]
    fn long_tail_has_no_subnormal_numbers() {
        let mut reverb = wet_reverb();
        reverb.set_param(SIZE, 0.3);
        reverb.process(1.0, 1.0);
        let tail: Vec<f32> = (0..20 * 48_000)
            .map(|_| reverb.process(0.0, 0.0).0)
            .collect();
        assert!(!crate::analysis::has_subnormal(&tail));
        assert_eq!(tail.last(), Some(&0.0));
    }
}
