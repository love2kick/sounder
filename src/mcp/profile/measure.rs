//! The sections of a song and their numbers.

use crate::mcp::numbers::r1;
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TimeSignature;
use sounder_dsp::analysis::integrated_loudness;
use sounder_dsp::loudness::LoudnessMeter;
use sounder_model::SongModel;

use super::Kind;
use crate::mcp::checks::{broad_bands, mono, tilt};
use crate::mcp::hearing::{self, BarClock};
use crate::mcp::rhythm;

/// A bar under this loudness in LUFS is silent.
pub(super) const SILENT_LUFS: f64 = -50.0;

/// A bar at most this many LU under the loud bars (the 90th percentile) is loud.
const LOUD_GAP_LU: f64 = 3.0;

/// The shortest section in bars: a shorter run of loud or quiet bars joins
/// the bars around it.
const MIN_RUN_BARS: usize = 4;

/// The tempo of the bar grid of a reference without a clear beat.
const DEFAULT_BPM: f64 = 120.0;

/// The level of silence in dB.
const SILENCE_DB: f64 = -120.0;

/// The numbers of one kind of section in one file.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Numbers {
    kind: Kind,
    pub(super) share_percent: f64,
    pub(super) loudness_lufs: f64,
    pub(super) loudness_range_lu: f64,
    pub(super) punch_db: Option<f64>,
    pub(super) events_per_second: f64,
    pub(super) width_percent: Vec<(String, f64)>,
    pub(super) bands_db: Vec<(String, f64)>,
    pub(super) tone_db: Vec<(f64, f64)>,
}

/// One file measured section by section.
#[derive(Debug, Clone)]
pub(super) struct Measured {
    pub(super) seconds: f64,
    pub(super) loudness_lufs: f64,
    pub(super) loudness_range_lu: f64,
    pub(super) true_peak_dbtp: f64,
    /// The bars: the bar number, the start in seconds and the loudness in LUFS.
    pub(super) bars: Vec<(u64, f64, f64)>,
    /// The sections in time order: the kind and the first and the last bar index.
    pub(super) runs: Vec<(Kind, usize, usize)>,
    /// The numbers of each kind of section that the file has.
    numbers: Vec<Numbers>,
}

impl Measured {
    /// Give the start and the end of the bars `first` to `last` in seconds.
    pub(super) fn span(&self, first: usize, last: usize) -> (f64, f64) {
        let end = self.bars.get(last + 1).map_or(self.seconds, |b| b.1);
        (self.bars[first].1, end)
    }

    /// Give the numbers of a kind of section, or `None`.
    pub(super) fn numbers(&self, kind: Kind) -> Option<&Numbers> {
        self.numbers.iter().find(|n| n.kind == kind)
    }
}

/// Give a level of the loudness meter in dB, with [`SILENCE_DB`] for silence.
pub(super) fn level(value: f32) -> f64 {
    if value.is_finite() {
        r1(f64::from(value).max(SILENCE_DB))
    } else {
        SILENCE_DB
    }
}

/// Give the runs of equal items: the first index and the length of each run.
pub(super) fn runs<T: PartialEq>(items: &[T]) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        match runs.last_mut() {
            Some((start, length)) if items[*start] == *item => *length += 1,
            _ => runs.push((i, 1)),
        }
    }
    runs
}

/// Give the kind of each bar from the loudness of the bars in LUFS. The
/// silent bars at the start and at the end have no kind.
pub(super) fn classify(loudness: &[f64]) -> Vec<Option<Kind>> {
    let sounding = |l: &f64| *l > SILENT_LUFS;
    let (Some(first), Some(last)) = (
        loudness.iter().position(sounding),
        loudness.iter().rposition(sounding),
    ) else {
        return vec![None; loudness.len()];
    };
    let body = &loudness[first..=last];
    let mut sorted = body.to_vec();
    sorted.sort_by(f64::total_cmp);
    let top = sorted[(sorted.len() - 1) * 9 / 10];
    let mut loud: Vec<bool> = body.iter().map(|l| *l >= top - LOUD_GAP_LU).collect();
    // Flip the shortest run under the limit until no run is too short: each
    // flip joins a run with the runs around it.
    loop {
        let all = runs(&loud);
        let short = all
            .iter()
            .filter(|(_, length)| *length < MIN_RUN_BARS)
            .min_by_key(|(_, length)| *length);
        match short {
            Some((start, length)) if all.len() > 1 => {
                for flag in &mut loud[*start..start + length] {
                    *flag = !*flag;
                }
            }
            _ => break,
        }
    }
    let first_loud = loud.iter().position(|l| *l).unwrap_or(0);
    let last_loud = loud.iter().rposition(|l| *l).unwrap_or(loud.len() - 1);
    let mut kinds = vec![None; first];
    kinds.extend(loud.iter().enumerate().map(|(i, l)| {
        Some(if *l || !loud.contains(&true) {
            Kind::Drop
        } else if i < first_loud {
            Kind::Intro
        } else if i > last_loud {
            Kind::Outro
        } else {
            Kind::Break
        })
    }));
    kinds.resize(loudness.len(), None);
    kinds
}

