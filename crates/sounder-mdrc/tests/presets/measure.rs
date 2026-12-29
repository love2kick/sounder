//! The render of a preset and its measurements.

use std::any::Any;

use rustfft::FftPlanner;
use rustfft::num_complex::Complex;
use sounder_core::denormal::flush_denormals;
use sounder_dsp::TransportInfo;
use sounder_dsp::analysis::max_momentary_loudness;
use sounder_dsp::loudness::true_peak_windows;
use sounder_mdrc::{FrameTables, Mdrc, MdrcEngine, PARAMS, Preset};
use sounder_modkit::Kit;
use sounder_synths::params::preset_values;
use sounder_synths::testing::{BLOCK, engine_with};
use sounder_synths::{Expression, SynthEngine};

pub const RATE: f32 = 48_000.0;

/// The frames in one second.
pub const SECOND: usize = 48_000;

/// The categories whose sounds are hits: their loudness and their pitch are free.
pub const HITS: [&str; 2] = ["drums", "fx"];

/// Give the lowest, the usual and the highest key of the sounds of `category`.
pub fn keys(category: &str) -> [u8; 3] {
    match category {
        "bass" => [28, 40, 55],
        "lead" => [55, 72, 88],
        "bell" => [60, 72, 84],
        "drums" => [36, 48, 60],
        "keys" | "pluck" => [43, 60, 84],
        _ => [48, 60, 79],
    }
}

/// Make the engine of `preset` with other `values` and `tables`.
pub fn engine_of(preset: &Preset, values: &[f64], tables: FrameTables) -> MdrcEngine {
    // As on the audio thread.
    flush_denormals();
    let mut engine = engine_with::<Mdrc>(RATE, values);
    engine.swap_kit(&mut Kit::new(&preset.mod_patch()));
    let mut tables: Box<dyn Any + Send> = Box::new(tables);
    engine.swap_data(&mut tables);
    engine
}

/// Make the engine of `preset`.
pub fn engine(preset: &Preset) -> MdrcEngine {
    let values = preset_values(&PARAMS, preset.changes);
    engine_of(preset, &values, preset.frame_tables())
}

/// A stereo sound.
#[derive(Default)]
pub struct Sound {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

impl Sound {
    /// Play `engine` for `frames` in a song that runs at 120 BPM, and add the sound.
    pub fn play(&mut self, engine: &mut MdrcEngine, frames: usize) {
        let start = TransportInfo {
            playing: true,
            tempo: 120.0,
            beats_per_frame: 2.0 / f64::from(RATE),
            ..TransportInfo::default()
        };
        let first = self.left.len();
        self.left.resize(first + frames, 0.0);
        self.right.resize(first + frames, 0.0);
        for at in (first..first + frames).step_by(BLOCK) {
            let end = (at + BLOCK).min(first + frames);
            let (left, right) = (&mut self.left[at..end], &mut self.right[at..end]);
            engine.render(left, right, &start.advanced(at as u32));
        }
    }

    /// Give the loudness of the loudest 400 ms in LUFS.
    pub fn loudness(&self) -> f64 {
        max_momentary_loudness(&[&self.left, &self.right], RATE)
    }

    /// Give the true peak in dBTP.
    pub fn true_peak(&self) -> f32 {
        let peaks = true_peak_windows(&self.left, &self.right, self.left.len());
        20.0 * peaks.into_iter().fold(1e-6, f32::max).log10()
    }

    /// Give the constant part of the left side.
    pub fn constant(&self) -> f32 {
        self.left.iter().sum::<f32>() / self.left.len() as f32
    }
}

/// Play one key for `hold` frames and its end for `tail` frames.
pub fn note(preset: &Preset, key: u8, velocity: f32, wheel: f32, times: (usize, usize)) -> Sound {
    let mut engine = engine(preset);
    engine.set_expression(&Expression {
        modulation: wheel,
        ..Expression::default()
    });
    let mut sound = Sound::default();
    engine.note_on(key, velocity);
    sound.play(&mut engine, times.0);
    engine.note_off(key);
    sound.play(&mut engine, times.1);
    sound
}

/// The parts of the note that a [`print_of`] compares, in milliseconds.
const PARTS: [(usize, usize); 6] = [
    (0, 40),
    (40, 120),
    (120, 300),
    (300, 700),
    (700, 1_300),
    (1_300, 1_700),
];

/// The bands of a [`print_of`]: four in each octave from 40 Hz to 14 kHz.
const BANDS: usize = 34;

/// The level under the loudest band of the sound at which a band counts as silent, in dB.
const FLOOR: f32 = -60.0;

/// Give the print of a sound: the levels of its bands in each part, in dB under the loudest one.
pub fn print_of(sound: &Sound) -> Vec<f32> {
    let mut planner = FftPlanner::new();
    let mut levels = Vec::with_capacity(PARTS.len() * BANDS);
    for (from, to) in PARTS {
        let part = &sound.left[from * SECOND / 1_000..to * SECOND / 1_000];
        let size = 1 << 15;
        let mut data = vec![Complex::default(); size];
        for (n, (slot, x)) in data.iter_mut().zip(part).enumerate() {
            let turn = std::f32::consts::TAU * n as f32 / part.len() as f32;
            slot.re = x * (0.5 - 0.5 * turn.cos()) / part.len() as f32;
        }
        planner.plan_fft_forward(size).process(&mut data);
        let mut bands = [1e-20_f32; BANDS];
        for (bin, value) in data[..size / 2].iter().enumerate().skip(1) {
            let octaves = (bin as f32 * RATE / size as f32 / 40.0).log2();
            if octaves >= 0.0
                && let Some(band) = bands.get_mut((octaves * 4.0) as usize)
            {
                *band += value.norm_sqr();
            }
        }
        levels.extend(bands.map(|power| 10.0 * power.log10()));
    }
    let top = levels.iter().copied().fold(f32::MIN, f32::max);
    levels.iter().map(|x| (x - top).max(FLOOR)).collect()
}

/// Give the distance of two prints in dB: the root mean square of the differences.
pub fn distance(a: &[f32], b: &[f32]) -> f32 {
    let sum: f32 = a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum();
    (sum / a.len() as f32).sqrt()
}
