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
//! data with the bar lines, the bar numbers and the locators. All functions
//! allocate and take time: run them on a worker thread, never on the audio
//! thread or the window thread.

use serde::Serialize;
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::{MusicalPosition, TempoTimeline};
use sounder_dsp::analysis::k_weighting_coefficients;
use sounder_dsp::fft::{Fft, hann};
use sounder_dsp::loudness::true_peak_windows;
use sounder_dsp::onset;
use sounder_model::Locator;

use super::pictures::{self, Canvas, GRID, Rgb, TEXT};

/// The size of the spectrum frames.
const FFT_SIZE: usize = 4_096;
/// The step between two spectrum frames.
const HOP: usize = 1_024;
/// The number of rows of the spectrogram data, on a log frequency axis.
const LOG_BINS: usize = 240;
/// The lowest and the highest frequency of the pictures and the bands, in Hz.
const LOW_HZ: f64 = 20.0;
const HIGH_HZ: f64 = 20_000.0;
/// The length of one loudness step in seconds (EBU R 128).
const STEP_SECONDS: f64 = 0.1;
/// The window of the true-peak search in seconds.
const PEAK_WINDOW_SECONDS: f64 = 0.01;
/// The number of true peaks in the answer.
const TOP_PEAKS: usize = 10;
/// The edges of the 3 stereo bands in Hz.
const STEREO_EDGES: [f64; 2] = [150.0, 2_000.0];
/// The dB range of the colors of the spectrogram.
const SPECTROGRAM_RANGE_DB: f32 = 80.0;
/// The difference in dB that has the full color in a difference picture.
const DIFFERENCE_RANGE_DB: f32 = 12.0;
/// The loudness at the bottom of the loudness picture, in LUFS.
const LOUDNESS_FLOOR: f64 = -48.0;
/// The level of silence in dB.
const SILENCE_DB: f64 = -120.0;
/// The scale of the text in the pictures.
const SCALE: usize = 2;
/// The color of the locators.
const LOCATOR: Rgb = [250, 210, 60];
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

/// The bar grid of a rendered file: it turns a time in the file into a bar
/// and a beat of the project.
#[derive(Debug, Clone)]
pub struct BarClock {
    timeline: TempoTimeline,
    /// The sample rate of `timeline` and of the file.
    rate: f64,
    /// The samples of the timeline at the file start.
    start_samples: f64,
    /// The locators: the time in the file in seconds and the name.
    locators: Vec<(f64, String)>,
}

impl BarClock {
    /// Make the bar grid of a file that starts at tick `start_tick` of the
    /// project. `timeline` must have the sample rate `rate` of the file.
    pub fn new(timeline: TempoTimeline, rate: f64, start_tick: f64, locators: &[Locator]) -> Self {
        let start_samples = timeline.ticks_to_samples(start_tick);
        let locators = locators
            .iter()
            .map(|l| {
                (
                    (timeline.ticks_to_samples(l.tick) - start_samples) / rate,
                    l.name.clone(),
                )
            })
            .collect();
        Self {
            timeline,
            rate,
            start_samples,
            locators,
        }
    }

    /// Give the position of the time `seconds` in the file.
    pub fn position(&self, seconds: f64) -> MusicalPosition {
        let ticks = self
            .timeline
            .samples_to_ticks(self.start_samples + seconds * self.rate);
        self.timeline.position(ticks.max(0.0))
    }

    /// Give the place of a time as `bar.beat`, for example `17.3`.
    pub fn place(&self, seconds: f64) -> String {
        let p = self.position(seconds);
        format!("{}.{}", p.bar, p.beat)
    }

    /// Give the time in the file in seconds of tick `tick` of the project.
    pub fn seconds_at(&self, tick: f64) -> f64 {
        (self.timeline.ticks_to_samples(tick) - self.start_samples) / self.rate
    }

    /// Give the grid step of `step` ticks nearest to the time `seconds` in
    /// the file: its number from the song start, its time in the file and
    /// its length, both in seconds.
    pub fn nearest_step(&self, seconds: f64, step: f64) -> (i64, f64, f64) {
        let tick = self
            .timeline
            .samples_to_ticks(self.start_samples + seconds * self.rate);
        let n = (tick / step).round();
        let at = self.seconds_at(n * step);
        (n as i64, at, self.seconds_at((n + 1.0) * step) - at)
    }

    /// Give the bars that start before `seconds`: the bar number and its
    /// start in the file in seconds. The first bar can start before 0.
    pub fn bars(&self, seconds: f64) -> Vec<(u64, f64)> {
        let first = self.position(0.0).bar;
        let mut bars = Vec::new();
        for bar in first.. {
            let at = (self.timeline.ticks_to_samples(self.timeline.bar_tick(bar))
                - self.start_samples)
                / self.rate;
            if at >= seconds || bars.len() > 10_000 {
                break;
            }
            bars.push((bar, at));
        }
        bars
    }

    /// The locators that are in the file: the time in seconds and the name.
    pub fn locators(&self, seconds: f64) -> impl Iterator<Item = (f64, &str)> {
        self.locators
            .iter()
            .filter(move |(at, _)| (0.0..seconds).contains(at))
            .map(|(at, name)| (*at, name.as_str()))
    }

    /// Give the name of the section that plays at `seconds`: the last
    /// locator before it, or `None`.
    pub fn section(&self, seconds: f64) -> Option<&str> {
        self.locators
            .iter()
            .filter(|(at, _)| *at <= seconds + 1e-6)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, name)| name.as_str())
    }
}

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

