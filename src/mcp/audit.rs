//! The audible share of each part of a mix: `mix_audit`, and the model that
//! `render_variants` uses for the changed track.
//!
//! The model is a simple partial loudness model. Each part (a track alone,
//! with the sound of its sends) gets the power of 24 critical bands (Bark)
//! in frames of 2048 samples. The other parts mask it: their power spreads
//! to the neighbour bands (12 dB per band up, 27 dB per band down) and gives
//! a masked threshold 13 dB under it. The loudness of a band follows the
//! power with the exponent 0.23 (Zwicker): alone a part gives
//! `(E + Q)^0.23 - Q^0.23` over the threshold in quiet `Q`, in the mix the
//! same over `Q` plus the masked threshold. The audible share is the
//! loudness in the mix over the loudness alone, summed over all frames. For
//! the threshold in quiet a full-scale sine counts as 100 dB SPL.

use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::fft::{Fft, hann};
use sounder_engine::TrackId;

use super::analysis;
use super::checks::{MASK_BANDS, PartExport, mono, part_exports};
use super::ears::{Pictures, Task, range_of, rate_of, run_exports};
use super::tools::checks::MixAuditArgs;
use crate::controller::Controller;
use crate::project_io::ExportContent;

/// The edges of the 24 critical bands in Hz.
const EDGES: [f64; 25] = [
    20.0, 100.0, 200.0, 300.0, 400.0, 510.0, 630.0, 770.0, 920.0, 1_080.0, 1_270.0, 1_480.0,
    1_720.0, 2_000.0, 2_320.0, 2_700.0, 3_150.0, 3_700.0, 4_400.0, 5_300.0, 6_400.0, 7_700.0,
    9_500.0, 12_000.0, 15_500.0,
];
/// The number of critical bands.
const BANDS: usize = EDGES.len() - 1;
/// The frame size and the step of the band analysis.
pub(super) const FRAME: usize = 2_048;
pub(super) const HOP: usize = 1_024;
/// The exponent of the loudness of a band (Zwicker).
const ALPHA: f64 = 0.23;
/// The masked threshold against the spread power of the masker (-13 dB).
const MASK_INDEX: f64 = 0.05;
/// The fall of the masking per band to higher and to lower bands, in dB.
const UP_DB: f64 = 12.0;
const DOWN_DB: f64 = 27.0;
/// The sound pressure level of a full-scale sine, for the threshold in quiet.
const FULL_SCALE_SPL: f64 = 100.0;
/// The audible share in percent under which a part is "not heard" or "low".
const NOT_HEARD: f64 = 15.0;
const LOW: f64 = 40.0;
/// The share of the loudness of the mix in percent from which a part that
/// covers another part is "too loud".
const TOO_LOUD: f64 = 50.0;
/// The share of its loudness that a part must lose in a band to drown there.
const DROWN_SHARE: f64 = 0.05;

/// The power of the critical bands in one frame, where a full-scale sine is 1.
pub(super) type Frame = [f64; BANDS];

/// Give the power of the critical bands in each frame of a buffer (the mean
/// of its channels).
pub(super) fn band_power(buffer: &AudioBuffer) -> Vec<Frame> {
    let signal = mono(buffer);
    let bin_hz = f64::from(buffer.sample_rate()) / FRAME as f64;
    let band_of: Vec<Option<usize>> = (0..FRAME / 2)
        .map(|k| {
            let f = k as f64 * bin_hz;
            EDGES.windows(2).position(|e| f >= e[0] && f < e[1])
        })
        .collect();
    // A full-scale sine with the Hann window gives a power sum of 3 N² / 32.
    let reference = 3.0 * (FRAME * FRAME) as f64 / 32.0;
    let fft = Fft::new(FRAME);
    let window = hann(FRAME);
    let (mut re, mut im) = (vec![0.0; FRAME], vec![0.0; FRAME]);
    let mut frames = Vec::new();
    let mut start = 0;
    while start < signal.len() {
        for i in 0..FRAME {
            re[i] = signal.get(start + i).copied().unwrap_or(0.0) * window[i];
            im[i] = 0.0;
        }
        fft.forward(&mut re, &mut im);
        let mut frame = [0.0; BANDS];
        for (k, band) in band_of.iter().enumerate().skip(1) {
            if let Some(b) = band {
                frame[*b] += f64::from(re[k] * re[k] + im[k] * im[k]) / reference;
            }
        }
        frames.push(frame);
        start += HOP;
    }
    frames
}

