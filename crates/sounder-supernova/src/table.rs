//! The wavetable oscillator of Supernova (phase 110).
//!
//! The oscillator reads a built-in table of Synth v2 ([`sounder_dsp::wavetable`])
//! or the user table of the plugin state (a factory table by its name or a
//! table with its own samples, see [`sounder_synths::waves`]). It plays up
//! to [`MAX_UNISON`] detuned copies with the levels of the Synth v2 unison.
//! The position and the mix move each sample: a line over the control block
//! ([`Ramp`]), so a Mod kit route on them has no steps.

use sounder_dsp::synth2::{self, unison_weights};
use sounder_dsp::wavebank::WaveBank;
use sounder_dsp::wavetable::{self, Wavetable};
use sounder_modkit::Ramp;

/// The most unison copies.
pub const MAX_UNISON: usize = synth2::MAX_UNISON;

/// The names of the tables, in the order of the steps of the table parameter:
/// the built-in tables, then the user table of the state.
pub const TABLE_NAMES: [&str; 6] = synth2::TABLE_NAMES;

/// The step of the user table.
pub const USER_TABLE: usize = synth2::USER_TABLE;

/// The highest phase step of a copy: the copies stay below half the sample rate.
const MAX_INCREMENT: f32 = 0.45;

/// A table that the oscillator reads.
#[derive(Clone, Copy)]
pub enum Table<'a> {
    /// A built-in table.
    Builtin(&'a Wavetable),
    /// The user table.
    User(&'a WaveBank),
    /// The user table step without a user table: silence.
    Silent,
}

impl<'a> Table<'a> {
    /// Give the table of step `step` of [`TABLE_NAMES`] with the user table `user`.
    pub fn of(step: f32, user: Option<&'a WaveBank>) -> Self {
        let step = step.round().max(0.0) as usize;
        match wavetable::tables().get(step) {
            Some(table) => Self::Builtin(table),
            None => user.map_or(Self::Silent, Self::User),
        }
    }

    /// Give the sample at `phase` and `position` for the phase `increment`.
    #[inline]
    fn sample(self, phase: f32, position: f32, increment: f32) -> f32 {
        match self {
            Self::Builtin(table) => table.sample(phase, position, increment),
            Self::User(bank) => bank.sample(phase, position, increment),
            Self::Silent => 0.0,
        }
    }
}

/// The unison settings of the oscillator of one voice for one control block.
#[derive(Debug, Clone, Copy)]
pub struct Unison {
    /// The number of copies (1 to [`MAX_UNISON`]).
    copies: usize,
    /// The frequency factor of each copy.
    ratios: [f32; MAX_UNISON],
    /// The level of each copy.
    weights: [f32; MAX_UNISON],
}

impl Default for Unison {
    fn default() -> Self {
        Self::new(1, 0.0, 0.0)
    }
}

impl Unison {
    /// Make the settings of `copies` copies that spread from `-detune` to
    /// `+detune` cents, with the outer copies at the level `blend` (see
    /// [`unison_weights`]).
    pub fn new(copies: usize, detune: f32, blend: f32) -> Self {
        let copies = copies.clamp(1, MAX_UNISON);
        let ratios = std::array::from_fn(|copy| {
            if copies == 1 {
                return 1.0;
            }
            let spread = 2.0 * copy as f32 / (copies - 1) as f32 - 1.0;
            (spread * detune / 1_200.0).exp2()
        });
        Self {
            copies,
            ratios,
            weights: unison_weights(copies, blend),
        }
    }
}

/// The wavetable oscillator of one voice.
#[derive(Debug, Clone, Copy, Default)]
pub struct TableOsc {
    /// The phase of each copy in cycles.
    phases: [f32; MAX_UNISON],
    /// The position in the table (0 to 1).
    pub position: Ramp,
    /// The mix with the oscillators 1 and 2 (0: only them, 1: only the table).
    pub mix: Ramp,
    /// The unison of the current control block.
    pub unison: Unison,
    /// Tells if the voice started since the last control block: the ramps jump then.
    pub fresh: bool,
    /// The state of the random start phases.
    seed: u32,
}

impl TableOsc {
    /// Make the oscillator with its own random start phases from `seed`.
    pub fn new(seed: u32) -> Self {
        Self {
            seed,
            ..Self::default()
        }
    }

    /// Start a note: the copies start at random phases (one copy at 0).
    pub fn start(&mut self) {
        for (copy, phase) in self.phases.iter_mut().enumerate() {
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            *phase = if copy == 0 {
                0.0
            } else {
                (self.seed >> 8) as f32 / (1 << 24) as f32
            };
        }
        self.fresh = true;
    }

    /// Set the position and the mix for the next `frames` frames: at once
    /// after a note start, else in a line.
    pub fn set_targets(&mut self, position: f32, mix: f32, frames: u32) {
        let frames = if std::mem::take(&mut self.fresh) {
            0
        } else {
            frames
        };
        self.position.set(position, frames);
        self.mix.set(mix, frames);
    }

    /// Give the next sample of the copies of `table` for the phase
    /// `increment` of the center pitch.
    #[inline]
    pub fn next_sample(&mut self, table: Table<'_>, increment: f32) -> f32 {
        let position = self.position.next_value();
        let unison = &self.unison;
        let mut sum = 0.0;
        for ((phase, ratio), weight) in self
            .phases
            .iter_mut()
            .zip(&unison.ratios)
            .zip(&unison.weights)
            .take(unison.copies)
        {
            let step = (increment * ratio).min(MAX_INCREMENT);
            *phase += step;
            if *phase >= 1.0 {
                *phase -= 1.0;
            }
            sum += weight * table.sample(*phase, position, step);
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unison_copies_spread_around_the_pitch_and_keep_the_power() {
        let one = Unison::new(1, 50.0, 0.5);
        assert_eq!((one.copies, one.ratios[0], one.weights[0]), (1, 1.0, 1.0));
        let wide = Unison::new(16, 100.0, 0.5);
        assert!((wide.ratios[0] - (-100.0_f32 / 1_200.0).exp2()).abs() < 1e-6);
        assert!((wide.ratios[15] - (100.0_f32 / 1_200.0).exp2()).abs() < 1e-6);
        let power: f32 = wide.weights.iter().map(|w| w * w).sum();
        assert!((power - 1.0).abs() < 1e-5);
        assert_eq!(Unison::new(40, 0.0, 0.5).copies, MAX_UNISON);
    }

    #[test]
    fn the_user_step_without_a_table_is_silent() {
        assert!(matches!(Table::of(0.0, None), Table::Builtin(_)));
        assert!(matches!(Table::of(USER_TABLE as f32, None), Table::Silent));
        let mut osc = TableOsc::new(1);
        osc.start();
        osc.set_targets(0.5, 1.0, 32);
        assert_eq!(osc.next_sample(Table::Silent, 0.01), 0.0);
        // A note start sets the targets at once.
        assert_eq!(osc.position.next_value(), 0.5);
    }
}
