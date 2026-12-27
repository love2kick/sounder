//! What the vocoder hears in the modulator: if the gate is open, if a sound is there to
//! hold, and if the sound is a consonant.

use std::f32::consts::SQRT_2;

use super::params::GATE_OFF_DB;
use super::sources::NoiseSource;
use crate::effects::{flush_tiny, time_coefficient};
use crate::filter::{Svf, SvfCoefficients};

/// The time in seconds in which the level of the gate falls to about 1/3.
const GATE_RELEASE: f32 = 0.05;

/// The part of the gate level at which an open gate closes (6 dB lower): the gate does not flutter.
const CLOSE_PART: f32 = 0.5;

/// Tells if the modulator is loud enough to open the bands.
#[derive(Debug, Clone, Copy)]
pub(super) struct Gate {
    /// The level that opens the gate, or 0 for a gate that is always open.
    threshold: f32,
    release: f32,
    level: f32,
    is_open: bool,
}

impl Gate {
    pub(super) fn new(db: f32, rate: f32) -> Self {
        let mut gate = Self {
            threshold: 0.0,
            release: time_coefficient(GATE_RELEASE, rate),
            level: 0.0,
            is_open: false,
        };
        gate.set(db);
        gate
    }

    pub(super) fn set(&mut self, db: f32) {
        self.threshold = if db <= GATE_OFF_DB {
            0.0
        } else {
            10.0_f32.powf(db / 20.0)
        };
    }

    /// Take one frame of the modulator. Tell if the gate is shut.
    #[inline]
    pub(super) fn is_shut(&mut self, modulator: f32) -> bool {
        if self.threshold == 0.0 {
            return false;
        }
        self.level = flush_tiny(self.level * self.release).max(modulator.abs());
        let needed = if self.is_open { CLOSE_PART } else { 1.0 };
        self.is_open = self.level >= self.threshold * needed;
        !self.is_open
    }
}

/// The level of the modulator over which it counts as a sound: -50 dB.
const SOUND: f32 = 0.003;

/// The time of sound in seconds that a freeze waits for in a device that heard nothing.
const FREEZE_WAIT: f32 = 0.1;

/// Holds the bands.
///
/// A project that starts with the freeze on has nothing to hold: the freeze then waits for the
/// start of a sound.
#[derive(Debug, Clone, Copy)]
pub(super) struct Freeze {
    is_on: bool,
    is_held: bool,
    /// The frames with a sound that a freeze still waits for.
    wait: u32,
    frames: u32,
}

impl Freeze {
    pub(super) fn new(is_on: bool, rate: f32) -> Self {
        let frames = (FREEZE_WAIT * rate) as u32;
        Self {
            is_on,
            is_held: false,
            wait: frames,
            frames,
        }
    }

    pub(super) fn set(&mut self, is_on: bool) {
        self.is_on = is_on;
        if !is_on {
            self.is_held = false;
        }
    }

    pub(super) fn reset(&mut self) {
        *self = Self {
            is_on: self.is_on,
            is_held: false,
            wait: self.frames,
            frames: self.frames,
        };
    }

    /// Tell if the bands stay.
    pub(super) fn is_held(&self) -> bool {
        self.is_held
    }

    /// Take one frame of the modulator.
    #[inline]
    pub(super) fn hear(&mut self, modulator: f32) {
        if self.wait > 0 {
            self.wait -= u32::from(modulator.abs() > SOUND);
        } else if self.is_on {
            self.is_held = true;
        }
    }
}

/// The time of the mean powers in seconds.
const POWER_SECONDS: f32 = 0.005;

/// The mean power under which no consonant is there (-70 dB).
const QUIET: f32 = 1e-7;

/// The parts of the power over the frequency for no consonant and for a full one.
const PARTS: (f32, f32) = (0.15, 0.45);

/// The times in seconds in which a consonant starts and ends.
const EDGES: (f32, f32) = (0.002, 0.02);

/// Finds consonants without a pitch (s, t, f, sh) and makes their sound.
///
/// Such a sound has much of its power over about 4 kHz. The bands of a synth have little sound
/// there, so without help words are hard to understand.
#[derive(Debug, Clone)]
pub(super) struct Consonants {
    rate: f32,
    hz: f32,
    filter: SvfCoefficients,
    /// The filters of the modulator and of the noise.
    states: [Svf; 2],
    noise: NoiseSource,
    /// The mean power over the frequency and of the whole modulator.
    powers: [f32; 2],
    power_part: f32,
    /// The parts of the way in each frame at the start and at the end of a consonant.
    edges: (f32, f32),
    /// How much the modulator is a consonant now, from 0 to 1.
    pub(super) amount: f32,
}

impl Consonants {
    pub(super) fn new(hz: f32, rate: f32) -> Self {
        let part = |seconds| 1.0 - time_coefficient(seconds, rate);
        Self {
            rate,
            hz,
            filter: SvfCoefficients::fast(hz, SQRT_2, rate),
            states: [Svf::new(); 2],
            noise: NoiseSource::new(0x9E37_79B9),
            powers: [0.0; 2],
            power_part: part(POWER_SECONDS),
            edges: (part(EDGES.0), part(EDGES.1)),
            amount: 0.0,
        }
    }

    /// Forget the sound.
    pub(super) fn rest(&mut self) {
        self.states = [Svf::new(); 2];
        self.powers = [0.0; 2];
        self.amount = 0.0;
    }

    pub(super) fn set_frequency(&mut self, hz: f32) {
        if hz != self.hz {
            self.hz = hz;
            self.filter = SvfCoefficients::fast(hz, SQRT_2, self.rate);
        }
    }

    /// Take one frame of the modulator. Give the part of the modulator over the frequency while a
    /// consonant sounds. A closed gate or a freeze (`is_off`) has no consonant.
    #[inline]
    pub(super) fn voice(&mut self, modulator: f32, is_off: bool) -> f32 {
        let high = self.states[0].process_with(modulator, &self.filter).high;
        for (power, x) in self.powers.iter_mut().zip([high, modulator]) {
            *power = flush_tiny(*power + (x * x - *power) * self.power_part);
        }
        let [over, all] = self.powers;
        let target = if is_off || all < QUIET {
            0.0
        } else {
            let place = ((over / all - PARTS.0) / (PARTS.1 - PARTS.0)).clamp(0.0, 1.0);
            place * place * (3.0 - 2.0 * place)
        };
        let part = if target > self.amount {
            self.edges.0
        } else {
            self.edges.1
        };
        self.amount = flush_tiny(self.amount + (target - self.amount) * part);
        high * self.amount
    }

    /// Give the noise over the frequency while a consonant sounds.
    #[inline]
    pub(super) fn noise(&mut self) -> f32 {
        let noise = self.noise.next();
        self.states[1].process_with(noise, &self.filter).high * self.amount
    }
}
