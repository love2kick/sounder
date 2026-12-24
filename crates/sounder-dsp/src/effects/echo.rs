//! A stereo delay (echo) with tempo sync, a time for each side, ping-pong and
//! a loop with filters, drive, modulation, diffusion, reverse and freeze.
//!
//! Without the new functions the *plain path* runs: the delay of older
//! projects, bit for bit. A new function turns the *full path* ([`full`]) on.
//! Both use the same line, filters and glide, so the change has no click.

use super::{
    FractionalDelay, OnePole, Ramps, flush_tiny, level_db, mix, process_sides, shown_peak,
};
use crate::device::Device;
use crate::param::{ParamInfo, Unit};
use crate::smoothed::SmoothedValue;
use crate::transport::TransportInfo;
use full::Full;

mod blur;
mod full;
mod movement;
mod response;
mod shape;
mod windows;

pub use response::{Repeat, Response};

/// The parameter index of the tempo sync step.
pub const SYNC: usize = 0;
/// The parameter index of the free delay time (used when the sync is off).
pub const TIME: usize = 1;
/// The parameter index of the feedback.
pub const FEEDBACK: usize = 2;
/// The parameter index of the ping-pong switch.
pub const PING_PONG: usize = 3;
/// The parameter index of the low cut in the feedback.
pub const LOW_CUT: usize = 4;
/// The parameter index of the high cut in the feedback.
pub const HIGH_CUT: usize = 5;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 6;

/// The parameter index of the triplet switch: the synced time is 2/3 as long.
pub const TRIPLET: usize = 7;
/// The parameter index of the time of the right side as a factor of the left one.
pub const RIGHT_TIME: usize = 8;
/// The parameter index of the stereo width of the wet sound.
pub const WIDTH: usize = 9;
/// The parameter index of the character: 0 is a tape, 1 is digital.
pub const CHARACTER: usize = 10;
/// The parameter index of the drive in the loop.
pub const DRIVE: usize = 11;
/// The parameter index of the modulation of the times.
pub const MODULATION: usize = 12;
/// The parameter index of the rate of the modulation.
pub const MOD_RATE: usize = 13;
/// The parameter index of the diffusion in the loop.
pub const DIFFUSION: usize = 14;
/// The parameter index of the reverse switch.
pub const REVERSE: usize = 15;
/// The parameter index of the freeze switch.
pub const FREEZE: usize = 16;
/// The parameter index of the ducking.
pub const DUCKING: usize = 17;

/// The names of the sync steps. Step 0 uses the free time.
pub const SYNC_STEPS: &[&str] = &[
    "Off",
    "1/16",
    "1/8",
    "1/8 dotted",
    "1/4",
    "1/4 dotted",
    "1/2",
    "1 bar",
];

/// The length of each sync step in quarter notes. Step 0 (off) is not used.
pub(crate) const SYNC_BEATS: [f64; 8] = [0.0, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 4.0];

/// Give the length of a sync step (from 1) in quarter notes, for the switch Triplet on or off.
pub fn note_beats(step: usize, is_triplet: bool) -> f64 {
    SYNC_BEATS[step] * if is_triplet { 2.0 / 3.0 } else { 1.0 }
}

/// The number of the parameters from before the new functions.
const OLD_COUNT: usize = 7;
/// The number of parameters.
const COUNT: usize = 18;

const OLD: [ParamInfo; OLD_COUNT] = [
    ParamInfo::stepped("Sync", SYNC_STEPS, 3),
    ParamInfo::log("Time", 0.001, 2.0, 0.25, Unit::Seconds),
    ParamInfo::linear("Feedback", 0.0, 0.95, 0.35, Unit::None),
    ParamInfo::stepped("Ping-pong", OFF_ON, 0),
    ParamInfo::log("Low cut", 20.0, 2_000.0, 100.0, Unit::Hertz),
    ParamInfo::log("High cut", 1_000.0, 20_000.0, 8_000.0, Unit::Hertz),
    ParamInfo::linear("Mix", 0.0, 1.0, 0.3, Unit::None),
];

/// The first seven parameters: a delay of a patch has only these.
pub static OLD_PARAMS: [ParamInfo; OLD_COUNT] = OLD;

