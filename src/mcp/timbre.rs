//! The timbre of a sound against a reference sample for agents: `timbre_compare`.
//!
//! "Make the lead sound like this sample" needs numbers: how much darker,
//! softer, cleaner or narrower the lead is, how far its spectral envelope
//! is, and which parameters most likely close the gap. The subject is a
//! track (its render alone, from the render cache) or one note of an
//! instrument preset (like `preset_preview`). The project does not change.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sounder_engine::TrackId;

use self::measure::mfcc_distance;
pub use self::measure::{Timbre, measure};
use self::suggest::{Knob, Need, add_moves, instrument_knobs, suggestions, track_knobs};
use super::analysis;
use super::checks::{self, Preview};
use super::ears::{
    Export, Pictures, Task, cache_folder, cached_export, clock_at, range_of, rate_of, size_of,
};
use super::hearing::BarClock;
use super::synth::{self};
use super::tools::references::TimbreArgs;
use crate::controller::{Controller, Stem};
use crate::project_io::{ExportContent, range_ticks};

mod measure;
mod suggest;

/// The MFCC distances under which two sounds are close, and similar.
const MFCC_CLOSE: f64 = 8.0;
const MFCC_SIMILAR: f64 = 20.0;

/// The differences of the subject against the reference, with the needs
/// and the size of each gap (larger is farther).
struct Gaps {
    words: Vec<&'static str>,
    needs: Vec<(Need, f64)>,
    value: Value,
}

/// Give the differences of the subject against the reference.
fn gaps(subject: &Timbre, reference: &Timbre) -> Gaps {
    let mut words = Vec::new();
    let mut needs = Vec::new();
    let brightness = (subject.centroid_hz.max(1.0) / reference.centroid_hz.max(1.0)).log2();
    if brightness.abs() >= 0.2 {
        let darker = brightness < 0.0;
        words.push(if darker { "darker" } else { "brighter" });
        needs.push((
            if darker { Need::Brighter } else { Need::Darker },
            brightness.abs(),
        ));
    }
    let attack = subject.attack_ms.zip(reference.attack_ms);
    if let Some((s, r)) = attack {
        let ratio = ((s + 2.0) / (r + 2.0)).log2();
        if (s - r).abs() >= 10.0 && ratio.abs() >= 0.6 {
            let softer = ratio > 0.0;
            words.push(if softer { "softer" } else { "sharper" });
            needs.push((
                if softer {
                    Need::SharperAttack
                } else {
                    Need::SofterAttack
                },
                ratio.abs() / 2.0,
            ));
        }
    }
    let noise = subject.flatness - reference.flatness;
    if noise.abs() >= 0.05 {
        let cleaner = noise < 0.0;
        words.push(if cleaner { "cleaner" } else { "noisier" });
        needs.push((
            if cleaner {
                Need::MoreNoise
            } else {
                Need::LessNoise
            },
            noise.abs() * 5.0,
        ));
    }
    let width = subject.width_percent - reference.width_percent;
    if width.abs() >= 5.0 {
        let narrower = width < 0.0;
        words.push(if narrower { "narrower" } else { "wider" });
        needs.push((
            if narrower {
                Need::Wider
            } else {
                Need::Narrower
            },
            width.abs() / 20.0,
        ));
    }
    needs.sort_by(|a, b| b.1.total_cmp(&a.1));
    let distance = subject
        .mfcc
        .zip(reference.mfcc)
        .map(|(a, b)| r1(mfcc_distance(&a, &b)));
    let bands = band_difference(&subject.tilt, &reference.tilt);
    let value = json!({
        "brightness_percent": ((2f64.powf(brightness) - 1.0) * 100.0).round(),
        "attack_ms": attack.map(|(s, r)| s - r),
        "flatness": (noise * 100.0).round() / 100.0,
        "width_percent": r1(width),
        "mfcc_distance": distance,
        "bands_db": bands.iter().map(|(b, d)| json!({ "band": b, "db": d })).collect::<Vec<_>>(),
    });
    Gaps {
        words,
        needs,
        value,
    }
}

