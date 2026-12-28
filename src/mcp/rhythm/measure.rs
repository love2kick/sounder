//! The numbers of the hits of a sound: their times, punch and timing, the level of a ducked part
//! at the kicks, and the hits that belong to an effect sound.

use crate::mcp::numbers::r1;
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::onset;

use crate::mcp::checks::{level_at, mono};
use crate::mcp::hearing::BarClock;

/// The length of the head of a hit in seconds.
const HEAD: f64 = 0.03;

/// The longest body of a hit in seconds.
const BODY: f64 = 0.15;

/// The shortest hit with a punch value in seconds: the head and a short body.
const MIN_HIT: f64 = 0.06;

/// The rise in dB of the level just before a hit over the level 250 ms
/// earlier from which the hit ends a build (a reverse cymbal, a riser).
const BUILD_DB: f64 = 6.0;

/// The level in dB under the head of a hit down to which the last 10 ms
/// before it count as a part of the same sound: the hit has no jump.
const BUILD_GAP_DB: f64 = 6.0;

/// The time in ms to 90 % of the peak (in 500 ms, at most to the next
/// hit) from which a hit swells: an FX sound, not a drum hit.
const SWELL_MS: f64 = 80.0;

/// The largest gap in seconds between a hit of a MIDI part and a note
/// start: a hit farther from all note starts is a part of a longer sound.
const NOTE_HIT: f64 = 0.04;

/// The swing in percent that differs from straight (50 %).
pub(super) const SWING_MIN: f64 = 3.0;

/// The fewest hits on the even and on the odd 1/16 steps for a swing value.
const MIN_SWING_HITS: usize = 8;

/// Give the times of the hits of a buffer in seconds.
pub(in crate::mcp) fn hits(buffer: &AudioBuffer, signal: &[f32]) -> Vec<f64> {
    let rate = f64::from(buffer.sample_rate());
    let frames = onset::transients(buffer, 0.5);
    // A transient can be a small rise (an echo, a burst) just before the
    // hit: the hit starts where the level first reaches a quarter of the
    // peak of the 50 ms after the transient.
    let window = (rate * 0.05) as usize;
    let mut hits: Vec<f64> = frames
        .iter()
        .enumerate()
        .map(|(k, frame)| {
            let a = (*frame as usize).min(signal.len());
            let end = frames.get(k + 1).map_or(a + window, |f| *f as usize);
            let part = &signal[a..end.min(a + window).min(signal.len())];
            let top = part.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
            let start = part.iter().position(|x| x.abs() >= 0.25 * top).unwrap_or(0);
            (a + start) as f64 / rate
        })
        .collect();
    // The first frame is never a transient: a loud start of the render is a hit.
    let peak = signal.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
    let opening = signal
        .iter()
        .take((rate * 0.005) as usize)
        .fold(0.0_f32, |m, x| m.max(x.abs()));
    if peak > 0.0 && opening > 0.25 * peak && hits.first().is_none_or(|t| *t >= 0.05) {
        hits.insert(0, 0.0);
    }
    hits
}

/// The punch of one hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::mcp) struct Punch {
    /// The level of the first 30 ms against the body in dB.
    pub head_db: f64,
    /// The peak against the RMS level of the hit in dB.
    pub crest_db: f64,
    /// The time from 10 % to 90 % of the peak in ms.
    pub attack_ms: f64,
}

/// Give the punch of the hit at `at` seconds, or `None` if the next hit
/// comes too soon or the hit is silent.
pub(in crate::mcp) fn punch(
    signal: &[f32],
    rate: f64,
    at: f64,
    next: Option<f64>,
) -> Option<Punch> {
    let length = signal.len() as f64 / rate;
    let end = (at + BODY).min(next.unwrap_or(f64::MAX)).min(length);
    if end - at < MIN_HIT {
        return None;
    }
    let (a, b) = ((at * rate) as usize, (end * rate) as usize);
    let part = &signal[a.min(signal.len())..b.min(signal.len())];
    let peak = part.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
    let whole = level_at(signal, rate, at, end);
    if peak <= 0.0 || whole < -90.0 {
        return None;
    }
    let head = level_at(signal, rate, at, at + HEAD);
    let body = level_at(signal, rate, at + HEAD, end);
    // The attack looks at the first 50 ms: a long body can have its peak later.
    let attack = &part[..part.len().min((0.05 * rate) as usize)];
    let top = attack.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
    let first = |share: f32| attack.iter().position(|x| x.abs() >= share * top);
    let attack_ms = match (first(0.1), first(0.9)) {
        (Some(low), Some(high)) => high.saturating_sub(low) as f64 / rate * 1_000.0,
        _ => 0.0,
    };
    Some(Punch {
        head_db: r1((head - body).min(40.0)),
        crest_db: r1(20.0 * f64::from(peak).log10() - whole),
        attack_ms: r1(attack_ms),
    })
}

