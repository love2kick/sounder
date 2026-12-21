//! The worker tools of the hearing aids that check the music: `masking`,
//! `sound_check`, `reference_compare` and `preset_preview`.
//!
//! Like [`super::ears`], each function reads the project on the controller
//! thread and gives a [`Task`] for a worker thread. The renders are offline
//! copies in the agent folder: the project of the person does not change.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::analysis::detect_pitch;
use sounder_dsp::fft::{Fft, hann};
use sounder_dsp::onset;
use sounder_dsp::param::{note_frequency, note_name};
use sounder_engine::TrackId;
use sounder_model::{InstrumentModel, Note};

use super::analysis::{self, Analysis};
use super::ears::{
    Export, Pictures, Task, clock_at, folder, next_call, rate_of, request, run_exports, size_of,
    stem_exports,
};
use super::harmony;
use super::hearing::{self, Hearing};
use super::music;
use super::pictures::{Canvas, GRID, Rgb, TEXT};
use super::tools::{MaskingArgs, PreviewArgs, ReferenceArgs, SoundCheckArgs};
use crate::controller::{Controller, PREVIEW_TEMPO, PresetFacts, Stem};
use crate::project_io::{ExportContent, ExportRange, range_ticks};

/// The bands of the masking report with their edges in Hz.
pub(super) const MASK_BANDS: [(&str, f64, f64); 9] = [
    ("20-60 Hz", 20.0, 60.0),
    ("60-120 Hz", 60.0, 120.0),
    ("120-250 Hz", 120.0, 250.0),
    ("250-500 Hz", 250.0, 500.0),
    ("500 Hz-1 kHz", 500.0, 1_000.0),
    ("1-2 kHz", 1_000.0, 2_000.0),
    ("2-4 kHz", 2_000.0, 4_000.0),
    ("4-8 kHz", 4_000.0, 8_000.0),
    ("8-16 kHz", 8_000.0, 16_000.0),
];
/// The frame size and the step of the band analysis.
const FRAME: usize = 2_048;
const HOP: usize = 1_024;
/// A band of a stem counts as active in a frame when it is this many dB
/// under its own loudest frame, or louder.
const ACTIVE_RANGE_DB: f64 = 20.0;
/// The level under which a band is silent.
const FLOOR_DB: f64 = -70.0;
/// The smallest share of the energy of a stem in a band for the masking report.
const MIN_SHARE: f64 = 0.12;
/// The folder of the preset previews in the agent folder.
const PREVIEW_FOLDER: &str = "Previews";

/// Give the mean of the channels of a buffer.
pub(super) fn mono(buffer: &AudioBuffer) -> Vec<f32> {
    let channels: Vec<&[f32]> = (0..buffer.channel_count())
        .filter_map(|c| buffer.channel(c))
        .collect();
    let n = channels.len().max(1) as f32;
    (0..buffer.frames())
        .map(|i| channels.iter().map(|c| c[i]).sum::<f32>() / n)
        .collect()
}

/// Give the power of each band of [`MASK_BANDS`] in each frame.
fn band_frames(signal: &[f32], rate: f64) -> Vec<[f64; 9]> {
    let fft = Fft::new(FRAME);
    let window = hann(FRAME);
    let bin_hz = rate / FRAME as f64;
    let mut frames = Vec::new();
    let (mut re, mut im) = (vec![0.0; FRAME], vec![0.0; FRAME]);
    let mut start = 0;
    while start + FRAME <= signal.len().max(FRAME) {
        for i in 0..FRAME {
            re[i] = signal.get(start + i).copied().unwrap_or(0.0) * window[i];
            im[i] = 0.0;
        }
        fft.forward(&mut re, &mut im);
        let mut bands = [0.0; 9];
        for (b, (_, low, high)) in MASK_BANDS.iter().enumerate() {
            let (from, to) = (
                (low / bin_hz) as usize,
                ((high / bin_hz) as usize).min(FRAME / 2),
            );
            bands[b] = (from.max(1)..to)
                .map(|k| f64::from(re[k] * re[k] + im[k] * im[k]))
                .sum::<f64>()
                / (FRAME as f64 * FRAME as f64 / 4.0);
        }
        frames.push(bands);
        start += HOP;
        if signal.len() < FRAME {
            break;
        }
    }
    frames
}

/// Give a power as dB.
fn db(power: f64) -> f64 {
    if power > 1e-14 {
        10.0 * power.log10()
    } else {
        -140.0
    }
}

/// Give a value rounded to one decimal place.
fn r1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// The band numbers of one stem for the masking report.
struct StemBands {
    name: String,
    frames: Vec<[f64; 9]>,
    share: [f64; 9],
    active: Vec<[bool; 9]>,
    signal: Vec<f32>,
}

impl StemBands {
    fn new(name: String, buffer: &AudioBuffer) -> Self {
        let signal = mono(buffer);
        let frames = band_frames(&signal, f64::from(buffer.sample_rate()));
        let mut share = [0.0; 9];
        let mut loudest = [f64::MIN; 9];
        for f in &frames {
            for b in 0..9 {
                share[b] += f[b];
                loudest[b] = loudest[b].max(db(f[b]));
            }
        }
        let total: f64 = share.iter().sum();
        if total > 0.0 {
            share.iter_mut().for_each(|s| *s /= total);
        }
        let active = frames
            .iter()
            .map(|f| {
                std::array::from_fn(|b| {
                    let level = db(f[b]);
                    level > FLOOR_DB && level > loudest[b] - ACTIVE_RANGE_DB
                })
            })
            .collect();
        Self {
            name,
            frames,
            share,
            active,
            signal,
        }
    }
}

