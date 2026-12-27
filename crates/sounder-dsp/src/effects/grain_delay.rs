//! A grain delay: a delay line that overlapping grains read with a pitch shift.
//!
//! "Frequency" sets the length of a grain and how often each voice starts one. A grain
//! reads the delay line from a start point at the delay time plus a random "Spray", and
//! moves through it at the pitch ratio. The voices are evenly apart, each with a Hann
//! window, so two of them add up to a constant level. The feedback sends the grains back
//! into the delay line.
//!
//! A grain takes the time, the spray, its random pitch, its direction and its pan at its
//! birth, where its window is silent: a change of them has no click. [`Response`] has the
//! repeats for the pictures.

use std::f32::consts::{LN_2, PI};

use super::{FractionalDelay, Ramps, flush_tiny, level_db, mix, sync_seconds};
use crate::device::Device;
use crate::effects::echo::SYNC_STEPS;
use crate::pan::constant_power_pan;
use crate::param::{ParamInfo, Unit};
use crate::trace::{Grain, SoundParts, TRACE_GRAINS, TracePoint};

mod response;

pub use response::{Repeat, Response};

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
/// The parameter index of the number of grains at the same time.
pub const GRAINS: usize = 7;
/// The parameter index of the random part of the pitch of a grain.
pub const RANDOM_PITCH: usize = 8;
/// The parameter index of the part of the grains that play backward.
pub const REVERSE: usize = 9;
/// The parameter index of the random pan of a grain.
pub const SPREAD: usize = 10;

const COUNT: usize = 11;

/// The parameters of the grain delay. The first seven are older than project version 46.
pub static PARAMS: [ParamInfo; COUNT] = [
    ParamInfo::stepped("Sync", SYNC_STEPS, 0),
    ParamInfo::log("Time", 0.001, 1.0, 0.1, Unit::Seconds),
    ParamInfo::linear("Spray", 0.0, 0.2, 0.01, Unit::Seconds),
    ParamInfo::log("Frequency", 2.0, 100.0, 20.0, Unit::Hertz),
    ParamInfo::linear("Pitch", -24.0, 24.0, 0.0, Unit::Semitones),
    ParamInfo::linear("Feedback", 0.0, 0.95, 0.3, Unit::Percent),
    ParamInfo::linear("Mix", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::stepped("Grains", &["2", "4", "8"], 0),
    ParamInfo::linear("Random pitch", 0.0, 12.0, 0.0, Unit::Semitones),
    ParamInfo::linear("Reverse", 0.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::linear("Spread", 0.0, 1.0, 0.0, Unit::Percent),
];

/// The longest delay in seconds: a synced delay of one bar at 60 BPM.
const MAX_DELAY_SECONDS: f32 = 4.0;
/// The largest pitch ratio (24 semitones up).
const MAX_RATIO: f32 = 4.0;
/// The longest grain in seconds.
const MAX_GRAIN_SECONDS: f32 = 0.5;

/// The number of voices of each step of "Grains".
const VOICES: [usize; 3] = [2, 4, TRACE_GRAINS];

/// The place of each voice in the cycle. The first 2, 4 and 8 voices are evenly apart, so a
/// new number of voices does not move the ones that play.
const PLACES: [f32; TRACE_GRAINS] = [0.0, 0.5, 0.25, 0.75, 0.125, 0.625, 0.375, 0.875];

/// Give the time of the grains in seconds, without the spray.
fn delay_seconds(sync: f32, time: f32, bpm: f64) -> f32 {
    sync_seconds(sync, bpm)
        .unwrap_or(time)
        .min(MAX_DELAY_SECONDS)
}

/// Give the number of voices for a step of "Grains".
fn voices(step: f32) -> usize {
    VOICES[(step as usize).min(VOICES.len() - 1)]
}

/// Give the gain of the output for the sum of the windows: more grains with their own
/// places add up like noise, so half of their lost loudness (in dB) comes back.
fn loudness(sum: f32) -> f32 {
    sum.sqrt().sqrt()
}

/// A grain that plays.
#[derive(Debug, Clone, Copy)]
struct Voice {
    /// The delay at the birth in frames.
    start: f32,
    /// The age in frames.
    position: f32,
    /// The speed as a factor of the pitch ratio: under 0 is backward.
    factor: f32,
    pan: f32,
    /// The gains of the pan.
    gains: (f32, f32),
}

/// A row of random values (xorshift).
#[derive(Debug, Clone, Copy)]
struct Random(u32);

impl Random {
    /// Give the next value from 0 to 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }

    /// Give the next value from -1 to 1.
    fn next_signed(&mut self) -> f32 {
        2.0 * self.next() - 1.0
    }
}

/// The grain delay.
#[derive(Debug, Clone)]
pub struct GrainDelay {
    rate: f32,
    ramps: Ramps<COUNT>,
    bpm: f64,
    line: FractionalDelay,
    /// The voices. The ones from [`Self::used`] on are silent.
    voices: [Option<Voice>; TRACE_GRAINS],
    used: usize,
    /// The place in the cycle of voice 0.
    phase: f32,
    /// The pitch ratio of now.
    ratio: f32,
    /// The part of a grain that one frame takes.
    step: f32,
    feedback: (f32, f32),
    /// The random values of the spray.
    spray: Random,
    /// The random values of the pitch, the direction and the pan. Their own row keeps the
    /// spray the same.
    color: Random,
    /// The peak of the wet sound since the last trace, while a panel shows the grains.
    shown: Option<f32>,
}

impl GrainDelay {
    /// Make a grain delay for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        // A backward grain goes away from the write point at the ratio plus 1.
        let longest = MAX_DELAY_SECONDS + PARAMS[SPRAY].max + MAX_GRAIN_SECONDS * (MAX_RATIO + 1.0);
        let mut device = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            bpm: 120.0,
            line: FractionalDelay::new((longest * rate) as usize + 4),
            voices: [None; TRACE_GRAINS],
            used: 0,
            phase: 0.0,
            ratio: 1.0,
            step: 0.0,
            feedback: (0.0, 0.0),
            spray: Random(0x1F2E_3D4C),
            color: Random(0x5A17_C3E9),
            shown: None,
        };
        device.follow();
        // The line is empty: the first grains need no places of their own.
        let first = device.new_voice();
        device.used = voices(device.ramps.get(GRAINS));
        device.voices[..device.used].fill(Some(first));
        device
    }

    /// Take the pitch and the length of the grains from the values of now.
    fn follow(&mut self) {
        self.ratio = (self.ramps.get(PITCH) / 12.0 * LN_2).exp();
        let length = self.rate / self.ramps.get(FREQUENCY);
        self.step = 1.0 / length;
    }

    /// Give the start delay of a new grain in frames: the delay time and the spray.
    fn start_frames(&mut self) -> f32 {
        let (sync, time) = (self.ramps.get(SYNC), self.ramps.get(TIME));
        let spray = self.ramps.get(SPRAY) * self.spray.next();
        (delay_seconds(sync, time, self.bpm) + spray) * self.rate
    }

    fn new_voice(&mut self) -> Voice {
        let start = self.start_frames();
        let far = self.ramps.get(RANDOM_PITCH) * self.color.next_signed();
        let factor = (far / 12.0 * LN_2).exp();
        let is_reversed = self.color.next() < self.ramps.get(REVERSE);
        let pan = self.ramps.get(SPREAD) * self.color.next_signed();
        Voice {
            start,
            position: 0.0,
            factor: if is_reversed { -factor } else { factor },
            pan,
            gains: constant_power_pan(pan),
        }
    }

    /// Start the next grain of a voice, or end the voice if there are fewer ones now.
    #[inline(never)]
    fn restart(&mut self, voice: usize) {
        let wanted = voices(self.ramps.get(GRAINS));
        self.voices[voice] = (voice < wanted).then(|| self.new_voice());
        // The wanted voices that did not start yet stay in the loop.
        while self.used > wanted && self.voices[self.used - 1].is_none() {
            self.used -= 1;
        }
    }

    /// Give the sum of the grains for the feedback, the same with their pans, and the sum
    /// of their windows.
    #[inline]
    fn read(&self) -> ((f32, f32), (f32, f32), f32) {
        let (mut plain, mut panned, mut sum) = ((0.0, 0.0), (0.0, 0.0), 0.0);
        for (voice, place) in self.voices[..self.used].iter().zip(PLACES) {
            let Some(voice) = voice else { continue };
            let phase = (self.phase + place).fract();
            // The read point moves at the speed of the grain, the write point at 1.
            let speed = self.ratio * voice.factor;
            let delay = voice.start - (speed - 1.0) * voice.position;
            let (l, r) = self.line.read(delay.max(1.0));
            let window = (PI * phase).sin().powi(2);
            let (l, r) = (l * window, r * window);
            plain.0 += l;
            plain.1 += r;
            panned.0 += l * voice.gains.0;
            panned.1 += r * voice.gains.1;
            sum += window;
        }
        (plain, panned, sum)
    }

    /// Move the grains one frame.
    #[inline]
    fn go_on(&mut self) {
        for (index, place) in PLACES.into_iter().enumerate().take(self.used) {
            if (self.phase + place).fract() + self.step >= 1.0 {
                self.restart(index);
            } else if let Some(voice) = &mut self.voices[index] {
                voice.position += 1.0;
            }
        }
        self.phase = (self.phase + self.step).fract();
    }

    /// Give the grains that play now.
    fn grains(&self) -> [Option<Grain>; TRACE_GRAINS] {
        std::array::from_fn(|index| {
            self.voices[index].map(|voice| Grain {
                delay: voice.start / self.rate,
                length: 1.0 / self.ramps.get(FREQUENCY),
                age: (self.phase + PLACES[index]).fract(),
                speed: self.ratio * voice.factor,
                pan: voice.pan,
            })
        })
    }
}

