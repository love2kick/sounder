//! The calculation: one pass over a file gives the bands, the bars and the stereo image.

use crate::mcp::numbers::round;
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::analysis::k_weighting_coefficients;
use sounder_dsp::fft::{Fft, hann};
use sounder_dsp::loudness::true_peak_windows;
use sounder_dsp::onset;
use sounder_dsp::spectrogram::LogRows;

use super::clock::BarClock;
use super::{
    BandLevel, BarNumbers, Detail, FFT_SIZE, Hearing, LOG_BINS, LowEnd, PeakAt, StereoBand,
    ThirdOctave, stereo,
};

/// The step between two spectrum frames.
pub(super) const HOP: usize = 1_024;

/// The length of one loudness step in seconds (EBU R 128).
pub(super) const STEP_SECONDS: f64 = 0.1;

/// The window of the true-peak search in seconds.
const PEAK_WINDOW_SECONDS: f64 = 0.01;

/// The number of true peaks in the answer.
const TOP_PEAKS: usize = 10;

/// The edges of the 3 stereo bands in Hz.
const STEREO_EDGES: [f64; 2] = [150.0, 2_000.0];

/// The level of silence in dB.
const SILENCE_DB: f64 = -120.0;

/// The 7 bands of [`super::analysis`] with their edges in Hz.
const BANDS: [(&str, f64, f64); 7] = [
    ("sub 20-60 Hz", 20.0, 60.0),
    ("bass 60-250 Hz", 60.0, 250.0),
    ("low mid 250-500 Hz", 250.0, 500.0),
    ("mid 500-2000 Hz", 500.0, 2_000.0),
    ("high mid 2-4 kHz", 2_000.0, 4_000.0),
    ("presence 4-6 kHz", 4_000.0, 6_000.0),
    ("air 6-20 kHz", 6_000.0, 20_000.0),
];

/// Listen to a buffer: compute the fine numbers and keep the picture data.
pub fn listen(buffer: &AudioBuffer, clock: BarClock) -> Hearing {
    let sound = Sound::new(buffer);
    let bars = clock.bars(sound.seconds());
    let spectrum = spectrum_pass(&sound, &bars);
    let steps = loudness_steps(sound.left, sound.right, sound.rate);
    let onsets = onset::transients(buffer, 0.5);
    let bar_numbers = bars
        .iter()
        .enumerate()
        .filter_map(|(i, (bar, start))| {
            let end = bars.get(i + 1).map_or(sound.seconds(), |(_, at)| *at);
            let levels = sound.bar_levels((*start, end), &steps)?;
            let (num, den) = spectrum.bar_centroids.get(i).copied().unwrap_or((0.0, 0.0));
            Some(BarNumbers {
                bar: *bar,
                section: clock.section(start.max(0.0)).map(str::to_owned),
                loudness_lufs: levels.loudness_lufs,
                peak_dbfs: levels.peak_dbfs,
                crest_db: levels.crest_db,
                centroid_hz: if den > 0.0 { (num / den).round() } else { 0.0 },
                onsets: onsets
                    .iter()
                    .filter(|f| levels.frames.contains(&(**f as usize)))
                    .count(),
            })
        })
        .collect();
    let envelope = sound
        .left
        .chunks(HOP)
        .zip(sound.right.chunks(HOP))
        .map(|(l, r)| l.iter().chain(r).fold(0.0_f32, |p, x| p.max(x.abs())))
        .collect();
    Hearing {
        detail: Detail {
            third_octaves: spectrum.third_octaves,
            bands_db: spectrum.bands_db,
            bars: bar_numbers,
            true_peaks: highest_peaks(&sound, &clock),
            stereo: spectrum.stereo,
            low_end: spectrum.low_end,
        },
        seconds: sound.seconds(),
        frames: spectrum.frames,
        steps,
        envelope,
        clock,
    }
}

