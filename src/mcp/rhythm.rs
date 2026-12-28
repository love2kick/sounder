//! The groove and the punch of the drums: `rhythm_check`, and the punch row
//! of the song map.
//!
//! Each drum part renders alone (a leaf stem from the render cache). A hit is
//! a transient of `sounder_dsp::onset` at the start of its level rise. Its
//! timing is its offset from the nearest 1/16 step of the tempo map. The
//! swing is the place of the hits on the odd 1/16 steps in their 1/8 step
//! (50 % is straight, 67 % is a triplet feel), after the mean offset of the
//! even steps. The punch of a hit is the RMS level of its first 30 ms
//! against the level of its body (30 ms to 150 ms or the next hit). The
//! side-chain depth is the level of a ducked track between two kicks
//! against its level at the kick.

use crate::mcp::numbers::r1;
use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::onset;
use sounder_engine::TrackId;
use sounder_model::{InstrumentModel, TimelineContent, rack::sidechains};

use super::analysis;
use super::checks::{level_at, mono};
use super::ears::{Pictures, Task, cache_folder, cached_export, clock_at, range_of, rate_of};
use super::hearing::BarClock;
use super::music::is_drum_track;
use super::tools::checks::RhythmArgs;
use crate::audio_edit::merge_midi;
use crate::controller::{Controller, Stem};
use crate::project_io::{ExportContent, range_ticks};

/// The length of the head of a hit in seconds.
const HEAD: f64 = 0.03;
/// The longest body of a hit in seconds.
const BODY: f64 = 0.15;
/// The shortest hit with a punch value in seconds: the head and a short body.
const MIN_HIT: f64 = 0.06;
/// The longest gap between two hits of a flam in seconds.
const FLAM: f64 = 0.015;
/// The shortest gap between the hits of two parts that counts as a flam, in
/// seconds: the hit detection has about 1 ms of error, and layers that hit
/// together are not a flam.
const MIN_FLAM_BETWEEN: f64 = 0.003;
/// The largest gap in seconds between the note starts of two parts that
/// play one layered hit.
const LAYER: f64 = 0.001;
/// The mean offset in ms from which a part is late or early.
const OFF_GRID_MS: f64 = 6.0;
/// The spread in ms from which the timing of a part is loose.
const LOOSE_MS: f64 = 6.0;
/// The punch in dB under which a part has no punch, and under which it is soft.
const NO_PUNCH_DB: f64 = 1.5;
const SOFT_DB: f64 = 4.0;
/// The attack time in ms from which an attack is slow.
const SLOW_ATTACK_MS: f64 = 15.0;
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
const SWING_MIN: f64 = 3.0;
/// The fewest hits on the even and on the odd 1/16 steps for a swing value.
const MIN_SWING_HITS: usize = 8;
/// The most hits of a part in its list of the hits farthest from the grid.
const WORST_HITS: usize = 5;

