//! The calculated pictures for the window: the wave of an oscillator and the curve of the filter.
//! They come from the tables of the chip, so the combined waves are right.

use crate::model::Model;
use crate::noise::Noise;
use crate::oscillator::{WaveSettings, write_wave};
use crate::probe::{PERIODS, SCOPE_POINTS};
use crate::tables::{Tables, Version};
use crate::waves::Waves;

/// The phases of a full period.
const PERIOD: f64 = (1 << 24) as f64;

/// The lowest level of [`FilterPicture::db`].
const LOWEST_DB: f64 = -96.0;

/// The wave of an oscillator as its knobs set it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WavePicture {
    /// The version of the chip.
    pub version: Version,
    /// The waves that play together.
    pub waves: Waves,
    /// The pulse width, 0 to 1.
    pub width: f32,
    /// The oscillator before this one changes the triangle.
    pub ring: bool,
    /// The oscillator before this one starts the wave again.
    pub sync: bool,
    /// The frequency of the oscillator before this one, as a part of the own frequency.
    pub source: f32,
}

impl WavePicture {
    /// Give the points of two periods, -1 to 1. No wave gives 0 at each point.
    ///
    /// The picture starts as the live scope: at the start of a period, or at the start of a period
    /// of the source if the source gives the period.
    pub fn points(&self) -> [f32; SCOPE_POINTS] {
        if self.waves == Waves::OFF {
            return [0.0; SCOPE_POINTS];
        }
        let source = f64::from(self.source).clamp(1.0 / 64.0, 64.0);
        let ring = self.ring && self.waves.has(Waves::TRIANGLE);
        let length = if self.sync || ring {
            PERIODS / source
        } else {
            PERIODS
        };
        let time = |n: usize| length * n as f64 / SCOPE_POINTS as f64;
        let phase = |part: f64| (part.fract() * PERIOD) as u32;
        let own: [u32; SCOPE_POINTS] = std::array::from_fn(|n| {
            if self.sync {
                // The top bit of the source goes up in the middle of its period.
                phase((time(n) * source + 0.5).fract() / source)
            } else {
                phase(time(n))
            }
        });
        let sources: [u32; SCOPE_POINTS] =
            std::array::from_fn(|n| if ring { phase(time(n) * source) } else { 0 });
        let settings = WaveSettings {
            waves: self.waves,
            width: (self.width.clamp(0.0, 1.0) * 4_095.0).round() as u32,
            ring: Some(&sources),
        };
        let tables = Tables::of(self.version);
        let mut lines = [0; SCOPE_POINTS];
        // At its start the register has only ones: a line, not a noise.
        let mut noise = Noise::new();
        (0..200).for_each(|_| noise.step());
        write_wave(&settings, 0, &own, &mut noise, tables, &mut lines);
        lines.map(|line| tables.wave[(line & 0xFFF) as usize])
    }
}

/// The curve of the filter for small signals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilterPicture {
    /// The cutoff in Hz.
    pub cutoff: f32,
    damping: f64,
    outputs: [bool; 3],
}

impl FilterPicture {
    /// Make the curve for a cutoff in Hz, a resonance from 0 to 1 (the chip has 16 steps), and the
    /// low, band and high output.
    pub fn new(version: Version, cutoff: f32, resonance: f32, outputs: [bool; 3]) -> Self {
        let [open, closed] = Model::of(version).damping;
        let resonance = f64::from((resonance.clamp(0.0, 1.0) * 15.0).round()) / 15.0;
        Self {
            cutoff,
            damping: open + (closed - open) * resonance,
            outputs,
        }
    }

    /// Give the gain in dB at a frequency in Hz, at least -96 dB.
    pub fn db(&self, hz: f32) -> f32 {
        let speed = f64::from(hz) / f64::from(self.cutoff.max(1.0));
        let [low, band, high] = self.outputs.map(|on| f64::from(u8::from(on)));
        // The sum of the outputs over 1 + damping × s + s², with s = i × speed.
        let square = speed * speed;
        let top = (low - high * square).hypot(band * speed);
        let bottom = (1.0 - square).hypot(self.damping * speed).max(1e-9);
        (20.0 * (top / bottom).log10()).max(LOWEST_DB) as f32
    }
}

#[cfg(test)]
mod tests;
