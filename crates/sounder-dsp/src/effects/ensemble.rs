//! A chorus and ensemble effect with a vibrato mode.
//!
//! Each side has one delay line. Moving read positions (voices) read it:
//! - Chorus: two voices for each side, a quarter cycle apart.
//! - Ensemble: three voices for each side, a third of a cycle apart, with a
//!   second, faster LFO for a richer movement.
//! - Vibrato: one voice for each side and only the wet signal.
//!
//! "Voices" gives another number of voices for the chorus and the ensemble, evenly over
//! the cycle ([`Voices`]). "Spread" moves the right side along the cycle. "Width" moves
//! the wet signal from mono (0) to full stereo (1). A new mode, a new
//! number of voices and a new shape fade in 10 ms.

use super::side_lfo::Tap;
use super::swap::{Swap, blend};
use super::{FractionalDelay, Ramps, flush_tiny, mix};
use crate::device::Device;
use crate::param::{ParamInfo, Unit};
use crate::trace::{Movement, TracePoint};

mod voices;

use voices::{Clock, Player};
pub use voices::{MAX_VOICES, Voices};

/// The parameter index of the mode.
pub const MODE: usize = 0;
/// The parameter index of the LFO rate.
pub const RATE: usize = 1;
/// The parameter index of the modulation amount.
pub const AMOUNT: usize = 2;
/// The parameter index of the center delay.
pub const DELAY: usize = 3;
/// The parameter index of the feedback.
pub const FEEDBACK: usize = 4;
/// The parameter index of the stereo width of the wet signal.
pub const WIDTH: usize = 5;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 6;
/// The parameter index of the number of voices of each side.
pub const VOICES: usize = 7;
/// The parameter index of the shape of the LFO.
pub const SHAPE: usize = 8;
/// The parameter index of the place of the right side in the cycle.
pub const SPREAD: usize = 9;

/// The step of [`MODE`] with one voice and without the dry sound.
pub const VIBRATO: f32 = 2.0;

const OLD_COUNT: usize = 7;
const COUNT: usize = OLD_COUNT + 3;