/// The two channels of a buffer with the same length.
pub(super) struct Sound<'a> {
    left: &'a [f32],
    right: &'a [f32],
    rate: f64,
}

impl<'a> Sound<'a> {
    pub(super) fn new(buffer: &'a AudioBuffer) -> Self {
        let (left, right) = stereo(buffer);
        let frames = left.len().min(right.len());
        Self {
            left: &left[..frames],
            right: &right[..frames],
            rate: f64::from(buffer.sample_rate()),
        }
    }

    fn frames(&self) -> usize {
        self.left.len()
    }

    fn seconds(&self) -> f64 {
        self.frames() as f64 / self.rate
    }

    /// Give the levels of a bar from `start` to `end` seconds, or `None` for a bar without a
    /// frame. `steps` has the loudness steps of the sound.
    fn bar_levels(&self, (start, end): (f64, f64), steps: &[f64]) -> Option<BarLevels> {
        let (a, b) = (
            ((start.max(0.0)) * self.rate) as usize,
            ((end * self.rate) as usize).min(self.frames()),
        );
        if b <= a {
            return None;
        }
        let (peak, square) = self.left[a..b]
            .iter()
            .chain(&self.right[a..b])
            .fold((0.0_f32, 0.0_f64), |(p, s), x| {
                (p.max(x.abs()), s + f64::from(*x) * f64::from(*x))
            });
        let rms = (square / (2 * (b - a)) as f64).sqrt();
        let energy: Vec<f64> = steps
            .iter()
            .enumerate()
            .filter(|(k, _)| {
                let mid = (*k as f64 + 0.5) * STEP_SECONDS;
                mid >= start && mid < end
            })
            .map(|(_, e)| *e)
            .collect();
        let mean = energy.iter().sum::<f64>() / energy.len().max(1) as f64;
        Some(BarLevels {
            frames: a..b,
            loudness_lufs: if energy.is_empty() {
                SILENCE_DB
            } else {
                lufs(mean)
            },
            peak_dbfs: db_of(f64::from(peak)),
            crest_db: if rms > 0.0 {
                round(20.0 * (f64::from(peak) / rms).log10(), 1)
            } else {
                0.0
            },
        })
    }
}

/// The levels of a bar.
struct BarLevels {
    /// The frames of the bar.
    frames: std::ops::Range<usize>,
    loudness_lufs: f64,
    peak_dbfs: f64,
    crest_db: f64,
}

/// Give the highest true peaks, at least 100 ms apart.
fn highest_peaks(sound: &Sound<'_>, clock: &BarClock) -> Vec<PeakAt> {
    let window = ((PEAK_WINDOW_SECONDS * sound.rate) as usize).max(1);
    let peaks = true_peak_windows(sound.left, sound.right, window);
    let mut order: Vec<usize> = (0..peaks.len()).collect();
    order.sort_by(|a, b| peaks[*b].total_cmp(&peaks[*a]));
    let mut chosen: Vec<usize> = Vec::new();
    let apart = (0.1 / PEAK_WINDOW_SECONDS) as usize;
    for i in order {
        if chosen.len() == TOP_PEAKS || peaks[i] <= 0.0 {
            break;
        }
        if chosen.iter().all(|c| c.abs_diff(i) >= apart) {
            chosen.push(i);
        }
    }
    chosen
        .into_iter()
        .map(|i| {
            let at = i as f64 * window as f64 / sound.rate;
            PeakAt {
                at: clock.place(at),
                seconds: round(at, 3),
                dbtp: db_of(f64::from(peaks[i])),
            }
        })
        .collect()
}

/// The results of the spectrum pass.
pub(super) struct Spectrum {
    third_octaves: Vec<ThirdOctave>,
    bands_db: Vec<BandLevel>,
    stereo: Vec<StereoBand>,
    low_end: LowEnd,
    pub(super) frames: Vec<[f32; LOG_BINS]>,
    /// The centroid sums of each bar: the sum of frequency × power and of power.
    bar_centroids: Vec<(f64, f64)>,
}