/// Prepare `masking`: render each stem and find the bands where two parts
/// sound at the same time, and the effect of the side-chain at the kicks.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn masking(c: &mut Controller, args: MaskingArgs) -> Result<Task, String> {
    let (range, range_name) = super::ears::range_of(args.range.as_deref())?;
    super::agent::check_render_length(c, range, ExportContent::Mix, 0.0)?;
    c.store_plugin_states();
    let kick_name = match args.kick_track {
        Some(n) => Some(
            c.project()
                .track(TrackId(n))
                .ok_or_else(|| format!("Track {n} does not exist."))?
                .name
                .clone(),
        ),
        None => c
            .stems_of(true)
            .into_iter()
            .map(|(name, _)| name)
            .find(|name| name.to_lowercase().contains("kick")),
    };
    let stems: Vec<_> = part_exports(c, range)?
        .into_iter()
        .map(|(name, _, export)| (name, export))
        .collect();
    let options = c.import_options(rate_of(c));
    Ok(Box::new(move || {
        let mut parts = Vec::new();
        for (name, summary) in run_exports(stems) {
            let summary = summary?;
            let Some(file) = summary.files.first() else {
                continue;
            };
            let buffer = analysis::read_file(file, &options)?;
            parts.push((StemBands::new(name, &buffer), buffer));
        }
        let rate = parts
            .first()
            .map_or(48_000.0, |(_, b)| f64::from(b.sample_rate()));
        // The pairs of parts that share a band.
        let mut pairs = Vec::new();
        for (i, (a, _)) in parts.iter().enumerate() {
            for (b, _) in &parts[i + 1..] {
                for (k, (band, ..)) in MASK_BANDS.iter().enumerate() {
                    if a.share[k] < MIN_SHARE || b.share[k] < MIN_SHARE {
                        continue;
                    }
                    let (mut both, mut only_a, mut only_b) = (0usize, 0usize, 0usize);
                    for (fa, fb) in a.active.iter().zip(&b.active) {
                        both += usize::from(fa[k] && fb[k]);
                        only_a += usize::from(fa[k]);
                        only_b += usize::from(fb[k]);
                    }
                    let quieter = only_a.min(only_b);
                    if quieter < 8 {
                        continue;
                    }
                    let overlap = both as f64 / quieter as f64;
                    if overlap < 0.5 {
                        continue;
                    }
                    // The level difference in the band while both sound.
                    let gap: f64 = a
                        .frames
                        .iter()
                        .zip(&b.frames)
                        .zip(a.active.iter().zip(&b.active))
                        .filter(|(_, (fa, fb))| fa[k] && fb[k])
                        .map(|((x, y), _)| db(x[k]) - db(y[k]))
                        .sum::<f64>()
                        / both.max(1) as f64;
                    let score = overlap * a.share[k].min(b.share[k]);
                    pairs.push((
                        score,
                        json!({
                            "parts": [a.name, b.name],
                            "band": band,
                            "overlap_percent": (overlap * 100.0).round(),
                            "level_difference_db": r1(gap),
                            "text": format!(
                                "{} and {} both sound at {band} in {}% of the frames where the \
                                 quieter one sounds there. {} is {} dB louder there.",
                                a.name, b.name, (overlap * 100.0).round(),
                                if gap >= 0.0 { &a.name } else { &b.name },
                                r1(gap.abs()),
                            ),
                        }),
                    ));
                }
            }
        }
        pairs.sort_by(|x, y| y.0.total_cmp(&x.0));
        let pairs: Vec<Value> = pairs.into_iter().take(12).map(|(_, v)| v).collect();
        let shares: Vec<Value> = parts
            .iter()
            .map(|(s, _)| {
                json!({
                    "part": s.name,
                    "bands": MASK_BANDS.iter().zip(s.share).filter(|(_, x)| *x >= 0.05)
                        .map(|((b, ..), x)| format!("{b} {}%", (x * 100.0).round()))
                        .collect::<Vec<_>>(),
                })
            })
            .collect();
        // The side-chain: the level of each part at the kicks and between them.
        let mut ducking = Vec::new();
        let kick = kick_name
            .as_ref()
            .and_then(|k| parts.iter().find(|(s, _)| &s.name == k));
        if let Some((kick, kick_buffer)) = kick {
            let onsets = analysis::analyze(kick_buffer).onsets_seconds;
            for (part, _) in parts.iter().filter(|(s, _)| s.name != kick.name) {
                let ducks = super::rhythm::ducks(&part.signal, rate, &onsets);
                if ducks.len() < 4 {
                    continue;
                }
                let count = ducks.len() as f64;
                let on: f64 = ducks.iter().map(|d| d.on_db).sum();
                let between: f64 = ducks.iter().map(|d| d.between_db).sum();
                let (on, between) = (on / count, between / count);
                let duck = r1(between - on);
                let text = if on < -60.0 {
                    format!(
                        "{} is silent on the kick: it rests there (its pattern or a gate).",
                        part.name
                    )
                } else if duck >= 2.0 {
                    format!(
                        "{} is {duck} dB lower on the kick than between the kicks: it ducks.",
                        part.name
                    )
                } else if duck <= -2.0 {
                    format!(
                        "{} is {} dB louder on the kick: it hits with the kick.",
                        part.name,
                        r1(-duck)
                    )
                } else {
                    format!(
                        "{} keeps its level on the kick: it does not duck.",
                        part.name
                    )
                };
                ducking.push(json!({
                    "part": part.name,
                    "duck_db": duck.clamp(-60.0, 60.0),
                    "silent_on_kick": on < -60.0,
                    "text": text,
                }));
            }
        }
        let summary = match pairs.first() {
            Some(first) => format!(
                "{} pairs of parts share a band. The strongest: {}",
                pairs.len(),
                first["text"].as_str().unwrap_or_default()
            ),
            None => "No two parts share a band for long.".to_owned(),
        };
        Ok((
            json!({
                "range": range_name,
                "summary": summary,
                "pairs": pairs,
                "kick": kick_name,
                "ducking": ducking,
                "shares": shares,
                "note": "A part is one track (also inside a group) with the sound of its \
                         sends in the return tracks. A part counts as sounding in a band when \
                         the band is at most 20 dB under its loudest frame. Only bands with at \
                         least 12 % of the energy of both parts count.",
            }),
            Pictures::new(),
        ))
    }))
}

/// Give the renders of the parts of a mix: the name, the group and the
/// export of each track alone, also inside a group, so a group never counts
/// against its own tracks. The stem of a track has the sound of its sends
/// in the return tracks, so a return track is not a part of its own: its
/// sound counts for the tracks that send to it.
pub(super) fn part_exports(
    c: &mut Controller,
    range: ExportRange,
) -> Result<Vec<(String, Option<String>, Export)>, String> {
    let kinds = super::ears::stem_groups(c, true);
    Ok(stem_exports(c, range, 0.0, true)?
        .into_iter()
        .zip(kinds)
        .filter(|(_, (kind, _))| *kind != "return")
        .map(|((name, export), (_, group))| (name, group, export))
        .collect())
}

/// Give the time in a render of `rate` Hz of a tick from the render start.
fn seconds_of(c: &Controller, rate: f64, start: f64) -> impl Fn(f64) -> f64 + Send + use<> {
    let timeline = c.tempo_timeline(rate);
    let origin = timeline.ticks_to_samples(start);
    move |tick: f64| (timeline.ticks_to_samples(start + tick) - origin) / rate
}

/// Give the pitch of a part of a signal from `from` to `to` seconds, or `None`.
fn pitch_at(signal: &[f32], rate: f64, from: f64, to: f64) -> Option<f64> {
    let (a, b) = ((from * rate) as usize, (to * rate) as usize);
    let b = b.min(signal.len()).min(a + 8_192);
    if b <= a + 1_024 {
        return None;
    }
    detect_pitch(&signal[a..b], rate as f32).map(f64::from)
}

/// The spectral flatness from which a note counts as noise.
const NOISY: f64 = 0.3;
/// The harmonic fit (see [`harmony::harmonic_fit`]) from which a pitch
/// explains the sound.
const CLEAR_FIT: f64 = 0.5;

/// What a note sounds like.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Heard {
    /// The pitch in Hz.
    Pitch(f64),
    /// The detected pitch differs, but the harmonics of the written note
    /// explain the sound better: a formant or a strong overtone led the
    /// detector. The note sounds as written.
    Formant,
    /// No single clear pitch (a detuned stack of oscillators, noise), but
    /// the strongest pitch class is the written one. The octave is not known.
    Class,
    /// No single clear pitch: noise, or a detected pitch that does not
    /// explain the harmonics either (an interval of two oscillators, a
    /// formant, an inharmonic sound).
    Unclear,
}

/// The largest share of the strongest spectral peak that a peak of a
/// related detected pitch, which is no harmonic of the written note, can
/// have when the note sounds as written (see [`detector_slip`]).
const FOREIGN_PEAK: f64 = 0.3;

/// The time in seconds after the start of a note in which its release can
/// still sound under the next notes.
const TAIL_SECONDS: f64 = 1.0;

/// Give what a note of `expected` Hz sounds like from `from` to `to`
/// seconds, or `None` without a pitch. `tails` has the pitches in Hz of the
/// notes before it that can still sound. The detector (YIN) gives the pitch.
/// The spectral peaks check it: a pitch that differs from the note must
/// explain the harmonics of the sound, else it is not a clear pitch.
fn heard_at(
    spectra: &mut harmony::Spectra,
    signal: &[f32],
    rate: f64,
    (from, to): (f64, f64),
    (expected, tails): (f64, &[f64]),
) -> Option<Heard> {
    let (a, b) = ((from * rate) as usize, (to * rate) as usize);
    let b = b.min(signal.len()).min(a + 8_192);
    if b <= a + 1_024 {
        return None;
    }
    let part = &signal[a..b];
    let peaks = spectra.peaks(part, 0, rate);
    let written = harmony::harmonic_fit(&peaks, expected);
    if spectrum_shape(part, rate).1 >= NOISY && written < CLEAR_FIT {
        return Some(class_of(&peaks, expected));
    }
    // A detuned stack (a supersaw) has no single period: the pitch class
    // of the peaks still tells the note (D102).
    let Some(hz) = detect_pitch(part, rate as f32).map(f64::from) else {
        return (!peaks.is_empty()).then(|| class_of(&peaks, expected));
    };
    if (1_200.0 * (hz / expected).log2()).abs() < 60.0 {
        return Some(Heard::Pitch(hz));
    }
    let detected = harmony::harmonic_fit(&peaks, hz);
    if written >= CLEAR_FIT
        && (written >= detected + 0.1 || detector_slip(&peaks, hz, expected, tails))
    {
        Some(Heard::Formant)
    } else if detected < CLEAR_FIT {
        Some(class_of(&peaks, expected))
    } else {
        Some(Heard::Pitch(hz))
    }
}

