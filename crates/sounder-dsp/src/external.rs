//! The external instrument: a hardware synth on a MIDI port and an audio input.
//!
//! The notes of the track go out through the MIDI output of the track. The
//! instrument gives the audio input of its channels as its output. Its
//! latency is the delay of the hardware: the engine delays the other tracks
//! by it, so the synth plays in time.
//!
//! The measure: a change of the [`MEASURE`] parameter sends one click to the
//! output and counts the frames until the input passes [`THRESHOLD`]. A cable
//! from the output to the input gives the delay of the audio path.
//! [`Device::display_value`] gives the result in milliseconds.

use crate::device::Device;
use crate::instrument::Instrument;
use crate::param::{ParamInfo, Unit};
use crate::smoothed::SmoothedValue;
use sounder_core::level::db_to_gain;

/// Parameter index: the first input channel (0 is channel 1).
pub const INPUT: usize = 0;
/// Parameter index: 1 takes two input channels, 0 takes one channel on both sides.
pub const STEREO: usize = 1;
/// Parameter index: the delay of the hardware in milliseconds.
pub const LATENCY: usize = 2;
/// Parameter index: the gain of the input in dB.
pub const GAIN: usize = 3;
/// Parameter index: a counter. Each change starts one measure.
pub const MEASURE: usize = 4;

/// The names of the input channels for the [`INPUT`] parameter.
const CHANNELS: [&str; 32] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17",
    "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31", "32",
];

/// The parameters of the external instrument, in index order.
pub const PARAMS: [ParamInfo; 5] = [
    ParamInfo::stepped("Input", &CHANNELS, 0),
    ParamInfo::stepped("Channels", &["Mono", "Stereo"], 1),
    ParamInfo::linear("Latency", 0.0, 500.0, 0.0, Unit::Suffix("ms")).kept(),
    ParamInfo::linear("Gain", -24.0, 24.0, 0.0, Unit::Decibels).kept(),
    ParamInfo::linear("Measure", 0.0, 1_000_000.0, 0.0, Unit::None).kept(),
];

/// The input level that ends a measure.
pub const THRESHOLD: f32 = 0.1;

/// The longest delay that a measure waits for, in seconds.
const MEASURE_SECONDS: f32 = 1.0;

/// The length of the gain ramp in seconds.
const GAIN_RAMP_SECONDS: f32 = 0.02;

/// The state of a latency measure.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Measure {
    Idle,
    /// The click went out this many frames ago.
    Waiting(u32),
}

/// The external instrument. See the module documentation.
pub struct ExternalInstrument {
    params: [f32; PARAMS.len()],
    sample_rate: f32,
    latency: u32,
    gain: SmoothedValue,
    measure: Measure,
    /// The last result in milliseconds, or -1 before the first result.
    result: f32,
    /// The click frame: the output of the next frame is the click.
    click: bool,
}

impl ExternalInstrument {
    /// Make the instrument for a sample rate in Hz with parameter values in index order.
    pub fn new(sample_rate: f32, values: &[f32]) -> Self {
        let params: [f32; PARAMS.len()] = std::array::from_fn(|i| {
            PARAMS[i].clamp(values.get(i).copied().unwrap_or(PARAMS[i].default))
        });
        let ramp = SmoothedValue::ramp_samples_for(GAIN_RAMP_SECONDS, sample_rate);
        Self {
            latency: latency_frames(params[LATENCY], sample_rate),
            gain: SmoothedValue::new(db_to_gain(params[GAIN]), ramp),
            params,
            sample_rate,
            measure: Measure::Idle,
            result: -1.0,
            click: false,
        }
    }
}

/// Give the latency of `ms` milliseconds in frames at `sample_rate` Hz.
pub fn latency_frames(ms: f32, sample_rate: f32) -> u32 {
    (ms.max(0.0) * sample_rate / 1000.0).round() as u32
}