/// Listen to a buffer: compute the fine numbers and keep the picture data.
pub fn listen(buffer: &AudioBuffer, clock: BarClock) -> Hearing {
    let rate = f64::from(buffer.sample_rate());
    let channels: Vec<&[f32]> = (0..buffer.channel_count().min(2))
        .filter_map(|c| buffer.channel(c))
        .collect();
    let (left, right) = match channels.as_slice() {
        [l, r] => (*l, *r),
        [one] => (*one, *one),
        _ => (&[][..], &[][..]),
    };
    let frames = left.len().min(right.len());
    let seconds = frames as f64 / rate;
    let bars = clock.bars(seconds);
    let spectrum = spectrum_pass(left, right, rate, &bars);
    let steps = loudness_steps(left, right, rate);
    let onsets = onset::transients(buffer, 0.5);

    // The numbers of each bar.
    let mut bar_numbers = Vec::new();
    for (i, (bar, start)) in bars.iter().enumerate() {
        let end = bars.get(i + 1).map_or(seconds, |(_, at)| *at);
        let (a, b) = (
            ((start.max(0.0)) * rate) as usize,
            ((end * rate) as usize).min(frames),
        );
        if b <= a {
            continue;
        }
        let (peak, square) = left[a..b]
            .iter()
            .chain(&right[a..b])
            .fold((0.0_f32, 0.0_f64), |(p, s), x| {
                (p.max(x.abs()), s + f64::from(*x) * f64::from(*x))
            });
        let rms = (square / (2 * (b - a)) as f64).sqrt();
        let energy: Vec<f64> = steps
            .iter()
            .enumerate()
            .filter(|(k, _)| {
                let mid = (*k as f64 + 0.5) * STEP_SECONDS;
                mid >= *start && mid < end
            })
            .map(|(_, e)| *e)
            .collect();
        let mean = energy.iter().sum::<f64>() / energy.len().max(1) as f64;
        let (num, den) = spectrum.bar_centroids.get(i).copied().unwrap_or((0.0, 0.0));
        bar_numbers.push(BarNumbers {
            bar: *bar,
            section: clock.section(start.max(0.0)).map(str::to_owned),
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
            centroid_hz: if den > 0.0 { (num / den).round() } else { 0.0 },
            onsets: onsets
                .iter()
                .filter(|f| (a..b).contains(&(**f as usize)))
                .count(),
        });
    }

    // The highest true peaks, at least 100 ms apart.
    let window = ((PEAK_WINDOW_SECONDS * rate) as usize).max(1);
    let peaks = true_peak_windows(&left[..frames], &right[..frames], window);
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
    let true_peaks = chosen
        .into_iter()
        .map(|i| {
            let at = i as f64 * window as f64 / rate;
            PeakAt {
                at: clock.place(at),
                seconds: round(at, 3),
                dbtp: db_of(f64::from(peaks[i])),
            }
        })
        .collect();

    let envelope = left[..frames]
        .chunks(HOP)
        .zip(right[..frames].chunks(HOP))
        .map(|(l, r)| l.iter().chain(r).fold(0.0_f32, |p, x| p.max(x.abs())))
        .collect();

    Hearing {
        detail: Detail {
            third_octaves: spectrum.third_octaves,
            bands_db: spectrum.bands_db,
            bars: bar_numbers,
            true_peaks,
            stereo: spectrum.stereo,
            low_end: spectrum.low_end,
        },
        seconds,
        frames: spectrum.frames,
        steps,
        envelope,
        clock,
    }
}