/// Tell [`Heard::Class`] if the strongest pitch class of `peaks` is the one
/// of `expected` Hz, else [`Heard::Unclear`].
fn class_of(peaks: &[harmony::Peak], expected: f64) -> Heard {
    let classes = harmony::pitch_classes(peaks);
    let top = classes.iter().copied().fold(0.0, f64::max);
    let class = (69.0 + 12.0 * (expected / 440.0).log2()).round() as i64;
    if top > 0.0 && classes[class.rem_euclid(12) as usize] >= 0.9 * top {
        Heard::Class
    } else {
        Heard::Unclear
    }
}

/// Give `p` and `q` if `hz` is `p`/`q` times `expected` (within 40 cents)
/// with small whole numbers and `q` of 2 or more: then both are harmonics
/// of one lower pitch, and the detector can take one for the other.
fn small_ratio(hz: f64, expected: f64) -> Option<(u32, u32)> {
    (2..=8_u32).find_map(|q| {
        (1..=8_u32)
            .filter(|p| p % q != 0)
            .find(|&p| {
                (1_200.0 * (hz / expected * f64::from(q) / f64::from(p)).log2()).abs() < 40.0
            })
            .map(|p| (p, q))
    })
}

/// Tell if the detector took a related pitch (see [`small_ratio`]) for a
/// note that sounds as written (a formant sweep or the tail of the last
/// notes, D102). A sound that really plays at `hz` has strong peaks that are
/// harmonics of `hz` and not of the note or of the `tails` (the pitches of
/// the notes before it), for example its fundamental.
fn detector_slip(peaks: &[harmony::Peak], hz: f64, expected: f64, tails: &[f64]) -> bool {
    if small_ratio(hz, expected).is_none() {
        return false;
    }
    let harmonic = |f: f64, f0: f64| harmony::harmonic_fit(&[(f, 1.0)], f0) > 0.0;
    let loudest = peaks.iter().map(|p| p.1).fold(0.0, f64::max);
    let foreign = (peaks.iter())
        .filter(|(f, _)| {
            harmonic(*f, hz)
                && !harmonic(*f, expected)
                && !tails.iter().any(|tail| harmonic(*f, *tail))
        })
        .map(|p| p.1)
        .fold(0.0, f64::max);
    foreign < FOREIGN_PEAK * loudest
}

/// Tell if `hz` is a harmonic or a subharmonic (2 to 8 times) of `expected`
/// within 40 cents.
fn harmonic_of(hz: f64, expected: f64) -> bool {
    let ratio = if hz > expected {
        hz / expected
    } else {
        expected / hz
    };
    let k = ratio.round();
    (2.0..=8.0).contains(&k) && (1_200.0 * (ratio / k).log2()).abs() < 40.0
}

/// Give the RMS level in dB of a part of a signal.
pub(super) fn level_at(signal: &[f32], rate: f64, from: f64, to: f64) -> f64 {
    let (a, b) = (
        (from.max(0.0) * rate) as usize,
        (to.max(0.0) * rate) as usize,
    );
    let part = &signal[a.min(signal.len())..b.min(signal.len())];
    let ms = part
        .iter()
        .map(|x| f64::from(*x) * f64::from(*x))
        .sum::<f64>()
        / part.len().max(1) as f64;
    db(ms)
}

/// Compare the notes that a track plays with the sound of its render:
/// octave errors, notes off pitch, pitch that moves in a note, releases that
/// fill the rest before the next note, and drum notes without a hit.
pub fn compare_notes(
    notes: &[Note],
    drums: bool,
    signal: &[f32],
    rate: f64,
    seconds: &dyn Fn(f64) -> f64,
    place: &dyn Fn(f64) -> String,
) -> Value {
    let mut notes: Vec<Note> = notes.to_vec();
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut findings = Vec::new();
    let mut add = |kind: &str, at: String, text: String| {
        if findings.len() < 30 {
            findings.push(json!({ "kind": kind, "at": at, "text": text }));
        }
    };
    if drums {
        let buffer = AudioBuffer::new(rate as u32, vec![signal.to_vec()]);
        let hits: Vec<f64> = onset::transients(&buffer, 0.5)
            .into_iter()
            .map(|s| s as f64 / rate)
            .collect();
        let mut silent = 0;
        for n in &notes {
            let t = seconds(n.start);
            if !hits.iter().any(|h| (h - t).abs() < 0.04)
                && level_at(signal, rate, t, t + 0.08) < -50.0
            {
                silent += 1;
                add(
                    "silent",
                    place(n.start),
                    format!("Pad {} gives no sound.", n.pitch),
                );
            }
        }
        return json!({
            "drums": true,
            "notes": notes.len(),
            "hits_found": hits.len(),
            "summary": if silent == 0 {
                format!("Each of the {} drum notes gives a hit.", notes.len())
            } else {
                format!("{silent} of {} drum notes give no sound: the pad has no sample or is muted.", notes.len())
            },
            "findings": findings,
        });
    }
    let (mut checked, mut octave_off, mut off, mut moving, mut covered) = (0, 0, 0, 0, 0);
    let (mut formant, mut class, mut unclear) = (0, 0, 0);
    let mut octaves = Vec::new();
    let mut spectra = harmony::Spectra::new();
    for (i, n) in notes.iter().enumerate() {
        let (start, end) = (seconds(n.start), seconds(n.start + n.length));
        // Only notes that sound alone: a chord has no single pitch.
        let alone = !notes
            .iter()
            .enumerate()
            .any(|(j, m)| j != i && m.start < n.start + n.length && m.start + m.length > n.start);
        let next = notes[i + 1..]
            .iter()
            .find(|m| m.start >= n.start + n.length);
        if alone && end - start >= 0.06 && checked < 300 {
            let (from, to) = (start + 0.02, end.min(start + 0.4));
            let expected = f64::from(note_frequency(f32::from(n.pitch)));
            // The releases of the notes of the last second can still sound.
            let tails: Vec<f64> = (notes[..i].iter())
                .filter(|m| seconds(m.start) > start - TAIL_SECONDS)
                .map(|m| f64::from(note_frequency(f32::from(m.pitch))))
                .collect();
            let heard = heard_at(&mut spectra, signal, rate, (from, to), (expected, &tails));
            match heard {
                Some(Heard::Pitch(_)) => checked += 1,
                Some(Heard::Formant) => {
                    checked += 1;
                    formant += 1;
                }
                Some(Heard::Class) => {
                    checked += 1;
                    class += 1;
                }
                Some(Heard::Unclear) => unclear += 1,
                None => {}
            }
            if let Some(Heard::Pitch(hz)) = heard {
                let cents = 1_200.0 * (hz / expected).log2();
                let octave = (cents / 1_200.0).round();
                let rest = cents - 1_200.0 * octave;
                if octave != 0.0 && rest.abs() < 60.0 {
                    octave_off += 1;
                    octaves.push(octave as i32);
                    add(
                        "octave",
                        place(n.start),
                        format!(
                            "{} sounds as {} ({} octave{}).",
                            note_name(n.pitch),
                            note_name((i32::from(n.pitch) + 12 * octave as i32).clamp(0, 127) as u8),
                            if octave > 0.0 { "up" } else { "down" },
                            if octave.abs() > 1.0 { "s" } else { "" },
                        ),
                    );
                } else if rest.abs() >= 60.0 {
                    off += 1;
                    add(
                        "off pitch",
                        place(n.start),
                        format!(
                            "{} sounds {} cents {}.",
                            note_name(n.pitch),
                            r1(rest.abs()),
                            if rest > 0.0 { "high" } else { "low" }
                        ),
                    );
                }
                let third = (to - from) / 3.0;
                let parts: Vec<f64> = (0..3)
                    .filter_map(|k| {
                        let span = (from + third * f64::from(k), from + third * f64::from(k + 1));
                        match heard_at(&mut spectra, signal, rate, span, (expected, &tails))? {
                            // A jump to a harmonic is the detector, not a glide.
                            Heard::Pitch(hz) if harmonic_of(hz, expected) => Some(expected),
                            Heard::Pitch(hz) => Some(hz),
                            Heard::Formant | Heard::Class => Some(expected),
                            Heard::Unclear => None,
                        }
                    })
                    .collect();
                if parts.len() == 3 {
                    let high = parts.iter().copied().fold(f64::MIN, f64::max);
                    let low = parts.iter().copied().fold(f64::MAX, f64::min);
                    let spread = 1_200.0 * (high / low).log2();
                    if spread > 80.0 {
                        moving += 1;
                        add(
                            "pitch moves",
                            place(n.start),
                            format!(
                                "The pitch of {} moves {} cents in the note (a glide, a pitch envelope or vibrato).",
                                note_name(n.pitch),
                                r1(spread)
                            ),
                        );
                    }
                }
            }
        }
        if let Some(next) = next {
            let gap = seconds(next.start) - end;
            if gap >= 0.06 {
                let body = level_at(signal, rate, start, start + (end - start).min(0.1));
                let rest = level_at(signal, rate, end + gap * 0.4, end + gap * 0.8);
                if body > -60.0 && rest > body - 12.0 {
                    covered += 1;
                    let level = if rest > body {
                        format!("{} dB louder than the start of the note", r1(rest - body))
                    } else {
                        format!("only {} dB under the start of the note", r1(body - rest))
                    };
                    add(
                        "long release",
                        place(n.start + n.length),
                        format!(
                            "The sound of {} fills the rest before the next note ({level}): a long release, a reverb or a delay.",
                            note_name(n.pitch)
                        ),
                    );
                }
            }
        }
    }
    let mut summary = vec![format!("{checked} single notes checked for pitch.")];
    if octave_off > 0 {
        let up = octaves.iter().filter(|o| **o > 0).count();
        summary.push(format!(
            "{octave_off} notes sound in another octave ({} up, {} down): check the octave of the preset or the notes.",
            up,
            octaves.len() - up
        ));
    }
    if off > 0 {
        summary.push(format!("{off} notes are off pitch by more than 60 cents."));
    }
    if moving > 0 {
        summary.push(format!("{moving} notes have a pitch that moves."));
    }
    if covered > 0 {
        summary.push(format!(
            "{covered} releases fill the rest before the next note."
        ));
    }
    if formant > 0 {
        summary.push(format!(
            "{formant} notes have a formant or a strong overtone: the detected pitch differs, \
             but the harmonics fit the written note, so they count as written."
        ));
    }
    if class > 0 {
        summary.push(format!(
            "{class} notes have no single clear pitch (a detuned stack such as a supersaw, or \
             noise), but their strongest pitch class is the written one: they count as \
             written, and their octave is not checked."
        ));
    }
    if unclear > 0 {
        summary.push(format!(
            "{unclear} notes have no single clear pitch (noise, an interval of two oscillators, \
             a formant or an inharmonic sound): their pitch is not judged. music_check gives \
             the chords of the audio."
        ));
    }
    if summary.len() == 1 {
        summary.push("The notes sound as written.".to_owned());
    }
    json!({
        "drums": false,
        "notes": notes.len(),
        "checked": checked,
        "octave_errors": octave_off,
        "off_pitch": off,
        "moving_pitch": moving,
        "long_releases": covered,
        "formant_notes": formant,
        "pitch_class_notes": class,
        "unclear_notes": unclear,
        "summary": summary.join(" "),
        "findings": findings,
    })
}