const OLD: [ParamInfo; OLD_COUNT] = [
    ParamInfo::stepped("Mode", &["Chorus", "Ensemble", "Vibrato"], 0),
    ParamInfo::log("Rate", 0.05, 8.0, 0.8, Unit::Hertz),
    ParamInfo::linear("Amount", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Delay", 0.002, 0.03, 0.012, Unit::Seconds),
    ParamInfo::linear("Feedback", 0.0, 0.9, 0.0, Unit::Percent),
    ParamInfo::linear("Width", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::linear("Mix", 0.0, 1.0, 0.5, Unit::Percent),
];

/// The parameters of the effect before project version 45. The modules of the patches keep them.
pub static OLD_PARAMS: [ParamInfo; OLD_COUNT] = OLD;

/// The parameters of the chorus and ensemble effect. The first ones are [`OLD_PARAMS`]. The
/// defaults of the others do not change the sound.
pub static PARAMS: [ParamInfo; COUNT] = [
    OLD[MODE],
    OLD[RATE],
    OLD[AMOUNT],
    OLD[DELAY],
    OLD[FEEDBACK],
    OLD[WIDTH],
    OLD[MIX],
    ParamInfo::stepped(
        "Voices",
        &["Auto", "1", "2", "3", "4", "5", "6", "7", "8"],
        0,
    ),
    ParamInfo::stepped("Shape", &["Sine", "Triangle"], 0),
    ParamInfo::linear("Spread", 0.0, 4.0, 1.0, Unit::Percent),
];

/// The largest swing of the delay at full amount, in seconds.
pub const MAX_SWING_SECONDS: f32 = 0.004;

/// The rate of the second ensemble LFO as a factor of the first.
pub const ENSEMBLE_FAST: f32 = 5.3;

/// The chorus and ensemble effect.
#[derive(Debug, Clone)]
pub struct Ensemble {
    rate: f32,
    ramps: Ramps<COUNT>,
    lines: [FractionalDelay; 2],
    voices: Swap<Player>,
    /// Tells if the mode, the number of voices or the shape changed since the last frame.
    is_changed: bool,
    /// The phases in cycles of the slow and the fast LFO.
    phase: (f32, f32),
    feedback: (f32, f32),
    tap: Tap,
}

/// Give the voices for the values.
fn voices(ramps: &Ramps<COUNT>) -> Voices {
    Voices::new(ramps.get(MODE), ramps.get(VOICES), ramps.get(SHAPE))
}

impl Ensemble {
    /// Make the effect for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let frames = ((PARAMS[DELAY].max + MAX_SWING_SECONDS) * rate) as usize + 4;
        let ramps = Ramps::new(&PARAMS, params, rate);
        Self {
            rate,
            lines: [FractionalDelay::new(frames), FractionalDelay::new(frames)],
            voices: Swap::new(Player::new(voices(&ramps)), rate),
            is_changed: false,
            phase: (0.0, 0.0),
            feedback: (0.0, 0.0),
            tap: Tap::default(),
            ramps,
        }
    }

    /// Change the mode at once if `is_old`: a device of an older project whose mode
    /// something moves keeps its samples.
    pub fn keep_jumps(mut self, is_old: bool) -> Self {
        self.voices.set_soft(!is_old);
        self
    }
}

impl Device for Ensemble {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
        self.is_changed |= matches!(index, MODE | VOICES | SHAPE);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        if self.is_changed && !self.voices.is_fading() {
            self.is_changed = false;
            let voices = voices(&self.ramps);
            if voices != self.voices.now.voices {
                self.voices.go_to(Player::new(voices));
            }
        }
        let swing = self.ramps.get(AMOUNT) * MAX_SWING_SECONDS * self.rate;
        let step = self.ramps.get(RATE) / self.rate;
        let clock = Clock {
            phase: self.phase,
            step,
            spread: self.ramps.get(SPREAD),
            center: (self.ramps.get(DELAY) * self.rate).max(swing + 1.0),
            swing,
        };
        let part = self.voices.advance();
        let now = &mut self.voices.now;
        let mut mean = now.read(&self.lines, &clock);
        let mut gain = now.voices.gain();
        // The vibrato has no dry sound.
        let dry_mix = self.ramps.get(MIX);
        let amount_of = |voices: &Voices| if voices.is_vibrato() { 1.0 } else { dry_mix };
        let mut amount = amount_of(&now.voices);
        if let (Some(part), Some(next)) = (part, &mut self.voices.next) {
            let new = next.read(&self.lines, &clock);
            mean = (blend(mean.0, new.0, part), blend(mean.1, new.1, part));
            gain = blend(gain, next.voices.gain(), part);
            amount = blend(amount, amount_of(&next.voices), part);
        }
        // The feedback has the mean of the voices: more voices do not make it louder.
        let feedback = self.ramps.get(FEEDBACK);
        self.lines[0].write(left + self.feedback.0 * feedback, 0.0);
        self.lines[1].write(right + self.feedback.1 * feedback, 0.0);
        self.feedback = (flush_tiny(mean.0), flush_tiny(mean.1));
        self.phase.0 = (self.phase.0 + step).fract();
        self.phase.1 = (self.phase.1 + step * ENSEMBLE_FAST).fract();

        let wet = (mean.0 * gain, mean.1 * gain);
        let width = self.ramps.get(WIDTH);
        let mid = 0.5 * (wet.0 + wet.1);
        let wet = (mid + (wet.0 - mid) * width, mid + (wet.1 - mid) * width);
        mix((left, right), wet, amount)
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        self.tap.read(frames);
        for frame in frames {
            *frame = self.process(frame.0, frame.1);
        }
    }

    fn set_traced(&mut self, on: bool) {
        self.tap.set(on);
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        let movement = Movement {
            phase: self.phase.0,
            fast_phase: self.phase.1,
            ..Movement::NONE
        };
        self.tap.take(seconds, movement)
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.clear();
        }
        self.feedback = (0.0, 0.0);
    }
}

#[cfg(test)]
mod tests;
