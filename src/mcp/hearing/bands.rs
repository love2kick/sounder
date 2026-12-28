//! The calculation: one pass over a file gives the bands, the bars and the stereo image.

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
    let rate = f64::from(buffer.sample_rate());
    let (left, right) = stereo(buffer);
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

/// Make one pass of spectrum frames over a stereo signal.
pub(super) fn spectrum_pass(
    left: &[f32],
    right: &[f32],
    rate: f64,
    bars: &[(u64, f64)],
) -> Spectrum {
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
    let log_rows = LogRows::new(rate, FFT_SIZE, LOG_BINS);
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
        log_rows.fill(&mids, &mut log);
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

/// Round a value to `places` decimals.
fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}