/// Give the masking of each frame: the power of each band spread over the
/// neighbour bands.
pub(super) fn spread(frames: &[Frame]) -> Vec<Frame> {
    let gain: [[f64; BANDS]; BANDS] = std::array::from_fn(|from| {
        std::array::from_fn(|to| {
            let db = if to >= from {
                UP_DB * (to - from) as f64
            } else {
                DOWN_DB * (from - to) as f64
            };
            10f64.powf(-db / 10.0)
        })
    });
    frames
        .iter()
        .map(|frame| {
            let mut out = [0.0; BANDS];
            for (power, row) in frame.iter().zip(&gain) {
                for (o, g) in out.iter_mut().zip(row) {
                    *o += power * g;
                }
            }
            out
        })
        .collect()
}

/// Give the threshold in quiet of each band as a power (Terhardt).
fn quiet() -> Frame {
    std::array::from_fn(|b| {
        let khz = (EDGES[b] * EDGES[b + 1]).sqrt() / 1_000.0;
        let spl =
            3.64 * khz.powf(-0.8) - 6.5 * (-0.6 * (khz - 3.3).powi(2)).exp() + 1e-3 * khz.powi(4);
        10f64.powf((spl - FULL_SCALE_SPL) / 10.0)
    })
}

/// Give the loudness of a band with the power `power` over the threshold `floor`.
fn loudness(power: f64, floor: f64) -> f64 {
    (power + floor).powf(ALPHA) - floor.powf(ALPHA)
}

/// Give the index in [`MASK_BANDS`] of a critical band.
fn region_of(band: usize) -> usize {
    let center = (EDGES[band] * EDGES[band + 1]).sqrt();
    MASK_BANDS
        .iter()
        .position(|(_, low, high)| center >= *low && center < *high)
        .unwrap_or(MASK_BANDS.len() - 1)
}

/// The loudness of a part alone and in the mix, in each band, summed over
/// the frames.
#[derive(Debug, Clone, Copy)]
pub(super) struct Heard {
    alone: Frame,
    heard: Frame,
    /// The loudest frame of the part alone.
    peak: f64,
}

impl Heard {
    /// Give the loudness of the part in the mix in percent of its loudness
    /// alone, or `None` for a part without sound.
    pub fn percent(&self) -> Option<f64> {
        // Under this a band is about 90 dB under full scale.
        (self.peak > 0.01).then(|| {
            let alone: f64 = self.alone.iter().sum();
            (1_000.0 * self.heard.iter().sum::<f64>() / alone).round() / 10.0
        })
    }

    /// Give the loudness of the part in the mix.
    fn loudness(&self) -> f64 {
        self.heard.iter().sum()
    }

    /// Give the index in [`MASK_BANDS`] of the band where the part loses the
    /// most loudness, or `None` if it loses almost nothing.
    pub fn drowns_in(&self) -> Option<usize> {
        let mut loss = [0.0; MASK_BANDS.len()];
        for b in 0..BANDS {
            loss[region_of(b)] += self.alone[b] - self.heard[b];
        }
        let (region, most) = loss.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
        (*most > DROWN_SHARE * self.alone.iter().sum::<f64>()).then_some(region)
    }
}

/// Give how much of `part` the masking `masker` (from [`spread`]) lets through.
pub(super) fn heard(part: &[Frame], masker: &[Frame]) -> Heard {
    let quiet = quiet();
    let mut result = Heard {
        alone: [0.0; BANDS],
        heard: [0.0; BANDS],
        peak: 0.0,
    };
    for (t, frame) in part.iter().enumerate() {
        let mut sum = 0.0;
        for b in 0..BANDS {
            let mask = masker.get(t).map_or(0.0, |m| m[b].max(0.0));
            let alone = loudness(frame[b], quiet[b]);
            sum += alone;
            result.alone[b] += alone;
            result.heard[b] += loudness(frame[b], quiet[b] + MASK_INDEX * mask);
        }
        result.peak = result.peak.max(sum);
    }
    result
}

/// Give the mark of an audible share in percent (not for "too loud").
pub(super) fn mark(percent: f64) -> &'static str {
    if percent < NOT_HEARD {
        "not heard"
    } else if percent < LOW {
        "low"
    } else {
        "good"
    }
}