const OFF_ON: &[&str] = &["Off", "On"];
const TIMES: &str = "Time";
const REPEATS: &str = "Feedback";
const LOOP: &str = "Loop";

const fn part(name: &'static str, default: f32) -> ParamInfo {
    ParamInfo::linear(name, 0.0, 1.0, default, Unit::Percent)
}

/// The parameters of the delay. The first seven are the ones of
/// [`OLD_PARAMS`]; the defaults of the others do not change the sound.
pub static PARAMS: [ParamInfo; COUNT] = [
    OLD[SYNC].in_group(TIMES),
    OLD[TIME].in_group(TIMES),
    OLD[FEEDBACK].in_group(REPEATS),
    OLD[PING_PONG].in_group(REPEATS),
    OLD[LOW_CUT].in_group(REPEATS),
    OLD[HIGH_CUT].in_group(REPEATS),
    OLD[MIX],
    ParamInfo::stepped("Triplet", OFF_ON, 0).in_group(TIMES),
    ParamInfo::log("Right time", 0.5, 2.0, 1.0, Unit::Percent).in_group(TIMES),
    part("Width", 1.0).in_group(REPEATS),
    ParamInfo::stepped("Character", &["Tape", "Digital"], 0).in_group(LOOP),
    part("Drive", 0.0).in_group(LOOP),
    part("Modulation", 0.0).in_group(LOOP),
    // The unit Hertz has no decimals.
    ParamInfo::log("Mod rate", 0.1, 10.0, 0.5, Unit::Suffix("Hz")).in_group(LOOP),
    part("Diffusion", 0.0).in_group(LOOP),
    ParamInfo::stepped("Reverse", OFF_ON, 0).in_group(LOOP),
    ParamInfo::stepped("Freeze", OFF_ON, 0).in_group(LOOP),
    part("Ducking", 0.0),
];

/// The longest delay in seconds.
const MAX_SECONDS: f32 = 4.0;

/// The time of a delay time glide in seconds.
const TIME_GLIDE_SECONDS: f32 = 0.1;

/// The default tempo before the engine tells the tempo.
const DEFAULT_BPM: f64 = 120.0;

/// The delay effect.
#[derive(Debug, Clone)]
pub struct Echo {
    rate: f32,
    ramps: Ramps<COUNT>,
    bpm: f64,
    /// The delay of the left side in frames, with a glide. The plain path uses it for both sides.
    delay: SmoothedValue,
    line: FractionalDelay,
    low_cut: [OnePole; 2],
    high_cut: [OnePole; 2],
    /// The low cut and the high cut in Hz of [`Self::coefficients`].
    cuts: (f32, f32),
    /// The filter coefficients of the low cut and the high cut: each needs an `exp`.
    coefficients: (f32, f32),
    full: Full,
    /// The followed peak of the wet sound, for the window.
    peak: f32,
}

impl Echo {
    /// Make a delay for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let glide = SmoothedValue::ramp_samples_for(TIME_GLIDE_SECONDS, rate);
        let [left, _] = shape::times(|index| ramps.target(index), DEFAULT_BPM, rate);
        let mut echo = Self {
            rate,
            bpm: DEFAULT_BPM,
            delay: SmoothedValue::new(left, glide),
            line: FractionalDelay::new((MAX_SECONDS * rate) as usize + 2),
            low_cut: [OnePole::default(); 2],
            high_cut: [OnePole::default(); 2],
            cuts: (f32::NAN, f32::NAN),
            coefficients: (0.0, 0.0),
            full: Full::new(rate),
            peak: 0.0,
            ramps,
        };
        if !echo.has_plain_values() {
            echo.start_clear();
        }
        echo
    }

    /// Give the time of the left and of the right side in frames for the current values.
    fn target_times(&self) -> [f32; 2] {
        shape::times(|index| self.ramps.target(index), self.bpm, self.rate)
    }

    /// Move the coefficients of the two cuts to their values now.
    #[inline]
    fn follow_cuts(&mut self) {
        let cuts = (self.ramps.get(LOW_CUT), self.ramps.get(HIGH_CUT));
        if cuts != self.cuts {
            self.cuts = cuts;
            self.coefficients = (
                OnePole::coefficient(cuts.0, self.rate),
                OnePole::coefficient(cuts.1, self.rate),
            );
        }
    }

    /// Process one frame without the new functions: the delay of older
    /// projects. Give the output and the wet sound.
    #[inline]
    fn plain(&mut self, left: f32, right: f32) -> ((f32, f32), (f32, f32)) {
        self.ramps.advance();
        let delayed = self.line.read(self.delay.next_value());
        let feedback = self.ramps.get(FEEDBACK);
        self.follow_cuts();
        let (low, high) = self.coefficients;
        let mut filter = |side: usize, sample: f32| {
            self.low_cut[side].high(self.high_cut[side].low(sample, high), low)
        };
        let echo = (
            flush_tiny(filter(0, delayed.0)),
            flush_tiny(filter(1, delayed.1)),
        );
        if self.ramps.get(PING_PONG) >= 0.5 {
            // The input goes to the left side; the echoes cross from side to side.
            let input = 0.5 * (left + right);
            self.line
                .write(input + echo.1 * feedback, echo.0 * feedback);
        } else {
            self.line
                .write(left + echo.0 * feedback, right + echo.1 * feedback);
        }
        (mix((left, right), delayed, self.ramps.get(MIX)), delayed)
    }

    /// Tell if the filters of the loop hold no sound.
    fn filters_are_clear(&self) -> bool {
        (self.low_cut.iter().chain(&self.high_cut)).all(OnePole::is_clear)
    }

    fn clear_filters(&mut self) {
        self.low_cut = [OnePole::default(); 2];
        self.high_cut = [OnePole::default(); 2];
    }
}

