//! A filter delay: three delay lines, each with a band-pass filter in its loop.
//!
//! Line 1 takes the left input, line 2 the mono sum and line 3 the right
//! input. Each line has its own time (free or synced to the tempo), filter
//! frequency, feedback, pan and volume. The filter is in the feedback loop,
//! so each echo is a bit narrower than the one before. "Dry" sets the level
//! of the input in the output.

use sounder_core::level::db_to_gain;

use super::{FractionalDelay, Ramps, flush_tiny, sync_seconds};
use crate::device::Device;
use crate::effects::echo::SYNC_STEPS;
use crate::filter::{Svf, SvfCoefficients};
use crate::pan::constant_power_pan;
use crate::param::{ParamInfo, Unit};
use crate::smoothed::SmoothedValue;

/// The number of parameters of each line.
pub const LINE_PARAMS: usize = 6;
/// The offset of the sync step in the parameters of a line.
pub const SYNC: usize = 0;
/// The offset of the free time in the parameters of a line.
pub const TIME: usize = 1;
/// The offset of the filter frequency in the parameters of a line.
pub const FREQUENCY: usize = 2;
/// The offset of the feedback in the parameters of a line.
pub const FEEDBACK: usize = 3;
/// The offset of the pan in the parameters of a line.
pub const PAN: usize = 4;
/// The offset of the volume in the parameters of a line.
pub const VOLUME: usize = 5;
/// The parameter index of the dry level.
pub const DRY: usize = 3 * LINE_PARAMS;

/// The longest delay in seconds.
const MAX_SECONDS: f32 = 4.0;
/// The glide of a time change in seconds.
const TIME_GLIDE_SECONDS: f32 = 0.1;
/// The damping of the band-pass filters (Q about 1.4).
const BAND_DAMPING: f32 = 0.7;

/// Make the parameters of one line.
const fn line(
    names: [&'static str; 6],
    sync: u8,
    frequency: f32,
    pan: f32,
    volume: f32,
) -> [ParamInfo; LINE_PARAMS] {
    [
        ParamInfo::stepped(names[0], SYNC_STEPS, sync),
        ParamInfo::log(names[1], 0.01, MAX_SECONDS, 0.3, Unit::Seconds),
        ParamInfo::log(names[2], 50.0, 18_000.0, frequency, Unit::Hertz),
        ParamInfo::linear(names[3], 0.0, 0.95, 0.4, Unit::Percent),
        ParamInfo::linear(names[4], -1.0, 1.0, pan, Unit::Percent),
        ParamInfo::linear(names[5], -60.0, 0.0, volume, Unit::Decibels),
    ]
}

const LINE_1: [ParamInfo; LINE_PARAMS] = line(
    [
        "Line 1 sync",
        "Line 1 time",
        "Line 1 freq",
        "Line 1 feedback",
        "Line 1 pan",
        "Line 1 volume",
    ],
    2,
    500.0,
    -1.0,
    -6.0,
);
const LINE_2: [ParamInfo; LINE_PARAMS] = line(
    [
        "Line 2 sync",
        "Line 2 time",
        "Line 2 freq",
        "Line 2 feedback",
        "Line 2 pan",
        "Line 2 volume",
    ],
    4,
    1_500.0,
    0.0,
    -60.0,
);
const LINE_3: [ParamInfo; LINE_PARAMS] = line(
    [
        "Line 3 sync",
        "Line 3 time",
        "Line 3 freq",
        "Line 3 feedback",
        "Line 3 pan",
        "Line 3 volume",
    ],
    3,
    4_000.0,
    1.0,
    -6.0,
);

/// The parameters of the filter delay: three lines of [`LINE_PARAMS`], then the dry level.
pub static PARAMS: [ParamInfo; 19] = [
    LINE_1[0],
    LINE_1[1],
    LINE_1[2],
    LINE_1[3],
    LINE_1[4],
    LINE_1[5],
    LINE_2[0],
    LINE_2[1],
    LINE_2[2],
    LINE_2[3],
    LINE_2[4],
    LINE_2[5],
    LINE_3[0],
    LINE_3[1],
    LINE_3[2],
    LINE_3[3],
    LINE_3[4],
    LINE_3[5],
    ParamInfo::linear("Dry", 0.0, 1.0, 1.0, Unit::Percent),
];

/// Give the gain of a line volume in dB. The lowest volume turns the line off.
fn volume_gain(db: f32) -> f32 {
    if db <= PARAMS[VOLUME].min {
        0.0
    } else {
        db_to_gain(db)
    }
}

/// One delay line with its filter.
#[derive(Debug, Clone)]
struct Line {
    buffer: FractionalDelay,
    filter: Svf,
    coefficients: SvfCoefficients,
    delay: SmoothedValue,
}

/// The filter delay.
#[derive(Debug, Clone)]
pub struct FilterDelay {
    rate: f32,
    ramps: Ramps<19>,
    bpm: f64,
    lines: [Line; 3],
}

impl FilterDelay {
    /// Make a filter delay for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let glide = SmoothedValue::ramp_samples_for(TIME_GLIDE_SECONDS, rate);
        let line = Line {
            buffer: FractionalDelay::new((MAX_SECONDS * rate) as usize + 4),
            filter: Svf::new(),
            coefficients: SvfCoefficients::new(1_000.0, BAND_DAMPING, rate),
            delay: SmoothedValue::new(1.0, glide),
        };
        let mut device = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            bpm: 120.0,
            lines: [line.clone(), line.clone(), line],
        };
        for index in 0..3 {
            let frames = device.target_frames(index);
            device.lines[index].delay = SmoothedValue::new(frames, glide);
            device.update_filter(index);
        }
        device
    }

    /// Give the delay in frames of line `index` for its sync step, time and the tempo.
    fn target_frames(&self, index: usize) -> f32 {
        let first = index * LINE_PARAMS;
        let seconds = sync_seconds(self.ramps.target(first + SYNC), self.bpm)
            .unwrap_or(self.ramps.target(first + TIME));
        (seconds * self.rate).clamp(1.0, self.lines[index].buffer.max_delay())
    }

    fn update_filter(&mut self, index: usize) {
        let frequency = self.ramps.get(index * LINE_PARAMS + FREQUENCY);
        self.lines[index].coefficients = SvfCoefficients::new(frequency, BAND_DAMPING, self.rate);
    }
}

