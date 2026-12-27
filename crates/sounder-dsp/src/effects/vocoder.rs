//! A vocoder: the spectrum envelope of the input (the modulator) shapes a carrier.
//!
//! A bank of band-pass filters splits the modulator (the mono sum of the
//! input) and the carrier. Each band has two filters in a row (fourth
//! order), so a band takes little from the frequencies of the other bands. An envelope follower
//! measures the level of each modulator band, and that level sets the gain of the same carrier band.
//! The carrier is the side-chain input (for example a synth track), noise,
//! or "Pitch": a saw wave at the pitch of the modulator, so a voice keeps its
//! melody. Without a side-chain source, the "Side-chain" carrier is silent.
//!
//! The pitch follower low-passes the modulator and measures the time between
//! two rising zero crossings. A period from 60 Hz to 1 kHz moves the saw
//! there with a short glide. Other periods (noise, silence) keep the last pitch.
//!
//! The formant shift moves the bands of the carrier against the bands of the modulator. Each band
//! has a gain and a pan. A consonant without a pitch can bring noise into the carrier, or the high
//! part of the voice to the output.
//!
//! A new carrier, number of bands or consonant type comes in a short dip of the wet sound. A device
//! of an older project whose steps something moves keeps its jumps ([`Vocoder::keep_jumps`]).
//!
//! The parts: [`params`] has the parameters and the rules of the bands, [`bank`] the filters and
//! the envelopes, [`tuning`] their coefficients, [`sources`] the own carriers and [`voice`] the gate,
//! the freeze and the consonants.

use sounder_core::level::db_to_gain;

use super::{Ramps, level_db, mix, time_coefficient};
use crate::device::Device;
use crate::pan::constant_power_pan;
use crate::smoothed::Switch;
use crate::trace::{BankLevels, SmallLevel, SoundParts, TracePoint};

mod bank;
mod params;
mod sources;
mod tuning;
mod voice;

pub use params::{
    ATTACK, BANDS, CARRIER, CONSONANT_FREQ, CONSONANT_TYPE, CONSONANTS, FIRST_GAIN, FORMANT,
    FREEZE, GAIN, GAIN_POINTS, GATE, GATE_OFF_DB, HIGH, LOW, MAX_BANDS, MAX_GAIN_DB, MIX, PARAMS,
    RELEASE, SILENT_DB, SPREAD, WIDTH, band_count, band_gains_db, band_hz, band_of_point,
    points_of_band,
};

use bank::{Bank, Follow, PerBand};
use params::HEAD;
use sources::{NoiseSource, PitchCarrier};
use tuning::{Places, Tuning};
use voice::{Consonants, Freeze, Gate};

/// The time in seconds in which the gains of the bands go to new values.
const GAIN_SECONDS: f32 = 0.02;

/// The steps that change the parts of the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Steps {
    carrier: usize,
    bands: usize,
    /// Tells if the consonants are the high part of the voice, not noise.
    has_voice: bool,
}

/// The highest levels since the last point for the window.
#[derive(Debug, Clone, Copy, Default)]
struct Seen {
    modulator: f32,
    carrier: f32,
    consonant: f32,
}

/// The vocoder.
#[derive(Debug, Clone)]
pub struct Vocoder {
    rate: f32,
    ramps: Ramps<FIRST_GAIN>,
    /// The points of the curve of the band gains in dB.
    points: [f32; GAIN_POINTS],
    steps: Steps,
    /// The wet sound: it is off while the steps change.
    wet: Switch,
    keeps_jumps: bool,
    bank: Bank,
    tuning: Tuning,
    follow: Follow,
    /// Tells if the gains of the bands must be calculated again.
    has_new_gains: bool,
    gain: f32,
    side: Option<(f32, f32)>,
    noise: NoiseSource,
    pitch: PitchCarrier,
    gate: Gate,
    freeze: Freeze,
    consonants: Consonants,
    is_traced: bool,
    seen: Seen,
}

