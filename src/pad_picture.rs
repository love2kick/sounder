//! The picture of a drum pad: the waveform and the spectrogram of one hit.
//!
//! [`PadPicture::new`] renders the pad with the code that plays (see
//! [`PadSound`]) and measures it. This takes some milliseconds: a worker
//! thread does it (see [`crate::controller::Controller::pad_picture`]).

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::drums::{VOICE, Voice, pad_param};
use sounder_dsp::spectrogram::Spectrogram;
use sounder_engine::{MAX_PAD_SECONDS, PadSound};

/// The number of columns of the waveform.
const WAVE_COLUMNS: usize = 640;

/// About the most frames that a column of the whole sample reads.
const COLUMN_FRAMES: usize = 1_024;

/// The columns and the rows of the spectrogram.
const SPECTROGRAM_SIZE: (usize, usize) = (256, 96);

/// The part of the peak where the sound ends (-60 dB).
const END_LEVEL: f32 = 0.001;

/// The lengths of the time axis in seconds. With a few steps, a knob drag
/// changes the picture and not only the numbers of the axis.
const AXIS_SECONDS: [f64; 15] = [
    0.05,
    0.1,
    0.15,
    0.2,
    0.3,
    0.4,
    0.6,
    0.8,
    1.0,
    1.5,
    2.0,
    3.0,
    4.0,
    6.0,
    MAX_PAD_SECONDS,
];

/// The picture of one hit of a pad.
#[derive(Debug, Clone, PartialEq)]
pub struct PadPicture {
    /// The length of the time axis in seconds.
    pub seconds: f64,
    /// The time in seconds until the sound is 60 dB under its peak.
    pub length: f64,
    /// Tells if the sound is longer than the render ([`MAX_PAD_SECONDS`]).
    pub cut: bool,
    /// The highest absolute sample as a linear gain. 0 for silence.
    pub peak: f32,
    /// The lowest and the highest sample of each column of the time axis.
    pub wave: Vec<(f32, f32)>,
    /// The lowest and the highest sample of each column of the whole sample of
    /// the pad, from its first frame. Empty for a synthesized voice.
    pub sample: Vec<(f32, f32)>,
    /// The spectrogram over the time axis.
    pub spectrogram: Spectrogram,
}

impl PadPicture {
    /// Render the pad `sound` at a sample rate in Hz and measure it.
    pub fn new(sound: &PadSound, sample_rate: u32) -> Self {
        Self {
            sample: sample_wave(sound),
            ..Self::of(&sound.render(sample_rate))
        }
    }

    /// Measure the render of a pad.
    fn of(buffer: &AudioBuffer) -> Self {
        let rate = f64::from(buffer.sample_rate());
        let left = buffer.channel(0).unwrap_or_default();
        let right = buffer.channel(1).unwrap_or(left);
        let level = |frame: usize| left[frame].abs().max(right[frame].abs());
        let frames = buffer.frames();
        let peak = (0..frames).map(level).fold(0.0, f32::max);
        let end = (0..frames)
            .rev()
            .find(|&frame| peak > 0.0 && level(frame) > peak * END_LEVEL)
            .map_or(0, |frame| frame + 1);
        let length = end as f64 / rate;
        let seconds = AXIS_SECONDS
            .into_iter()
            .find(|&axis| length <= axis)
            .unwrap_or(MAX_PAD_SECONDS);
        let shown = seconds * rate;
        let wave = (0..WAVE_COLUMNS)
            .map(|column| {
                let at = |column: usize| (column as f64 / WAVE_COLUMNS as f64 * shown) as usize;
                let from = at(column).min(frames);
                let to = at(column + 1).clamp(from, frames);
                left[from..to]
                    .iter()
                    .chain(&right[from..to])
                    .fold((0.0_f32, 0.0_f32), |(low, high), &x| {
                        (low.min(x), high.max(x))
                    })
            })
            .collect();
        Self {
            seconds,
            length,
            // The last block of a long sound can be quiet.
            cut: length > MAX_PAD_SECONDS - 0.1,
            peak,
            wave,
            sample: Vec::new(),
            spectrogram: Spectrogram::new((left, right), rate, shown as usize, SPECTROGRAM_SIZE),
        }
    }
}