/// Give the name of a band of [`MASK_BANDS`].
pub(super) fn band_name(region: usize) -> &'static str {
    MASK_BANDS[region].0
}

/// One part of the mix with the band power of its render.
pub(super) struct Part {
    name: String,
    group: Option<String>,
    power: Vec<Frame>,
}

impl Part {
    /// Tell if the part gives no sound in the range.
    fn is_silent(&self) -> bool {
        heard(&self.power, &[]).percent().is_none()
    }
}

/// A track whose signal does not go to the master: the audit does not judge it.
struct Outside {
    name: String,
    /// What the track is for, or why it is silent.
    reason: String,
}

impl Outside {
    /// Give the text for people.
    fn text(&self) -> String {
        format!("{} is not in the mix: {}.", self.name, self.reason)
    }
}

/// The audit of one part.
#[derive(Debug, Clone, PartialEq)]
struct Audit {
    name: String,
    group: Option<String>,
    /// The audible share in percent, or `None` for a part without sound.
    percent: Option<f64>,
    mark: &'static str,
    /// The share of the loudness of the mix in percent.
    loudness_share: f64,
    /// The band of [`MASK_BANDS`] where the part drowns.
    drowns_in: Option<usize>,
    /// The part that masks it most there.
    masked_by: Option<usize>,
}

/// Audit all parts: each part against the sum of the others.
fn audit(parts: &[Part]) -> Vec<Audit> {
    let spreads: Vec<Vec<Frame>> = parts.iter().map(|p| spread(&p.power)).collect();
    let frames = spreads.iter().map(Vec::len).max().unwrap_or(0);
    let mut total = vec![[0.0; BANDS]; frames];
    for s in &spreads {
        for (sum, frame) in total.iter_mut().zip(s) {
            for (a, b) in sum.iter_mut().zip(frame) {
                *a += b;
            }
        }
    }
    let quiet = quiet();
    let mut audits: Vec<(Audit, f64)> = parts
        .iter()
        .enumerate()
        .map(|(p, part)| {
            let masker: Vec<Frame> = total
                .iter()
                .zip(spreads[p].iter().chain(std::iter::repeat(&[0.0; BANDS])))
                .map(|(all, own)| std::array::from_fn(|b| all[b] - own[b]))
                .collect();
            let result = heard(&part.power, &masker);
            let drowns_in = result.drowns_in();
            // The part that masks most where this part loses its loudness.
            let masked_by = drowns_in.and_then(|region| {
                let mut scores = vec![0.0; parts.len()];
                for (t, frame) in part.power.iter().enumerate() {
                    for b in (0..BANDS).filter(|b| region_of(*b) == region) {
                        let lost = loudness(frame[b], quiet[b])
                            - loudness(frame[b], quiet[b] + MASK_INDEX * masker[t][b].max(0.0));
                        for (q, score) in scores.iter_mut().enumerate() {
                            if q != p {
                                *score += lost * spreads[q].get(t).map_or(0.0, |f| f[b]);
                            }
                        }
                    }
                }
                scores
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| **s > 0.0)
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map(|(q, _)| q)
            });
            let percent = result.percent();
            let audit = Audit {
                name: part.name.clone(),
                group: part.group.clone(),
                percent,
                mark: percent.map_or("silent", mark),
                loudness_share: 0.0,
                drowns_in,
                masked_by,
            };
            (audit, result.loudness())
        })
        .collect();
    let all: f64 = audits.iter().map(|(_, l)| l).sum();
    let sounding = audits.iter().filter(|(a, _)| a.percent.is_some()).count();
    let covered: Vec<usize> = audits
        .iter()
        .filter(|(a, _)| matches!(a.mark, "low" | "not heard"))
        .filter_map(|(a, _)| a.masked_by)
        .collect();
    for (p, (audit, loudness)) in audits.iter_mut().enumerate() {
        if all > 0.0 {
            audit.loudness_share = (1_000.0 * *loudness / all).round() / 10.0;
        }
        if sounding >= 3 && audit.loudness_share >= TOO_LOUD && covered.contains(&p) {
            audit.mark = "too loud";
        }
    }
    audits.into_iter().map(|(a, _)| a).collect()
}