/// Give the bar grid of a reference file: 4/4 bars at its tempo.
pub(super) fn reference_clock(rate: f64, tempo: Option<f64>) -> BarClock {
    let timeline =
        SongModel::default().timeline(rate, tempo.unwrap_or(DEFAULT_BPM), TimeSignature::default());
    BarClock::new(timeline, rate, 0.0, &[])
}

/// Measure a file: the whole sound, the kind of each bar, and the numbers
/// of each kind of section. `clock` is the bar grid of the file.
pub(super) fn measure(buffer: &AudioBuffer, clock: &BarClock) -> Measured {
    let rate = f64::from(buffer.sample_rate());
    let (left, right) = hearing::stereo(buffer);
    let frames = left.len().min(right.len());
    let (left, right) = (&left[..frames], &right[..frames]);
    let seconds = frames as f64 / rate;
    let index = |t: f64| ((t.max(0.0) * rate) as usize).min(frames);
    let grid = clock.bars(seconds);
    let bars: Vec<(u64, f64, f64)> = grid
        .iter()
        .enumerate()
        .map(|(i, (bar, at))| {
            let end = grid.get(i + 1).map_or(seconds, |b| b.1);
            let (a, b) = (index(*at), index(end));
            let lufs = integrated_loudness(&[&left[a..b], &right[a..b]], rate as f32);
            (*bar, at.max(0.0), r1(lufs.max(SILENCE_DB)))
        })
        .collect();
    let kinds = classify(&bars.iter().map(|b| b.2).collect::<Vec<_>>());
    let runs: Vec<(Kind, usize, usize)> = runs(&kinds)
        .into_iter()
        .filter_map(|(start, length)| kinds[start].map(|k| (k, start, start + length - 1)))
        .collect();
    let mut measured = Measured {
        seconds,
        loudness_lufs: SILENCE_DB,
        loudness_range_lu: 0.0,
        true_peak_dbtp: SILENCE_DB,
        bars,
        runs,
        numbers: Vec::new(),
    };
    let whole = LoudnessMeter::measure(left, right, rate as f32);
    measured.loudness_lufs = level(whole.integrated);
    measured.loudness_range_lu = r1(f64::from(whole.range));
    measured.true_peak_dbtp = level(whole.true_peak);
    let sounding: f64 = measured
        .runs
        .iter()
        .map(|(_, a, b)| measured.span(*a, *b))
        .map(|(a, b)| b - a)
        .sum();
    for kind in Kind::ALL {
        // The bars of one kind play one after the other in one buffer.
        let (mut l, mut r) = (Vec::new(), Vec::new());
        for (_, a, b) in measured.runs.iter().filter(|run| run.0 == kind) {
            let (from, to) = measured.span(*a, *b);
            l.extend_from_slice(&left[index(from)..index(to)]);
            r.extend_from_slice(&right[index(from)..index(to)]);
        }
        if l.is_empty() {
            continue;
        }
        let part = AudioBuffer::new(buffer.sample_rate(), vec![l, r]);
        let share = 100.0 * part.frames() as f64 / rate / sounding.max(1e-9);
        measured
            .numbers
            .push(section_numbers(kind, &part, clock.clone(), share));
    }
    measured
}

/// Give the numbers of the sound of one kind of section. `share` is its
/// share of the length in percent.
fn section_numbers(kind: Kind, buffer: &AudioBuffer, clock: BarClock, share: f64) -> Numbers {
    let rate = f64::from(buffer.sample_rate());
    let (left, right) = hearing::stereo(buffer);
    let meter = LoudnessMeter::measure(left, right, rate as f32);
    let hearing = hearing::listen(buffer, clock);
    let signal = mono(buffer);
    let hits = rhythm::hits(buffer, &signal);
    let punches: Vec<f64> = hits
        .iter()
        .enumerate()
        .filter_map(|(k, at)| rhythm::punch(&signal, rate, *at, hits.get(k + 1).copied()))
        .map(|p| p.head_db)
        .collect();
    let seconds = buffer.frames() as f64 / rate;
    let tone = tilt(&hearing);
    Numbers {
        kind,
        share_percent: r1(share),
        loudness_lufs: level(meter.integrated),
        loudness_range_lu: r1(f64::from(meter.range)),
        punch_db: (!punches.is_empty())
            .then(|| r1(punches.iter().sum::<f64>() / punches.len() as f64)),
        events_per_second: r1(hits.len() as f64 / seconds.max(1e-9)),
        width_percent: hearing
            .detail
            .stereo
            .iter()
            .map(|s| (s.band.clone(), s.width_percent))
            .collect(),
        bands_db: broad_bands(&tone),
        tone_db: tone.iter().map(|(hz, db)| (*hz, r1(*db))).collect(),
    }
}
