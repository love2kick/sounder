//! The tool `masking`: the parts that cover each other in a frequency band.

use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::fft::{Fft, hann};
use sounder_engine::TrackId;

use super::{mono, part_exports};
use crate::controller::Controller;
use crate::mcp::analysis;
use crate::mcp::ears::{Pictures, Task, rate_of, run_exports};
use crate::mcp::tools::checks::MaskingArgs;
use crate::project_io::ExportContent;

/// The bands of the masking report with their edges in Hz.
pub(in crate::mcp) const MASK_BANDS: [(&str, f64, f64); 9] = [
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
pub(super) fn db(power: f64) -> f64 {
    if power > 1e-14 {
        10.0 * power.log10()
    } else {
        -140.0
    }
}

/// Give a value rounded to one decimal place.
pub(super) fn r1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// The band numbers of one stem for the masking report.
pub(super) struct StemBands {
    name: String,
    frames: Vec<[f64; 9]>,
    pub(super) share: [f64; 9],
    pub(super) active: Vec<[bool; 9]>,
    signal: Vec<f32>,
}

impl StemBands {
    pub(super) fn new(name: String, buffer: &AudioBuffer) -> Self {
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
    let (range, range_name) = crate::mcp::ears::range_of(args.range.as_deref())?;
    crate::mcp::ears::request::check_render_length(c, range, ExportContent::Mix, 0.0)?;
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
                let ducks = crate::mcp::rhythm::ducks(&part.signal, rate, &onsets);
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
