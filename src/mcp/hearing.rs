//! Hearing aids for agents: fine numbers over time and pictures of a render.
//!
//! An agent cannot hear. [`listen`] makes one pass over a rendered buffer and
//! gives what a person hears in a mix:
//!
//! - the spectrum in 31 third-octave bands and the energy of the 7 bands of
//!   [`super::analysis`] in dB,
//! - for each bar: the loudness, the spectral centroid, the crest factor,
//!   the peak and the number of transients,
//! - the 10 highest true peaks with their place (bar.beat),
//! - the stereo width and the correlation in 3 bands, and a mono check of
//!   the low end.
//!
//! [`Hearing::spectrogram`] and [`Hearing::loudness_picture`] draw the same
//! data with the bar lines, the bar numbers and the locators.
//! [`Hearing::low_end_picture`] shows 20 to 300 Hz on a linear axis, and
//! [`Hearing::stem_panel`] puts a small spectrogram of each stem on the time
//! axis of the mix. All functions
//! allocate and take time: run them on a worker thread, never on the audio
//! thread or the window thread.

mod bands;
mod clock;
mod map;
mod plot;
mod spectrogram;

pub use bands::listen;
pub use clock::BarClock;
pub use map::{Activity, Row, Span, TrackBars, bar_picture, map_picture};
pub use spectrogram::Strip;

use serde::Serialize;
use sounder_core::buffer::AudioBuffer;

use super::pictures::Rgb;

/// The size of the spectrum frames.
const FFT_SIZE: usize = 4_096;

/// The number of rows of the spectrogram data, on a log frequency axis.
const LOG_BINS: usize = 240;

/// The scale of the text in the pictures.
const SCALE: usize = 2;

/// The color of the locators.
const LOCATOR: Rgb = [250, 210, 60];

/// The level of one third-octave band.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ThirdOctave {
    /// The center frequency in Hz.
    pub hz: f64,
    /// The mean level in dB, where a full-scale sine is 0 dB.
    pub db: f64,
}

/// The level of one band of [`super::analysis`] in dB.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BandLevel {
    /// The name of the band with its range.
    pub band: String,
    /// The mean level in dB, where a full-scale sine is 0 dB.
    pub db: f64,
}

/// The numbers of one bar.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BarNumbers {
    /// The bar number of the project.
    pub bar: u64,
    /// The name of the section (the last locator), or `None`.
    pub section: Option<String>,
    /// The loudness of the bar in LUFS (without gates).
    pub loudness_lufs: f64,
    /// The highest sample in dBFS.
    pub peak_dbfs: f64,
    /// The peak over the RMS level in dB: small for a dense, limited sound.
    pub crest_db: f64,
    /// The spectral centroid in Hz: high for a bright sound, low for a dark one.
    pub centroid_hz: f64,
    /// The number of transients.
    pub onsets: usize,
}

/// One true peak with its place.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PeakAt {
    /// The place as `bar.beat`.
    pub at: String,
    /// The time in the file in seconds.
    pub seconds: f64,
    /// The true peak in dBTP.
    pub dbtp: f64,
}

/// The stereo image of one band.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct StereoBand {
    /// The band.
    pub band: String,
    /// The side energy in percent of all energy: 0 is mono, 50 is two
    /// different channels, over 50 is out of phase.
    pub width_percent: f64,
    /// The correlation of left and right from -1 to 1 (1 is mono).
    pub correlation: f64,
}

/// The mono check of the low end.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LowEnd {
    /// The correlation under 150 Hz.
    pub correlation: f64,
    /// The side level under 150 Hz against the mid level, in dB.
    pub side_db: f64,
    /// Tells if the low end stays the same on a mono speaker.
    pub mono_safe: bool,
    /// The result for people.
    pub text: String,
}

/// The fine numbers over time of a render.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Detail {
    /// The spectrum in 31 third-octave bands from 20 Hz to 20 kHz.
    pub third_octaves: Vec<ThirdOctave>,
    /// The level of the 7 bands in dB (for differences between renders).
    pub bands_db: Vec<BandLevel>,
    /// The numbers of each bar.
    pub bars: Vec<BarNumbers>,
    /// The highest true peaks, at least 100 ms apart, the highest first.
    pub true_peaks: Vec<PeakAt>,
    /// The stereo width and the correlation in 3 bands.
    pub stereo: Vec<StereoBand>,
    /// The mono check of the low end.
    pub low_end: LowEnd,
}

/// The result of one pass over a buffer: the numbers and the data of the pictures.
#[derive(Debug, Clone)]
pub struct Hearing {
    /// The fine numbers.
    pub detail: Detail,
    seconds: f64,
    /// The power of each spectrum frame in [`LOG_BINS`] log bins.
    frames: Vec<[f32; LOG_BINS]>,
    /// The loudness steps: the K-weighted mean square of each 100 ms.
    steps: Vec<f64>,
    /// The peak of each [`HOP`] frames of the file.
    envelope: Vec<f32>,
    clock: BarClock,
}

/// Give the left and the right channel of a buffer. A mono buffer gives
/// its channel two times.
pub(super) fn stereo(buffer: &AudioBuffer) -> (&[f32], &[f32]) {
    let channels: Vec<&[f32]> = (0..buffer.channel_count().min(2))
        .filter_map(|c| buffer.channel(c))
        .collect();
    match channels.as_slice() {
        [l, r] => (*l, *r),
        [one] => (*one, *one),
        _ => (&[][..], &[][..]),
    }
}

#[cfg(test)]
mod tests;