/// Give the times of the hits of a buffer in seconds.
pub(super) fn hits(buffer: &AudioBuffer, signal: &[f32]) -> Vec<f64> {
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
pub(super) struct Punch {
    /// The level of the first 30 ms against the body in dB.
    pub head_db: f64,
    /// The peak against the RMS level of the hit in dB.
    pub crest_db: f64,
    /// The time from 10 % to 90 % of the peak in ms.
    pub attack_ms: f64,
}

/// Give the punch of the hit at `at` seconds, or `None` if the next hit
/// comes too soon or the hit is silent.
pub(super) fn punch(signal: &[f32], rate: f64, at: f64, next: Option<f64>) -> Option<Punch> {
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
fn median(mut values: Vec<f64>) -> f64 {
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
fn mean_spread(values: impl Iterator<Item = f64> + Clone) -> (f64, f64) {
    let count = values.clone().count().max(1) as f64;
    let mean = values.clone().sum::<f64>() / count;
    let variance = values.map(|v| (v - mean) * (v - mean)).sum::<f64>() / count;
    (r1(mean), r1(variance.sqrt()))
}

/// The level of a ducked part at one kick and between it and the next kick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Duck {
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
pub(super) fn ducks(signal: &[f32], rate: f64, kicks: &[f64]) -> Vec<Duck> {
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
pub(super) fn punch_by_bar(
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
fn jumps(signal: &[f32], rate: f64, at: f64) -> bool {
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
fn is_fx_hit(signal: &[f32], rate: f64, at: f64, next: Option<f64>, notes: &[f64]) -> bool {
    let fx = if notes.is_empty() {
        ends_build(signal, rate, at)
    } else {
        !notes.iter().any(|s| (s - at).abs() <= NOTE_HIT)
    };
    fx || swells(signal, rate, at, next)
}

/// The check of one drum part.
#[derive(Debug, Clone, PartialEq)]
struct PartCheck {
    name: String,
    hits: Vec<f64>,
    /// The FX hits: builds, swells and hits with no note, not in the timing
    /// (see [`is_fx_hit`]).
    fx_hits: Vec<f64>,
    timing: Timing,
    /// The median punch values of the hits with a body.
    punch: Option<Punch>,
}

impl PartCheck {
    /// Give the words of the timing.
    fn timing_mark(&self) -> String {
        if self.hits.is_empty() {
            return "no hits".to_owned();
        }
        let t = &self.timing;
        let mut mark = if t.mean_ms >= OFF_GRID_MS {
            "late".to_owned()
        } else if t.mean_ms <= -OFF_GRID_MS {
            "early".to_owned()
        } else {
            "on the grid".to_owned()
        };
        if t.spread_ms >= LOOSE_MS {
            mark.push_str(", loose");
        }
        mark
    }

    /// Give the words of the punch, or `None` without a punch value.
    fn punch_mark(&self) -> Option<&'static str> {
        let p = self.punch?;
        Some(if p.head_db < NO_PUNCH_DB {
            "no punch"
        } else if p.head_db < SOFT_DB {
            "soft"
        } else {
            "punchy"
        })
    }

    /// Give the check of the part for people.
    fn text(&self) -> String {
        if self.hits.is_empty() {
            return format!("{} has no hits in the range.", self.name);
        }
        let t = &self.timing;
        let timing = match self.timing_mark().as_str() {
            "on the grid" => format!(
                "on the grid ({:+} ms, spread {} ms)",
                t.mean_ms, t.spread_ms
            ),
            mark => format!(
                "{mark}: {:+} ms on average, spread {} ms",
                t.mean_ms, t.spread_ms
            ),
        };
        let mut text = format!("{}: {} hits, {timing}", self.name, self.hits.len());
        if let Some(swing) = t.swing.filter(|s| (s - 50.0).abs() >= SWING_MIN) {
            text.push_str(&format!(", swing {swing} %"));
        }
        match t.off_grid() {
            0 => {}
            1 => text.push_str(" (1 hit off the 1/16 grid)"),
            n => text.push_str(&format!(" ({n} hits off the 1/16 grid)")),
        }
        match self.fx_hits.len() {
            0 => {}
            1 => text.push_str(" (1 FX hit is not in the timing: a build, a swell or no note)"),
            n => text.push_str(&format!(
                " ({n} FX hits are not in the timing: builds, swells or no note)"
            )),
        }
        if let (Some(p), Some(mark)) = (self.punch, self.punch_mark()) {
            let words = match mark {
                "no punch" => format!(
                    "has no punch: its first 30 ms are only {} dB over the body",
                    p.head_db
                ),
                mark => format!(
                    "is {mark}: its first 30 ms are {} dB over the body",
                    p.head_db
                ),
            };
            text.push_str(&format!(". It {words}"));
            if p.attack_ms >= SLOW_ATTACK_MS {
                text.push_str(&format!(", with a slow attack of {} ms", p.attack_ms));
            }
        }
        text.push('.');
        text
    }
}

/// Check the hits of one part.
fn check_part(name: String, buffer: &AudioBuffer, clock: &BarClock, notes: &[f64]) -> PartCheck {
    let signal = mono(buffer);
    let rate = f64::from(buffer.sample_rate());
    let all = hits(buffer, &signal);
    let (mut hits, mut fx_hits) = (Vec::new(), Vec::new());
    let jump: Vec<bool> = all.iter().map(|t| jumps(&signal, rate, *t)).collect();
    for (k, at) in all.iter().enumerate() {
        let next = (k + 1..all.len()).find(|j| jump[*j]).map(|j| all[j]);
        if is_fx_hit(&signal, rate, *at, next, notes) {
            fx_hits.push(*at);
        } else {
            hits.push(*at);
        }
    }
    let punches: Vec<Punch> = hits
        .iter()
        .enumerate()
        .filter_map(|(k, at)| punch(&signal, rate, *at, hits.get(k + 1).copied()))
        .collect();
    let punch = (!punches.is_empty()).then(|| Punch {
        head_db: median(punches.iter().map(|p| p.head_db).collect()),
        crest_db: median(punches.iter().map(|p| p.crest_db).collect()),
        attack_ms: median(punches.iter().map(|p| p.attack_ms).collect()),
    });
    PartCheck {
        name,
        timing: timing(&hits, clock, notes),
        hits,
        fx_hits,
        punch,
    }
}

/// Give the flams of the MIDI notes of one part: two note starts less than
/// 15 ms apart. `starts` are the note starts in seconds.
fn note_flams(starts: &[f64]) -> Vec<(f64, f64)> {
    let mut starts = starts.to_vec();
    starts.sort_by(f64::total_cmp);
    starts.dedup_by(|a, b| (*a - *b).abs() < 0.000_5);
    starts
        .windows(2)
        .filter(|w| w[1] - w[0] < FLAM)
        .map(|w| (w[0], w[1] - w[0]))
        .collect()
}

/// Give the flams between the hits of two parts: the hits of `a` with a
/// hit of `b` from 3 ms to 15 ms away, and the gap in seconds (positive if
/// `b` comes later). Two hits whose parts have notes that start together
/// (`notes_a` and `notes_b`, in seconds) are a layer, not a flam: the
/// samples only have attacks of other lengths (D103).
fn part_flams(a: &[f64], b: &[f64], notes_a: &[f64], notes_b: &[f64]) -> Vec<(f64, f64)> {
    let layered = |t: f64| {
        notes_a
            .iter()
            .filter(|s| (t - **s).abs() < FLAM)
            .any(|s| notes_b.iter().any(|u| (s - u).abs() < LAYER))
    };
    a.iter()
        .filter_map(|t| {
            let near = b
                .iter()
                .map(|u| u - t)
                .min_by(|x, y| x.abs().total_cmp(&y.abs()))?;
            ((MIN_FLAM_BETWEEN..FLAM).contains(&near.abs()) && !layered(*t)).then_some((*t, near))
        })
        .collect()
}

/// One track that a side-chain ducks, and the source of the side-chain.
struct Ducked {
    track: TrackId,
    source: TrackId,
}

/// Give the tracks with a device that a side-chain drives, and the source.
fn ducked_tracks(c: &Controller) -> Vec<Ducked> {
    let mut list = Vec::new();
    for track in c.project().tracks() {
        let sources = std::iter::once(&track.devices)
            .chain(
                track
                    .instrument
                    .iter()
                    .flat_map(InstrumentModel::device_lists),
            )
            .flat_map(|devices| sidechains(devices))
            .map(|s| s.track);
        for source in sources {
            if source != track.id && !list.iter().any(|d: &Ducked| d.track == track.id) {
                list.push(Ducked {
                    track: track.id,
                    source,
                });
            }
        }
    }
    list
}

/// Give the drum parts of `rhythm_check`: the tracks of `tracks`, or each
/// drum track that is not a group, not muted and has clips.
fn drum_parts(c: &Controller, tracks: Option<&[u32]>) -> Result<Vec<TrackId>, String> {
    let project = c.project();
    match tracks {
        Some(list) if !list.is_empty() => list
            .iter()
            .map(|n| {
                project
                    .track(TrackId(*n))
                    .map(|t| t.id)
                    .ok_or_else(|| format!("Track {n} does not exist."))
            })
            .collect(),
        _ => {
            let parts: Vec<TrackId> = project
                .tracks()
                .iter()
                .filter(|t| !t.routing.group && !t.channel.mute && !t.clips.is_empty())
                .filter(|t| is_drum_track(t))
                .map(|t| t.id)
                .collect();
            if parts.is_empty() {
                Err(
                    "No drum track found (a drum machine, or a name such as Kick, Snare or \
                     Hats): give the drum tracks in `tracks`."
                        .into(),
                )
            } else {
                Ok(parts)
            }
        }
    }
}

/// Prepare `rhythm_check`: render each drum part and each ducked track alone
/// and check the timing, the swing, the punch, the flams and the side-chain.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn rhythm_check(c: &mut Controller, args: RhythmArgs) -> Result<Task, String> {
    let (range, range_name) = range_of(args.range.as_deref())?;
    crate::mcp::ears::request::check_render_length(c, range, ExportContent::Mix, 0.0)?;
    let parts = drum_parts(c, args.tracks.as_deref())?;
    let ducked = ducked_tracks(c);
    let (start, end) = range_ticks(c.project(), c.settings(), range);
    let clock = clock_at(c, start);
    let tempo = c.settings().tempo;
    // The note starts of each part in seconds, for the flams of the notes.
    let notes: Vec<Vec<f64>> = parts
        .iter()
        .map(|id| {
            let Some(track) = c.project().track(*id) else {
                return Vec::new();
            };
            if !track
                .clips
                .iter()
                .any(|clip| matches!(clip.content, TimelineContent::Midi(_)))
            {
                return Vec::new();
            }
            merge_midi(&track.clips, start, end, tempo)
                .notes()
                .iter()
                .filter(|n| !n.muted)
                .map(|n| clock.seconds_at(start + n.start))
                .collect()
        })
        .collect();
    // Each track renders once: the parts, the ducked tracks and their sources.
    let mut renders: Vec<TrackId> = parts.clone();
    for d in &ducked {
        for id in [d.track, d.source] {
            if !renders.contains(&id) {
                renders.push(id);
            }
        }
    }
    c.store_plugin_states();
    let dir = cache_folder(c)?;
    let settings = *c.settings();
    let mut exports = Vec::new();
    for id in &renders {
        let name = c
            .project()
            .track(*id)
            .map_or_else(String::new, |t| t.name.clone());
        let project = c
            .stem_project(Stem::Track(*id))
            .ok_or_else(|| format!("Track {} does not exist.", id.0))?;
        exports.push((name, cached_export(c, &dir, project, settings, range, 0.0)));
    }
    let options = c.import_options(rate_of(c));
    Ok(Box::new(move || {
        let mut buffers = Vec::new();
        for (name, summary) in crate::mcp::ears::run_exports(exports) {
            let summary = summary?;
            let file = summary.files.first().ok_or("The render gave no file.")?;
            buffers.push((name, analysis::read_file(file, &options)?));
        }
        let checks: Vec<PartCheck> = buffers
            .iter()
            .zip(&notes)
            .map(|((name, buffer), starts)| check_part(name.clone(), buffer, &clock, starts))
            .collect();
        let index = |id: TrackId| renders.iter().position(|r| *r == id);
        let sidechain: Vec<Value> = ducked
            .iter()
            .filter_map(|d| {
                let (name, buffer) = &buffers[index(d.track)?];
                let (source, kick) = &buffers[index(d.source)?];
                let kick_signal = mono(kick);
                let kicks = hits(kick, &kick_signal);
                let rate = f64::from(buffer.sample_rate());
                sidechain_answer(name, source, &ducks(&mono(buffer), rate, &kicks), &clock)
            })
            .collect();
        Ok((
            answer(&checks, &notes, &sidechain, &clock, &range_name),
            Pictures::new(),
        ))
    }))
}

/// Give the side-chain answer of one ducked part, or `None` without enough kicks.
fn sidechain_answer(part: &str, source: &str, ducks: &[Duck], clock: &BarClock) -> Option<Value> {
    if ducks.len() < 4 {
        return None;
    }
    let mut bars: Vec<(u64, f64, usize)> = Vec::new();
    for d in ducks {
        let bar = clock.position(d.at).bar;
        let depth = d.between_db - d.on_db;
        match bars.last_mut() {
            Some(last) if last.0 == bar => {
                last.1 += depth;
                last.2 += 1;
            }
            _ => bars.push((bar, depth, 1)),
        }
    }
    let per_bar: Vec<(u64, f64)> = bars
        .iter()
        .map(|(bar, sum, n)| (*bar, r1(sum / *n as f64)))
        .collect();
    let n = ducks.len() as f64;
    let on = ducks.iter().map(|d| d.on_db).sum::<f64>() / n;
    let depth = r1(ducks.iter().map(|d| d.between_db - d.on_db).sum::<f64>() / n);
    let (low, high) = per_bar.iter().fold((f64::MAX, f64::MIN), |(l, h), (_, d)| {
        (l.min(*d), h.max(*d))
    });
    let text = if on < -60.0 {
        format!("{part} is silent on each hit of {source}: it rests there.")
    } else if depth >= 2.0 {
        format!("{part} ducks {depth} dB on {source} (from {low} to {high} dB in the bars).")
    } else if depth <= -2.0 {
        format!(
            "{part} is {} dB louder on {source}: it hits with it.",
            -depth
        )
    } else {
        format!("{part} keeps its level on {source}: the side-chain does almost nothing.")
    };
    Some(json!({
        "part": part,
        "source": source,
        "depth_db": depth.clamp(-60.0, 60.0),
        "bars": per_bar
            .iter()
            .map(|(bar, d)| json!({ "bar": bar, "depth_db": d.clamp(-60.0, 60.0) }))
            .collect::<Vec<_>>(),
        "text": text,
    }))
}

/// Give the answer of `rhythm_check`.
fn answer(
    checks: &[PartCheck],
    notes: &[Vec<f64>],
    sidechain: &[Value],
    clock: &BarClock,
    range: &str,
) -> Value {
    let mut table = String::from(
        "part | hits | off grid | mean ms | spread ms | swing % | timing | punch dB | crest dB | attack ms | punch\n",
    );
    for check in checks {
        table.push_str(&check.table_row());
    }
    let parts: Vec<Value> = checks.iter().map(|check| check.json(clock)).collect();
    let flams = flams_answer(checks, notes, clock);
    let beat = Beat::of(checks);
    let mut summary = vec![beat.text.clone()];
    summary.extend(punch_and_swing(checks));
    match flams.len() {
        0 => {}
        1 => summary.push("1 flam.".to_owned()),
        n => summary.push(format!("{n} flams.")),
    }
    if let Some(first) = sidechain.first().and_then(|s| s["text"].as_str()) {
        summary.push(first.to_owned());
    }
    json!({
        "range": range,
        "summary": summary.join(" "),
        "beat": { "mean_ms": beat.mean_ms, "spread_ms": beat.spread_ms, "text": beat.text },
        "parts": parts,
        "flams": flams,
        "sidechain": sidechain,
        "table": table,
        "note": NOTE,
    })
}

/// The meaning of the numbers for the agent.
const NOTE: &str = "Each part renders alone. A hit is a transient of the render. The offset is the \
    time of the hit minus the nearest 1/16 step of the tempo map (positive: late), \
    after the swing. The swing is the place of the hits on the odd 1/16 steps in \
    their 1/8 step: 50 % is straight, 67 % is a triplet feel. `punch_db` is the RMS \
    level of the first 30 ms of a hit against its body (30 ms to 150 ms or the next \
    hit), the median of the hits: under 1.5 dB is \"no punch\", under 4 dB is \
    \"soft\". The crest is the peak against the RMS level of the hit, the attack the \
    time from 10 % to 90 % of the peak. A flam is two notes of a part, or two hits \
    of two parts 3 ms to 15 ms apart whose notes do not start together (a layer is \
    no flam). A hit more than a quarter of a 1/16 step from the median offset of \
    its part is off the grid, unless a note of the part starts there (a written \
    1/32 note, triplet or roll counts from its note). A hit off the grid does not \
    count in the mean. An FX hit (`fx_hits`) ends a build (the level rises 6 dB \
    into it with no jump at the hit: a reverse cymbal or a riser), swells 80 ms or \
    more to its peak, or has no note start of its MIDI part in 40 ms (a part of a \
    longer sound): it is not in the timing and makes no flam. The side-chain depth \
    is the level of a ducked track between two kicks against its level in the 60 \
    ms after a kick.";

impl PartCheck {
    /// Give the row of the part in the table.
    fn table_row(&self) -> String {
        let (t, punch) = (&self.timing, self.punch);
        let text = |v: Option<f64>| v.map_or("-".to_owned(), |v| v.to_string());
        format!(
            "{} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {}\n",
            self.name,
            self.hits.len(),
            t.off_grid(),
            t.mean_ms,
            t.spread_ms,
            text(t.swing),
            self.timing_mark(),
            text(punch.map(|x| x.head_db)),
            text(punch.map(|x| x.crest_db)),
            text(punch.map(|x| x.attack_ms)),
            self.punch_mark().unwrap_or("-"),
        )
    }

    /// Give the numbers of the part and its hits with the largest offsets.
    fn json(&self, clock: &BarClock) -> Value {
        let (t, punch) = (&self.timing, self.punch);
        let mut worst: Vec<(f64, f64)> = self
            .hits
            .iter()
            .zip(&t.offsets_ms)
            .filter_map(|(at, offset)| offset.map(|o| (*at, o)))
            .collect();
        worst.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        json!({
            "part": self.name,
            "hits": self.hits.len(),
            "fx_hits": self.fx_hits.len(),
            "off_grid_hits": t.off_grid(),
            "mean_ms": t.mean_ms,
            "spread_ms": t.spread_ms,
            "swing_percent": t.swing,
            "timing": self.timing_mark(),
            "punch_db": punch.map(|x| x.head_db),
            "crest_db": punch.map(|x| x.crest_db),
            "attack_ms": punch.map(|x| x.attack_ms),
            "punch": self.punch_mark(),
            "worst_hits": worst
                .iter()
                .take(WORST_HITS)
                .map(|(at, ms)| json!({ "at": clock.place(*at), "offset_ms": ms }))
                .collect::<Vec<_>>(),
            "text": self.text(),
        })
    }
}

/// The timing of all hits of all parts.
struct Beat {
    mean_ms: f64,
    spread_ms: f64,
    /// The timing in words, with the part that is the farthest from the grid.
    text: String,
}

impl Beat {
    fn of(checks: &[PartCheck]) -> Self {
        let all: Vec<f64> = checks
            .iter()
            .flat_map(|p| p.timing.offsets_ms.iter().flatten().copied())
            .collect();
        let (mean, spread) = mean_spread(all.iter().copied());
        let mut text = if all.is_empty() {
            "The drum parts have no hits in the range.".to_owned()
        } else if mean >= OFF_GRID_MS {
            format!("The beat drags: the drum hits are {mean} ms late on average.")
        } else if mean <= -OFF_GRID_MS {
            format!(
                "The beat rushes: the drum hits are {} ms early on average.",
                -mean
            )
        } else {
            format!("The beat is on the grid ({mean:+} ms on average, spread {spread} ms).")
        };
        let farthest = checks
            .iter()
            .filter(|p| !p.hits.is_empty())
            .max_by(|a, b| a.timing.mean_ms.abs().total_cmp(&b.timing.mean_ms.abs()));
        if let Some(p) = farthest.filter(|p| p.timing.mean_ms.abs() >= OFF_GRID_MS) {
            let way = if p.timing.mean_ms > 0.0 {
                "late"
            } else {
                "early"
            };
            let ms = p.timing.mean_ms.abs();
            text.push_str(&format!(" {} is {ms} ms {way}.", p.name));
        }
        Self {
            mean_ms: mean,
            spread_ms: spread,
            text,
        }
    }
}

/// Tell which parts have no punch, and the first part that swings.
fn punch_and_swing(checks: &[PartCheck]) -> Vec<String> {
    let mut texts: Vec<String> = checks
        .iter()
        .filter(|p| p.punch_mark() == Some("no punch"))
        .map(|p| {
            let db = p.punch.map_or(0.0, |x| x.head_db);
            format!("{} has no punch ({db} dB).", p.name)
        })
        .collect();
    let swing = checks.iter().find_map(|p| {
        let swing = p.timing.swing.filter(|s| (s - 50.0).abs() >= SWING_MIN)?;
        Some(format!("{} swings at {swing} %.", p.name))
    });
    texts.extend(swing);
    texts
}

/// Give the flams of the notes of each part and of the hits of each pair of parts.
fn flams_answer(checks: &[PartCheck], notes: &[Vec<f64>], clock: &BarClock) -> Vec<Value> {
    let place = |list: &[(f64, f64)]| -> Vec<String> {
        list.iter()
            .take(4)
            .map(|(at, _)| clock.place(*at))
            .collect()
    };
    let gap_ms = |list: &[(f64, f64)]| {
        r1(list.iter().map(|(_, g)| g.abs()).sum::<f64>() / list.len().max(1) as f64 * 1_000.0)
    };
    let mut flams = Vec::new();
    for (p, starts) in checks.iter().zip(notes) {
        let list = note_flams(starts);
        if !list.is_empty() {
            flams.push(json!({
                "parts": [p.name],
                "count": list.len(),
                "gap_ms": gap_ms(&list),
                "at": place(&list),
                "text": format!(
                    "{} has {} notes that start {} ms after another note (a flam), first at {}.",
                    p.name, list.len(), gap_ms(&list), place(&list).join(", ")
                ),
            }));
        }
    }
    for (i, a) in checks.iter().enumerate() {
        for (j, b) in checks.iter().enumerate().skip(i + 1) {
            let list = part_flams(&a.hits, &b.hits, &notes[i], &notes[j]);
            if list.is_empty() {
                continue;
            }
            let later = list.iter().filter(|(_, g)| *g > 0.0).count() * 2 >= list.len();
            let (first, second) = if later { (a, b) } else { (b, a) };
            flams.push(json!({
                "parts": [a.name, b.name],
                "count": list.len(),
                "gap_ms": gap_ms(&list),
                "at": place(&list),
                "text": format!(
                    "{} hits {} ms after {} {} times (a flam), first at {}.",
                    second.name, gap_ms(&list), first.name, list.len(), place(&list).join(", ")
                ),
            }));
        }
    }
    flams.truncate(12);
    flams
}

#[cfg(test)]
mod tests {
    use sounder_core::time::TimeSignature;
    use sounder_model::SongModel;

    use super::*;

    const RATE: u32 = 48_000;

    /// A bar grid at 120 BPM: a 1/16 step is 125 ms.
    fn clock() -> BarClock {
        let timeline =
            SongModel::default().timeline(f64::from(RATE), 120.0, TimeSignature::default());
        BarClock::new(timeline, f64::from(RATE), 0.0, &[])
    }

    /// A hit at each time of `times` in seconds: a 2 ms rise, then a decay
    /// with the time constant `decay` in seconds over a floor `floor`.
    fn hits_at(times: &[f64], decay: f64, floor: f32) -> AudioBuffer {
        let mut signal = vec![0.0_f32; RATE as usize * 4];
        for t in times {
            let start = (t * f64::from(RATE)) as usize;
            for i in 0..RATE as usize / 4 {
                let s = i as f64 / f64::from(RATE);
                let rise = (s / 0.002).min(1.0);
                let level = (rise * (-s / decay).exp()) as f32 * (1.0 - floor) + floor;
                // A noise burst: a drum hit has no pitch.
                let noise = (((start + i) as u32).wrapping_mul(2_654_435_761) >> 8) as f32
                    / (1 << 24) as f32
                    * 2.0
                    - 1.0;
                if let Some(x) = signal.get_mut(start + i) {
                    *x = 0.8 * level * noise;
                }
            }
        }
        AudioBuffer::new(RATE, vec![signal])
    }

    #[test]
    fn late_hits_drag_and_a_sharp_hit_is_punchy() {
        // Eighth notes 10 ms late.
        let times: Vec<f64> = (1..12).map(|k| f64::from(k) * 0.25 + 0.010).collect();
        let check = check_part("Snare".into(), &hits_at(&times, 0.02, 0.0), &clock(), &[]);
        assert_eq!(check.hits.len(), 11, "{check:?}");
        assert!((check.timing.mean_ms - 10.0).abs() < 2.0, "{check:?}");
        assert!(check.timing.spread_ms < 2.0, "{check:?}");
        assert_eq!(check.timing_mark(), "late");
        assert_eq!(check.punch_mark(), Some("punchy"), "{check:?}");
        let value = answer(&[check], &[Vec::new()], &[], &clock(), "all");
        let summary = value["summary"].as_str().unwrap();
        assert!(summary.starts_with("The beat drags"), "{summary}");
    }

    #[test]
    fn builds_and_swells_are_fx_hits_not_off_grid_hits_or_flams() {
        // D117: hits on the beats, a reverse cymbal that swells for 1 s into
        // beat 3 (it starts off the grid), and a slow swell at 2.81 s.
        let times: Vec<f64> = (0..4).map(|k| f64::from(k) * 0.5).collect();
        let mut signal = hits_at(&times, 0.02, 0.0).channel(0).unwrap().to_vec();
        let noise = |i: usize| {
            ((i as u32).wrapping_mul(2_654_435_761) >> 8) as f32 / (1 << 24) as f32 * 2.0 - 1.0
        };
        let rate = f64::from(RATE);
        let (from, to) = ((0.47 * rate) as usize, (1.47 * rate) as usize);
        for (i, x) in signal.iter_mut().enumerate().take(to).skip(from) {
            let t = (i - from) as f64 / rate;
            *x += 0.7 * noise(i) * ((t - 1.0) / 0.2).exp() as f32;
        }
        let swell = (2.81 * rate) as usize;
        let swell_end = swell + (0.4 * rate) as usize;
        for (i, x) in signal.iter_mut().enumerate().take(swell_end).skip(swell) {
            let t = (i - swell) as f64 / rate;
            *x += 0.6 * noise(i) * (t / 0.3).min(1.0) as f32;
        }
        let buffer = AudioBuffer::new(RATE, vec![signal]);
        let check = check_part("FX hits".into(), &buffer, &clock(), &[]);
        assert!(!check.fx_hits.is_empty(), "{check:?}");
        assert_eq!(check.timing.off_grid(), 0, "{check:?}");
        assert!(check.timing.spread_ms < 3.0, "{check:?}");
        assert!(
            check.text().contains("not in the timing"),
            "{}",
            check.text()
        );
        // The end of the build is no flam with a kick on the beat.
        let kick = check_part("Kick".into(), &hits_at(&times, 0.02, 0.0), &clock(), &[]);
        assert!(part_flams(&check.hits, &kick.hits, &[], &[]).is_empty());
        // A hit of a MIDI part with no note start near it is a part of a longer sound.
        let mut with_tail = times.clone();
        with_tail.push(1.8);
        let check = check_part(
            "FX hits".into(),
            &hits_at(&with_tail, 0.02, 0.0),
            &clock(),
            &times,
        );
        assert_eq!(check.fx_hits.len(), 1, "{check:?}");
        assert_eq!(check.timing.off_grid(), 0, "{check:?}");
    }

    #[test]
    fn a_flat_hit_has_no_punch() {
        // A long decay over a loud floor: the head is not louder than the body.
        let times: Vec<f64> = (1..12).map(|k| f64::from(k) * 0.25).collect();
        let check = check_part("Snare".into(), &hits_at(&times, 1.0, 0.0), &clock(), &[]);
        assert!(check.hits.len() >= 8, "{check:?}");
        assert_eq!(check.punch_mark(), Some("no punch"), "{check:?}");
        assert!(check.text().contains("no punch"), "{}", check.text());
        assert_eq!(check.timing_mark(), "on the grid", "{check:?}");
    }

    #[test]
    fn swing_moves_the_odd_sixteenths() {
        // 1/16 steps of 125 ms, the odd steps 2/3 into their 1/8 step.
        let times: Vec<f64> = (2..28)
            .map(|k| {
                let base = f64::from(k) * 0.125;
                if k % 2 == 1 {
                    base + 0.25 * (2.0 / 3.0 - 0.5)
                } else {
                    base
                }
            })
            .collect();
        let check = check_part("Hats".into(), &hits_at(&times, 0.015, 0.0), &clock(), &[]);
        let swing = check.timing.swing.unwrap();
        assert!((swing - 66.7).abs() < 2.0, "{check:?}");
        // After the swing the hits are on the grid.
        assert!(check.timing.mean_ms.abs() < 2.0, "{check:?}");
        assert!(check.timing.spread_ms < 2.0, "{check:?}");
    }

    #[test]
    fn flams_of_notes_and_of_two_parts() {
        assert_eq!(note_flams(&[1.0, 1.008, 2.0, 2.0, 3.0]).len(), 1);
        let flams = part_flams(&[1.0, 2.0, 3.0], &[1.01, 2.0, 3.1], &[], &[]);
        assert_eq!(flams.len(), 1, "{flams:?}");
        assert!((flams[0].1 - 0.01).abs() < 1e-9);
        // D103: a clap layered on a kick. The notes start together, the
        // hits are 4 ms apart.
        let layer = part_flams(
            &[1.0, 2.0],
            &[1.004, 2.004],
            &[0.999, 1.999],
            &[0.999, 1.999],
        );
        assert!(layer.is_empty(), "{layer:?}");
        // Notes 10 ms apart are a written flam.
        let written = part_flams(&[1.0], &[1.01], &[1.0], &[1.01]);
        assert_eq!(written.len(), 1, "{written:?}");
    }

    /// D103: a 1/32 roll is off the 1/16 grid but on its notes.
    #[test]
    fn a_written_roll_is_on_its_notes() {
        // 1/16 steps of 125 ms, then a roll of 1/32 notes (62.5 ms).
        let mut times: Vec<f64> = (2..10).map(|k| f64::from(k) * 0.125).collect();
        times.extend((0..8).map(|k| 1.25 + f64::from(k) * 0.0625));
        let free = check_part("Snare".into(), &hits_at(&times, 0.01, 0.0), &clock(), &[]);
        assert!(free.timing.off_grid() >= 3, "{free:?}");
        let written = check_part(
            "Snare".into(),
            &hits_at(&times, 0.01, 0.0),
            &clock(),
            &times,
        );
        assert_eq!(written.timing.off_grid(), 0, "{written:?}");
        assert!(written.timing.mean_ms.abs() < 2.0, "{written:?}");
    }

    #[test]
    fn a_ducked_part_is_lower_at_the_kicks() {
        let rate = f64::from(RATE);
        let kicks: Vec<f64> = (0..8).map(|k| f64::from(k) * 0.5).collect();
        // A tone at 0.5 that falls to 0.1 for 100 ms after each kick.
        let signal: Vec<f32> = (0..RATE as usize * 4)
            .map(|i| {
                let t = i as f64 / rate;
                let gain = if t % 0.5 < 0.1 { 0.1 } else { 0.5 };
                gain * (t * 440.0 * std::f64::consts::TAU).sin() as f32
            })
            .collect();
        let ducks = ducks(&signal, rate, &kicks);
        assert_eq!(ducks.len(), 7);
        let value = sidechain_answer("Bass", "Kick", &ducks, &clock()).unwrap();
        let depth = value["depth_db"].as_f64().unwrap();
        assert!((depth - 14.0).abs() < 1.0, "{value}");
        assert!(
            value["text"].as_str().unwrap().starts_with("Bass ducks"),
            "{value}"
        );
    }
}
