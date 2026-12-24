//! The type `Classic`: the reverb from before the other types (Freeverb by
//! Jezar at Dreampoint, public domain). The synths and the patches use it too.
//!
//! Its samples must never change: old projects sound the same, bit for bit.
//!
//! Each side has 8 parallel comb filters with damping in the feedback and 4
//! allpass filters in series. The right side has slightly longer filters,
//! which gives the stereo width.

use super::response::smear;
use super::{DAMPING, MIX, PRE_DELAY, SIZE, WIDTH};
use crate::delay::wrap_next;
use crate::device::Device;
use crate::effects::{FractionalDelay, Ramps, flush_tiny, mix};
use crate::param::{ParamInfo, Unit};

/// The number of parameters.
pub(super) const COUNT: usize = 5;

/// The parameters of the type `Classic`: the first ones of [`super::PARAMS`].
pub static CLASSIC_PARAMS: [ParamInfo; COUNT] = PARAM_LIST;

/// The entries of [`CLASSIC_PARAMS`], for the longer list.
pub(super) const PARAM_LIST: [ParamInfo; COUNT] = [
    ParamInfo::linear("Size", 0.0, 1.0, 0.7, Unit::Percent),
    ParamInfo::linear("Damping", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Width", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::linear("Pre-delay", 0.0, 0.2, 0.01, Unit::Seconds),
    ParamInfo::linear("Mix", 0.0, 1.0, 0.3, Unit::Percent),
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

/// The reverb with comb filters.
#[derive(Debug, Clone)]
pub struct Classic {
    rate: f32,
    ramps: Ramps<COUNT>,
    pre_delay: FractionalDelay,
    left: Side,
    right: Side,
}

impl Classic {
    /// Make a reverb for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let scale = rate / 44_100.0;
        Self {
            rate,
            ramps: Ramps::new(&CLASSIC_PARAMS, params, rate),
            pre_delay: FractionalDelay::new((CLASSIC_PARAMS[PRE_DELAY].max * rate) as usize + 2),
            left: Side::new(scale, 0),
            right: Side::new(scale, STEREO_SPREAD),
        }
    }

    /// Process one stereo frame. Give the wet frame and the dry and wet mix.
    #[inline]
    pub(super) fn wet(&mut self, left: f32, right: f32) -> ((f32, f32), f32) {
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
        (wet, self.ramps.get(MIX))
    }

    /// The current dry and wet mix.
    pub(super) fn mix(&self) -> f32 {
        self.ramps.get(MIX)
    }

    /// Start from a clear state at the values `params`, without memory work
    /// other than the clear.
    pub(super) fn restart(&mut self, params: &[f32]) {
        self.ramps = Ramps::new(&CLASSIC_PARAMS, params, self.rate);
        self.reset();
    }

    /// Give the time in seconds in which the tail loses 60 dB at a frequency
    /// in Hz, for the parameter values `params`: the mean of the comb filters.
    pub(super) fn decay_seconds(params: &[f32], hz: f32, rate: f32) -> f32 {
        let feedback = FEEDBACK_MIN + FEEDBACK_RANGE * params[SIZE];
        let damping = DAMPING_MAX * params[DAMPING];
        // The filter in the loop: y = x (1 - d) + d y'.
        let turn = std::f32::consts::TAU * hz / rate;
        let filter =
            (1.0 - damping) / (1.0 - 2.0 * damping * turn.cos() + damping * damping).sqrt();
        let length = COMB_LENGTHS.iter().sum::<usize>() as f32 / COMB_LENGTHS.len() as f32;
        -3.0 * length / 44_100.0 / (feedback * filter).log10()
    }

    /// Give the energy of the first 10 ms of the tail for a short sound on both sides.
    pub(super) fn start_energy(params: &[f32]) -> f32 {
        // Steps of 0.25 ms from the first comb filter on. No sound is in the
        // loop of a comb filter for the second time.
        let steps = |frames: usize| (frames as f32 / 44.1 / 0.25) as usize;
        let mut energy = [0.0; 40];
        for length in COMB_LENGTHS {
            if let Some(step) = energy.get_mut(steps(length - COMB_LENGTHS[0])) {
                *step += (2.0 * INPUT_GAIN * WET_GAIN).powi(2);
            }
        }
        for length in ALLPASS_LENGTHS {
            let factor = ALLPASS_FEEDBACK * ALLPASS_FEEDBACK;
            smear(&mut energy, steps(length), [1.0, 1.0, factor]);
        }
        let width = params[WIDTH];
        let sides = (0.5 + width / 2.0).powi(2) + (0.5 - width / 2.0).powi(2);
        energy.iter().sum::<f32>() * sides
    }

    /// Give the time in seconds of the first sound of the tail after the pre-delay.
    pub(super) fn first_seconds() -> f32 {
        COMB_LENGTHS[0] as f32 / 44_100.0
    }
}

impl Device for Classic {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let (wet, amount) = self.wet(left, right);
        mix((left, right), wet, amount)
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

    fn wet_reverb() -> Classic {
        let mut values = defaults(&CLASSIC_PARAMS);
        values[MIX] = 1.0;
        values[PRE_DELAY] = 0.0;
        Classic::new(RATE, &values)
    }

    /// Give the energy of the left output in each 0.1 s window after one impulse.
    fn decay(reverb: &mut Classic, windows: usize) -> Vec<f32> {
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
        let mut values = defaults(&CLASSIC_PARAMS);
        values[MIX] = 0.0;
        let mut reverb = Classic::new(RATE, &values);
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