/// Prepare `sound_check`: render one track and compare its sound with its notes.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn sound_check(c: &mut Controller, args: SoundCheckArgs) -> Result<Task, String> {
    let (range, range_name) = super::ears::range_of(args.range.as_deref())?;
    super::agent::check_render_length(c, range, ExportContent::Mix, 0.0)?;
    let track = c
        .project()
        .track(TrackId(args.track))
        .ok_or_else(|| format!("Track {} does not exist.", args.track))?;
    let name = track.name.clone();
    let r = music::range_of(c, args.range.as_deref())?;
    // The note about the notes of this part, for example of a Mono sequencer (D116).
    let mut notices: Vec<String> = r
        .notices
        .iter()
        .filter(|(id, _)| id.0 == args.track)
        .map(|(_, n)| n.clone())
        .collect();
    // A Granular module on a sample with long silence plays silent grains:
    // the answer for a silent render tells the cause (D123).
    let grain_warnings = c.grain_warnings(TrackId(args.track));
    let mut part = r
        .parts
        .into_iter()
        .find(|p| p.name == name)
        .ok_or_else(|| format!("Track {} has no MIDI notes in the range.", args.track))?;
    // The notes of a sequencer slide glide into the next note: their pitch
    // moves (D129). The notes at both ends of a slide are not judged.
    if let Some((_, slides)) = r.slides.iter().find(|(id, _)| id.0 == args.track) {
        let count = part.notes.len();
        let at_slide = |tick: f64| slides.iter().any(|s| (s - tick).abs() < 1e-6);
        part.notes
            .retain(|n| !at_slide(n.start) && !at_slide(n.start + n.length));
        if part.notes.len() < count {
            notices.push(format!(
                "{} notes slide into or from the next step: their pitch is not judged.",
                count - part.notes.len()
            ));
        }
    }
    c.store_plugin_states();
    let project = c
        .stem_project(Stem::Track(TrackId(args.track)))
        .ok_or_else(|| format!("Track {} does not exist.", args.track))?;
    let renders = folder(c, super::agent::RENDER_FOLDER)?;
    super::agent::remove_old_files(&renders, "check-", ".wav", 2);
    let export: Export = Box::new(c.export_task_of(
        project,
        *c.settings(),
        request(
            renders.join(format!("check-{}.wav", next_call())),
            range,
            0.5,
            ExportContent::Mix,
        ),
        Arc::default(),
    ));
    let options = c.import_options(rate_of(c));
    let rate = f64::from(rate_of(c));
    let seconds = seconds_of(c, rate, r.start);
    let timeline = c.tempo_timeline(rate);
    let start = r.start;
    let place = move |tick: f64| {
        let p = timeline.position(start + tick);
        format!("{}.{}", p.bar, p.beat)
    };
    Ok(Box::new(move || {
        let summary = export()?;
        let file = summary.files.first().ok_or("The render gave no file.")?;
        let buffer = analysis::read_file(file, &options)?;
        let signal = mono(&buffer);
        let mut value = compare_notes(
            &part.notes,
            part.drums,
            &signal,
            f64::from(buffer.sample_rate()),
            &seconds,
            &place,
        );
        value["track"] = json!(name);
        value["range"] = json!(range_name);
        let mut notices = notices;
        if signal.iter().all(|x| x.abs() < 0.001) {
            notices.extend(grain_warnings);
        }
        music::add_notices(&mut value, &notices);
        Ok((value, Pictures::new()))
    }))
}

/// Give the key of an audio signal and the correlation, or `None`.
pub fn audio_key(signal: &[f32], rate: f64) -> Option<(String, f64)> {
    music::find_key(&harmony::chroma(signal, rate)).map(|(k, r)| (k.name(), r))
}

/// Give a third-octave curve with its mean from 250 Hz to 4 kHz at 0 dB:
/// the tone balance without the loudness.
pub(super) fn tilt(hearing: &Hearing) -> Vec<(f64, f64)> {
    let thirds = &hearing.detail.third_octaves;
    let middle: Vec<f64> = thirds
        .iter()
        .filter(|t| (250.0..=4_000.0).contains(&t.hz))
        .map(|t| t.db)
        .collect();
    let mean = middle.iter().sum::<f64>() / middle.len().max(1) as f64;
    thirds.iter().map(|t| (t.hz, t.db - mean)).collect()
}

/// The broad bands of a tone curve for people: name, low edge and high edge in Hz.
const BROAD_BANDS: [(&str, f64, f64); 7] = [
    ("sub", 20.0, 60.0),
    ("bass", 60.0, 250.0),
    ("low mid", 250.0, 500.0),
    ("mid", 500.0, 2_000.0),
    ("high mid", 2_000.0, 4_000.0),
    ("presence", 4_000.0, 8_000.0),
    ("air", 8_000.0, 20_000.0),
];

