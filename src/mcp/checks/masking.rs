//! The tool `masking`: the parts that cover each other in a frequency band.

use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::fft::{Fft, hann};
use sounder_engine::TrackId;
use sounder_io::import::ImportOptions;

use super::{mono, part_exports};
use crate::controller::{Controller, Stem};
use crate::mcp::ears::request::check_render_length;
use crate::mcp::ears::{Export, Pictures, Task, range_of, rate_of, run_exports};
use crate::mcp::tools::checks::MaskingArgs;
use crate::mcp::{analysis, rhythm};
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

/// The parts of a mix, each rendered alone.
struct Parts {
    /// The parts in the order of the mix.
    parts: Vec<StemBands>,
    /// The sample rate of the renders.
    rate: f64,
    /// The place and the hits (in seconds) of the kick part, or `None` without one.
    kick: Option<(usize, Vec<f64>)>,
    /// Tells if the kick is not in the mix: it only gives the hits.
    key_only: bool,
}

/// Prepare `masking`: render each stem and find the bands where two parts
/// sound at the same time, and the effect of the side-chain at the kicks.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn masking(c: &mut Controller, args: MaskingArgs) -> Result<Task, String> {
    let (range, range_name) = range_of(args.range.as_deref())?;
    check_render_length(c, range, ExportContent::Mix, 0.0)?;
    c.store_plugin_states();
    let kick = kick_track(c, args.kick_track)?;
    let mut kick_name = None;
    let mut key_only = false;
    let mut stems = Vec::new();
    // The hits of a muted kick are the key of the side-chain check.
    for part in part_exports(c, range, kick)? {
        if Some(part.id) == kick {
            kick_name = Some(part.name.clone());
            key_only = part.closed.is_some();
        }
        stems.push((part.name, part.export));
    }
    let options = c.import_options(rate_of(c));
    Ok(Box::new(move || {
        let mut parts = Parts::render(stems, &options, kick_name.as_deref())?;
        parts.key_only = key_only;
        let pairs = parts.pairs();
        let summary = match pairs.first() {
            Some(first) => format!(
                "{} pairs of parts share a band. The strongest: {}",
                pairs.len(),
                first["text"].as_str().unwrap_or_default()
            ),
            None => "No two parts share a band for long.".to_owned(),
        };
        let shares: Vec<Value> = parts.parts.iter().map(StemBands::shares_json).collect();
        Ok((
            json!({
                "range": range_name,
                "summary": summary,
                "pairs": pairs,
                "kick": kick_name,
                "ducking": parts.ducking(),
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

/// Give the kick part: the track `track`, or the first part with "kick" in its name.
fn kick_track(c: &Controller, track: Option<u32>) -> Result<Option<TrackId>, String> {
    match track {
        Some(n) => {
            let track = c.project().track(TrackId(n));
            let track = track.ok_or_else(|| format!("Track {n} does not exist."))?;
            Ok(Some(track.id))
        }
        None => Ok(c
            .stems_of(true)
            .into_iter()
            .find_map(|(name, stem)| match stem {
                Stem::Track(id) if name.to_lowercase().contains("kick") => Some(id),
                _ => None,
            })),
    }
}

impl Parts {
    /// Render the parts and read their bands.
    fn render(
        stems: Vec<(String, Export)>,
        options: &ImportOptions,
        kick_name: Option<&str>,
    ) -> Result<Self, String> {
        let mut parts: Vec<StemBands> = Vec::new();
        let mut rate = None;
        let mut kick = None;
        for (name, summary) in run_exports(stems) {
            let summary = summary?;
            let Some(file) = summary.files.first() else {
                continue;
            };
            let buffer = analysis::read_file(file, options)?;
            rate.get_or_insert(f64::from(buffer.sample_rate()));
            if kick.is_none() && Some(name.as_str()) == kick_name {
                kick = Some((parts.len(), analysis::analyze(&buffer).onsets_seconds));
            }
            parts.push(StemBands::new(name, &buffer));
        }
        Ok(Self {
            parts,
            rate: rate.unwrap_or(48_000.0),
            kick,
            key_only: false,
        })
    }

    /// Give the pairs of parts that share a band, the strongest first, at most 12.
    fn pairs(&self) -> Vec<Value> {
        let outside = self.kick.as_ref().filter(|_| self.key_only);
        let in_mix: Vec<&StemBands> = (self.parts.iter().enumerate())
            .filter(|(i, _)| outside.is_none_or(|(kick, _)| kick != i))
            .map(|(_, part)| part)
            .collect();
        let mut pairs = Vec::new();
        for (i, a) in in_mix.iter().enumerate() {
            for b in &in_mix[i + 1..] {
                pairs.extend((0..MASK_BANDS.len()).filter_map(|band| a.masks(b, band)));
            }
        }
        pairs.sort_by(|x, y| y.0.total_cmp(&x.0));
        pairs.into_iter().take(12).map(|(_, v)| v).collect()
    }

    /// Give the side-chain: the level of each part at the kicks and between them.
    fn ducking(&self) -> Vec<Value> {
        let Some((kick, onsets)) = &self.kick else {
            return Vec::new();
        };
        let kick = &self.parts[*kick].name;
        self.parts
            .iter()
            .filter(|part| part.name != *kick)
            .filter_map(|part| part.duck(self.rate, onsets))
            .collect()
    }
}

impl StemBands {
    /// Compare this part with `other` in band `k`. Give the score and the answer of a pair
    /// that sounds in this band at the same time.
    fn masks(&self, other: &Self, k: usize) -> Option<(f64, Value)> {
        let (a, b, band) = (self, other, MASK_BANDS[k].0);
        if a.share[k] < MIN_SHARE || b.share[k] < MIN_SHARE {
            return None;
        }
        let (mut both, mut only_a, mut only_b) = (0usize, 0usize, 0usize);
        for (fa, fb) in a.active.iter().zip(&b.active) {
            both += usize::from(fa[k] && fb[k]);
            only_a += usize::from(fa[k]);
            only_b += usize::from(fb[k]);
        }
        let quieter = only_a.min(only_b);
        if quieter < 8 {
            return None;
        }
        let overlap = both as f64 / quieter as f64;
        if overlap < 0.5 {
            return None;
        }
        let gap = a.level_gap(b, k) / both.max(1) as f64;
        let score = overlap * a.share[k].min(b.share[k]);
        let percent = (overlap * 100.0).round();
        let louder = if gap >= 0.0 { &a.name } else { &b.name };
        Some((
            score,
            json!({
                "parts": [a.name, b.name],
                "band": band,
                "overlap_percent": percent,
                "level_difference_db": r1(gap),
                "text": format!(
                    "{} and {} both sound at {band} in {percent}% of the frames where the \
                     quieter one sounds there. {louder} is {} dB louder there.",
                    a.name, b.name, r1(gap.abs()),
                ),
            }),
        ))
    }

    /// Give the sum of the level differences to `other` in band `k` in dB over the frames
    /// where both sound.
    fn level_gap(&self, other: &Self, k: usize) -> f64 {
        self.frames
            .iter()
            .zip(&other.frames)
            .zip(self.active.iter().zip(&other.active))
            .filter(|(_, (fa, fb))| fa[k] && fb[k])
            .map(|((x, y), _)| db(x[k]) - db(y[k]))
            .sum()
    }

    /// Give the bands with 5 % or more of the energy of this part.
    fn shares_json(&self) -> Value {
        json!({
            "part": self.name,
            "bands": MASK_BANDS.iter().zip(self.share).filter(|(_, x)| *x >= 0.05)
                .map(|((b, ..), x)| format!("{b} {}%", (x * 100.0).round()))
                .collect::<Vec<_>>(),
        })
    }

    /// Give how much the part ducks at the kicks (`onsets` in seconds), or `None` with less
    /// than 4 kicks to compare.
    fn duck(&self, rate: f64, onsets: &[f64]) -> Option<Value> {
        let ducks = rhythm::ducks(&self.signal, rate, onsets);
        if ducks.len() < 4 {
            return None;
        }
        let count = ducks.len() as f64;
        let on: f64 = ducks.iter().map(|d| d.on_db).sum();
        let between: f64 = ducks.iter().map(|d| d.between_db).sum();
        let (on, between) = (on / count, between / count);
        let duck = r1(between - on);
        let name = &self.name;
        let text = if on < -60.0 {
            format!("{name} is silent on the kick: it rests there (its pattern or a gate).")
        } else if duck >= 2.0 {
            format!("{name} is {duck} dB lower on the kick than between the kicks: it ducks.")
        } else if duck <= -2.0 {
            let louder = r1(-duck);
            format!("{name} is {louder} dB louder on the kick: it hits with the kick.")
        } else {
            format!("{name} keeps its level on the kick: it does not duck.")
        };
        Some(json!({
            "part": name,
            "duck_db": duck.clamp(-60.0, 60.0),
            "silent_on_kick": on < -60.0,
            "text": text,
        }))
    }
}