impl Vocoder {
    /// Make a vocoder for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&HEAD, params, rate);
        let points = std::array::from_fn(|n| {
            let info = &PARAMS[FIRST_GAIN + n];
            info.clamp(params.get(FIRST_GAIN + n).copied().unwrap_or(info.default))
        });
        let steps = wanted_steps(&ramps);
        let mut device = Self {
            rate,
            points,
            steps,
            wet: Switch::new(true, rate),
            keeps_jumps: false,
            bank: Bank::new(),
            tuning: Tuning::new(places(&ramps, steps.bands), rate),
            follow: Follow {
                attack: 0.0,
                release: 0.0,
                is_held: false,
                is_shut: false,
            },
            has_new_gains: false,
            gain: db_to_gain(ramps.get(GAIN)),
            side: None,
            noise: NoiseSource::new(0x6A09_E667),
            pitch: PitchCarrier::new(rate),
            gate: Gate::new(ramps.get(GATE), rate),
            freeze: Freeze::new(ramps.get(FREEZE) >= 0.5, rate),
            consonants: Consonants::new(ramps.get(CONSONANT_FREQ), rate),
            is_traced: false,
            seen: Seen::default(),
            ramps,
        };
        device.update_gains(0);
        device.update_times();
        device
    }

    /// Let the carrier and the number of bands jump, and calculate the filters in each frame
    /// while a frequency moves. An older project has the same samples then.
    #[must_use]
    pub fn keep_jumps(mut self, keeps: bool) -> Self {
        self.keeps_jumps = keeps;
        self
    }

    fn update_times(&mut self) {
        self.follow.attack = time_coefficient(self.ramps.target(ATTACK), self.rate);
        self.follow.release = time_coefficient(self.ramps.target(RELEASE), self.rate);
    }

    /// Calculate the gain of each band on each side. They are there after `frames` frames.
    fn update_gains(&mut self, frames: u32) {
        self.has_new_gains = false;
        let spread = self.ramps.target(SPREAD);
        let db = band_gains_db(&self.points, self.steps.bands);
        let mut gains: [PerBand; 2] = Default::default();
        for (band, db) in db.into_iter().enumerate() {
            let (left, right) = constant_power_pan(if band % 2 == 0 { -spread } else { spread });
            // A mean of the lowest values can have a small error.
            let gain = if db <= SILENT_DB + 0.01 {
                0.0
            } else {
                db_to_gain(db)
            };
            gains[0].as_flattened_mut()[band] = gain * left;
            gains[1].as_flattened_mut()[band] = gain * right;
        }
        self.bank.set_gains(gains, frames);
    }

    /// Do the work of a frame in which a value can move: the filters, the gains and the steps.
    #[inline(never)]
    fn control(&mut self, has_moved: bool) {
        if self.has_new_gains {
            self.update_gains((GAIN_SECONDS * self.rate) as u32);
        }
        if self.keeps_jumps {
            // The old device placed its bands only while a value moved.
            let places = places(&self.ramps, self.steps.bands);
            if has_moved && !self.tuning.is_at(&places) {
                self.tuning.set(places);
            }
            return;
        }
        let wanted = wanted_steps(&self.ramps);
        self.wet.set(wanted == self.steps);
        if self.wet.is_off() {
            self.change_steps(wanted);
            self.wet.set(true);
        }
        let places = places(&self.ramps, self.steps.bands);
        if !self.tuning.is_at(&places) {
            self.tuning.follow(places);
        }
    }

    /// Change the steps while the wet sound is silent.
    fn change_steps(&mut self, wanted: Steps) {
        let old = std::mem::replace(&mut self.steps, wanted);
        if wanted.bands != old.bands {
            self.bank.change_count(old.bands, wanted.bands);
            self.tuning.set(places(&self.ramps, wanted.bands));
            self.update_gains(0);
        }
        self.bank.join_sides();
    }

    /// Tell if [`Vocoder::control`] has work in this frame.
    #[inline]
    fn needs_control(&self) -> bool {
        self.has_new_gains || !self.wet.is_full() || self.tuning.is_waiting()
    }

    /// Give the carrier of this frame.
    #[inline]
    fn carrier(&mut self, modulator: f32) -> (f32, f32) {
        let side = self.side.take();
        match self.steps.carrier {
            0 => side.unwrap_or((0.0, 0.0)),
            1 => {
                let noise = self.noise.next();
                (noise, noise)
            }
            _ => {
                let saw = self.pitch.next(modulator);
                (saw, saw)
            }
        }
    }

    /// Give the level of the consonants, or `None` while they are off.
    #[inline]
    fn consonant_level(&self) -> Option<f32> {
        let level = self.ramps.get(CONSONANTS);
        (level != 0.0 || self.ramps.target(CONSONANTS) != 0.0).then_some(level)
    }
}

/// Give the steps that the values ask for.
fn wanted_steps(ramps: &Ramps<FIRST_GAIN>) -> Steps {
    Steps {
        carrier: ramps.get(CARRIER).round() as usize,
        bands: band_count(ramps.get(BANDS)),
        has_voice: ramps.get(CONSONANT_TYPE) >= 0.5,
    }
}

