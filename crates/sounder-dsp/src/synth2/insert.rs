//! The insert effects of a voice (phase 106): drives, a wavefolder, a bit
//! crusher, a comb, a frequency shifter, a ring modulator, a small delay and
//! a formant filter.
//!
//! An insert is a node of the voice route ([`super::route`]). Its settings
//! are parameters of the synth (see [`super::insert_param`]), so the Mod
//! kit can move them. The voice makes an [`InsertFrame`] once for each
//! control block and runs [`InsertSide::process`] for each sample.

use crate::approx;
use crate::filter::{Formant, read_line, write_line};

/// The types of an insert, in the order of the steps of its type parameter.
pub const INSERT_TYPES: [&str; 11] = [
    "Off",
    "Soft drive",
    "Hard drive",
    "Tube drive",
    "Fold",
    "Crush",
    "Comb",
    "Shift",
    "Ring",
    "Delay",
    "Formant",
];

/// The frequency at which the formant insert keeps the vowels (middle C).
const FORMANT_HOME_HZ: f32 = 261.63;

/// The longest delay of the comb and the delay inserts in seconds (20 Hz).
const MAX_DELAY_SECONDS: f32 = 0.05;

/// Give the length of the delay line of one side of an insert for a sample rate.
pub fn line_length(sample_rate: f32) -> usize {
    (sample_rate * MAX_DELAY_SECONDS).ceil() as usize + 4
}

/// The type of an insert.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InsertKind {
    /// The signal passes.
    #[default]
    Off,
    /// A soft clip (tanh).
    Soft,
    /// A hard clip.
    Hard,
    /// An asymmetric soft clip: even harmonics.
    Tube,
    /// A triangle wavefolder.
    Fold,
    /// Fewer bits and a lower sample rate.
    Crush,
    /// A comb filter with feedback, tuned to the frequency.
    Comb,
    /// A frequency shifter.
    Shift,
    /// A ring modulator with a sine.
    Ring,
    /// A delay with feedback, time 1 / frequency.
    Delay,
    /// A formant filter.
    Formant,
}

impl InsertKind {
    /// Give the type for a step of [`INSERT_TYPES`].
    pub fn from_step(step: f32) -> Self {
        match step as usize {
            1 => Self::Soft,
            2 => Self::Hard,
            3 => Self::Tube,
            4 => Self::Fold,
            5 => Self::Crush,
            6 => Self::Comb,
            7 => Self::Shift,
            8 => Self::Ring,
            9 => Self::Delay,
            10 => Self::Formant,
            _ => Self::Off,
        }
    }

    /// Tell if the type reads a delay line.
    pub fn uses_line(self) -> bool {
        matches!(self, Self::Comb | Self::Delay)
    }
}

/// The values of an insert parameter set for one control block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InsertValues {
    /// The type.
    pub kind: InsertKind,
    /// The amount from 0 to 1: the drive, the fold, the bits, the damping,
    /// the shift (0.5 is no shift), the ring depth or the vowel.
    pub amount: f32,
    /// The frequency in Hz with the key tracking.
    pub hz: f32,
    /// The frequency in Hz without the key tracking (the formant shift).
    pub plain_hz: f32,
    /// The feedback from -1 to 1 (the formant: the resonance).
    pub feedback: f32,
    /// The part of the effect signal from 0 to 1.
    pub mix: f32,
}

/// The settings of one insert of a voice for one control block.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct InsertFrame {
    kind: InsertKind,
    /// The drive gain, the fold gain or the ring depth.
    gain: f32,
    /// The gain after a drive.
    makeup: f32,
    /// The offset of the tube drive.
    bias: f32,
    /// The quantization step of the crusher and its inverse.
    step: f32,
    inverse_step: f32,
    /// The phase step of the crusher hold, the ring or the shift, in cycles.
    increment: f32,
    /// The delay in samples.
    delay: f32,
    feedback: f32,
    /// The coefficient of the low pass in the delay loop (1: no damping).
    damp: f32,
    /// The vowel, the resonance and the shift of the formant filter.
    vowel: f32,
    resonance: f32,
    shift: f32,
    /// The sample rate, for the formant filter.
    rate: f32,
    mix: f32,
}

impl InsertFrame {
    /// Make the settings of an insert from its values at `sample_rate`.
    pub fn new(v: &InsertValues, sample_rate: f32) -> Self {
        let amount = v.amount.clamp(0.0, 1.0);
        let hz = v.hz.clamp(1.0, sample_rate * 0.49);
        let feedback = 0.98 * v.feedback.clamp(-1.0, 1.0);
        let mut f = Self {
            kind: v.kind,
            mix: v.mix.clamp(0.0, 1.0),
            ..Self::default()
        };
        match v.kind {
            InsertKind::Off => {}
            InsertKind::Soft | InsertKind::Hard | InsertKind::Tube => {
                f.gain = 1.0 + 24.0 * amount * amount;
                f.bias = if v.kind == InsertKind::Tube {
                    0.2 + 0.4 * amount
                } else {
                    0.0
                };
                f.makeup = match v.kind {
                    InsertKind::Hard => 1.0,
                    _ => 1.0 / approx::tanh(f.gain).max(0.1),
                };
            }
            InsertKind::Fold => f.gain = 1.0 + 7.0 * amount,
            InsertKind::Crush => {
                let levels = approx::exp2(16.0 - 15.0 * amount);
                f.step = 2.0 / levels;
                f.inverse_step = levels / 2.0;
                f.increment = (hz / sample_rate).min(1.0);
            }
            InsertKind::Comb | InsertKind::Delay => {
                f.delay = sample_rate / hz.max(1.0 / MAX_DELAY_SECONDS);
                f.feedback = feedback;
                f.damp = 1.0 - 0.9 * amount;
            }
            InsertKind::Shift => f.increment = hz * (2.0 * amount - 1.0) / sample_rate,
            InsertKind::Ring => {
                f.gain = amount;
                f.increment = hz / sample_rate;
            }
            InsertKind::Formant => {
                f.vowel = amount;
                f.resonance = v.feedback.abs().min(1.0);
                f.shift = (v.plain_hz / FORMANT_HOME_HZ).clamp(0.25, 4.0);
                f.rate = sample_rate;
            }
        }
        f
    }

