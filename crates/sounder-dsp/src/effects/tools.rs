//! Tool devices that show the signal and do not change it: the spectrum
//! analyzer, the tuner and the loudness meter.
//!
//! The engine sends the output of the shown device to the spectrum queue
//! (see the device panel). The user interface analyzes it: the spectrum with
//! an FFT, the pitch with [`crate::pitch::PitchFinder`]. The loudness
//! meter measures on the audio thread and the engine reports its values.

use crate::device::Device;
use crate::loudness::{Loudness, LoudnessMeter};
use crate::param::{ParamInfo, Snap, Unit};
use crate::smoothed::Switch;
use crate::transport::TransportInfo;

/// The steps of a switch.
const OFF_ON: &[&str] = &["Off", "On"];

/// The parameter index of the picture of the spectrum analyzer.
pub const VIEW: usize = 0;
/// The parameter index of the signals that the spectrum analyzer shows.
pub const CHANNELS: usize = 1;
/// The parameter index of the time over which the spectrum analyzer averages.
pub const AVERAGE: usize = 2;
/// The parameter index of the line of the highest levels.
pub const HOLD: usize = 3;
/// The parameter index of the length of an analysis (see [`RESOLUTION_SIZES`]).
pub const RESOLUTION: usize = 4;
/// The parameter index of the tilt.
pub const TILT: usize = 5;
/// The parameter index of the range of the levels.
pub const RANGE: usize = 6;

/// The seconds of each step of [`AVERAGE`]. `None` shows the peaks, which fall slowly.
pub const AVERAGE_SECONDS: [Option<f32>; 4] = [None, Some(0.3), Some(1.0), Some(4.0)];

/// The frames of an analysis for each step of [`RESOLUTION`] at 44.1 and 48 kHz.
pub const RESOLUTION_SIZES: [usize; 3] = [2048, 4096, 8192];

/// The parameters of the spectrum analyzer. Only the window uses them: the sound never changes.
pub static SPECTRUM_PARAMS: [ParamInfo; 7] = [
    ParamInfo::stepped("View", &["Curve", "Spectrogram", "Both"], 0),
    ParamInfo::stepped("Channels", &["Sum", "Left and right", "Mid and side"], 0),
    ParamInfo::stepped("Average", &["Peaks", "Fast", "Medium", "Slow"], 0),
    ParamInfo::stepped("Hold", OFF_ON, 0),
    ParamInfo::stepped("Resolution", &["Normal", "Fine", "Finest"], 0),
    ParamInfo::linear("Tilt", 0.0, 6.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Range", 40.0, 120.0, 90.0, Unit::Decibels),
];

/// The parameter index of the reference pitch of the tuner.
pub const REFERENCE: usize = 0;

/// The parameters of the tuner.
pub static TUNER_PARAMS: [ParamInfo; 1] = [ParamInfo::linear(
    "Reference",
    415.0,
    466.0,
    440.0,
    Unit::Hertz,
)];

/// The index of the value that mutes the output of the tuner. It is not a parameter: the project
/// never has it, so an export is never silent.
pub const TUNER_MUTE: usize = TUNER_PARAMS.len();

/// The parameter index of the loudness target of the loudness meter.
pub const TARGET: usize = 0;
/// The parameter index of the highest true peak that the display permits.
pub const PEAK_LIMIT: usize = 1;
/// The parameter index of the switch that starts the measurement again with the song.
pub const START_WITH_SONG: usize = 2;
/// The parameter index of the time that the history shows.
pub const HISTORY: usize = 3;

/// The seconds of each step of [`HISTORY`]. `None` is the whole measurement.
pub const HISTORY_SPANS: [Option<f32>; 4] = [Some(30.0), Some(120.0), Some(600.0), None];

/// The parameters of the loudness meter. The sound never changes.
pub static LOUDNESS_PARAMS: [ParamInfo; 4] = [
    ParamInfo::linear("Target", -30.0, -5.0, -14.0, Unit::Suffix("LUFS")),
    ParamInfo::linear("Peak limit", -9.0, 0.0, -1.0, Unit::Decibels).snapping(Snap::Ceiling),
    ParamInfo::stepped("Start with song", OFF_ON, 0),
    ParamInfo::stepped("History", &["30 s", "2 min", "10 min", "All"], 0),
];

/// The loudness meter device: it gives its input unchanged and measures it.
#[derive(Debug, Clone)]
pub struct LoudnessDevice {
    meter: LoudnessMeter,
    /// Tells if a start of the song starts the measurement again.
    starts_with_song: bool,
    is_playing: bool,
}

impl LoudnessDevice {
    /// Make a loudness meter for a sample rate in Hz with the parameter values `params`.
    pub fn new(sample_rate: f32, params: &[f32]) -> Self {
        Self {
            meter: LoudnessMeter::new(sample_rate),
            starts_with_song: params.get(START_WITH_SONG).is_some_and(|on| *on >= 0.5),
            is_playing: false,
        }
    }
}

impl Device for LoudnessDevice {
    fn set_param(&mut self, index: usize, value: f32) {
        if index == START_WITH_SONG {
            self.starts_with_song = value >= 0.5;
        }
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        if transport.playing && !self.is_playing && self.starts_with_song {
            self.meter.reset();
        }
        self.is_playing = transport.playing;
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.meter.process(left, right);
        (left, right)
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        self.meter.process_block(frames);
    }

    fn reset(&mut self) {
        self.meter.reset();
    }

    fn loudness(&self) -> Option<Loudness> {
        Some(self.meter.loudness())
    }

    fn reset_loudness(&mut self) {
        self.meter.reset();
    }
}

/// A device that gives its input unchanged: the audio part of the spectrum analyzer.
#[derive(Debug, Clone, Copy, Default)]
pub struct PassThrough;

impl Device for PassThrough {
    fn at_rest(&self) -> bool {
        true
    }

    fn skip_silence(&mut self, _frames: usize) -> bool {
        true
    }

    fn set_param(&mut self, _index: usize, _value: f32) {}

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        (left, right)
    }

    fn process_frames(&mut self, _frames: &mut [(f32, f32)]) {}
}