/// The timing of the hits of a part against the 1/16 grid.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Timing {
    /// The mean offset in ms of the hits on the grid: positive is late.
    pub mean_ms: f64,
    /// The standard deviation of the offsets in ms.
    pub spread_ms: f64,
    /// The swing in percent (50 is straight), or `None` without enough hits
    /// on the even and the odd steps.
    pub swing: Option<f64>,
    /// The offset of each hit in ms after the swing, or `None` for a hit off
    /// the 1/16 grid.
    pub offsets_ms: Vec<Option<f64>>,
}

impl Timing {
    /// Give the number of hits off the 1/16 grid.
    pub fn off_grid(&self) -> usize {
        self.offsets_ms.iter().filter(|o| o.is_none()).count()
    }
}

/// Give the median of values, or 0 for none.
pub(super) fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// Give the timing of hits at the times `hits` in seconds. A hit more than
/// a quarter of a 1/16 step away from the median offset is off the grid (a
/// 1/32 note, a triplet, a roll): it does not count in the mean. A hit near
/// a note start of `notes` (in seconds) off the 1/16 grid is on its written
/// place: its offset is from that note (D103).
pub(super) fn timing(hits: &[f64], clock: &BarClock, notes: &[f64]) -> Timing {
    let sixteenth = f64::from(TICKS_PER_QUARTER) / 4.0;
    // Each hit: on an odd step, its offset and the length of a 1/16 step.
    let mut steps: Vec<(bool, f64, f64)> = hits
        .iter()
        .map(|t| {
            let (n, at, length) = clock.nearest_step(*t, sixteenth);
            (n.rem_euclid(2) == 1, t - at, length)
        })
        .collect();
    let even: Vec<f64> = steps.iter().filter(|s| !s.0).map(|s| s.1).collect();
    let odd: Vec<f64> = steps.iter().filter(|s| s.0).map(|s| s.1).collect();
    let mut swing = None;
    if even.len() >= MIN_SWING_HITS && odd.len() >= MIN_SWING_HITS {
        let shift = median(odd) - median(even);
        let eighth = 2.0 * median(steps.iter().map(|s| s.2).collect());
        let percent = 50.0 + 100.0 * shift / eighth;
        if (percent - 50.0).abs() >= SWING_MIN {
            for step in steps.iter_mut().filter(|s| s.0) {
                step.1 -= shift;
            }
        }
        swing = Some(r1(percent));
    }
    let center = median(steps.iter().map(|s| s.1).collect());
    let offsets: Vec<Option<f64>> = steps
        .iter()
        .zip(hits)
        .map(|((_, offset, length), t)| {
            if (offset - center).abs() <= length / 4.0 {
                return Some(offset * 1_000.0);
            }
            let written = notes
                .iter()
                .map(|s| t - s)
                .min_by(|a, b| a.abs().total_cmp(&b.abs()))?;
            ((written - center).abs() <= length / 4.0).then_some(written * 1_000.0)
        })
        .collect();
    let (mean, spread) = mean_spread(offsets.iter().flatten().copied());
    Timing {
        mean_ms: mean,
        spread_ms: spread,
        swing,
        offsets_ms: offsets.iter().map(|o| o.map(r1)).collect(),
    }
}

/// Give the mean and the standard deviation of values, rounded.
pub(super) fn mean_spread(values: impl Iterator<Item = f64> + Clone) -> (f64, f64) {
    let count = values.clone().count().max(1) as f64;
    let mean = values.clone().sum::<f64>() / count;
    let variance = values.map(|v| (v - mean) * (v - mean)).sum::<f64>() / count;
    (r1(mean), r1(variance.sqrt()))
}

