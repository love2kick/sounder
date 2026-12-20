//! Wavetables for the synth: tables of single-cycle waves that the code makes.
//!
//! A table has [`FRAMES`] waves. The position from 0 to 1 moves through them
//! with a crossfade of the two nearest waves. Each wave has [`LEVELS`] band
//! limited copies: copy `n` has the harmonics up to `512 >> n`. The oscillator
//! takes the copy with no harmonic above half the sample rate, so the table
//! has no aliasing at all pitches.
//!
//! The tables come from harmonic spectra (an inverse FFT), not from sound
//! files: there is no licence question. [`tables`] makes them on the first
//! call. Call it outside the audio thread.

use std::sync::OnceLock;

use crate::fft::Fft;

/// The number of samples of one wave.
pub const SIZE: usize = 1024;

/// The number of waves in a table.
pub const FRAMES: usize = 16;

/// The number of band-limited copies of a wave.
pub const LEVELS: usize = 10;

/// The highest harmonic of the full copy (level 0).
const MAX_HARMONIC: usize = SIZE / 2;

/// The names of the tables, in the order of [`tables`].
pub const NAMES: [&str; 5] = ["Basic", "Harmonics", "Vocal", "Pulse", "Organ"];

/// One table: `FRAMES` waves with `LEVELS` copies each.
///
/// The samples of a copy are `SIZE + 1` values: the last value repeats the
/// first, so the interpolation needs no wrap.
pub struct Wavetable {
    samples: Vec<f32>,
}

impl Wavetable {
    /// Make a table from a spectrum function: `spectrum(position, harmonic)`
    /// gives the sine amplitude of a harmonic (1 and more) at a position from 0 to 1.
    fn new(fft: &Fft, spectrum: impl Fn(f32, usize) -> f32) -> Self {
        let mut samples = vec![0.0; FRAMES * LEVELS * (SIZE + 1)];
        let mut re = vec![0.0; SIZE];
        let mut im = vec![0.0; SIZE];
        for frame in 0..FRAMES {
            let position = frame as f32 / (FRAMES - 1) as f32;
            let amplitudes: Vec<f32> = (1..MAX_HARMONIC).map(|h| spectrum(position, h)).collect();
            let mut scale = 1.0;
            for level in 0..LEVELS {
                let highest = (MAX_HARMONIC >> level).min(MAX_HARMONIC - 1);
                re.fill(0.0);
                im.fill(0.0);
                for (h, amplitude) in (1..=highest).zip(&amplitudes) {
                    // A sine of amplitude `a` at bin `h`: see the inverse FFT scale.
                    im[h] = -amplitude * SIZE as f32 / 2.0;
                    im[SIZE - h] = amplitude * SIZE as f32 / 2.0;
                }
                fft.inverse(&mut re, &mut im);
                if level == 0 {
                    // All copies of a wave get the scale of the full copy: the level
                    // stays the same when the pitch changes the copy.
                    let peak = re.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
                    scale = if peak > 0.0 { 1.0 / peak } else { 0.0 };
                }
                let start = (frame * LEVELS + level) * (SIZE + 1);
                let wave = &mut samples[start..start + SIZE + 1];
                for (out, value) in wave.iter_mut().zip(&re) {
                    *out = value * scale;
                }
                wave[SIZE] = wave[0];
            }
        }
        Self { samples }
    }

    /// Give the sample at `phase` (cycles, 0 to 1) and `position` (0 to 1) for
    /// an oscillator with the phase `increment` for each sample.
    pub fn sample(&self, phase: f32, position: f32, increment: f32) -> f32 {
        self.morph(phase, position, level_for(increment))
    }