/// Give the places of `count` bands.
fn places(ramps: &Ramps<FIRST_GAIN>, count: usize) -> Places {
    Places {
        count,
        low: ramps.get(LOW),
        high: ramps.get(HIGH),
        width: ramps.get(WIDTH),
        formant: ramps.get(FORMANT),
    }
}

impl Device for Vocoder {
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(point) = index.checked_sub(FIRST_GAIN) {
            if let Some(info) = PARAMS.get(index) {
                let value = info.clamp(value);
                self.has_new_gains |= self.points[point] != value;
                self.points[point] = value;
            }
            return;
        }
        let spread = self.ramps.target(SPREAD);
        self.ramps.set(index, value);
        match index {
            ATTACK | RELEASE => self.update_times(),
            GATE => self.gate.set(self.ramps.target(GATE)),
            SPREAD => self.has_new_gains |= self.ramps.target(SPREAD) != spread,
            FREEZE => self.freeze.set(self.ramps.get(FREEZE) >= 0.5),
            CARRIER | BANDS | CONSONANT_TYPE => {
                let wanted = wanted_steps(&self.ramps);
                if self.keeps_jumps {
                    self.has_new_gains |= wanted.bands != self.steps.bands;
                    self.steps = wanted;
                } else {
                    self.wet.set(wanted == self.steps);
                }
            }
            _ => {}
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let has_moved = self.ramps.advance_each(|index, value| match index {
            GAIN => self.gain = db_to_gain(value),
            CONSONANT_FREQ => self.consonants.set_frequency(value),
            _ => {}
        });
        if has_moved || self.needs_control() {
            self.control(has_moved);
        }
        let modulator = 0.5 * (left + right);
        let mut carrier = self.carrier(modulator);
        self.freeze.hear(modulator);
        self.follow.is_held = self.freeze.is_held();
        self.follow.is_shut = self.gate.is_shut(modulator);
        let mut voice = 0.0;
        if let Some(level) = self.consonant_level() {
            let is_off = self.follow.is_held || self.follow.is_shut;
            let high = self.consonants.voice(modulator, is_off);
            if self.steps.has_voice {
                voice = high * level;
            } else {
                let noise = self.consonants.noise() * level;
                carrier = (carrier.0 + noise, carrier.1 + noise);
            }
        } else if self.consonants.amount != 0.0 {
            self.consonants.rest();
        }
        let (count, tuning, follow) = (self.steps.bands, &self.tuning, &self.follow);
        let mut wet = if self.is_traced {
            self.seen.modulator = self.seen.modulator.max(modulator.abs());
            let level = carrier.0.abs().max(carrier.1.abs());
            self.seen.carrier = self.seen.carrier.max(level);
            self.seen.consonant = self.seen.consonant.max(self.consonants.amount);
            (self.bank).process::<true>(modulator, carrier, count, tuning, follow)
        } else {
            (self.bank).process::<false>(modulator, carrier, count, tuning, follow)
        };
        wet = (wet.0 * self.gain + voice, wet.1 * self.gain + voice);
        if !self.wet.is_full() {
            let level = self.wet.next_level();
            wet = (wet.0 * level, wet.1 * level);
        }
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn set_sidechain(&mut self, left: f32, right: f32) {
        self.side = Some((left, right));
    }

    /// Held bands sound as soon as the carrier plays, without a sound at the input.
    fn has_echo(&self) -> bool {
        self.freeze.is_held() && self.steps.carrier == 0
    }

    fn set_traced(&mut self, on: bool) {
        self.is_traced = on;
        self.seen = Seen::default();
        self.bank.take_peaks();
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        if !self.is_traced {
            return None;
        }
        let small = |levels: &PerBand| {
            let levels = levels.as_flattened();
            std::array::from_fn(|n| SmallLevel::of_peak(levels.get(n).copied().unwrap_or(0.0)))
        };
        let seen = std::mem::take(&mut self.seen);
        Some(TracePoint {
            seconds,
            level: level_db(seen.modulator),
            output: level_db(seen.carrier),
            parts: SoundParts::Bank(BankLevels {
                modulator: small(self.bank.envelopes()),
                output: small(&self.bank.take_peaks()),
                consonant: seen.consonant,
            }),
            ..TracePoint::SILENCE
        })
    }

    fn reset(&mut self) {
        self.bank.reset();
        self.pitch = PitchCarrier::new(self.rate);
        self.consonants.rest();
        self.freeze.reset();
    }
}

#[cfg(test)]
mod tests;