/// Give a value rounded to one decimal place.
fn r1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// Give the mean difference of two tone curves in broad bands (subject minus reference).
fn band_difference(subject: &[(f64, f64)], reference: &[(f64, f64)]) -> Vec<(String, f64)> {
    let broad = [
        ("bass", 20.0, 250.0),
        ("low mid", 250.0, 1_000.0),
        ("mid", 1_000.0, 4_000.0),
        ("presence", 4_000.0, 8_000.0),
        ("air", 8_000.0, 20_000.0),
    ];
    broad
        .iter()
        .filter_map(|(name, low, high)| {
            let values: Vec<f64> = subject
                .iter()
                .zip(reference)
                .filter(|(s, r)| s.1 > -100.0 && r.1 > -100.0 && s.0 >= *low && s.0 < *high)
                .map(|(s, r)| s.1 - r.1)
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

/// Give the answer of `timbre_compare`. `one_note` tells that the subject
/// is one note of a preset.
fn answer(subject: &Timbre, reference: &Timbre, knobs: &[Knob], one_note: bool) -> Value {
    let gaps = gaps(subject, reference);
    let mut words = match gaps.words.as_slice() {
        [] => format!(
            "{} is close to the reference sample in brightness, attack, noise and width.",
            subject.name
        ),
        [one] => format!("{} is {one} than the reference sample.", subject.name),
        [first @ .., last] => format!(
            "{} is {} and {last} than the reference sample.",
            subject.name,
            first.join(", ")
        ),
    };
    if let Some(distance) = gaps.value["mfcc_distance"].as_f64() {
        words.push_str(&match distance {
            d if d < MFCC_CLOSE => format!(" The spectral envelope is close (MFCC distance {d})."),
            d if d < MFCC_SIMILAR => {
                format!(" The spectral envelope is similar (MFCC distance {d}).")
            }
            d => format!(
                " The spectral envelope is far (MFCC distance {d}): another filter shape, \
                 oscillator wave or formant."
            ),
        });
    }
    // A track plays many notes: only the note of a preset has one pitch to compare.
    if let (true, Some(a), Some(b)) = (one_note, subject.pitch_hz, reference.pitch_hz)
        && (12.0 * (a / b).log2()).abs() >= 7.0
    {
        words.push_str(&format!(
            " The pitches differ ({} against {}): the brightness depends on the pitch, so \
             compare at the note of the sample.",
            subject.pitch.as_deref().unwrap_or("?"),
            reference.pitch.as_deref().unwrap_or("?")
        ));
    }
    let suggestions = suggestions(&gaps.needs, knobs);
    let mut summary = words.clone();
    if !suggestions.is_empty() {
        let first: Vec<String> = suggestions
            .iter()
            .take(3)
            .map(|s| {
                format!(
                    "{} {} (now {})",
                    s["direction"].as_str().unwrap_or_default(),
                    s["param"].as_str().unwrap_or_default(),
                    s["now"].as_str().unwrap_or_default()
                )
            })
            .collect();
        summary.push_str(&format!(" Try first: {}.", first.join(", ")));
    }
    json!({
        "summary": summary,
        "words": words,
        "subject": subject,
        "reference": reference,
        "difference": gaps.value,
        "suggestions": suggestions,
        "note": "The difference is the subject minus the reference. The brightness is the \
                 spectral centroid, the attack the median rise time of the notes from 10 % to \
                 90 % of their peak, the noise the spectral flatness. The MFCC distance \
                 compares the spectral envelope without the loudness (the RMS of the \
                 differences of MFCC 1 to 12 in dB): under 8 is close, from 20 it is far. The tone curves have their mean from 250 Hz to 4 kHz at 0 dB. \
                 Try the suggestions with render_variants.",
    })
}

/// Prepare `timbre_compare`: render the track or the preset and compare it
/// with the sample at `path`. `preset` is the preset file of `args.preset`.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn timbre_compare(
    c: &mut Controller,
    path: PathBuf,
    preset: Option<PathBuf>,
    args: &TimbreArgs,
) -> Result<Task, String> {
    let one_note = preset.is_some();
    let base = match (args.track, &preset) {
        (Some(track), None) => synth::move_base(c, TrackId(track)),
        _ => None,
    };
    let (reference_text, range_text) = (args.path.clone(), args.range.clone());
    let (export, name, knobs, clock): (Export, String, Vec<Knob>, BarClock) =
        match (args.track, preset) {
            (Some(track), None) => {
                let (range, _) = range_of(args.range.as_deref())?;
                crate::mcp::ears::request::check_render_length(c, range, ExportContent::Mix, 0.0)?;
                let id = TrackId(track);
                let name = c
                    .project()
                    .track(id)
                    .map(|t| t.name.clone())
                    .ok_or_else(|| format!("Track {track} does not exist."))?;
                c.store_plugin_states();
                let project = c
                    .stem_project(Stem::Track(id))
                    .ok_or_else(|| format!("Track {track} does not exist."))?;
                let dir = cache_folder(c)?;
                let start = range_ticks(c.project(), c.settings(), range).0;
                let export = cached_export(c, &dir, project, *c.settings(), range, 0.0);
                (export, name, track_knobs(c, id), clock_at(c, start))
            }
            (None, Some(file)) => {
                let Preview {
                    export,
                    facts,
                    instrument,
                    ..
                } = checks::prepare_preview(c, &file, args.note, false, args.length_beats)?;
                let owner = json!({ "preset": facts.name });
                let knobs = instrument
                    .as_ref()
                    .map_or_else(Vec::new, |m| instrument_knobs(m, &owner));
                (export, facts.name, knobs, clock_at(c, 0.0))
            }
            _ => return Err("Give one of `track` and `preset`.".into()),
        };
    let options = c.import_options(rate_of(c));
    let reference_clock = clock_at(c, 0.0);
    let (width, height) = size_of(args.image_width, args.image_height);
    let image = args.image.unwrap_or(true);
    Ok(Box::new(move || {
        let sample = analysis::read_file(&path, &options)?;
        let sample_name = file_name(&path);
        let reference = measure(&sample_name, &sample, reference_clock)
            .ok_or_else(|| format!("{sample_name} is silent: nothing to compare."))?;
        let summary = export()?;
        let file = summary.files.first().ok_or("The render gave no file.")?;
        let buffer = analysis::read_file(file, &options)?;
        let subject = measure(&name, &buffer, clock)
            .ok_or_else(|| format!("{name} is silent in the render: nothing to compare."))?;
        let mut pictures = Pictures::new();
        if image {
            let title = format!("Tone balance - reference (grey) and {name} (orange)");
            pictures.push((
                "timbre".to_owned(),
                checks::curves_picture(&title, &reference.tilt, &subject.tilt, &[], width, height)
                    .png()?,
            ));
        }
        let mut value = answer(&subject, &reference, &knobs, one_note);
        if let Some(base) = &base {
            let needs = gaps(&subject, &reference).needs;
            add_moves(
                &mut value,
                base,
                &needs,
                &reference_text,
                range_text.as_deref(),
            );
        }
        Ok((value, pictures))
    }))
}

/// Give the file name of a path for people.
fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use sounder_core::buffer::AudioBuffer;
    use sounder_core::time::TimeSignature;
    use sounder_dsp::param::{ParamInfo, Unit};
    use sounder_model::SongModel;

    use super::*;

    const RATE: u32 = 48_000;

    fn clock() -> BarClock {
        let timeline =
            SongModel::default().timeline(f64::from(RATE), 120.0, TimeSignature::default());
        BarClock::new(timeline, f64::from(RATE), 0.0, &[])
    }

    /// Four notes of A3 with `harmonics` harmonics of falling level, a rise
    /// of `attack` seconds and a fade, in stereo with no side signal.
    fn notes(harmonics: u32, attack: f64) -> AudioBuffer {
        let rate = f64::from(RATE);
        let mut signal = Vec::new();
        for _ in 0..4 {
            signal.extend((0..(0.5 * rate) as usize).map(|i| {
                let t = i as f64 / rate;
                let level = (t / attack.max(1e-3)).min(1.0) * (1.0 - t / 0.5).max(0.0).sqrt();
                let tone: f64 = (1..=harmonics)
                    .map(|h| {
                        (std::f64::consts::TAU * 220.0 * f64::from(h) * t).sin() / f64::from(h)
                    })
                    .sum();
                (0.2 * level * tone) as f32
            }));
        }
        AudioBuffer::new(RATE, vec![signal.clone(), signal])
    }

    static CUTOFF: ParamInfo =
        ParamInfo::log("Filter 1 cutoff", 20.0, 20_000.0, 1_500.0, Unit::Hertz);
    static ATTACK: ParamInfo = ParamInfo::log("Amp attack", 0.001, 10.0, 0.005, Unit::Seconds);
    static ENV_ATTACK: ParamInfo =
        ParamInfo::log("Filter attack", 0.001, 10.0, 0.005, Unit::Seconds);

    #[test]
    fn the_same_sound_is_close_to_itself() {
        let a = measure("Lead", &notes(20, 0.005), clock()).unwrap();
        let v = answer(&a, &a.clone(), &[], false);
        assert_eq!(v["difference"]["mfcc_distance"], 0.0, "{v}");
        assert!(v["words"].as_str().unwrap().contains("is close to"), "{v}");
        assert_eq!(v["suggestions"].as_array().unwrap().len(), 0, "{v}");
    }

    #[test]
    fn a_dark_soft_lead_is_darker_and_softer_and_gets_the_cutoff_and_the_attack() {
        let lead = measure("Lead", &notes(3, 0.12), clock()).unwrap();
        let sample = measure("sample.wav", &notes(30, 0.002), clock()).unwrap();
        assert!(lead.centroid_hz < sample.centroid_hz, "{lead:?} {sample:?}");
        let (a, b) = (lead.attack_ms.unwrap(), sample.attack_ms.unwrap());
        assert!(a > 60.0 && b < 15.0, "{a} {b}");
        let knobs = [&CUTOFF, &ENV_ATTACK, &ATTACK].map(|info| Knob {
            owner: json!({ "track": 3 }),
            info,
            value: info.default,
            instrument: true,
        });
        let v = answer(&lead, &sample, &knobs, false);
        let words = v["words"].as_str().unwrap();
        assert!(words.starts_with("Lead is darker and softer than"), "{v}");
        assert!(
            v["difference"]["mfcc_distance"].as_f64().unwrap() >= MFCC_CLOSE,
            "{v}"
        );
        let suggestions = v["suggestions"].as_array().unwrap();
        let named: Vec<(&str, &str)> = suggestions
            .iter()
            .map(|s| {
                (
                    s["param"].as_str().unwrap(),
                    s["direction"].as_str().unwrap(),
                )
            })
            .collect();
        assert!(named.contains(&("Filter 1 cutoff", "raise")), "{v}");
        assert!(named.contains(&("Amp attack", "lower")), "{v}");
        // The attack of the filter envelope is not the attack of the sound.
        assert!(!named.iter().any(|(p, _)| *p == "Filter attack"), "{v}");
        assert_eq!(suggestions[0]["track"], 3, "{v}");
        assert!(
            v["summary"].as_str().unwrap().contains("Try first: "),
            "{v}"
        );
    }
}