impl Device for ExternalInstrument {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(info) = PARAMS.get(index) else {
            return;
        };
        let value = info.clamp(value);
        let changed = self.params[index] != value;
        self.params[index] = value;
        match index {
            GAIN => self.gain.set_target(db_to_gain(value)),
            MEASURE if changed => {
                self.click = true;
                self.measure = Measure::Waiting(0);
                // The old result must not answer for this measure.
                self.result = -1.0;
            }
            _ => {}
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let (l, r) = self.next_frame();
        (left + l, right + r)
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn display_value(&self) -> f32 {
        self.result
    }
}

impl Instrument for ExternalInstrument {
    fn note_on(&mut self, _pitch: u8, _velocity: u8) {}

    fn note_off(&mut self, _pitch: u8) {}

    fn release_all(&mut self) {}

    fn next_frame(&mut self) -> (f32, f32) {
        self.next_frame_input((0.0, 0.0))
    }

    fn takes_audio_input(&self) -> bool {
        true
    }

    fn next_frame_input(&mut self, input: (f32, f32)) -> (f32, f32) {
        if let Measure::Waiting(frames) = self.measure {
            if input.0.abs().max(input.1.abs()) >= THRESHOLD && frames > 0 {
                self.result = frames as f32 * 1000.0 / self.sample_rate;
                self.measure = Measure::Idle;
            } else if frames as f32 >= MEASURE_SECONDS * self.sample_rate {
                // No signal came back: no cable, or the input is not this channel.
                self.result = -2.0;
                self.measure = Measure::Idle;
            } else {
                self.measure = Measure::Waiting(frames + 1);
            }
        }
        let gain = self.gain.next_value();
        let measuring = self.measure != Measure::Idle;
        let click = if std::mem::take(&mut self.click) {
            0.5
        } else {
            0.0
        };
        if measuring {
            // The input is the click that comes back: it does not go out again.
            return (click, click);
        }
        (input.0 * gain, input.1 * gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    #[test]
    fn a_loop_with_a_delay_measures_the_delay() {
        const RATE: f32 = 48_000.0;
        for delay in [1usize, 37, 480, 2_400] {
            let mut external = ExternalInstrument::new(RATE, &defaults(&PARAMS));
            let mut line = vec![0.0_f32; delay];
            external.set_param(MEASURE, 1.0);
            for n in 0..48_000 {
                let back = line[n % delay];
                let (out, _) = external.next_frame_input((back, back));
                line[n % delay] = out;
            }
            let expected = delay as f32 * 1000.0 / RATE;
            assert!(
                (external.display_value() - expected).abs() < 0.001,
                "{delay}: {}",
                external.display_value()
            );
        }
    }

    #[test]
    fn no_signal_back_gives_no_result() {
        let mut external = ExternalInstrument::new(48_000.0, &defaults(&PARAMS));
        external.set_param(MEASURE, 1.0);
        for _ in 0..50_000 {
            external.next_frame_input((0.0, 0.0));
        }
        assert_eq!(external.display_value(), -2.0);
    }

    #[test]
    fn a_new_measure_forgets_the_last_result() {
        // A first measure with a cable, then a second one without: while the
        // second measure runs, the old result must not show as its result.
        let mut external = ExternalInstrument::new(48_000.0, &defaults(&PARAMS));
        external.set_param(MEASURE, 1.0);
        let mut back = 0.0;
        for _ in 0..100 {
            back = external.next_frame_input((back, back)).0;
        }
        assert!(external.display_value() > 0.0);
        external.set_param(MEASURE, 0.0);
        for _ in 0..7_200 {
            external.next_frame_input((0.0, 0.0));
        }
        assert_eq!(external.display_value(), -1.0);
        for _ in 0..50_000 {
            external.next_frame_input((0.0, 0.0));
        }
        assert_eq!(external.display_value(), -2.0);
    }

    #[test]
    fn the_input_plays_with_the_gain_and_the_latency_is_the_setting() {
        let mut values = defaults(&PARAMS);
        values[LATENCY] = 10.0;
        values[GAIN] = -6.0;
        let mut external = ExternalInstrument::new(48_000.0, &values);
        assert_eq!(external.latency(), 480);
        let (l, r) = external.next_frame_input((1.0, -1.0));
        assert!(
            (l - 0.501).abs() < 0.01 && (r + 0.501).abs() < 0.01,
            "{l} {r}"
        );
    }
}