/// The sums of one stereo band.
#[derive(Default, Clone, Copy)]
struct StereoSums {
    mid: f64,
    side: f64,
    cross: f64,
    left: f64,
    right: f64,
}

/// The bands of each FFT bin.
struct BinMap {
    /// The width of a bin in Hz.
    bin_hz: f64,
    /// The centers of the third-octave bands in Hz.
    centers: Vec<f64>,
    /// The third-octave band of each bin, or `None` outside the range.
    third_of: Vec<Option<usize>>,
    /// The band of [`BANDS`] of each bin, or `None` outside the range.
    band_of: Vec<Option<usize>>,
    /// For a third-octave band without a bin: the bin under its center, the weight of the
    /// next bin and the width of the band in bins.
    third_between: Vec<Option<(usize, f32, f64)>>,
}

impl BinMap {
    fn new(rate: f64) -> Self {
        let bin_hz = rate / FFT_SIZE as f64;
        let half = FFT_SIZE / 2;
        let centers = third_octave_centers();
        let edge = 2f64.powf(1.0 / 6.0);
        let third_of: Vec<Option<usize>> = (0..half)
            .map(|k| {
                let f = k as f64 * bin_hz;
                centers.iter().position(|c| f >= c / edge && f < c * edge)
            })
            .collect();
        let band_of = (0..half)
            .map(|k| {
                let f = k as f64 * bin_hz;
                BANDS
                    .iter()
                    .position(|(_, low, high)| f >= *low && f < *high)
            })
            .collect();
        // A low third-octave band can be narrower than one FFT bin: it takes the
        // power density between its two nearest bins, times its width.
        let third_between = centers
            .iter()
            .enumerate()
            .map(|(t, center)| {
                (!third_of.contains(&Some(t))).then(|| {
                    let width = (center * edge - center / edge) / bin_hz;
                    let position = center / bin_hz;
                    let k = (position.floor() as usize).clamp(1, half - 2);
                    (k, (position - k as f64).clamp(0.0, 1.0) as f32, width)
                })
            })
            .collect();
        Self {
            bin_hz,
            centers,
            third_of,
            band_of,
            third_between,
        }
    }
}

/// The power sums of all spectrum frames.
struct Sums {
    third: Vec<f64>,
    band: [f64; BANDS.len()],
    stereo: [StereoSums; 3],
    /// The number of frames.
    count: usize,
}

impl Sums {
    /// Add the spectra of one frame of the left and the right channel. `mids` gets the
    /// power of the mid signal of each bin. Give the centroid sums of the frame.
    fn add(&mut self, map: &BinMap, left: &Bins, right: &Bins, mids: &mut [f32]) -> (f64, f64) {
        let (mut num, mut den) = (0.0, 0.0);
        for (k, power) in mids.iter_mut().enumerate().take(FFT_SIZE / 2).skip(1) {
            let (a, b, c, d) = (
                f64::from(left.re[k]),
                f64::from(left.im[k]),
                f64::from(right.re[k]),
                f64::from(right.im[k]),
            );
            let mid = ((a + c) * (a + c) + (b + d) * (b + d)) / 4.0;
            let side = ((a - c) * (a - c) + (b - d) * (b - d)) / 4.0;
            let f = k as f64 * map.bin_hz;
            if let Some(t) = map.third_of[k] {
                self.third[t] += mid;
            }
            if let Some(t) = map.band_of[k] {
                self.band[t] += mid;
            }
            *power = mid as f32;
            num += f * mid;
            den += mid;
            let s = &mut self.stereo[STEREO_EDGES.iter().filter(|e| f >= **e).count()];
            s.mid += mid;
            s.side += side;
            s.cross += a * c + b * d;
            s.left += a * a + b * b;
            s.right += c * c + d * d;
        }
        for (t, between) in map.third_between.iter().enumerate() {
            if let Some((k, w, width)) = between {
                self.third[t] += f64::from(mids[*k] * (1.0 - w) + mids[k + 1] * w) * width;
            }
        }
        self.count += 1;
        (num, den)
    }