/// Give the mean of a curve of `(hz, db)` points in each band of
/// [`BROAD_BANDS`] that has a point, with the name and the range of the band.
pub(super) fn broad_bands(curve: &[(f64, f64)]) -> Vec<(String, f64)> {
    BROAD_BANDS
        .iter()
        .filter_map(|(name, low, high)| {
            let values: Vec<f64> = curve
                .iter()
                .filter(|(hz, _)| hz >= low && hz < high)
                .map(|(_, d)| *d)
                .collect();
            (!values.is_empty()).then(|| {
                (
                    format!("{name} {low}-{high} Hz"),
                    r1(values.iter().sum::<f64>() / values.len() as f64),
                )
            })
        })
        .collect()
}

/// Draw two tone curves under `title`: the reference in grey, the other in
/// orange. `range` gives a band behind the curves as `(hz, low dB, high dB)`
/// points (empty for none).
pub(super) fn curves_picture(
    title: &str,
    reference: &[(f64, f64)],
    project: &[(f64, f64)],
    range: &[(f64, f64, f64)],
    width: usize,
    height: usize,
) -> Canvas {
    const RANGE_DB: f64 = 30.0;
    let mut canvas = Canvas::new(width, height);
    let (left, top, right, bottom) = (70i64, 50i64, width as i64 - 20, height as i64 - 40);
    let x = |hz: f64| left + ((hz / 20.0).log10() / 3.0 * (right - left) as f64) as i64;
    let y = |db: f64| {
        let v = (db.clamp(-RANGE_DB, RANGE_DB) + RANGE_DB) / (2.0 * RANGE_DB);
        bottom - (v * (bottom - top) as f64) as i64
    };
    canvas.text(10, 12, title, 2, TEXT);
    for db in [-24.0, -12.0, 0.0, 12.0, 24.0] {
        canvas.hline(left, right, y(db), GRID);
        canvas.text(8, y(db) - 7, &format!("{db:+}"), 2, TEXT);
    }
    for (hz, label) in [
        (50.0, "50"),
        (100.0, "100"),
        (250.0, "250"),
        (1_000.0, "1k"),
        (4_000.0, "4k"),
        (10_000.0, "10k"),
    ] {
        canvas.vline(x(hz), top, bottom, GRID);
        canvas.text(x(hz) - 8, bottom + 10, label, 2, TEXT);
    }
    let draw = |canvas: &mut Canvas, curve: &[(f64, f64)], color: Rgb| {
        for pair in curve.windows(2) {
            if pair[0].1 > -100.0 && pair[1].1 > -100.0 {
                for dy in 0..2 {
                    canvas.line(
                        (x(pair[0].0), y(pair[0].1) + dy),
                        (x(pair[1].0), y(pair[1].1) + dy),
                        color,
                    );
                }
            }
        }
    };
    for pair in range.windows(2) {
        let ((hz0, low0, high0), (hz1, low1, high1)) = (pair[0], pair[1]);
        if low0 <= -100.0 || low1 <= -100.0 {
            continue;
        }
        let (x0, x1) = (x(hz0), x(hz1));
        for px in x0..x1 {
            let t = (px - x0) as f64 / (x1 - x0).max(1) as f64;
            let low = low0 + (low1 - low0) * t;
            let high = high0 + (high1 - high0) * t;
            canvas.vline(px, y(low), y(high), [55, 55, 75]);
        }
    }
    draw(&mut canvas, reference, [150, 150, 160]);
    draw(&mut canvas, project, [255, 150, 40]);
    canvas
}

/// Prepare `reference_compare`: analyze a reference file and a render of the
/// project, and give the differences.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn reference_compare(
    c: &mut Controller,
    path: PathBuf,
    args: &ReferenceArgs,
) -> Result<Task, String> {
    let (range, range_name) = super::ears::range_of(args.range.as_deref())?;
    super::agent::check_render_length(c, range, ExportContent::Mix, 0.0)?;
    c.store_plugin_states();
    let renders = folder(c, super::agent::RENDER_FOLDER)?;
    super::agent::remove_old_files(&renders, "compare-", ".wav", 2);
    let export: Export = Box::new(c.export_task_of(
        c.project().clone(),
        *c.settings(),
        request(
            renders.join(format!("compare-{}.wav", next_call())),
            range,
            0.0,
            ExportContent::Mix,
        ),
        Arc::default(),
    ));
    let options = c.import_options(rate_of(c));
    let start = range_ticks(c.project(), c.settings(), range).0;
    let (clock_project, clock_reference) = (clock_at(c, start), clock_at(c, 0.0));
    let (width, height) = size_of(args.image_width, args.image_height);
    let image = args.image.unwrap_or(true);
    Ok(Box::new(move || {
        let listen = |buffer: &AudioBuffer, clock| {
            (analysis::analyze(buffer), hearing::listen(buffer, clock))
        };
        let reference = analysis::read_file(&path, &options)?;
        let (a_ref, h_ref) = listen(&reference, clock_reference);
        let summary = export()?;
        let file = summary.files.first().ok_or("The render gave no file.")?;
        let project = analysis::read_file(file, &options)?;
        let (a_pro, h_pro) = listen(&project, clock_project);
        let (t_ref, t_pro) = (tilt(&h_ref), tilt(&h_pro));
        let diff: Vec<(f64, f64)> = t_pro
            .iter()
            .zip(&t_ref)
            .filter(|(p, r)| p.1 > -100.0 && r.1 > -100.0)
            .map(|(p, r)| (p.0, r1(p.1 - r.1)))
            .collect();
        let bands = broad_bands(&diff);
        let mut tone: Vec<String> = bands
            .iter()
            .filter(|(_, d)| d.abs() >= 2.0)
            .map(|(b, d)| {
                format!(
                    "{} dB {} at {b}",
                    r1(d.abs()),
                    if *d > 0.0 { "more" } else { "less" }
                )
            })
            .collect();
        if tone.is_empty() {
            tone.push("The tone balance is within 2 dB of the reference in all bands.".into());
        }
        let width_of = |h: &Hearing| {
            h.detail
                .stereo
                .iter()
                .map(|s| json!({ "band": s.band, "width_percent": s.width_percent }))
                .collect::<Vec<_>>()
        };
        let key = |b: &AudioBuffer| audio_key(&mono(b), f64::from(b.sample_rate()));
        let numbers = |a: &Analysis, h: &Hearing, b: &AudioBuffer| {
            json!({
                "loudness_lufs": a.loudness_lufs,
                "loudness_range_lu": a.loudness_range_lu,
                "true_peak_dbtp": a.true_peak_dbtp,
                "tempo_bpm": a.tempo_bpm,
                "key": key(b).map(|(k, r)| json!({ "name": k, "correlation": r })),
                "stereo": width_of(h),
            })
        };
        let loud = r1(a_pro.loudness_lufs - a_ref.loudness_lufs);
        let lra = r1(a_pro.loudness_range_lu - a_ref.loudness_range_lu);
        let summary = format!(
            "The project is {} LU {} and has {} LU {} loudness range than the reference. Tone (the \
             project against the reference, without the loudness): {}.",
            loud.abs(),
            if loud >= 0.0 { "louder" } else { "quieter" },
            lra.abs(),
            if lra >= 0.0 { "more" } else { "less" },
            tone.join(", ")
        );
        let mut pictures = Pictures::new();
        if image {
            pictures.push((
                "tone".to_owned(),
                curves_picture(
                    "Tone balance - reference (grey) and project (orange)",
                    &t_ref,
                    &t_pro,
                    &[],
                    width,
                    height,
                )
                .png()?,
            ));
        }
        Ok((
            json!({
                "range": range_name,
                "summary": summary,
                "reference": numbers(&a_ref, &h_ref, &reference),
                "project": numbers(&a_pro, &h_pro, &project),
                "difference": {
                    "loudness_lu": loud,
                    "loudness_range_lu": lra,
                    "bands_db": bands.iter().map(|(b, d)| json!({ "band": b, "db": d })).collect::<Vec<_>>(),
                    "third_octaves_db": diff.iter().map(|(hz, d)| json!({ "hz": hz, "db": d })).collect::<Vec<_>>(),
                },
                "note": "The tone curves have their mean from 250 Hz to 4 kHz at 0 dB, so they \
                         compare the balance, not the loudness. Positive dB: the project has more.",
            }),
            pictures,
        ))
    }))
}

