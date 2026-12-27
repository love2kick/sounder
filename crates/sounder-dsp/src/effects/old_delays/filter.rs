//! The filter delay before project version 46.

use sounder_core::level::db_to_gain;

use crate::device::Device;
use crate::effects::echo::SYNC_STEPS;
use crate::effects::{FractionalDelay, Ramps, flush_tiny, sync_seconds};
use crate::filter::{Svf, SvfCoefficients};
use crate::pan::constant_power_pan;
use crate::param::{ParamInfo, Unit};
use crate::smoothed::SmoothedValue;

/// The number of parameters of each line.
const LINE_PARAMS: usize = 6;
/// The offset of the sync step in the parameters of a line.
const SYNC: usize = 0;
/// The offset of the free time in the parameters of a line.
const TIME: usize = 1;
/// The offset of the filter frequency in the parameters of a line.
const FREQUENCY: usize = 2;
/// The offset of the feedback in the parameters of a line.
const FEEDBACK: usize = 3;
/// The offset of the pan in the parameters of a line.
const PAN: usize = 4;
/// The offset of the volume in the parameters of a line.
const VOLUME: usize = 5;
/// The parameter index of the dry level.
const DRY: usize = 3 * LINE_PARAMS;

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
pub(in crate::effects) static PARAMS: [ParamInfo; 19] = [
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
pub(in crate::effects) struct OldFilterDelay {
    rate: f32,
    ramps: Ramps<19>,
    bpm: f64,
    lines: [Line; 3],
}

impl OldFilterDelay {
    /// Make a filter delay for a sample rate in Hz with the parameter values `params`.
    pub(in crate::effects) fn new(rate: f32, params: &[f32]) -> Self {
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

impl Device for OldFilterDelay {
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