    /// Give the sample at `phase` and `position` of copy `level`, a level
    /// from 0 with a part: the part crossfades two levels. From
    /// `LEVELS - 1` to `LEVELS` the sound fades out.
    pub fn sample_level(&self, phase: f32, position: f32, level: f32) -> f32 {
        let level = level.max(0.0);
        let first = level as usize;
        if first >= LEVELS {
            return 0.0;
        }
        let mix = level - first as f32;
        let a = self.morph(phase, position, first);
        if mix == 0.0 {
            return a;
        }
        let b = if first + 1 < LEVELS {
            self.morph(phase, position, first + 1)
        } else {
            0.0
        };
        a + (b - a) * mix
    }

    /// Give the sample of copy `level` with the crossfade of the two nearest waves.
    fn morph(&self, phase: f32, position: f32, level: usize) -> f32 {
        let place = position.clamp(0.0, 1.0) * (FRAMES - 1) as f32;
        let frame = (place as usize).min(FRAMES - 2);
        let mix = place - frame as f32;
        let a = self.read(frame, level, phase);
        let b = self.read(frame + 1, level, phase);
        a + (b - a) * mix
    }

    /// Give the sample of one copy at a phase with a linear interpolation.
    fn read(&self, frame: usize, level: usize, phase: f32) -> f32 {
        let start = (frame * LEVELS + level) * (SIZE + 1);
        let x = phase * SIZE as f32;
        let index = (x as usize).min(SIZE - 1);
        let t = x - index as f32;
        let a = self.samples[start + index];
        let b = self.samples[start + index + 1];
        a + (b - a) * t
    }
}

/// Give the copy level for a phase increment: the first copy whose highest
/// harmonic stays below half the sample rate.
pub fn level_for(increment: f32) -> usize {
    // The highest harmonic of level `n` is `512 >> n`. It must be below `0.5 / increment`.
    let x = increment * (2 * MAX_HARMONIC) as f32;
    if x <= 1.0 {
        return 0;
    }
    // The exponent of the float is the floor of the log2: one more gives the ceiling or more.
    let floor_log2 = ((x.to_bits() >> 23) & 0xff) as usize - 127;
    (floor_log2 + 1).min(LEVELS - 1)
}

/// Give all tables, in the order of [`NAMES`]. The first call makes them (about 20 ms).
pub fn tables() -> &'static [Wavetable; NAMES.len()] {
    static TABLES: OnceLock<[Wavetable; NAMES.len()]> = OnceLock::new();
    TABLES.get_or_init(|| {
        let fft = Fft::new(SIZE);
        [
            Wavetable::new(&fft, basic),
            Wavetable::new(&fft, harmonics),
            Wavetable::new(&fft, vocal),
            Wavetable::new(&fft, pulse),
            Wavetable::new(&fft, organ),
        ]
    })
}

/// Sine, triangle, saw and square, with a crossfade of the spectra between them.
fn basic(position: f32, h: usize) -> f32 {
    let hf = h as f32;
    let odd = h % 2 == 1;
    let sine = if h == 1 { 1.0 } else { 0.0 };
    let triangle = if odd {
        let sign = if (h / 2).is_multiple_of(2) { 1.0 } else { -1.0 };
        sign / (hf * hf)
    } else {
        0.0
    };
    let saw = 1.0 / hf;
    let square = if odd { 1.0 / hf } else { 0.0 };
    let shapes = [sine, triangle, saw, square];
    let place = position * 3.0;
    let index = (place as usize).min(2);
    let t = place - index as f32;
    shapes[index] + (shapes[index + 1] - shapes[index]) * t
}

/// A band of harmonics that moves up: from a dull to a bright, nasal sound.
fn harmonics(position: f32, h: usize) -> f32 {
    let hf = h as f32;
    let center = 1.0 + position * 40.0;
    let width = 1.5 + center * 0.3;
    let band = (-((hf - center) / width).powi(2)).exp();
    let base = if h == 1 { 0.5 } else { 0.0 };
    base + band / hf.sqrt()
}