/// The sound of one preset preview in numbers and words.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Descriptors {
    /// The loudness in LUFS.
    pub loudness_lufs: f64,
    /// The peak in dBFS.
    pub peak_dbfs: f64,
    /// The spectral centroid in Hz while the note sounds.
    pub centroid_hz: f64,
    /// The spectral flatness from 0 (pure tone) to 1 (white noise).
    pub flatness: f64,
    /// The time from the note start to half the peak level (-6 dB), in ms.
    pub attack_ms: f64,
    /// The level at the note end against the peak, in dB (0: it holds).
    pub sustain_db: f64,
    /// The time from the note end to 40 dB under the peak, in ms.
    pub tail_ms: f64,
    /// The pitch that sounds, or `None` for noise.
    pub pitch: Option<String>,
    /// The difference to the played note in cents, or `None`.
    pub pitch_cents: Option<f64>,
    /// The pitch movement in the note in cents (0: stable).
    pub pitch_movement_cents: Option<f64>,
    /// The side energy in percent of all energy: 0 is mono.
    pub width_percent: f64,
    /// The sound in a few words.
    pub words: String,
}

/// Measure the sound of a preview: one note of `note_seconds` from the start of `buffer`.
pub fn describe(buffer: &AudioBuffer, played: u8, note_seconds: f64) -> Option<Descriptors> {
    let rate = f64::from(buffer.sample_rate());
    let signal = mono(buffer);
    let a = analysis::analyze(buffer);
    if a.peak_dbfs < -80.0 {
        return None;
    }
    // The RMS envelope in steps of 10 ms: the beats of detuned voices average out.
    const STEP: f64 = 0.01;
    let step = (rate * STEP) as usize;
    let envelope: Vec<f64> = signal
        .chunks(step.max(1))
        .map(|c| {
            (c.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / c.len() as f64).sqrt()
        })
        .collect();
    // The peak while the key is down: the tail of a reverb does not count.
    let held = ((note_seconds + 0.05) / STEP) as usize;
    let peak = envelope
        .iter()
        .take(held.max(1))
        .copied()
        .fold(0.0, f64::max)
        .max(1e-9);
    // Half the peak (-6 dB): a chorus or a reverb can lift the peak later.
    let peak_index = envelope.iter().position(|v| *v >= peak * 0.5).unwrap_or(0);
    let attack_ms = peak_index as f64 * STEP * 1_000.0;
    let note_end = ((note_seconds / STEP) as usize).min(envelope.len().saturating_sub(1));
    let at_end = envelope
        .get(note_end.saturating_sub(2))
        .copied()
        .unwrap_or(0.0);
    let sustain_db = r1(20.0 * (at_end.max(1e-9) / peak).log10()).max(-90.0);
    let tail_end = envelope
        .iter()
        .enumerate()
        .skip(note_end)
        .rfind(|(_, v)| **v > peak * 0.01)
        .map(|(i, _)| i)
        .unwrap_or(note_end);
    let tail_ms = (tail_end.saturating_sub(note_end)) as f64 * STEP * 1_000.0;
    // The spectrum while the note sounds.
    let sounding = &signal[..(((note_seconds + 0.3) * rate) as usize).min(signal.len())];
    let (centroid_hz, flatness) = spectrum_shape(sounding, rate);
    // The pitch.
    let from = (attack_ms / 1_000.0).max(0.02);
    let to = note_seconds.max(from + 0.1);
    let pitch_hz = pitch_at(&signal, rate, from, to);
    let expected = f64::from(note_frequency(f32::from(played)));
    let pitch_cents = pitch_hz.map(|hz| r1(1_200.0 * (hz / expected).log2()));
    let pitch = pitch_hz.map(|hz| {
        note_name(
            (69.0 + 12.0 * (hz / 440.0).log2())
                .round()
                .clamp(0.0, 127.0) as u8,
        )
    });
    let third = (to - from) / 3.0;
    let parts: Vec<f64> = (0..3)
        .filter_map(|k| {
            pitch_at(
                &signal,
                rate,
                from + third * f64::from(k),
                from + third * f64::from(k + 1),
            )
        })
        .collect();
    let pitch_movement_cents = (parts.len() == 3).then(|| {
        let high = parts.iter().copied().fold(f64::MIN, f64::max);
        let low = parts.iter().copied().fold(f64::MAX, f64::min);
        r1(1_200.0 * (high / low).log2())
    });
    let width_percent = side_percent(buffer);
    let mut d = Descriptors {
        loudness_lufs: a.loudness_lufs,
        peak_dbfs: a.peak_dbfs,
        centroid_hz: centroid_hz.round(),
        flatness: (flatness * 100.0).round() / 100.0,
        attack_ms,
        sustain_db,
        tail_ms,
        pitch,
        pitch_cents,
        pitch_movement_cents,
        width_percent,
        words: String::new(),
    };
    d.words = words(&d);
    Some(d)
}

/// Give the spectral centroid (of the magnitudes) and the flatness of a signal.
pub(super) fn spectrum_shape(signal: &[f32], rate: f64) -> (f64, f64) {
    const SIZE: usize = 4_096;
    let fft = Fft::new(SIZE);
    let window = hann(SIZE);
    let mut power = vec![0.0_f64; SIZE / 2];
    let mut magnitude = vec![0.0_f64; SIZE / 2];
    let (mut re, mut im) = (vec![0.0; SIZE], vec![0.0; SIZE]);
    let mut start = 0;
    loop {
        for i in 0..SIZE {
            re[i] = signal.get(start + i).copied().unwrap_or(0.0) * window[i];
            im[i] = 0.0;
        }
        fft.forward(&mut re, &mut im);
        for (k, p) in power.iter_mut().enumerate() {
            *p += f64::from(re[k] * re[k] + im[k] * im[k]);
            magnitude[k] += f64::from(re[k] * re[k] + im[k] * im[k]).sqrt();
        }
        start += SIZE / 2;
        if start + SIZE > signal.len() {
            break;
        }
    }
    let bin_hz = rate / SIZE as f64;
    let (low, high) = (
        (40.0 / bin_hz) as usize,
        ((12_000.0 / bin_hz) as usize).min(SIZE / 2),
    );
    let total_magnitude: f64 = magnitude[low..high].iter().sum();
    if total_magnitude <= 0.0 {
        return (0.0, 0.0);
    }
    // The centroid of the magnitudes: the usual measure of brightness.
    let centroid = magnitude[low..high]
        .iter()
        .enumerate()
        .map(|(k, m)| (k + low) as f64 * bin_hz * m)
        .sum::<f64>()
        / total_magnitude;
    // The flatness only over the bins with sound (at most 60 dB under the
    // loudest bin): a filtered noise has silent bins that are not "tonal".
    let loudest = power[low..high].iter().copied().fold(0.0, f64::max);
    let sounding: Vec<f64> = power[low..high]
        .iter()
        .copied()
        .filter(|p| *p > loudest * 1e-6)
        .collect();
    let n = sounding.len().max(1) as f64;
    let mean = sounding.iter().sum::<f64>() / n;
    let geometric = (sounding.iter().map(|p| p.ln()).sum::<f64>() / n).exp();
    (centroid, (geometric / mean).clamp(0.0, 1.0))
}

/// Give the side energy of a stereo buffer in percent of all energy.
pub(super) fn side_percent(buffer: &AudioBuffer) -> f64 {
    let (Some(l), Some(r)) = (buffer.channel(0), buffer.channel(1)) else {
        return 0.0;
    };
    let (mut mid, mut side) = (0.0, 0.0);
    for (a, b) in l.iter().zip(r) {
        let (m, s) = (f64::from(a + b) / 2.0, f64::from(a - b) / 2.0);
        mid += m * m;
        side += s * s;
    }
    if mid + side <= 0.0 {
        0.0
    } else {
        (1_000.0 * side / (mid + side)).round() / 10.0
    }
}