impl Device for Echo {
    fn at_rest(&self) -> bool {
        if self.full.runs {
            return self.full.resting;
        }
        let cuts = (self.ramps.get(LOW_CUT), self.ramps.get(HIGH_CUT));
        self.ramps.is_idle()
            && self.delay.is_still()
            && cuts == self.cuts
            && self.line.is_clear()
            && self.filters_are_clear()
    }

    fn has_echo(&self) -> bool {
        // The full path can read the line at each place. An echo that nobody can
        // hear does not keep the engine awake.
        let longest = if self.full.runs {
            self.line.max_delay()
        } else {
            self.delay.current().max(self.delay.target())
        };
        self.line.has_sound(longest)
    }

    fn skip_silence(&mut self, frames: usize) -> bool {
        let rests = self.at_rest();
        if rests {
            self.full.clock.go(frames);
            self.peak = 0.0;
        }
        rests
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if self.needs_full(index, value) {
            self.leave_plain();
        }
        if !self.ramps.set(index, value) {
            return;
        }
        if matches!(index, SYNC | TIME | TRIPLET | RIGHT_TIME) {
            self.glide_to_times();
        }
        self.wake();
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.full.runs {
            let mut frame = [(left, right)];
            self.process_frames(&mut frame);
            return frame[0];
        }
        self.plain(left, right).0
    }

    fn process_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        process_sides(self, left, right);
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        let mut rest = frames;
        while self.full.runs && !rest.is_empty() {
            let done = self.process_full(rest);
            rest = &mut rest[done..];
        }
        if rest.is_empty() {
            return;
        }
        let mut peak = 0.0_f32;
        for frame in &mut *rest {
            let (out, wet) = self.plain(frame.0, frame.1);
            *frame = out;
            peak = peak.max(wet.0.abs()).max(wet.1.abs());
        }
        self.full.clock.go(rest.len());
        self.peak = shown_peak(self.peak, peak, rest.len(), self.rate);
    }

    fn set_tempo(&mut self, bpm: f64) {
        if bpm > 0.0 && bpm != self.bpm {
            self.bpm = bpm;
            self.glide_to_times();
            self.wake();
        }
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.full.clock.set(transport);
        self.align_windows();
    }

    fn set_transport_lead(&mut self, frames: i64) {
        self.full.clock.set_lead(frames);
    }

    /// The change of the wet sound by the ducking.
    fn gain_reduction(&self) -> f32 {
        self.full.ducker.reduction
    }

    /// The peak of the wet sound in dB, which falls slowly.
    fn display_value(&self) -> f32 {
        level_db(self.peak)
    }

    fn reset(&mut self) {
        self.line.clear();
        self.clear_filters();
        self.peak = 0.0;
        self.full.clear();
    }
}

#[cfg(test)]
mod tests;