/// The level of a ducked part at one kick and between it and the next kick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::mcp) struct Duck {
    /// The time of the kick in seconds.
    pub at: f64,
    /// The RMS level in the 60 ms after the kick in dB.
    pub on_db: f64,
    /// The RMS level in the 60 ms around the middle of the kicks in dB.
    pub between_db: f64,
}

/// Give the level of `signal` at each kick of `kicks` (seconds) and between
/// it and the next kick. Kicks closer than 150 ms or farther than 1.5 s, and
/// places where the part is silent, do not count.
pub(in crate::mcp) fn ducks(signal: &[f32], rate: f64, kicks: &[f64]) -> Vec<Duck> {
    kicks
        .windows(2)
        .filter_map(|pair| {
            let gap = pair[1] - pair[0];
            if !(0.15..1.5).contains(&gap) {
                return None;
            }
            let middle = pair[0] + gap / 2.0 - 0.03;
            let duck = Duck {
                at: pair[0],
                on_db: level_at(signal, rate, pair[0], pair[0] + 0.06),
                between_db: level_at(signal, rate, middle, middle + 0.06),
            };
            (duck.on_db >= -90.0 || duck.between_db >= -90.0).then_some(duck)
        })
        .collect()
}

/// Give the mean punch of the hits in each bar of `bars` (bar numbers), from
/// a render that starts at the place of `clock`.
pub(in crate::mcp) fn punch_by_bar(
    buffer: &AudioBuffer,
    clock: &BarClock,
    bars: &[u64],
) -> Vec<Option<f64>> {
    let signal = mono(buffer);
    let rate = f64::from(buffer.sample_rate());
    let times = hits(buffer, &signal);
    let mut sums = vec![(0.0, 0_usize); bars.len()];
    for (k, at) in times.iter().enumerate() {
        let Some(p) = punch(&signal, rate, *at, times.get(k + 1).copied()) else {
            continue;
        };
        if let Some(i) = bars.iter().position(|b| *b == clock.position(*at).bar) {
            sums[i].0 += p.head_db;
            sums[i].1 += 1;
        }
    }
    sums.into_iter()
        .map(|(sum, n)| (n > 0).then(|| r1(sum / n as f64)))
        .collect()
}

/// Tell if the level jumps at the hit at `at` seconds: the last 10 ms
/// before it are more than [`BUILD_GAP_DB`] under its head.
pub(super) fn jumps(signal: &[f32], rate: f64, at: f64) -> bool {
    level_at(signal, rate, at - 0.01, at) <= level_at(signal, rate, at, at + HEAD) - BUILD_GAP_DB
}

/// Tell if the hit at `at` seconds ends a build: the level rises into it
/// with no jump at the hit (a reverse cymbal, a riser).
fn ends_build(signal: &[f32], rate: f64, at: f64) -> bool {
    let before = level_at(signal, rate, at - 0.01, at);
    let earlier = level_at(signal, rate, at - 0.3, at - 0.25);
    before > earlier + BUILD_DB && !jumps(signal, rate, at)
}

/// Tell if the hit at `at` seconds swells slowly to its peak before the
/// next hit with a jump at `next`.
fn swells(signal: &[f32], rate: f64, at: f64, next: Option<f64>) -> bool {
    let end = (at + 0.5).min(next.unwrap_or(f64::MAX));
    let a = ((at * rate) as usize).min(signal.len());
    let part = &signal[a..((end * rate) as usize).clamp(a, signal.len())];
    let top = part.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
    top > 0.0
        && part
            .iter()
            .position(|x| x.abs() >= 0.9 * top)
            .is_some_and(|p| p as f64 / rate * 1_000.0 >= SWELL_MS)
}

/// Tell if the hit at `at` seconds is an FX sound, not a hit on a beat
/// (D117): it swells slowly to its peak, or it has no note start of its
/// MIDI part (`notes`, in seconds) near it: a part of a longer sound such
/// as a reverse cymbal or the tail of an impact. A part without notes (an
/// audio track) has FX hits at the end of a build. FX hits do not count in
/// the timing and the flams.
pub(super) fn is_fx_hit(
    signal: &[f32],
    rate: f64,
    at: f64,
    next: Option<f64>,
    notes: &[f64],
) -> bool {
    let fx = if notes.is_empty() {
        ends_build(signal, rate, at)
    } else {
        !notes.iter().any(|s| (s - at).abs() <= NOTE_HIT)
    };
    fx || swells(signal, rate, at, next)
}