/// Describe a sound in a few words from its numbers.
pub fn words(d: &Descriptors) -> String {
    let tone = match d.centroid_hz {
        c if c < 300.0 => "deep",
        c if c < 1_000.0 => "dark",
        c if c < 2_000.0 => "warm",
        c if c < 4_000.0 => "bright",
        _ => "very bright",
    };
    let body = match d.flatness {
        f if f < 0.08 => "tonal",
        f if f < 0.3 => "rich",
        _ => "noisy",
    };
    let attack = match d.attack_ms {
        a if a <= 15.0 => "a sharp attack",
        a if a <= 60.0 => "a quick attack",
        a if a <= 300.0 => "a soft attack",
        _ => "a slow fade-in",
    };
    let hold = match d.sustain_db {
        s if s > -6.0 => "holds while the key is down",
        s if s > -24.0 => "fades while the key is down",
        _ => "is short like a pluck or a hit",
    };
    let tail = match d.tail_ms {
        t if t < 100.0 => "almost no tail".to_owned(),
        t if t < 600.0 => format!("a short tail of {} ms", t.round()),
        t => format!("a long tail of {:.1} s", t / 1_000.0),
    };
    let stereo = match d.width_percent {
        w if w < 2.0 => "mono",
        w if w < 15.0 => "narrow stereo",
        _ => "wide stereo",
    };
    let moving = match d.pitch_movement_cents {
        Some(m) if m > 80.0 => ", the pitch moves",
        _ => "",
    };
    format!("A {tone}, {body} sound with {attack} that {hold}, {tail}, {stereo}{moving}.")
}

/// Give the notes of a preview: one note, a triad on it, and the clip length.
pub fn preview_notes(note: u8, chord: bool, beats: f64) -> (Vec<Note>, f64) {
    let q = f64::from(TICKS_PER_QUARTER);
    let length = beats * q;
    let mut notes = vec![Note::new(0.0, length, note, 100)];
    if chord {
        notes.push(Note::new(0.0, length, note.saturating_add(4).min(127), 100));
        notes.push(Note::new(0.0, length, note.saturating_add(7).min(127), 100));
    }
    // The clip runs one bar longer for the release.
    (notes, length + 4.0 * q)
}

/// Give the note of a preview from the name and the tags of a preset: C2
/// (36, the first drum pad) for drums and basses, C4 for the rest.
pub fn preview_note(name: &str, tags: &[String], drums: bool) -> u8 {
    let words: String = format!("{} {}", name, tags.join(" ")).to_lowercase();
    let low = [
        "kick", "snare", "clap", "hat", "tom", "drum", "perc", "bass", "sub", "reese", "808",
    ];
    if drums || low.iter().any(|w| words.contains(w)) {
        36
    } else {
        60
    }
}

/// A preset preview that is ready to render.
pub(super) struct Preview {
    /// The render of the preview project.
    pub(super) export: Export,
    /// The note that plays.
    pub(super) note: u8,
    /// The length of the note in seconds.
    pub(super) note_seconds: f64,
    /// The facts of the preset.
    pub(super) facts: PresetFacts,
    /// The instrument with the values of the preset.
    pub(super) instrument: Option<InstrumentModel>,
}

/// Prepare the render of one note (or a major triad with `chord`) of
/// `beats` beats (default 1) of the instrument preset `path`. The note
/// is `note`, else the default of the preset (see [`preview_note`]).
///
/// # Errors
///
/// Gives a message for a preset of an effect or an incorrect input.
pub(super) fn prepare_preview(
    c: &mut Controller,
    path: &Path,
    note: Option<u8>,
    chord: bool,
    beats: Option<f64>,
) -> Result<Preview, String> {
    let beats = beats.unwrap_or(1.0);
    if !(0.25..=8.0).contains(&beats) {
        return Err("`length_beats` must be 0.25 to 8.".into());
    }
    let preset = crate::presets::read(path)?;
    let first = match note {
        Some(n) if n <= 127 => n,
        Some(_) => return Err("`note` must be 0 to 127.".into()),
        None => preview_note(&preset.name, &preset.tags, false),
    };
    let (notes, length) = preview_notes(first, chord, beats);
    let (project, settings, facts) = c.preset_project(path, notes, length)?;
    let note = note.unwrap_or_else(|| preview_note(&facts.name, &facts.tags, facts.drums));
    let instrument = project.tracks().first().and_then(|t| t.instrument.clone());
    let dir = folder(c, PREVIEW_FOLDER)?;
    super::agent::remove_old_files(&dir, "preview-", ".wav", 10);
    let file = dir.join(format!(
        "preview-{}-{}.wav",
        super::agent::unix_seconds(),
        next_call()
    ));
    let export: Export = Box::new(c.export_task_of(
        project,
        settings,
        request(file, ExportRange::Bars(1, 2), 1.0, ExportContent::Mix),
        Arc::default(),
    ));
    Ok(Preview {
        export,
        note,
        note_seconds: beats * 60.0 / PREVIEW_TEMPO,
        facts,
        instrument,
    })
}

