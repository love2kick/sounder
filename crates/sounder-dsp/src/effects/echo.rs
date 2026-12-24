//! A stereo delay effect (echo) with tempo sync, ping-pong and a filtered feedback.

use super::{FractionalDelay, OnePole, Ramps, flush_tiny, mix};
use crate::device::Device;
use crate::param::{ParamInfo, Unit};
use crate::smoothed::SmoothedValue;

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

/// The parameters of the delay effect.
pub static PARAMS: [ParamInfo; 7] = [
    ParamInfo::stepped("Sync", SYNC_STEPS, 3),
    ParamInfo::log("Time", 0.001, 2.0, 0.25, Unit::Seconds),
    ParamInfo::linear("Feedback", 0.0, 0.95, 0.35, Unit::None),
    ParamInfo::stepped("Ping-pong", &["Off", "On"], 0),
    ParamInfo::log("Low cut", 20.0, 2_000.0, 100.0, Unit::Hertz),
    ParamInfo::log("High cut", 1_000.0, 20_000.0, 8_000.0, Unit::Hertz),
    ParamInfo::linear("Mix", 0.0, 1.0, 0.3, Unit::None),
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
    ramps: Ramps<7>,
    bpm: f64,
    /// The delay in frames, with a glide.
    delay: SmoothedValue,
    line: FractionalDelay,
    low_cut: [OnePole; 2],
    high_cut: [OnePole; 2],
    /// The low cut and the high cut in Hz of [`Self::coefficients`].
    cuts: (f32, f32),
    /// The filter coefficients of the low cut and the high cut: each needs an `exp`.
    coefficients: (f32, f32),
}

impl Echo {
    /// Make a delay for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let glide = SmoothedValue::ramp_samples_for(TIME_GLIDE_SECONDS, rate);
        let mut echo = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            bpm: DEFAULT_BPM,
            delay: SmoothedValue::new(0.0, glide),
            line: FractionalDelay::new((MAX_SECONDS * rate) as usize + 2),
            low_cut: [OnePole::default(); 2],
            high_cut: [OnePole::default(); 2],
            cuts: (f32::NAN, f32::NAN),
            coefficients: (0.0, 0.0),
        };
        echo.delay = SmoothedValue::new(echo.target_frames(), glide);
        echo
    }

    /// Give the delay in frames for the current sync step, time and tempo.
    fn target_frames(&self) -> f32 {
        let step = self.ramps.target(SYNC) as usize;
        let seconds = if step == 0 {
            self.ramps.target(TIME)
        } else {
            (SYNC_BEATS[step.min(SYNC_BEATS.len() - 1)] * 60.0 / self.bpm) as f32
        };
        (seconds * self.rate).clamp(1.0, self.line.max_delay())
    }
}

impl Device for Echo {
    fn skip_silence(&mut self, _frames: usize) -> bool {
        let cuts = (self.ramps.get(LOW_CUT), self.ramps.get(HIGH_CUT));
        self.ramps.is_idle()
            && self.delay.is_still()
            && cuts == self.cuts
            && self.line.is_clear()
            && self
                .low_cut
                .iter()
                .chain(&self.high_cut)
                .all(OnePole::is_clear)
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if self.ramps.set(index, value) && matches!(index, SYNC | TIME) {
            self.delay.set_target(self.target_frames());
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let delayed = self.line.read(self.delay.next_value());
        let feedback = self.ramps.get(FEEDBACK);
        let cuts = (self.ramps.get(LOW_CUT), self.ramps.get(HIGH_CUT));
        if cuts != self.cuts {
            self.cuts = cuts;
            self.coefficients = (
                OnePole::coefficient(cuts.0, self.rate),
                OnePole::coefficient(cuts.1, self.rate),
            );
        }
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
        mix((left, right), delayed, self.ramps.get(MIX))
    }

    fn set_tempo(&mut self, bpm: f64) {
        if bpm > 0.0 && bpm != self.bpm {
            self.bpm = bpm;
            self.delay.set_target(self.target_frames());
        }
    }

    fn reset(&mut self) {
        self.line.clear();
        self.low_cut = [OnePole::default(); 2];
        self.high_cut = [OnePole::default(); 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn echo(changes: &[(usize, f32)]) -> Echo {
        let mut values = defaults(&PARAMS);
        for (index, value) in changes {
            values[*index] = *value;
        }
        Echo::new(RATE, &values)
    }

    /// Give the frames where the left output is more than 0.05 after one impulse.
    fn echo_frames(echo: &mut Echo, frames: usize) -> Vec<usize> {
        (0..frames)
            .filter(|&n| {
                let input = if n == 0 { 1.0 } else { 0.0 };
                let (left, right) = echo.process(input, input);
                n > 0 && left.abs().max(right.abs()) > 0.05
            })
            .collect()
    }

    #[test]
    fn free_time_gives_echo_at_time() {
        let mut e = echo(&[
            (SYNC, 0.0),
            (TIME, 0.1),
            (MIX, 1.0),
            (LOW_CUT, 20.0),
            (HIGH_CUT, 20_000.0),
        ]);
        let frames = echo_frames(&mut e, 6_000);
        assert!(frames.iter().any(|&n| n.abs_diff(4_800) <= 2), "{frames:?}");
    }

    #[test]
    fn the_kept_filter_coefficients_follow_the_cuts() {
        let mut kept = echo(&[(SYNC, 0.0), (TIME, 0.01), (MIX, 1.0)]);
        let mut fresh = kept.clone();
        for n in 0..6_000 {
            if n == 2_000 {
                for e in [&mut kept, &mut fresh] {
                    e.set_param(LOW_CUT, 900.0);
                    e.set_param(HIGH_CUT, 2_000.0);
                }
            }
            // The reference makes the coefficients for each frame.
            fresh.cuts = (f32::NAN, f32::NAN);
            let x = if n % 480 == 0 { 1.0 } else { 0.0 };
            assert_eq!(kept.process(x, x), fresh.process(x, x), "{n}");
        }
    }

    #[test]
    fn sync_follows_tempo() {
        let mut e = echo(&[
            (SYNC, 4.0),
            (MIX, 1.0),
            (LOW_CUT, 20.0),
            (HIGH_CUT, 20_000.0),
        ]);
        e.set_tempo(120.0);
        // A quarter note at 120 BPM is 0.5 s: 24000 frames.
        assert!((e.target_frames() - 24_000.0).abs() < 1.0);
        e.set_tempo(60.0);
        assert!((e.target_frames() - 48_000.0).abs() < 1.0);
    }

    #[test]
    fn feedback_repeats_and_dies_out() {
        let mut e = echo(&[
            (SYNC, 0.0),
            (TIME, 0.01),
            (FEEDBACK, 0.5),
            (MIX, 1.0),
            (LOW_CUT, 20.0),
            (HIGH_CUT, 20_000.0),
        ]);
        let frames = echo_frames(&mut e, 48_000);
        assert!(frames.len() >= 3);
        assert!(frames.last().copied().unwrap_or(0) < 48_000 / 2);
    }

    #[test]
    fn dry_signal_passes_at_zero_mix() {
        let mut e = echo(&[(MIX, 0.0)]);
        assert_eq!(e.process(0.5, -0.5), (0.5, -0.5));
    }
}