impl Device for GrainDelay {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
        if index == GRAINS {
            // A new voice waits for its place in the cycle.
            self.used = self.used.max(voices(self.ramps.get(GRAINS)));
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.follow();
        }
        let (mut plain, mut wet, sum) = self.read();
        // The windows of two grains add up to 1.
        if self.used > 2 {
            let part = 1.0 / sum;
            plain = (plain.0 * part, plain.1 * part);
            let gain = part * loudness(sum);
            wet = (wet.0 * gain, wet.1 * gain);
        }
        let feedback = self.ramps.get(FEEDBACK);
        self.line.write(
            left + feedback * self.feedback.0,
            right + feedback * self.feedback.1,
        );
        self.feedback = (flush_tiny(plain.0), flush_tiny(plain.1));
        self.go_on();
        if let Some(peak) = &mut self.shown {
            *peak = peak.max(wet.0.abs()).max(wet.1.abs());
        }
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn set_tempo(&mut self, bpm: f64) {
        if bpm > 0.0 {
            self.bpm = bpm;
        }
    }

    fn set_traced(&mut self, on: bool) {
        self.shown = on.then_some(0.0);
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        let peak = std::mem::take(self.shown.as_mut()?);
        Some(TracePoint {
            seconds,
            level: level_db(peak),
            parts: SoundParts::Grains(self.grains()),
            ..TracePoint::SILENCE
        })
    }

    fn reset(&mut self) {
        self.line.clear();
        self.feedback = (0.0, 0.0);
    }
}

#[cfg(test)]
mod tests;