/// The formants of the vowels A, E, I, O and U for a voice at 130 Hz.
fn vocal(position: f32, h: usize) -> f32 {
    const VOWELS: [[f32; 3]; 5] = [
        [800.0, 1_150.0, 2_900.0],
        [400.0, 1_600.0, 2_700.0],
        [300.0, 2_200.0, 3_000.0],
        [450.0, 800.0, 2_830.0],
        [325.0, 700.0, 2_530.0],
    ];
    let place = position * 4.0;
    let index = (place as usize).min(3);
    let t = place - index as f32;
    let frequency = 130.0 * h as f32;
    let mut amplitude = 0.0;
    for (i, level) in [1.0, 0.5, 0.25].into_iter().enumerate() {
        let formant = VOWELS[index][i] + (VOWELS[index + 1][i] - VOWELS[index][i]) * t;
        let distance = (frequency - formant) / (formant * 0.12);
        amplitude += level * (-distance * distance).exp();
    }
    // The fundamental of the voice is always there.
    let fundamental = if h == 1 { 0.3 } else { 0.0 };
    fundamental + amplitude / (h as f32).sqrt()
}

/// A pulse with a width from 50 % (a square) to 10 %.
fn pulse(position: f32, h: usize) -> f32 {
    let width = 0.5 - 0.4 * position;
    (std::f32::consts::PI * h as f32 * width).sin() / h as f32
}

/// Drawbar organ sounds: from a soft flute to a full sound with high harmonics.
fn organ(position: f32, h: usize) -> f32 {
    // Levels of the harmonics 1, 2, 3, 4, 6 and 8 at the start and at the end.
    const HARMONICS: [usize; 6] = [1, 2, 3, 4, 6, 8];
    const SOFT: [f32; 6] = [1.0, 0.6, 0.0, 0.1, 0.0, 0.0];
    const FULL: [f32; 6] = [1.0, 0.8, 0.7, 0.6, 0.5, 0.5];
    HARMONICS
        .iter()
        .position(|&x| x == h)
        .map_or(0.0, |i| SOFT[i] + (FULL[i] - SOFT[i]) * position)
}

#[cfg(test)]
mod tests {
    use crate::analysis::{magnitude, peak};

    use super::*;

    const RATE: f32 = 48_000.0;

    fn render(table: &Wavetable, frequency: f32, position: f32) -> Vec<f32> {
        let increment = frequency / RATE;
        let mut phase = 0.0;
        (0..RATE as usize)
            .map(|_| {
                let value = table.sample(phase, position, increment);
                phase = (phase + increment).fract();
                value
            })
            .collect()
    }

    #[test]
    fn levels_keep_harmonics_below_half_the_rate() {
        assert_eq!(level_for(0.0001), 0);
        for i in 1..2_000 {
            let increment = i as f32 / 4_000.0;
            let level = level_for(increment);
            let highest = (MAX_HARMONIC >> level).max(1) as f32;
            assert!(
                highest * increment <= 0.5 || level == LEVELS - 1,
                "{increment}"
            );
        }
    }

    #[test]
    fn tables_are_normalized_and_play_their_pitch() {
        for (table, name) in tables().iter().zip(NAMES) {
            for position in [0.0, 0.5, 1.0] {
                let out = render(table, 220.0, position);
                let p = peak(&out);
                assert!(p > 0.5 && p <= 1.01, "{name} {position}: {p}");
                assert!(magnitude(&out, 220.0, RATE) > 0.05, "{name} {position}");
            }
        }
    }

    #[test]
    fn high_notes_have_no_aliasing() {
        // A saw at 5 kHz: harmonic 5 is at 25 kHz and would fold back to 23 kHz.
        let saw = &tables()[0];
        let out = render(saw, 5_000.0, 2.0 / 3.0);
        assert!(magnitude(&out, 5_000.0, RATE) > 0.1);
        for alias in [23_000.0, 18_000.0, 13_000.0] {
            assert!(magnitude(&out, alias, RATE) < 1e-3, "{alias} Hz");
        }
    }
}