/// Give the columns of the whole sample of a pad (see [`PadPicture::sample`]).
fn sample_wave(sound: &PadSound) -> Vec<(f32, f32)> {
    let voice = sound.params.get(pad_param(sound.pad, VOICE)).copied();
    let sample = (sound.sample.as_ref())
        .filter(|_| Voice::from_value(voice.unwrap_or_default()) == Voice::Sample)
        .filter(|sample| sample.frames() > 0);
    let Some(sample) = sample else {
        return Vec::new();
    };
    let at = |column: usize| column * sample.frames() / WAVE_COLUMNS;
    (0..WAVE_COLUMNS)
        .map(|column| {
            let (from, to) = (at(column), at(column + 1).max(at(column) + 1));
            // A very long sample skips frames: the time of a job has a limit.
            let step = ((to - from) / COLUMN_FRAMES).max(1);
            (from..to)
                .step_by(step)
                .map(|frame| sample.stereo_frame(frame))
                .fold((0.0_f32, 0.0_f32), |(low, high), (left, right)| {
                    (low.min(left).min(right), high.max(left).max(right))
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn buffer(samples: Vec<f32>) -> AudioBuffer {
        AudioBuffer::new(RATE, vec![samples.clone(), samples])
    }

    #[test]
    fn the_wave_the_length_and_the_peak_are_the_ones_of_the_sound() {
        // 0.25 s of a square wave, then silence.
        let mut samples: Vec<f32> = (0..12_000)
            .map(|n| if n % 40 < 20 { 0.5 } else { -0.25 })
            .collect();
        samples.resize(48_000, 0.0);
        let picture = PadPicture::of(&buffer(samples));
        assert_eq!(picture.length, 0.25);
        assert_eq!(picture.seconds, 0.3);
        assert_eq!(picture.peak, 0.5);
        assert!(!picture.cut);
        let end = (0.25 / 0.3 * WAVE_COLUMNS as f64) as usize;
        assert!(picture.wave[end + 1..].iter().all(|c| *c == (0.0, 0.0)));
        let filled = picture.wave[..end].iter();
        assert!(filled.clone().filter(|c| c.1 == 0.5).count() > end / 2);
        assert!(filled.clone().all(|c| c.0 >= -0.25 && c.1 <= 0.5));
        assert_eq!(picture.spectrogram.columns, SPECTROGRAM_SIZE.0);
    }

    #[test]
    fn silence_has_no_length_and_a_long_sound_is_cut() {
        let silent = PadPicture::of(&buffer(vec![0.0; 100]));
        assert_eq!((silent.length, silent.peak, silent.cut), (0.0, 0.0, false));
        assert_eq!(silent.seconds, AXIS_SECONDS[0]);
        let long = PadPicture::of(&buffer(vec![0.5; RATE as usize * 8]));
        assert!(long.cut);
        assert_eq!(long.seconds, MAX_PAD_SECONDS);
    }

    /// Phase 163: the picture has the whole sample, also the part that the pad
    /// does not play, and nothing for a synthesized voice.
    #[test]
    fn the_whole_sample_is_in_the_picture() {
        use std::sync::Arc;

        use sounder_dsp::drums::{END, START, params};
        // Silence, then a level of 0.5 from the middle on. Then a very long sample.
        for frames in [100, 48_000, 6_000_000] {
            let samples = (0..frames).map(|n| if n < frames / 2 { 0.0 } else { 0.5 });
            let sample = AudioBuffer::new(RATE, vec![samples.collect()]);
            let mut sound = PadSound {
                pad: 0,
                params: sounder_dsp::param::defaults(params()),
                sample: Some(Arc::new(sample)),
                chain: Vec::new(),
                tempo: 120.0,
            };
            assert!(sample_wave(&sound).is_empty(), "a synthesized voice");
            for (param, value) in [(VOICE, 0.0), (START, 0.9), (END, 0.95)] {
                sound.params[pad_param(0, param)] = value;
            }
            let wave = sample_wave(&sound);
            assert_eq!(wave.len(), WAVE_COLUMNS);
            assert_eq!(wave[WAVE_COLUMNS / 2 - 8], (0.0, 0.0), "{frames}");
            assert_eq!(wave[WAVE_COLUMNS / 2 + 8], (0.0, 0.5), "{frames}");
            assert_eq!(wave[WAVE_COLUMNS - 1], (0.0, 0.5), "{frames}");
        }
    }

    /// Print the time of one picture. Run with
    /// `cargo test --release pad_picture_time -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measure, not a check"]
    fn pad_picture_time() {
        use sounder_dsp::drums::{OUTPUT, SUSTAIN, VOICE, pad_param, params};
        use sounder_model::{DeviceId, DeviceKind, DeviceModel};

        let sample: Vec<f32> = (0..RATE * 3)
            .map(|n| (n as f32 * 0.07).sin() * 0.5)
            .collect();
        let effect = |kind| DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: DeviceId(1),
            kind,
            params: sounder_dsp::param::defaults(sounder_engine::device_params(kind)),
            bypass: false,
            plugin: None,
            rack: None,
            impulse: None,
            patch: None,
        };
        let sound = |voice: f32, chain: &[DeviceKind]| {
            let mut values = sounder_dsp::param::defaults(params());
            values[pad_param(0, VOICE)] = voice;
            values[pad_param(0, OUTPUT)] = f32::from(!chain.is_empty());
            values[pad_param(0, SUSTAIN)] = f32::from(voice == 0.0);
            PadSound {
                pad: 0,
                params: values,
                sample: Some(std::sync::Arc::new(buffer(sample.clone()))),
                chain: chain.iter().copied().map(effect).collect(),
                tempo: 120.0,
            }
        };
        let chain = [DeviceKind::Saturator, DeviceKind::Eq, DeviceKind::Reverb];
        for (name, sound) in [
            ("a kick voice", sound(1.0, &[])),
            (
                "a kick voice with a saturator and an EQ",
                sound(1.0, &chain[..2]),
            ),
            (
                "a kick voice with a saturator, an EQ and a reverb",
                sound(1.0, &chain),
            ),
            ("a sample of 3 s", sound(0.0, &[])),
        ] {
            let mut times: Vec<f64> = (0..15)
                .map(|_| {
                    let start = std::time::Instant::now();
                    std::hint::black_box(PadPicture::new(&sound, RATE));
                    start.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            times.sort_by(f64::total_cmp);
            let length = PadPicture::new(&sound, RATE).length;
            println!(
                "{name} ({length:.2} s): {:.1} ms, worst {:.1} ms",
                times[7], times[14]
            );
        }
    }
}