    /// Give the mean levels of the third octaves (with their centers) and of the bands.
    fn levels(&self, centers: &[f64]) -> (Vec<ThirdOctave>, Vec<BandLevel>) {
        // A full-scale sine of the Hann window gives a power sum of 3 N² / 32.
        let reference = 3.0 * (FFT_SIZE * FFT_SIZE) as f64 / 32.0 * self.count.max(1) as f64;
        let level = |power: f64| db_of_power(power / reference);
        let third_octaves = centers
            .iter()
            .zip(&self.third)
            .map(|(hz, p)| ThirdOctave {
                hz: round(*hz, 0),
                db: level(*p),
            })
            .collect();
        let bands_db = BANDS
            .iter()
            .zip(self.band)
            .map(|((name, ..), p)| BandLevel {
                band: (*name).to_owned(),
                db: level(p),
            })
            .collect();
        (third_octaves, bands_db)
    }

    /// Give the width and the correlation of the three stereo bands.
    fn stereo_bands(&self) -> Vec<StereoBand> {
        ["low under 150 Hz", "mid 150 Hz-2 kHz", "high over 2 kHz"]
            .iter()
            .zip(self.stereo)
            .map(|(name, s)| StereoBand {
                band: (*name).to_owned(),
                width_percent: if s.mid + s.side > 0.0 {
                    round(100.0 * s.side / (s.mid + s.side), 1)
                } else {
                    0.0
                },
                correlation: correlation(s),
            })
            .collect()
    }
}