impl Device for FilterDelay {
    fn set_param(&mut self, index: usize, value: f32) {
        if self.ramps.set(index, value) && index < DRY && matches!(index % LINE_PARAMS, SYNC | TIME)
        {
            let line = index / LINE_PARAMS;
            let frames = self.target_frames(line);
            self.lines[line].delay.set_target(frames);
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let changed = self.ramps.advance();
        let inputs = [left, 0.5 * (left + right), right];
        let dry = self.ramps.get(DRY);
        let mut out = (left * dry, right * dry);
        for (index, input) in inputs.into_iter().enumerate() {
            if changed {
                self.update_filter(index);
            }
            let first = index * LINE_PARAMS;
            let feedback = self.ramps.get(first + FEEDBACK);
            let volume = volume_gain(self.ramps.get(first + VOLUME));
            let (pan_left, pan_right) = constant_power_pan(self.ramps.get(first + PAN));
            let line = &mut self.lines[index];
            let delay = line.delay.next_value();
            let echo = line.buffer.read(delay).0;
            let filtered = line
                .filter
                .process_with(input + feedback * echo, &line.coefficients);
            // The band output times the damping has a gain of 1 at the center.
            line.buffer
                .write(flush_tiny(filtered.band * BAND_DAMPING), 0.0);
            out.0 += echo * volume * pan_left;
            out.1 += echo * volume * pan_right;
        }
        out
    }

    fn set_tempo(&mut self, bpm: f64) {
        if bpm > 0.0 && bpm != self.bpm {
            self.bpm = bpm;
            for index in 0..3 {
                let frames = self.target_frames(index);
                self.lines[index].delay.set_target(frames);
            }
        }
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.buffer.clear();
            line.filter.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::has_subnormal;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    /// Give the frame of the largest output after an impulse, with only line 2 on.
    fn echo_frame(changes: &[(usize, f32)], tempo: f64) -> usize {
        let mut params = defaults(&PARAMS);
        params[DRY] = 0.0;
        params[VOLUME] = -60.0;
        params[2 * LINE_PARAMS + VOLUME] = -60.0;
        params[LINE_PARAMS + VOLUME] = 0.0;
        params[LINE_PARAMS + FEEDBACK] = 0.0;
        for (index, value) in changes {
            params[*index] = *value;
        }
        let mut device = FilterDelay::new(RATE, &params);
        device.set_tempo(tempo);
        // A glide to the tempo time: wait for it before the impulse.
        for _ in 0..9_600 {
            device.process(0.0, 0.0);
        }
        let out: Vec<f32> = (0..30_000)
            .map(|n| {
                let x = if n == 0 { 1.0 } else { 0.0 };
                device.process(x, x).0.abs()
            })
            .collect();
        assert!(!has_subnormal(&out));
        out.iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0
    }

    #[test]
    fn free_time_gives_the_echo_at_that_time() {
        let frame = echo_frame(
            &[(LINE_PARAMS + SYNC, 0.0), (LINE_PARAMS + TIME, 0.1)],
            120.0,
        );
        // The band-pass rings: the peak is close after the delay.
        assert!((4_800..4_900).contains(&frame), "{frame}");
    }

    #[test]
    fn synced_time_follows_the_tempo() {
        // 1/8 at 120 BPM is 0.25 s.
        let frame = echo_frame(&[(LINE_PARAMS + SYNC, 2.0)], 120.0);
        assert!((12_000..12_100).contains(&frame), "{frame}");
    }

    #[test]
    fn dry_only_passes_the_input() {
        let mut params = defaults(&PARAMS);
        for index in [VOLUME, LINE_PARAMS + VOLUME, 2 * LINE_PARAMS + VOLUME] {
            params[index] = -60.0;
        }
        let mut device = FilterDelay::new(RATE, &params);
        let (l, r) = device.process(0.5, -0.25);
        assert!((l - 0.5).abs() < 1e-6 && (r + 0.25).abs() < 1e-6);
    }
}