/// The audio part of the tuner: it gives its input unchanged, or silence while a person tunes
/// ([`TUNER_MUTE`]).
#[derive(Debug, Clone)]
pub struct TunerDevice {
    mute: Switch,
}

impl TunerDevice {
    /// Make a tuner for a sample rate in Hz.
    pub fn new(sample_rate: f32) -> Self {
        Self {
            mute: Switch::new(false, sample_rate),
        }
    }
}

impl Device for TunerDevice {
    fn at_rest(&self) -> bool {
        true
    }

    fn skip_silence(&mut self, _frames: usize) -> bool {
        !self.mute.is_fading()
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if index == TUNER_MUTE {
            self.mute.set(value >= 0.5);
        }
    }

    /// Set all parameters after a graph swap. A graph of the project has no value for
    /// [`TUNER_MUTE`]: it ends the mute.
    fn set_params(&mut self, params: &[f32]) {
        self.set_param(TUNER_MUTE, params.get(TUNER_MUTE).copied().unwrap_or(0.0));
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.mute.is_off() {
            return (left, right);
        }
        let gain = 1.0 - self.mute.next_level();
        (left * gain, right * gain)
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        if self.mute.is_off() {
            return;
        }
        for frame in frames {
            *frame = self.process(frame.0, frame.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::testing::noise;

    fn bits(frames: &[(f32, f32)]) -> Vec<[u32; 2]> {
        let bits = |f: &(f32, f32)| [f.0.to_bits(), f.1.to_bits()];
        frames.iter().map(bits).collect()
    }

    /// The analyzers do not change the sound, bit for bit, also while all their values move.
    #[test]
    fn the_analyzers_change_nothing() {
        let devices: [(Box<dyn Device>, &[ParamInfo]); 3] = [
            (Box::new(PassThrough), &SPECTRUM_PARAMS),
            (Box::new(TunerDevice::new(48_000.0)), &TUNER_PARAMS),
            (
                Box::new(LoudnessDevice::new(48_000.0, &[])),
                &LOUDNESS_PARAMS,
            ),
        ];
        let sound = noise(48_000, 1.3);
        for (mut device, infos) in devices {
            let mut out = sound.clone();
            let (mut rest, mut turn) = (&mut out[..], 0_usize);
            while !rest.is_empty() {
                let size = [32, 96, 240, 441, 1, 7][turn % 6].min(rest.len());
                let (now, later) = rest.split_at_mut(size);
                for (index, info) in infos.iter().enumerate() {
                    device.set_param(index, info.from_normalized((turn % 11) as f32 / 10.0));
                }
                device.set_traced(turn.is_multiple_of(3));
                if turn.is_multiple_of(2) {
                    device.process_frames(now);
                } else {
                    now.iter_mut().for_each(|f| *f = device.process(f.0, f.1));
                }
                (rest, turn) = (later, turn + 1);
            }
            assert_eq!(bits(&out), bits(&sound));
        }
    }

    /// The mute of the tuner fades, and a new graph without its value ends it.
    #[test]
    fn a_muted_tuner_is_silent_without_a_click() {
        let mut device = TunerDevice::new(48_000.0);
        let run = |device: &mut TunerDevice| {
            let mut frames = [(0.5, -0.5); 960];
            device.process_frames(&mut frames);
            let steps = frames.windows(2).map(|two| (two[1].0 - two[0].0).abs());
            assert!(steps.fold(0.0, f32::max) < 0.002);
            frames[959]
        };
        device.set_param(TUNER_MUTE, 1.0);
        assert_eq!(run(&mut device), (0.0, 0.0));
        device.set_params(&[440.0, 1.0]);
        assert_eq!(run(&mut device), (0.0, 0.0));
        device.set_params(&[440.0]);
        assert_eq!(run(&mut device), (0.5, -0.5));
    }

    #[test]
    fn loudness_device_passes_the_signal_and_measures_it() {
        let mut device = LoudnessDevice::new(48_000.0, &[]);
        assert_eq!(device.loudness(), Some(Loudness::default()));
        for i in 0..48_000 {
            let x = 0.1 * (i as f32 * 0.13).sin();
            assert_eq!(device.process(x, x), (x, x));
        }
        let values = device.loudness().unwrap();
        assert!(values.integrated.is_finite() && values.true_peak < -19.0);
        device.reset_loudness();
        assert_eq!(device.loudness(), Some(Loudness::default()));
    }

    /// "Start with song" starts the measurement again at each start, and only then.
    #[test]
    fn a_start_of_the_song_can_start_the_measurement_again() {
        for (on, wanted) in [(0.0, 20), (1.0, 10)] {
            let mut device = LoudnessDevice::new(48_000.0, &[-14.0, -1.0, on]);
            let transport = |playing| TransportInfo {
                playing,
                ..TransportInfo::default()
            };
            for playing in [false, true] {
                for _ in 0..10 {
                    device.set_transport(&transport(playing));
                    device.process_frames(&mut [(0.2, 0.2); 4_800]);
                }
            }
            assert_eq!(device.loudness().unwrap().steps, wanted, "{on}");
        }
    }
}