/// The spectrum of one frame of a channel.
struct Bins {
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Bins {
    fn new() -> Self {
        Self {
            re: vec![0.0; FFT_SIZE],
            im: vec![0.0; FFT_SIZE],
        }
    }

    /// Transform the frame of `samples` at `start` with the window. The end of the samples
    /// is silent.
    fn transform(&mut self, fft: &Fft, window: &[f32], samples: &[f32], start: usize) {
        for (i, w) in window.iter().enumerate() {
            self.re[i] = samples.get(start + i).copied().unwrap_or(0.0) * w;
        }
        self.im.fill(0.0);
        fft.forward(&mut self.re, &mut self.im);
    }
}

/// Make one pass of spectrum frames over a stereo signal.
pub(super) fn spectrum_pass(sound: &Sound<'_>, bars: &[(u64, f64)]) -> Spectrum {
    let fft = Fft::new(FFT_SIZE);
    let window = hann(FFT_SIZE);
    let map = BinMap::new(sound.rate);
    let log_rows = LogRows::new(sound.rate, FFT_SIZE, LOG_BINS);
    let mut sums = Sums {
        third: vec![0.0; map.centers.len()],
        band: [0.0; BANDS.len()],
        stereo: [StereoSums::default(); 3],
        count: 0,
    };
    let mut mids = vec![0.0_f32; FFT_SIZE / 2];
    let (mut left, mut right) = (Bins::new(), Bins::new());
    let mut frames = Vec::new();
    let mut bar_centroids = vec![(0.0_f64, 0.0_f64); bars.len()];
    for start in (0..sound.frames().max(1)).step_by(HOP) {
        left.transform(&fft, &window, sound.left, start);
        right.transform(&fft, &window, sound.right, start);
        let (num, den) = sums.add(&map, &left, &right, &mut mids);
        let mut log = [0.0_f32; LOG_BINS];
        log_rows.fill(&mids, &mut log);
        frames.push(log);
        let center = (start + FFT_SIZE / 2) as f64 / sound.rate;
        if let Some(i) = bars.iter().rposition(|(_, at)| *at <= center)
            && let Some(centroid) = bar_centroids.get_mut(i)
        {
            centroid.0 += num;
            centroid.1 += den;
        }
    }
    let (third_octaves, bands_db) = sums.levels(&map.centers);
    Spectrum {
        third_octaves,
        bands_db,
        stereo: sums.stereo_bands(),
        low_end: low_end(sums.stereo[0]),
        frames,
        bar_centroids,
    }
}

/// Tell if the low end is safe on a mono speaker, from the sums of the lowest stereo band.
fn low_end(low: StereoSums) -> LowEnd {
    let correlation = correlation(low);
    let side_db = if low.mid > 0.0 {
        round(10.0 * (low.side.max(1e-30) / low.mid).log10(), 1)
    } else {
        SILENCE_DB
    };
    let mono_safe = correlation >= 0.8 && side_db <= -12.0;
    LowEnd {
        correlation,
        side_db,
        mono_safe,
        text: if low.mid + low.side <= 0.0 {
            "No low end.".to_owned()
        } else if mono_safe {
            "The low end is mono-safe.".to_owned()
        } else {
            "The low end is wide or out of phase: it can get weak on a mono speaker or a club \
             system. Make the bass and the kick mono under 150 Hz."
                .to_owned()
        },
    }
}

/// Give the correlation of the sums of a band from -1 to 1. Silence gives 1.
fn correlation(s: StereoSums) -> f64 {
    if s.left * s.right <= 0.0 {
        return 1.0;
    }
    round(s.cross / (s.left * s.right).sqrt(), 2)
}

/// Give the K-weighted mean square of each 100 ms of a stereo signal: the
/// sum of both channels, as in BS.1770.
fn loudness_steps(left: &[f32], right: &[f32], rate: f64) -> Vec<f64> {
    let [shelf, high] = k_weighting_coefficients(rate);
    let step = ((STEP_SECONDS * rate) as usize).max(1);
    let mut filters = [[[0.0_f64; 4]; 2]; 2];
    let mut steps = Vec::new();
    let (mut sum, mut n) = (0.0_f64, 0_usize);
    for (l, r) in left.iter().zip(right) {
        for (channel, x) in [*l, *r].into_iter().enumerate() {
            let mut y = f64::from(x);
            for (stage, c) in [shelf, high].iter().enumerate() {
                let s = &mut filters[channel][stage];
                let out = c[0] * y + c[1] * s[0] + c[2] * s[1] - c[3] * s[2] - c[4] * s[3];
                *s = [y, s[0], out, s[2]];
                y = out;
            }
            sum += y * y;
        }
        n += 1;
        if n == step {
            steps.push(sum / n as f64);
            sum = 0.0;
            n = 0;
        }
    }
    if n > 0 {
        steps.push(sum / n as f64);
    }
    steps
}

/// Give the centers of the 31 third-octave bands from 20 Hz to 20 kHz.
fn third_octave_centers() -> Vec<f64> {
    (-17..=13)
        .map(|n| 1_000.0 * 2f64.powf(f64::from(n) / 3.0))
        .collect()
}

/// Give the loudness of a mean square in LUFS.
pub(super) fn lufs(mean_square: f64) -> f64 {
    if mean_square <= 0.0 {
        SILENCE_DB
    } else {
        round(-0.691 + 10.0 * mean_square.log10(), 1)
    }
}

/// Give a gain in dB, with [`SILENCE_DB`] for silence.
fn db_of(gain: f64) -> f64 {
    if gain <= 0.0 {
        SILENCE_DB
    } else {
        round((20.0 * gain.log10()).max(SILENCE_DB), 1)
    }
}

/// Give a power ratio in dB, with [`SILENCE_DB`] for silence.
fn db_of_power(power: f64) -> f64 {
    if power <= 0.0 {
        SILENCE_DB
    } else {
        round((10.0 * power.log10()).max(SILENCE_DB), 1)
    }
}