    /// Tell if the insert changes the signal.
    pub fn is_on(&self) -> bool {
        self.kind != InsertKind::Off && self.mix > 0.0
    }
}

/// The coefficients of the two all-pass chains of the Hilbert transformer
/// (O. Niemitalo): the outputs differ by 90 degrees from about 20 Hz to 20 kHz.
const HILBERT: [[f32; 4]; 2] = [
    [0.692_387_8, 0.936_065_43, 0.988_229_5, 0.998_748_84],
    [0.402_192_12, 0.856_171_1, 0.972_290_95, 0.995_288_5],
];

/// The state of the Hilbert transformer of the frequency shifter.
#[derive(Debug, Clone, Copy, Default)]
struct Hilbert {
    /// For each chain and stage: the inputs and outputs one and two samples ago.
    stages: [[[f32; 4]; 4]; 2],
    /// The output of the first chain one sample ago.
    delayed: f32,
}

impl Hilbert {
    /// Give the two outputs with 90 degrees between them.
    fn process(&mut self, input: f32) -> (f32, f32) {
        let mut out = [input; 2];
        for ((chain, coefficients), x) in self.stages.iter_mut().zip(HILBERT).zip(&mut out) {
            for (s, a) in chain.iter_mut().zip(coefficients) {
                // y[n] = a^2 (x[n] + y[n-2]) - x[n-2], with s = [x1, x2, y1, y2].
                let y = a * a * (*x + s[3]) - s[1];
                *s = [*x, s[0], y, s[2]];
                *x = y;
            }
        }
        let real = std::mem::replace(&mut self.delayed, out[0]);
        (real, out[1])
    }
}

/// The state of one insert for one side of a voice.
#[derive(Debug, Clone, Copy, Default)]
pub struct InsertSide {
    /// The phase of the ring, the shift or the crusher hold, in cycles.
    phase: f32,
    /// The value that the crusher holds.
    hold: f32,
    /// The write place in the delay line.
    write: usize,
    /// The state of the low pass in the delay loop.
    damp: f32,
    hilbert: Hilbert,
    formant: Formant,
}

impl InsertSide {
    /// Process one sample with the settings `f` and the delay line `line`
    /// (empty for a type without a line).
    pub fn process(&mut self, x: f32, line: &mut [f32], f: &InsertFrame) -> f32 {
        let wet = match f.kind {
            InsertKind::Off => return x,
            InsertKind::Soft => approx::tanh(x * f.gain) * f.makeup,
            InsertKind::Hard => (x * f.gain).clamp(-1.0, 1.0),
            InsertKind::Tube => {
                (approx::tanh(x * f.gain + f.bias) - approx::tanh(f.bias)) * f.makeup
            }
            InsertKind::Fold => fold(x * f.gain),
            InsertKind::Crush => {
                self.phase += f.increment;
                if self.phase >= 1.0 {
                    self.phase -= 1.0;
                    // 1.5 x 2^23 rounds to a whole number with the float rounding.
                    const ROUND: f32 = 12_582_912.0;
                    self.hold = ((x * f.inverse_step + ROUND) - ROUND) * f.step;
                }
                self.hold
            }
            InsertKind::Comb => {
                let delayed = self.damped(line, f);
                let y = x + f.feedback * delayed;
                write_line(line, &mut self.write, y);
                y * (1.0 - 0.7 * f.feedback.abs())
            }
            InsertKind::Delay => {
                let delayed = self.damped(line, f);
                write_line(line, &mut self.write, x + f.feedback * delayed);
                delayed
            }
            InsertKind::Shift => {
                let (real, imaginary) = self.hilbert.process(x);
                let phase = self.next_phase(f.increment);
                // The second chain lags the first by 90 degrees: the sum keeps the upper side band.
                real * approx::sin_cycles(phase + 0.25) + imaginary * approx::sin_cycles(phase)
            }
            InsertKind::Ring => {
                let phase = self.next_phase(f.increment);
                x * (1.0 - f.gain + f.gain * approx::sin_cycles(phase))
            }
            InsertKind::Formant => {
                self.formant
                    .process_shifted(x, f.vowel, f.resonance, f.shift, f.rate)
            }
        };
        x + (wet - x) * f.mix
    }

    /// Read the delay line at the delay of `f` through the low pass of the loop.
    fn damped(&mut self, line: &[f32], f: &InsertFrame) -> f32 {
        let delayed = read_line(line, self.write, f.delay);
        self.damp += (delayed - self.damp) * f.damp;
        if self.damp.abs() < 1e-20 {
            self.damp = 0.0;
        }
        self.damp
    }

    /// Give the phase now and move it by `increment` cycles (also below 0).
    fn next_phase(&mut self, increment: f32) -> f32 {
        let phase = self.phase;
        self.phase = approx::wrap(phase + increment);
        phase
    }
}

/// Give a triangle fold of `x`: the signal bounces back at -1 and 1.
fn fold(x: f32) -> f32 {
    let t = approx::wrap(0.25 * (x + 1.0));
    1.0 - 4.0 * (t - 0.5).abs()
}

#[cfg(test)]
mod tests;