/// The results of the spectrum pass.
struct Spectrum {
    third_octaves: Vec<ThirdOctave>,
    bands_db: Vec<BandLevel>,
    stereo: Vec<StereoBand>,
    low_end: LowEnd,
    frames: Vec<[f32; LOG_BINS]>,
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

/// Make one pass of spectrum frames over a stereo signal.
fn spectrum_pass(left: &[f32], right: &[f32], rate: f64, bars: &[(u64, f64)]) -> Spectrum {
    let frames = left.len().min(right.len());
    let fft = Fft::new(FFT_SIZE);
    let window = hann(FFT_SIZE);
    let bin_hz = rate / FFT_SIZE as f64;
    let half = FFT_SIZE / 2;
    let centers = third_octave_centers();
    // The band of each FFT bin, or `None` outside the range.
    let third_of: Vec<Option<usize>> = (0..half)
        .map(|k| {
            let f = k as f64 * bin_hz;
            centers.iter().position(|c| {
                let edge = 2f64.powf(1.0 / 6.0);
                f >= c / edge && f < c * edge
            })
        })
        .collect();
    let band_of: Vec<Option<usize>> = (0..half)
        .map(|k| {
            let f = k as f64 * bin_hz;
            BANDS
                .iter()
                .position(|(_, low, high)| f >= *low && f < *high)
        })
        .collect();
    let log_of: Vec<Option<usize>> = (0..half)
        .map(|k| {
            let f = k as f64 * bin_hz;
            (LOW_HZ..HIGH_HZ)
                .contains(&f)
                .then(|| ((f / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln() * LOG_BINS as f64) as usize)
        })
        .map(|b| b.map(|b| b.min(LOG_BINS - 1)))
        .collect();
    // The spectrogram rows show the mean power of their FFT bins. A low row
    // with no bin of its own takes the power between its two nearest bins.
    let mut log_count = [0_usize; LOG_BINS];
    for t in log_of.iter().flatten() {
        log_count[*t] += 1;
    }
    let log_between: Vec<Option<(usize, f32)>> = (0..LOG_BINS)
        .map(|t| {
            (log_count[t] == 0).then(|| {
                let center = LOW_HZ * (HIGH_HZ / LOW_HZ).powf((t as f64 + 0.5) / LOG_BINS as f64);
                let position = center / bin_hz;
                let k = (position.floor() as usize).clamp(1, half - 2);
                (k, (position - k as f64).clamp(0.0, 1.0) as f32)
            })
        })
        .collect();
    // A low third-octave band can be narrower than one FFT bin: it takes the
    // power density between its two nearest bins, times its width.
    let third_between: Vec<Option<(usize, f32, f64)>> = centers
        .iter()
        .enumerate()
        .map(|(t, center)| {
            (!third_of.contains(&Some(t))).then(|| {
                let edge = 2f64.powf(1.0 / 6.0);
                let width = (center * edge - center / edge) / bin_hz;
                let position = center / bin_hz;
                let k = (position.floor() as usize).clamp(1, half - 2);
                (k, (position - k as f64).clamp(0.0, 1.0) as f32, width)
            })
        })
        .collect();
    let mut mids = vec![0.0_f32; half];
    let stereo_of = |f: f64| STEREO_EDGES.iter().filter(|e| f >= **e).count();

    let mut third = vec![0.0_f64; centers.len()];
    let mut band = [0.0_f64; BANDS.len()];
    let mut stereo = [StereoSums::default(); 3];
    let mut log_frames = Vec::new();
    let mut bar_centroids = vec![(0.0_f64, 0.0_f64); bars.len()];
    let mut count = 0_usize;
    let (mut lr, mut li, mut rr, mut ri) = (
        vec![0.0; FFT_SIZE],
        vec![0.0; FFT_SIZE],
        vec![0.0; FFT_SIZE],
        vec![0.0; FFT_SIZE],
    );
    let mut start = 0;
    while start < frames.max(1) {
        for i in 0..FFT_SIZE {
            let w = window[i];
            lr[i] = left.get(start + i).copied().unwrap_or(0.0) * w;
            rr[i] = right.get(start + i).copied().unwrap_or(0.0) * w;
            li[i] = 0.0;
            ri[i] = 0.0;
        }
        fft.forward(&mut lr, &mut li);
        fft.forward(&mut rr, &mut ri);
        let mut log = [0.0_f32; LOG_BINS];
        let (mut num, mut den) = (0.0, 0.0);
        for k in 1..half {
            let (a, b, c, d) = (
                f64::from(lr[k]),
                f64::from(li[k]),
                f64::from(rr[k]),
                f64::from(ri[k]),
            );
            let mid = ((a + c) * (a + c) + (b + d) * (b + d)) / 4.0;
            let side = ((a - c) * (a - c) + (b - d) * (b - d)) / 4.0;
            let f = k as f64 * bin_hz;
            if let Some(t) = third_of[k] {
                third[t] += mid;
            }
            if let Some(t) = band_of[k] {
                band[t] += mid;
            }
            if let Some(t) = log_of[k] {
                log[t] += mid as f32;
            }
            mids[k] = mid as f32;
            num += f * mid;
            den += mid;
            let s = &mut stereo[stereo_of(f)];
            s.mid += mid;
            s.side += side;
            s.cross += a * c + b * d;
            s.left += a * a + b * b;
            s.right += c * c + d * d;
        }
        for (t, between) in third_between.iter().enumerate() {
            if let Some((k, w, width)) = between {
                third[t] += f64::from(mids[*k] * (1.0 - w) + mids[k + 1] * w) * width;
            }
        }
        for (t, value) in log.iter_mut().enumerate() {
            match log_between[t] {
                Some((k, w)) => *value = mids[k] * (1.0 - w) + mids[k + 1] * w,
                None => *value /= log_count[t] as f32,
            }
        }
        let center = (start + FFT_SIZE / 2) as f64 / rate;
        if let Some(i) = bars.iter().rposition(|(_, at)| *at <= center)
            && let Some(sums) = bar_centroids.get_mut(i)
        {
            sums.0 += num;
            sums.1 += den;
        }
        log_frames.push(log);
        count += 1;
        start += HOP;
    }

    // A full-scale sine of the Hann window gives a power sum of 3 N² / 32.
    let reference = 3.0 * (FFT_SIZE * FFT_SIZE) as f64 / 32.0 * count.max(1) as f64;
    let level = |power: f64| db_of_power(power / reference);
    let third_octaves = centers
        .iter()
        .zip(&third)
        .map(|(hz, p)| ThirdOctave {
            hz: round(*hz, 0),
            db: level(*p),
        })
        .collect();
    let bands_db = BANDS
        .iter()
        .zip(band)
        .map(|((name, ..), p)| BandLevel {
            band: (*name).to_owned(),
            db: level(p),
        })
        .collect();
    let names = ["low under 150 Hz", "mid 150 Hz-2 kHz", "high over 2 kHz"];
    let stereo_bands: Vec<StereoBand> = names
        .iter()
        .zip(stereo)
        .map(|(name, s)| StereoBand {
            band: (*name).to_owned(),
            width_percent: if s.mid + s.side > 0.0 {
                round(100.0 * s.side / (s.mid + s.side), 1)
            } else {
                0.0
            },
            correlation: correlation(s),
        })
        .collect();
    let low = stereo[0];
    let low_correlation = correlation(low);
    let side_db = if low.mid > 0.0 {
        round(10.0 * (low.side.max(1e-30) / low.mid).log10(), 1)
    } else {
        SILENCE_DB
    };
    let mono_safe = low_correlation >= 0.8 && side_db <= -12.0;
    let low_end = LowEnd {
        correlation: low_correlation,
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
    };
    Spectrum {
        third_octaves,
        bands_db,
        stereo: stereo_bands,
        low_end,
        frames: log_frames,
        bar_centroids,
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
fn lufs(mean_square: f64) -> f64 {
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

/// Round a value to `places` decimals.
fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}

/// The parts of a picture: the plot area and the margins.
struct Frame {
    left: i64,
    top: i64,
    width: i64,
    height: i64,
}

impl Frame {
    /// Give the x of a time in seconds.
    fn x(&self, seconds: f64, total: f64) -> i64 {
        self.left + (seconds / total.max(1e-9) * self.width as f64).round() as i64
    }
}

impl Hearing {
    /// Draw the spectrogram: time to the right, frequency up on a log axis,
    /// the level as a color (bright is loud), with the bar lines, the bar
    /// numbers and the locators.
    pub fn spectrogram(&self, width: usize, height: usize, title: &str) -> Canvas {
        self.spectrogram_at(width, height, title, self.top_db())
    }

    /// Give the level of the loudest cell of the spectrogram in dB.
    pub fn top_db(&self) -> f32 {
        self.frames
            .iter()
            .flat_map(|f| f.iter())
            .fold(0.0_f32, |m, p| m.max(*p))
            .max(1e-30)
            .log10()
            * 10.0
    }

    /// Draw the spectrogram like [`Self::spectrogram`] with `top_db` at the
    /// top of the color range: spectrograms with one top compare by color.
    pub fn spectrogram_at(&self, width: usize, height: usize, title: &str, top_db: f32) -> Canvas {
        let floor_db = top_db - SPECTROGRAM_RANGE_DB;
        self.frequency_plot(width, height, title, |a, b, bin| {
            let db = 10.0 * self.power(a, b, bin).max(1e-30).log10();
            pictures::heat((db - floor_db) / SPECTROGRAM_RANGE_DB)
        })
    }

    /// Draw the difference spectrogram of two renders of the same range:
    /// `self` minus `other` in dB, orange where `self` is louder, blue where
    /// it is quieter, dark where both are the same or silent.
    pub fn difference_picture(
        &self,
        other: &Hearing,
        width: usize,
        height: usize,
        title: &str,
    ) -> Canvas {
        let floor_db = self.top_db().max(other.top_db()) - SPECTROGRAM_RANGE_DB;
        let (count, other_count) = (self.frames.len().max(1), other.frames.len().max(1));
        let mut canvas = self.frequency_plot(width, height, title, |a, b, bin| {
            // The renders can differ by a frame in length: the columns map by place.
            let (c, d) = (
                a * other_count / count,
                (b * other_count / count).max(a + 1),
            );
            let now = 10.0 * self.power(a, b, bin).max(1e-30).log10();
            let then = 10.0 * other.power(c, d, bin).max(1e-30).log10();
            if now.max(then) < floor_db {
                return pictures::BACKGROUND;
            }
            pictures::diverging((now.max(floor_db) - then.max(floor_db)) / DIFFERENCE_RANGE_DB)
        });
        let legend = format!("ORANGE LOUDER, BLUE QUIETER, FULL COLOR {DIFFERENCE_RANGE_DB} DB");
        canvas.text(
            width as i64 - 12 - pictures::text_width(&legend, 1) as i64,
            10,
            &legend,
            1,
            TEXT,
        );
        canvas
    }

    /// Give the highest power of row `bin` in the frames from `a` to `b`.
    fn power(&self, a: usize, b: usize, bin: usize) -> f32 {
        let count = self.frames.len();
        if count == 0 {
            return 0.0;
        }
        self.frames[a.min(count - 1)..b.clamp(a.min(count - 1) + 1, count)]
            .iter()
            .fold(0.0_f32, |m, f| m.max(f[bin]))
    }

    /// Draw a time and frequency plot with the frequency axis, the bar lines,
    /// the bar numbers and the locators. `cell` gives the color of the frames
    /// from `a` to `b` in spectrogram row `bin`.
    fn frequency_plot(
        &self,
        width: usize,
        height: usize,
        title: &str,
        cell: impl Fn(usize, usize, usize) -> Rgb,
    ) -> Canvas {
        let mut canvas = Canvas::new(width, height);
        let frame = Frame {
            left: 64,
            top: 64,
            width: width as i64 - 64 - 12,
            height: height as i64 - 64 - 34,
        };
        canvas.text(8, 6, title, SCALE, TEXT);
        let count = self.frames.len().max(1);
        for column in 0..frame.width {
            let a = column as usize * count / frame.width as usize;
            let b = ((column as usize + 1) * count / frame.width as usize).max(a + 1);
            for row in 0..frame.height {
                // Row 0 is the top: the highest frequency.
                let bin = ((frame.height - 1 - row) as usize * LOG_BINS / frame.height as usize)
                    .min(LOG_BINS - 1);
                canvas.set(frame.left + column, frame.top + row, cell(a, b, bin));
            }
        }
        // The frequency axis.
        for (hz, text) in [
            (50.0, "50"),
            (100.0, "100"),
            (200.0, "200"),
            (500.0, "500"),
            (1_000.0, "1K"),
            (2_000.0, "2K"),
            (5_000.0, "5K"),
            (10_000.0, "10K"),
        ] {
            let y = frame.top + frame.height
                - ((f64::ln(hz / LOW_HZ) / f64::ln(HIGH_HZ / LOW_HZ)) * frame.height as f64) as i64;
            canvas.hline(frame.left - 4, frame.left - 1, y, TEXT);
            canvas.text(
                frame.left - 6 - pictures::text_width(text, SCALE) as i64,
                y - 7,
                text,
                SCALE,
                TEXT,
            );
        }
        canvas.text(8, frame.top - 22, "HZ", SCALE, TEXT);
        self.bar_lines(&mut canvas, &frame, true);
        canvas
    }

    /// Draw the waveform (the peak of each moment) and under it the
    /// momentary and the short-term loudness in LUFS, with the bar lines,
    /// the bar numbers and the locators.
    pub fn loudness_picture(&self, width: usize, height: usize, title: &str) -> Canvas {
        let mut canvas = Canvas::new(width, height);
        let plot_height = height as i64 - 64 - 34;
        let wave_height = plot_height / 3;
        let wave = Frame {
            left: 64,
            top: 64,
            width: width as i64 - 64 - 12,
            height: wave_height,
        };
        let loud = Frame {
            left: 64,
            top: 64 + wave_height + 10,
            width: width as i64 - 64 - 12,
            height: plot_height - wave_height - 10,
        };
        canvas.text(8, 6, title, SCALE, TEXT);
        // The waveform: the peak of each column, up and down from the middle.
        let count = self.envelope.len().max(1);
        let middle = wave.top + wave.height / 2;
        for column in 0..wave.width {
            let a = column as usize * count / wave.width as usize;
            let b = ((column as usize + 1) * count / wave.width as usize).max(a + 1);
            let peak = self.envelope[a.min(count - 1)..b.min(count)]
                .iter()
                .fold(0.0_f32, |m, p| m.max(*p))
                .min(1.0);
            let h = (f64::from(peak) * (wave.height / 2) as f64) as i64;
            canvas.vline(wave.left + column, middle - h, middle + h, [110, 150, 210]);
        }
        canvas.hline(wave.left, wave.left + wave.width, middle, GRID);
        // The loudness axis.
        let y_of = |lufs: f64| {
            let v = ((lufs - LOUDNESS_FLOOR) / -LOUDNESS_FLOOR).clamp(0.0, 1.0);
            loud.top + loud.height - (v * loud.height as f64) as i64
        };
        for lufs in [-6.0, -12.0, -18.0, -24.0, -30.0, -36.0, -42.0] {
            let y = y_of(lufs);
            canvas.hline(loud.left, loud.left + loud.width, y, GRID);
            let text = format!("{lufs:.0}");
            canvas.text(
                loud.left - 6 - pictures::text_width(&text, SCALE) as i64,
                y - 7,
                &text,
                SCALE,
                TEXT,
            );
        }
        canvas.text(8, loud.top - 2, "LUFS", 1, TEXT);
        // The momentary (400 ms) and the short-term (3 s) loudness.
        for (steps, color) in [(4_usize, [120, 120, 130]), (30, [250, 140, 40])] {
            let mut last: Option<(i64, i64)> = None;
            for k in 0..self.steps.len() {
                let from = (k + 1).saturating_sub(steps);
                let mean = self.steps[from..=k].iter().sum::<f64>() / (k + 1 - from) as f64;
                let value = lufs(mean).max(LOUDNESS_FLOOR);
                let x = loud.x((k as f64 + 1.0) * STEP_SECONDS, self.seconds);
                let point = (x.min(loud.left + loud.width), y_of(value));
                if let Some(previous) = last {
                    canvas.line(previous, point, color);
                    if steps == 30 {
                        canvas.line((previous.0, previous.1 + 1), (point.0, point.1 + 1), color);
                    }
                }
                last = Some(point);
            }
        }
        canvas.text(
            loud.left + 6,
            loud.top + 4,
            "SHORT-TERM",
            SCALE,
            [250, 140, 40],
        );
        canvas.text(
            loud.left + 6 + pictures::text_width("SHORT-TERM ", SCALE) as i64,
            loud.top + 4,
            "MOMENTARY",
            SCALE,
            [150, 150, 160],
        );
        let full = Frame {
            left: wave.left,
            top: wave.top,
            width: wave.width,
            height: plot_height,
        };
        self.bar_lines(&mut canvas, &full, false);
        canvas
    }

    /// Draw the bar lines, the bar numbers above the plot and the locators.
    fn bar_lines(&self, canvas: &mut Canvas, frame: &Frame, over_picture: bool) {
        let bars = self.clock.bars(self.seconds);
        let label_width = pictures::text_width("000", SCALE) as f64 + 10.0;
        let per_bar = frame.width as f64 / bars.len().max(1) as f64;
        let every = [1_u64, 2, 4, 8, 16, 32, 64]
            .into_iter()
            .find(|k| per_bar * *k as f64 >= label_width)
            .unwrap_or(128);
        for (bar, at) in bars {
            if at < 0.0 {
                continue;
            }
            let x = frame.x(at, self.seconds);
            let labelled = (bar - 1) % every == 0;
            let color = if labelled { [150, 150, 160] } else { GRID };
            if over_picture && !labelled {
                // Short ticks only: thin lines over the spectrogram hide it.
                canvas.vline(x, frame.top, frame.top + 6, color);
                canvas.vline(
                    x,
                    frame.top + frame.height - 6,
                    frame.top + frame.height,
                    color,
                );
            } else {
                canvas.vline(x, frame.top, frame.top + frame.height, color);
            }
            let text = bar.to_string();
            // A number that does not fit at the right edge stays away.
            let fits =
                x + pictures::text_width(&text, SCALE) as i64 <= frame.left + frame.width + 8;
            if labelled && fits {
                canvas.text(x + 2, frame.top - 18, &text, SCALE, TEXT);
            }
        }
        for (at, name) in self.clock.locators(self.seconds) {
            let x = frame.x(at, self.seconds);
            canvas.vline(x, frame.top - 2, frame.top + frame.height, LOCATOR);
            canvas.label(x + 3, frame.top + frame.height + 8, name, SCALE, LOCATOR);
        }
    }
}

/// The activity of one track in one bar of the arrangement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Activity {
    /// Nothing plays.
    Rest,
    /// MIDI notes start in the bar: the number of notes.
    Notes(usize),
    /// An audio clip plays in the bar.
    Audio,
    /// A MIDI note from an earlier bar still sounds.
    Held,
}

/// What one track plays in each bar of a range.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackBars {
    /// The track name, with "(muted)" for a muted track.
    pub name: String,
    /// Tells if the track is muted.
    pub muted: bool,
    /// The activity in each bar.
    pub activity: Vec<Activity>,
    /// The note pattern of each bar: the pitch and the 1/16 step of each
    /// note start, sorted.
    pub patterns: Vec<Vec<(u8, u16)>>,
}

/// A row of values under the loudness of a bar picture: one value from 0
/// to 1 for each bar, or `None` for no value.
#[derive(Debug, Clone)]
pub struct Row {
    /// The name at the left.
    pub label: &'static str,
    /// The value of each bar.
    pub values: Vec<Option<f64>>,
    /// The color of the values.
    pub color: Rgb,
}

/// A span of bars with a name in a bar picture: for example a repeat.
#[derive(Debug, Clone)]
pub struct Span {
    /// The index of the first and of the last bar of the span.
    pub bars: (usize, usize),
    /// The name in the span.
    pub label: String,
    /// The color of the span.
    pub color: Rgb,
}

/// The color of the loudness of the bars.
const LOUDNESS_COLOR: Rgb = [250, 140, 40];

/// The columns of a picture with one column for each bar, as in the song
/// map: pictures with the same width put their bars at the same place.
struct BarGrid {
    left: i64,
    plot_width: i64,
    count: i64,
    /// A bar number at each `every` bars.
    every: i64,
}

impl BarGrid {
    /// Make the columns of `count` bars in a picture `width` pixels wide.
    fn new(count: usize, width: usize) -> Self {
        let names = pictures::text_width("MMMMMMMMMMMM", SCALE) as i64 + 16;
        let left = names.min(width as i64 / 3);
        let plot_width = width as i64 - left - 12;
        let count = count.max(1) as i64;
        let label_width = pictures::text_width("000", SCALE) as i64 + 10;
        let every = [1_i64, 2, 4, 8, 16, 32, 64]
            .into_iter()
            .find(|k| plot_width / count * k >= label_width)
            .unwrap_or(128);
        Self {
            left,
            plot_width,
            count,
            every,
        }
    }

    /// Give the x of the left edge of bar column `i`.
    fn x(&self, i: usize) -> i64 {
        self.left + i as i64 * self.plot_width / self.count
    }

    /// Tell if bar number `bar` gets a number and a line.
    fn labelled(&self, bar: u64) -> bool {
        (bar as i64 - 1) % self.every == 0
    }

    /// Draw the bar numbers above `top`.
    fn numbers(&self, canvas: &mut Canvas, bars: &[u64], top: i64) {
        for (i, bar) in bars.iter().enumerate() {
            let x = self.x(i);
            let text = bar.to_string();
            let fits =
                x + pictures::text_width(&text, SCALE) as i64 <= self.left + self.plot_width + 8;
            if self.labelled(*bar) && fits {
                canvas.text(x + 1, top - 18, &text, SCALE, TEXT);
            }
        }
    }

    /// Draw a row of values from `y` with the height `h`: a column from the
    /// bottom for each value.
    fn row(&self, canvas: &mut Canvas, row: &Row, y: i64, h: i64) {
        canvas.text(8, y + h / 2 - 7, row.label, SCALE, TEXT);
        for (i, value) in row.values.iter().enumerate() {
            let Some(v) = value else {
                continue;
            };
            let filled = (v.clamp(0.0, 1.0) * h as f64).round() as i64;
            let (x0, x1) = (self.x(i), self.x(i + 1));
            canvas.fill(
                x0 + 1,
                y + h - filled,
                (x1 - x0 - 1).max(1),
                filled,
                row.color,
            );
        }
        canvas.hline(self.left, self.left + self.plot_width, y + h, [35, 35, 42]);
    }

    /// Draw the bar lines from `top` to `bottom` and the sections (the
    /// locators) under `bottom`.
    fn lines(&self, canvas: &mut Canvas, bars: &[(u64, Option<&str>)], top: i64, bottom: i64) {
        let mut section: Option<&str> = None;
        for (i, (bar, name)) in bars.iter().enumerate() {
            let x = self.x(i);
            if self.labelled(*bar) {
                canvas.vline(x, top, bottom, GRID);
            }
            if *name != section {
                section = *name;
                if let Some(name) = section {
                    canvas.vline(x, top, bottom + 4, LOCATOR);
                    canvas.label(x + 3, bottom + 8, name, SCALE, LOCATOR);
                }
            }
        }
    }
}

/// The height of a row of values in a bar picture.
const ROW_HEIGHT: i64 = 30;

/// Draw the arrangement map: a row for each track and a column for each bar,
/// with the loudness of each bar above, the `rows` of values under it, the
/// bar numbers and the locators.
pub fn map_picture(
    tracks: &[TrackBars],
    bars: &[BarNumbers],
    rows: &[Row],
    width: usize,
    title: &str,
) -> Canvas {
    let row = 22_i64;
    let loud_height = 90_i64;
    let values_height = (ROW_HEIGHT + 6) * rows.len() as i64;
    let height =
        (64 + loud_height + 10 + values_height + row * tracks.len() as i64 + 40).max(200) as usize;
    let mut canvas = Canvas::new(width, height);
    canvas.text(8, 6, title, SCALE, TEXT);
    let grid = BarGrid::new(bars.len(), width);
    let top = 64_i64;
    // The loudness of each bar.
    let loudness = Row {
        label: "LUFS",
        values: bars
            .iter()
            .map(|b| Some((b.loudness_lufs - LOUDNESS_FLOOR) / -LOUDNESS_FLOOR))
            .collect(),
        color: LOUDNESS_COLOR,
    };
    grid.row(&mut canvas, &loudness, top, loud_height);
    let numbers: Vec<u64> = bars.iter().map(|b| b.bar).collect();
    grid.numbers(&mut canvas, &numbers, top);
    let mut y = top + loud_height + 10;
    for values in rows {
        grid.row(&mut canvas, values, y, ROW_HEIGHT);
        y += ROW_HEIGHT + 6;
    }
    let grid_top = y;
    let palette: [Rgb; 6] = [
        [90, 170, 250],
        [120, 220, 120],
        [240, 120, 120],
        [220, 170, 250],
        [250, 200, 90],
        [100, 220, 220],
    ];
    let most = tracks
        .iter()
        .flat_map(|t| t.activity.iter())
        .map(|a| match a {
            Activity::Notes(n) => *n,
            _ => 0,
        })
        .max()
        .unwrap_or(1)
        .max(1);
    for (t, track) in tracks.iter().enumerate() {
        let y = grid_top + t as i64 * row;
        let short: String = track.name.chars().take(12).collect();
        canvas.text(8, y + 4, &short, SCALE, TEXT);
        let color = palette[t % palette.len()];
        for (i, a) in track.activity.iter().enumerate() {
            let (x0, x1) = (grid.x(i), grid.x(i + 1));
            let strength = match a {
                Activity::Rest => continue,
                Activity::Audio => 1.0,
                Activity::Held => 0.3,
                Activity::Notes(n) => 0.35 + 0.65 * (*n as f32 / most as f32).sqrt(),
            };
            let shade = color.map(|c| (f32::from(c) * strength) as u8);
            canvas.fill(x0 + 1, y + 2, (x1 - x0 - 1).max(1), row - 4, shade);
        }
        canvas.hline(
            grid.left,
            grid.left + grid.plot_width,
            y + row - 1,
            [35, 35, 42],
        );
    }
    let bottom = grid_top + row * tracks.len() as i64;
    let sections: Vec<(u64, Option<&str>)> =
        bars.iter().map(|b| (b.bar, b.section.as_deref())).collect();
    grid.lines(&mut canvas, &sections, top, bottom);
    canvas
}

/// Draw a picture with the columns of the song map: the `rows` of values,
/// then one line of `spans` for each list, with the bar numbers and the
/// locators. `bars` has the number and the section of each bar.
pub fn bar_picture(
    bars: &[(u64, Option<&str>)],
    rows: &[(Row, i64)],
    spans: &[(&'static str, Vec<Span>)],
    width: usize,
    title: &str,
) -> Canvas {
    let lane = 22_i64;
    let rows_height: i64 = rows.iter().map(|(_, h)| h + 10).sum();
    let height = (64 + rows_height + lane * spans.len() as i64 + 40).max(160) as usize;
    let mut canvas = Canvas::new(width, height);
    canvas.text(8, 6, title, SCALE, TEXT);
    let grid = BarGrid::new(bars.len(), width);
    let top = 64_i64;
    let numbers: Vec<u64> = bars.iter().map(|(b, _)| *b).collect();
    grid.numbers(&mut canvas, &numbers, top);
    let mut y = top;
    for (row, h) in rows {
        grid.row(&mut canvas, row, y, *h);
        y += h + 10;
    }
    for (label, list) in spans {
        canvas.text(8, y + 4, label, SCALE, TEXT);
        for span in list {
            let (x0, x1) = (grid.x(span.bars.0), grid.x(span.bars.1 + 1));
            canvas.fill(x0 + 1, y + 2, (x1 - x0 - 1).max(1), lane - 4, span.color);
            if pictures::text_width(&span.label, 1) as i64 + 4 <= x1 - x0 {
                canvas.text(x0 + 3, y + 7, &span.label, 1, pictures::BACKGROUND);
            }
        }
        canvas.hline(
            grid.left,
            grid.left + grid.plot_width,
            y + lane - 1,
            [35, 35, 42],
        );
        y += lane;
    }
    grid.lines(&mut canvas, bars, top, y);
    canvas
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use sounder_core::time::TimeSignature;
    use sounder_model::SongModel;

    use super::*;

    const RATE: u32 = 48_000;

    fn clock(locators: &[Locator]) -> BarClock {
        let timeline =
            SongModel::default().timeline(f64::from(RATE), 120.0, TimeSignature::default());
        BarClock::new(timeline, f64::from(RATE), 0.0, locators)
    }

    fn tone(frequency: f32, amplitude: f32, seconds: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .map(|i| amplitude * (2.0 * PI * frequency * i as f32 / RATE as f32).sin())
            .collect()
    }

    #[test]
    fn a_sine_lands_in_its_third_octave_at_its_level() {
        let s = tone(1_000.0, 0.5, 4.0);
        let hearing = listen(&AudioBuffer::new(RATE, vec![s.clone(), s]), clock(&[]));
        let d = &hearing.detail;
        let loudest = d
            .third_octaves
            .iter()
            .max_by(|a, b| a.db.total_cmp(&b.db))
            .unwrap();
        assert_eq!(loudest.hz, 1_000.0);
        assert!((loudest.db + 6.0).abs() < 0.5, "{loudest:?}");
        // 4 s at 120 BPM are 2 bars.
        assert_eq!(d.bars.len(), 2, "{:?}", d.bars);
        assert!(
            (d.bars[0].centroid_hz - 1_000.0).abs() < 30.0,
            "{:?}",
            d.bars[0]
        );
        // A sine has a crest of 3 dB.
        assert!((d.bars[0].crest_db - 3.0).abs() < 0.2, "{:?}", d.bars[0]);
        assert!(d.low_end.mono_safe || d.low_end.text.starts_with("No"));
        assert_eq!(d.stereo[1].correlation, 1.0);
        assert!(d.stereo[1].width_percent < 0.1);
    }

    #[test]
    fn pink_noise_is_flat_in_third_octaves() {
        // Pink noise by the filter of Paul Kellet.
        let mut seed = 1_u32;
        let mut b = [0.0_f32; 3];
        let noise: Vec<f32> = (0..RATE as usize * 6)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let white = (seed >> 8) as f32 / (1 << 24) as f32 * 2.0 - 1.0;
                b[0] = 0.99765 * b[0] + white * 0.099_046;
                b[1] = 0.963 * b[1] + white * 0.296_516_4;
                b[2] = 0.57 * b[2] + white * 1.052_691_3;
                0.05 * (b[0] + b[1] + b[2] + white * 0.1848)
            })
            .collect();
        let hearing = listen(&AudioBuffer::new(RATE, vec![noise]), clock(&[]));
        let mid: Vec<f64> = hearing
            .detail
            .third_octaves
            .iter()
            .filter(|t| (100.0..=10_000.0).contains(&t.hz))
            .map(|t| t.db)
            .collect();
        let (low, high) = mid
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        assert!(high - low < 4.0, "{mid:?}");
    }

    #[test]
    fn clicks_give_onsets_in_their_bars_and_the_peak_place() {
        let mut signal = vec![0.0_f32; RATE as usize * 4];
        // One click on each beat of bar 2 (2 s to 4 s), the last one loudest.
        for (n, start) in [96_000, 120_000, 144_000, 168_000].into_iter().enumerate() {
            let gain = if n == 3 { 0.9 } else { 0.4 };
            for (i, x) in signal[start..start + 600].iter_mut().enumerate() {
                *x = gain * (1.0 - i as f32 / 600.0) * if i % 2 == 0 { 1.0 } else { -1.0 };
            }
        }
        let locators = [Locator {
            tick: 4.0 * 960.0,
            name: "Verse".into(),
        }];
        let hearing = listen(&AudioBuffer::new(RATE, vec![signal]), clock(&locators));
        let d = &hearing.detail;
        assert_eq!(d.bars[0].onsets, 0);
        assert_eq!(d.bars[1].onsets, 4, "{:?}", d.bars);
        assert_eq!(d.bars[1].section.as_deref(), Some("Verse"));
        assert_eq!(d.bars[0].section, None);
        assert_eq!(d.true_peaks[0].at, "2.4", "{:?}", d.true_peaks);
        assert_eq!(d.true_peaks.len(), 4);
    }

    #[test]
    fn a_wide_bass_fails_the_mono_check() {
        let left = tone(60.0, 0.5, 2.0);
        let right: Vec<f32> = left.iter().map(|x| -x).collect();
        let hearing = listen(&AudioBuffer::new(RATE, vec![left, right]), clock(&[]));
        assert!(!hearing.detail.low_end.mono_safe);
        assert!(hearing.detail.low_end.correlation < -0.9);
        assert!(hearing.detail.stereo[0].width_percent > 90.0);
    }

    #[test]
    fn pictures_have_the_size_and_show_the_sound() {
        let s = tone(1_000.0, 0.5, 4.0);
        let hearing = listen(&AudioBuffer::new(RATE, vec![s.clone(), s]), clock(&[]));
        let picture = hearing.spectrogram(800, 400, "Test");
        assert_eq!((picture.width(), picture.height()), (800, 400));
        // The 1 kHz row is bright, a row near 10 kHz is dark.
        let row_of = |hz: f64| {
            let top = 64.0;
            let height = 400.0 - 64.0 - 34.0;
            (top + height - (hz / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln() * height) as usize
        };
        let sum = |c: Rgb| c.iter().map(|v| u32::from(*v)).sum::<u32>();
        let row = row_of(1_000.0);
        let bright = (row - 3..=row + 3)
            .map(|y| sum(picture.get(400, y).unwrap()))
            .max()
            .unwrap();
        let dark = sum(picture.get(400, row_of(12_000.0)).unwrap());
        assert!(bright > 500 && dark < 150, "{bright} {dark}");
        let loudness = hearing.loudness_picture(800, 400, "Test");
        assert_eq!((loudness.width(), loudness.height()), (800, 400));
        assert!(loudness.png().is_ok());
    }
}