/// Give the text of the audit of one part for people.
fn text_of(audit: &Audit, audits: &[Audit]) -> String {
    let Some(percent) = audit.percent else {
        return format!("{} plays no sound in the range.", audit.name);
    };
    let place = match (audit.drowns_in, audit.masked_by) {
        (Some(band), Some(q)) => format!("in {} under {}", band_name(band), audits[q].name),
        (Some(band), None) => format!("in {}", band_name(band)),
        _ => String::new(),
    };
    match audit.mark {
        "too loud" => {
            let covered: Vec<&str> = audits
                .iter()
                .filter(|a| matches!(a.mark, "low" | "not heard"))
                .filter(|a| a.masked_by.is_some_and(|q| audits[q].name == audit.name))
                .map(|a| a.name.as_str())
                .collect();
            format!(
                "{} is too loud: it has {} % of the loudness of the mix and covers {}.",
                audit.name,
                audit.loudness_share,
                covered.join(", ")
            )
        }
        "good" if place.is_empty() => format!("{} is heard well ({percent} %).", audit.name),
        "good" => format!(
            "{} is heard well ({percent} %). It loses the most {place}.",
            audit.name
        ),
        mark if place.is_empty() => format!("{}: {mark}, {percent} % heard.", audit.name),
        mark => format!(
            "{}: {mark}, {percent} % heard. It drowns {place}.",
            audit.name
        ),
    }
}

/// Prepare `mix_audit`: render each part of the mix alone and give how much
/// of each part the other parts let through.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn mix_audit(c: &mut Controller, args: MixAuditArgs) -> Result<Task, String> {
    let (range, range_name) = range_of(args.range.as_deref())?;
    crate::mcp::ears::request::check_render_length(c, range, ExportContent::Mix, 0.0)?;
    let focus = match args.track {
        Some(n) => {
            let track = c
                .project()
                .track(TrackId(n))
                .ok_or_else(|| format!("Track {n} does not exist."))?;
            if track.routing.group {
                return Err(format!(
                    "Track {n} is a group: give a track inside it. The parts are the tracks \
                     inside the groups."
                ));
            }
            Some(track.name.clone())
        }
        None => None,
    };
    c.store_plugin_states();
    let (names, exports): (Vec<_>, Vec<_>) = part_exports(c, range, None)?
        .into_iter()
        .map(|part| {
            let PartExport { name, export, .. } = part;
            ((name.clone(), part.group, part.closed), (name, export))
        })
        .unzip();
    let options = c.import_options(rate_of(c));
    Ok(Box::new(move || {
        let mut parts = Vec::new();
        let mut outside = Vec::new();
        for ((name, group, closed), (_, summary)) in names.into_iter().zip(run_exports(exports)) {
            let summary = summary?;
            let Some(file) = summary.files.first() else {
                continue;
            };
            let buffer = analysis::read_file(file, &options)?;
            let part = Part {
                name,
                group,
                power: band_power(&buffer),
            };
            // A closed track can still sound through a send before its fader.
            match closed {
                Some(reason) if part.is_silent() => outside.push(Outside {
                    name: part.name,
                    reason,
                }),
                _ => parts.push(part),
            }
        }
        Ok((
            answer(&audit(&parts), &outside, focus.as_deref(), &range_name),
            Pictures::new(),
        ))
    }))
}