/// Prepare `preset_preview`: render one note (or a chord) of an instrument
/// preset in a project of its own and describe the sound.
///
/// # Errors
///
/// Gives a message for a preset of an effect or an incorrect input.
pub fn preset_preview(
    c: &mut Controller,
    path: PathBuf,
    args: &PreviewArgs,
) -> Result<Task, String> {
    let Preview {
        export,
        note,
        note_seconds,
        facts,
        ..
    } = prepare_preview(c, &path, args.note, args.chord, args.length_beats)?;
    let options = c.import_options(rate_of(c));
    let description = crate::presets::description(&path);
    let (chord, beats) = (args.chord, args.length_beats.unwrap_or(1.0));
    Ok(Box::new(move || {
        let summary = export()?;
        let file = summary
            .files
            .first()
            .ok_or("The render gave no file.")?
            .clone();
        let buffer = analysis::read_file(&file, &options)?;
        let sound = describe(&buffer, note, note_seconds);
        Ok((
            json!({
                "preset": facts.name,
                "device": facts.plugin_id,
                "tags": facts.tags,
                "description": description,
                "played": { "note": note_name(note), "chord": chord, "beats": beats },
                "file": file,
                "sound": sound,
                "silent": if sound.is_none() {
                    Some(facts.silent.unwrap_or_else(|| "The preview is silent.".to_owned()))
                } else {
                    None
                },
            }),
            Pictures::new(),
        ))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn tone(hz: f32, seconds: f32, decay: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                (2.0 * std::f32::consts::PI * hz * t).sin() * 0.5 * (-t * decay).exp()
            })
            .collect()
    }

    #[test]
    fn a_note_an_octave_up_is_an_octave_error() {
        let q = f64::from(TICKS_PER_QUARTER);
        // Two notes of A3 (220 Hz) at 120 BPM: the sound is A4.
        let mut signal = tone(440.0, 0.5, 0.0);
        signal.extend(vec![0.0; RATE as usize / 2]);
        signal.extend(tone(440.0, 0.5, 0.0));
        let notes = vec![Note::new(0.0, q, 57, 100), Note::new(2.0 * q, q, 57, 100)];
        let seconds = |tick: f64| tick / q * 0.5;
        let place = |tick: f64| format!("1.{}", (tick / q) as u64 + 1);
        let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
        assert_eq!(v["octave_errors"], 2, "{v}");
        assert!(v["findings"][0]["text"].as_str().unwrap().contains("A4"));
    }

    #[test]
    fn notes_that_sound_as_written_give_no_findings() {
        let q = f64::from(TICKS_PER_QUARTER);
        let mut signal = tone(220.0, 0.5, 0.0);
        signal.extend(vec![0.0; RATE as usize / 2]);
        let notes = vec![Note::new(0.0, q, 57, 100)];
        let seconds = |tick: f64| tick / q * 0.5;
        let place = |_: f64| "1.1".to_owned();
        let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
        assert_eq!(v["checked"], 1);
        assert_eq!(v["octave_errors"], 0);
        assert_eq!(v["off_pitch"], 0);
    }

    /// A note of C#2 through a formant at 550 Hz: harmonic 8 is the loudest,
    /// the fundamental is weak. The pitch detector hears C#5.
    fn formant_bass(seconds: f64) -> Vec<f32> {
        let rate = f64::from(RATE);
        let f0 = f64::from(note_frequency(37.0));
        (0..(seconds * rate) as usize)
            .map(|i| {
                let t = i as f64 / rate;
                (1..60)
                    .map(|h| {
                        let hz = f0 * f64::from(h);
                        let level = if h == 1 {
                            0.05
                        } else {
                            (-((hz - 550.0) / 80.0).powi(2)).exp() + 0.02 / f64::from(h)
                        };
                        level * (std::f64::consts::TAU * hz * t + f64::from(h) * 0.7).sin()
                    })
                    .sum::<f64>() as f32
                    * 0.2
            })
            .collect()
    }

    #[test]
    fn a_formant_bass_sounds_as_written() {
        let q = f64::from(TICKS_PER_QUARTER);
        let mut signal = formant_bass(0.5);
        signal.extend(vec![0.0; RATE as usize / 2]);
        let notes = vec![Note::new(0.0, q, 37, 100)];
        let seconds = |tick: f64| tick / q * 0.5;
        let place = |_: f64| "1.1".to_owned();
        let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
        assert_eq!(v["checked"], 1, "{v}");
        assert_eq!(v["formant_notes"], 1, "{v}");
        assert_eq!(v["octave_errors"], 0, "{v}");
        assert_eq!(v["off_pitch"], 0, "{v}");
        assert_eq!(v["moving_pitch"], 0, "{v}");
    }

    #[test]
    fn a_noise_note_has_no_clear_pitch_to_judge() {
        let q = f64::from(TICKS_PER_QUARTER);
        // White noise from a small linear congruential generator.
        let mut state = 1_u32;
        let mut signal: Vec<f32> = (0..RATE as usize / 2)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) as f32 / (1 << 24) as f32 - 0.5
            })
            .collect();
        signal.extend(vec![0.0; RATE as usize / 2]);
        let notes = vec![Note::new(0.0, q, 57, 100)];
        let seconds = |tick: f64| tick / q * 0.5;
        let place = |_: f64| "1.1".to_owned();
        let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
        assert_eq!(v["unclear_notes"], 1, "{v}");
        assert_eq!(v["checked"], 0, "{v}");
        assert_eq!(v["off_pitch"], 0, "{v}");
    }

    /// D102: seven saws, detuned by up to 50 cents, have no single period.
    fn supersaw(hz: f64, seconds: f64) -> Vec<f32> {
        let rate = f64::from(RATE);
        let detunes = [-50.0, -33.0, -17.0, 0.0, 17.0, 33.0, 50.0];
        (0..(seconds * rate) as usize)
            .map(|i| {
                let t = i as f64 / rate;
                let sum: f64 = (detunes.iter().enumerate())
                    .map(|(v, cents)| {
                        let f = hz * 2f64.powf(cents / 1_200.0);
                        (1..(18_000.0 / f) as usize)
                            .map(|h| {
                                let phase = std::f64::consts::TAU * f * h as f64 * t;
                                (phase + v as f64 * 1.3 * h as f64).sin() / h as f64
                            })
                            .sum::<f64>()
                    })
                    .sum();
                (sum * 0.05) as f32
            })
            .collect()
    }

    #[test]
    fn a_supersaw_note_counts_by_its_pitch_class() {
        let q = f64::from(TICKS_PER_QUARTER);
        let mut signal = supersaw(440.0, 0.5);
        signal.extend(vec![0.0; RATE as usize / 2]);
        let notes = vec![Note::new(0.0, q, 69, 100)];
        let seconds = |tick: f64| tick / q * 0.5;
        let place = |_: f64| "1.1".to_owned();
        let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
        assert_eq!(v["checked"], 1, "{v}");
        assert_eq!(v["pitch_class_notes"], 1, "{v}");
        assert_eq!(v["off_pitch"], 0, "{v}");
        assert_eq!(v["octave_errors"], 0, "{v}");
    }

    /// D102: the peaks of a C#6 note of a formant lead (from the J-Core demo
    /// song) with the tails of F#5 and A5 before it. The detector hears
    /// F#4, a subharmonic.
    #[test]
    fn a_subharmonic_from_the_tails_of_the_last_notes_is_a_slip() {
        let peaks = [
            (1108.0, 79.0),
            (5543.0, 67.0),
            (4435.0, 46.1),
            (740.0, 28.7),
            (876.0, 18.1),
        ];
        let c6 = f64::from(note_frequency(85.0));
        let tails = [
            f64::from(note_frequency(78.0)),
            f64::from(note_frequency(81.0)),
        ];
        assert!(detector_slip(&peaks, 369.5, c6, &tails));
        assert!(!detector_slip(&peaks, 369.5, c6, &[]));
        // A saw that really plays an octave lower has its loud fundamental.
        let lower = [
            (554.0, 100.0),
            (1108.0, 50.0),
            (1662.0, 33.0),
            (2217.0, 25.0),
        ];
        assert!(!detector_slip(&lower, 554.0, c6, &tails));
        // No related ratio: no slip.
        assert!(!detector_slip(&peaks, 1_000.0, c6, &tails));
    }

    #[test]
    fn a_long_release_that_fills_the_rest_is_found() {
        let q = f64::from(TICKS_PER_QUARTER);
        // The note is 1 beat, the sound rings 2 beats, the next note comes at beat 3.
        let mut signal = tone(220.0, 1.0, 0.2);
        signal.extend(vec![0.0; RATE as usize / 2]);
        signal.extend(tone(220.0, 0.5, 0.0));
        let notes = vec![Note::new(0.0, q, 57, 100), Note::new(3.0 * q, q, 57, 100)];
        let seconds = |tick: f64| tick / q * 0.5;
        let place = |_: f64| "1.1".to_owned();
        let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
        assert_eq!(v["long_releases"], 1, "{v}");
    }

    #[test]
    fn the_words_of_a_plucked_bright_tone_and_a_pad() {
        let pluck = AudioBuffer::new(RATE, vec![tone(880.0, 1.5, 8.0), tone(880.0, 1.5, 8.0)]);
        let d = describe(&pluck, 81, 0.5).unwrap();
        assert_eq!(d.pitch.as_deref(), Some("A5"));
        assert!(d.attack_ms <= 15.0, "{d:?}");
        assert!(d.words.contains("short like a pluck"), "{}", d.words);
        assert!(d.words.contains("tonal"), "{}", d.words);
        assert!(d.words.contains("mono"), "{}", d.words);
        let mut pad = tone(110.0, 3.0, 0.0);
        for (i, x) in pad.iter_mut().enumerate() {
            *x *= (i as f32 / RATE as f32).min(1.0);
        }
        let d = describe(&AudioBuffer::new(RATE, vec![pad.clone(), pad]), 45, 2.0).unwrap();
        assert!(d.attack_ms > 300.0, "{d:?}");
        assert!(d.words.contains("holds"), "{}", d.words);
    }

    #[test]
    fn the_key_of_an_a_minor_chord_sound_is_found() {
        let mut signal = vec![0.0_f32; RATE as usize * 2];
        for hz in [220.0, 261.63, 329.63, 110.0] {
            for (x, y) in signal.iter_mut().zip(tone(hz, 2.0, 0.0)) {
                *x += y;
            }
        }
        let (key, _) = audio_key(&signal, f64::from(RATE)).unwrap();
        assert!(key == "A minor" || key == "C major", "{key}");
    }

    #[test]
    fn two_parts_in_the_same_band_mask_each_other() {
        let a = StemBands::new(
            "Kick".into(),
            &AudioBuffer::new(RATE, vec![tone(80.0, 2.0, 0.0)]),
        );
        let b = StemBands::new(
            "Bass".into(),
            &AudioBuffer::new(RATE, vec![tone(90.0, 2.0, 0.0)]),
        );
        assert!(a.share[1] > 0.5 && b.share[1] > 0.5);
        let both = a
            .active
            .iter()
            .zip(&b.active)
            .filter(|(x, y)| x[1] && y[1])
            .count();
        assert!(both as f64 > 0.9 * a.active.len() as f64);
    }
}