/// Give the answer of `mix_audit`. `outside` has the tracks that the mix does not have.
fn answer(audits: &[Audit], outside: &[Outside], focus: Option<&str>, range: &str) -> Value {
    let mut table = String::from("part | heard % | mark | loudness share % | drowns in | under\n");
    let list: Vec<Value> = audits
        .iter()
        .map(|a| {
            let band = a.drowns_in.map(band_name);
            let under = a.masked_by.map(|q| audits[q].name.as_str());
            table.push_str(&format!(
                "{} | {} | {} | {} | {} | {}\n",
                a.name,
                a.percent.map_or("-".to_owned(), |p| p.to_string()),
                a.mark,
                a.loudness_share,
                band.unwrap_or("-"),
                under.unwrap_or("-"),
            ));
            json!({
                "part": a.name,
                "group": a.group,
                "audible_percent": a.percent,
                "mark": a.mark,
                "loudness_share_percent": a.loudness_share,
                "drowns_in": band,
                "masked_by": under,
                "text": text_of(a, audits),
            })
        })
        .collect();
    let mut ranked: Vec<&Audit> = audits.iter().filter(|a| a.percent.is_some()).collect();
    ranked.sort_by(|a, b| {
        a.percent
            .unwrap_or(0.0)
            .total_cmp(&b.percent.unwrap_or(0.0))
    });
    let ranking: Vec<String> = ranked
        .iter()
        .take(5)
        .filter(|a| a.mark != "good")
        .map(|a| text_of(a, audits))
        .collect();
    let count = |mark: &str| audits.iter().filter(|a| a.mark == mark).count();
    let of_focus = focus.and_then(|name| {
        let part = audits.iter().find(|a| a.name == name);
        let part = part.map(|a| text_of(a, audits));
        part.or_else(|| outside.iter().find(|o| o.name == name).map(Outside::text))
    });
    let summary = match of_focus {
        Some(text) => text,
        None => {
            let mut line = format!(
                "{} parts: {} good, {} low, {} not heard, {} too loud.",
                audits.len(),
                count("good"),
                count("low"),
                count("not heard"),
                count("too loud"),
            );
            if let Some(first) = ranking.first() {
                line.push_str(&format!(" The most masked: {first}"));
            }
            for track in outside {
                line.push_str(&format!(" {}", track.text()));
            }
            line
        }
    };
    json!({
        "range": range,
        "summary": summary,
        "parts": list,
        "not_in_mix": outside.iter()
            .map(|o| json!({ "part": o.name, "reason": o.reason }))
            .collect::<Vec<_>>(),
        "ranking": ranking,
        "table": table,
        "note": "A part is one track (also inside a group) with the sound of its sends in the \
                 return tracks, without the master effects. `audible_percent` is the loudness \
                 of the part in the mix against its loudness alone, from a partial loudness \
                 model in 24 critical bands: under 15 % is \"not heard\", under 40 % is \
                 \"low\". \"too loud\" is a part with half the loudness of the mix or more \
                 that covers a low part. `drowns_in` is the band where the part loses the most. \
                 `not_in_mix` has the tracks whose sound does not go to the master, for \
                 example a muted track that only controls a vocoder: they get no mark.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn sine(hz: f32, amplitude: f32) -> Vec<f32> {
        (0..RATE as usize * 2)
            .map(|i| amplitude * (2.0 * std::f32::consts::PI * hz * i as f32 / RATE as f32).sin())
            .collect()
    }

    fn noise(amplitude: f32) -> Vec<f32> {
        let mut seed = 7_u32;
        (0..RATE as usize * 2)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                amplitude * ((seed >> 8) as f32 / (1 << 24) as f32 * 2.0 - 1.0)
            })
            .collect()
    }

    fn part(name: &str, samples: Vec<f32>) -> Part {
        Part {
            name: name.into(),
            group: None,
            power: band_power(&AudioBuffer::new(RATE, vec![samples])),
        }
    }

    #[test]
    fn a_quiet_sine_under_noise_is_not_heard() {
        let audits = audit(&[part("Arp", sine(700.0, 0.003)), part("Grit", noise(0.3))]);
        assert_eq!(audits[0].mark, "not heard", "{audits:?}");
        assert_eq!(band_name(audits[0].drowns_in.unwrap()), "500 Hz-1 kHz");
        assert_eq!(audits[0].masked_by, Some(1));
        assert_eq!(audits[1].mark, "good", "{audits:?}");
        let text = text_of(&audits[0], &audits);
        assert!(text.contains("drowns in 500 Hz-1 kHz under Grit"), "{text}");
    }

    #[test]
    fn a_loud_sine_over_quiet_noise_is_heard() {
        let audits = audit(&[part("Lead", sine(700.0, 0.5)), part("Pad", noise(0.002))]);
        assert_eq!(audits[0].mark, "good", "{audits:?}");
        assert!(audits[0].percent.unwrap() > 80.0, "{audits:?}");
    }

    #[test]
    fn a_silent_part_and_a_part_that_covers_the_others() {
        let audits = audit(&[
            part("Wall", noise(0.5)),
            part("Arp", sine(1_500.0, 0.004)),
            part("Bell", sine(3_000.0, 0.004)),
            part("Gone", vec![0.0; RATE as usize * 2]),
        ]);
        assert_eq!(audits[3].mark, "silent", "{audits:?}");
        assert_eq!(audits[0].mark, "too loud", "{audits:?}");
        let value = answer(&audits, &[], Some("Arp"), "all");
        assert!(
            value["summary"]
                .as_str()
                .unwrap()
                .starts_with("Arp: not heard"),
            "{value}"
        );
        assert_eq!(value["ranking"].as_array().unwrap().len(), 3, "{value}");
    }
}
