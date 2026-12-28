//! The timbre of a sound against a reference sample for agents: `timbre_compare`.
//!
//! "Make the lead sound like this sample" needs numbers: how much darker,
//! softer, cleaner or narrower the lead is, how far its spectral envelope
//! is, and which parameters most likely close the gap. The subject is a
//! track (its render alone, from the render cache) or one note of an
//! instrument preset (like `preset_preview`). The project does not change.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::fft::{Fft, hann};
use sounder_dsp::onset;
use sounder_dsp::param::ParamInfo;
use sounder_dsp::synth2::Fx;
use sounder_engine::TrackId;
use sounder_model::InstrumentModel;
use sounder_modkit::EnvDef;

use super::analysis;
use super::checks::{self, Preview, mono, side_percent, spectrum_shape, tilt};
use super::ears::{
    Export, Pictures, Task, cache_folder, cached_export, clock_at, range_of, rate_of, size_of,
};
use super::hearing::{self, BarClock};
use super::paths::AgentPath;
use super::synth::{self, MoveBase};
use super::tools::references::TimbreArgs;
use crate::controller::{Controller, Stem};
use crate::project_io::{ExportContent, range_ticks};

/// The frame size and the step of the MFCC analysis.
const FRAME: usize = 2_048;
const HOP: usize = 1_024;
/// The mel bands of the MFCC from 40 Hz to 16 kHz.
const MEL_BANDS: usize = 40;
const MEL_HZ: (f64, f64) = (40.0, 16_000.0);
/// The range of the mel band levels in dB under the loudest band of a frame.
const MEL_RANGE_DB: f64 = 60.0;
/// The MFCC coefficients 1 to 12: coefficient 0 is the loudness.
const COEFFICIENTS: usize = 12;
/// A frame counts for the spectrum when it is at most this many dB under the loudest frame.
const BODY_DB: f64 = 30.0;
/// The step of the level envelope of the attack in seconds.
const ENVELOPE_STEP: f64 = 0.002;
/// The most notes that the attack measures.
const MAX_ATTACKS: usize = 300;
/// The MFCC distances under which two sounds are close, and similar.
const MFCC_CLOSE: f64 = 8.0;
const MFCC_SIMILAR: f64 = 20.0;
/// The most parameter suggestions.
const MAX_SUGGESTIONS: usize = 6;

/// The timbre of one sound in numbers.
#[derive(Debug, Clone, Serialize)]
pub struct Timbre {
    /// The name of the sound: the track, the preset or the file.
    pub name: String,
    /// The spectral centroid (of the magnitudes) in Hz: the brightness.
    pub centroid_hz: f64,
    /// The median rise time of the notes from 10 % to 90 % of their peak
    /// in ms, or `None` without a note.
    pub attack_ms: Option<f64>,
    /// The spectral flatness from 0 (pure tone) to 1 (white noise).
    pub flatness: f64,
    /// The side energy in percent of all energy: 0 is mono.
    pub width_percent: f64,
    /// The main pitch, or `None`.
    pub pitch: Option<String>,
    /// The loudness in LUFS.
    pub loudness_lufs: f64,
    /// The mean MFCC 1 to 12 of the sounding frames.
    #[serde(skip)]
    mfcc: Option<[f64; COEFFICIENTS]>,
    /// The main pitch in Hz.
    #[serde(skip)]
    pitch_hz: Option<f64>,
    /// The third-octave tone curve without the loudness.
    #[serde(skip)]
    tilt: Vec<(f64, f64)>,
}

/// Measure the timbre of `buffer`, or give `None` for silence (a peak under
/// -80 dBFS). `clock` is the bar grid of the buffer.
pub fn measure(name: &str, buffer: &AudioBuffer, clock: BarClock) -> Option<Timbre> {
    let rate = f64::from(buffer.sample_rate());
    let a = analysis::analyze(buffer);
    if a.peak_dbfs < -80.0 {
        return None;
    }
    let signal = mono(buffer);
    let (centroid, flatness) = spectrum_shape(&signal, rate);
    Some(Timbre {
        name: name.to_owned(),
        centroid_hz: centroid.round(),
        attack_ms: attack_ms(buffer, &signal),
        flatness: (flatness * 100.0).round() / 100.0,
        width_percent: side_percent(buffer),
        pitch: a.pitch_note,
        loudness_lufs: a.loudness_lufs,
        mfcc: mfcc(&signal, rate),
        pitch_hz: a.pitch_hz,
        tilt: tilt(&hearing::listen(buffer, clock)),
    })
}

impl Timbre {
    /// Give the MFCC distance to `other` (see [`mfcc_distance`]), or `None` if one is silent.
    pub fn distance(&self, other: &Timbre) -> Option<f64> {
        self.mfcc
            .zip(other.mfcc)
            .map(|(a, b)| r1(mfcc_distance(&a, &b)))
    }

    /// Give the brightness against `other` in percent: 0 is the same, -50
    /// is half the spectral centroid.
    pub fn brightness_percent(&self, other: &Timbre) -> f64 {
        (self.centroid_hz.max(1.0) / other.centroid_hz.max(1.0) * 100.0 - 100.0).round()
    }
}

/// Give the median rise time in ms of the notes of a sound: from 10 % to
/// 90 % of the peak of each note, in a level envelope of 2 ms steps. The
/// notes start at the transients and at the first sound. Notes more than
/// 30 dB under the loudest note do not count.
fn attack_ms(buffer: &AudioBuffer, signal: &[f32]) -> Option<f64> {
    let rate = f64::from(buffer.sample_rate());
    let step = ((rate * ENVELOPE_STEP) as usize).max(1);
    let envelope: Vec<f64> = signal
        .chunks(step)
        .map(|c| {
            (c.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / c.len() as f64).sqrt()
        })
        .collect();
    let loudest = envelope.iter().copied().fold(0.0, f64::max);
    if loudest <= 1e-6 {
        return None;
    }
    let mut starts: Vec<usize> = onset::transients(buffer, 0.5)
        .into_iter()
        .map(|s| s as usize / step)
        .collect();
    // The transients never give the first frame: the first sound is a note too.
    if let Some(first) = envelope.iter().position(|v| *v > loudest * 0.1)
        && starts
            .first()
            .is_none_or(|s| s.abs_diff(first) * step > rate as usize / 20)
    {
        starts.insert(0, first);
    }
    let reach = (0.5 / ENVELOPE_STEP) as usize;
    let back = (0.03 / ENVELOPE_STEP) as usize;
    let mut rises: Vec<f64> = Vec::new();
    for (i, start) in starts.iter().enumerate().take(MAX_ATTACKS) {
        let from = start.saturating_sub(back);
        let to = starts
            .get(i + 1)
            .copied()
            .unwrap_or(usize::MAX)
            .min(start + reach)
            .min(envelope.len());
        let Some((peak_at, peak)) = envelope[from..to]
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(k, v)| (from + k, *v))
        else {
            continue;
        };
        if peak < loudest * 10f64.powf(-BODY_DB / 20.0) {
            continue;
        }
        let low = (from..peak_at)
            .rev()
            .find(|k| envelope[*k] < peak * 0.1)
            .map_or(from, |k| k + 1);
        let high = (low..=peak_at)
            .find(|k| envelope[*k] >= peak * 0.9)
            .unwrap_or(peak_at);
        rises.push((high - low) as f64 * ENVELOPE_STEP * 1_000.0);
    }
    if rises.is_empty() {
        return None;
    }
    rises.sort_by(f64::total_cmp);
    Some(rises[rises.len() / 2].round())
}

/// Give the mel scale of a frequency.
fn mel(hz: f64) -> f64 {
    2_595.0 * (1.0 + hz / 700.0).log10()
}

/// Give the mean MFCC 1 to 12 of the frames of a signal that sound (at
/// most 30 dB under the loudest frame), or `None` for silence. The bands
/// are in dB, so the coefficients are in dB too and their distance does
/// not depend on the loudness.
fn mfcc(signal: &[f32], rate: f64) -> Option<[f64; COEFFICIENTS]> {
    let fft = Fft::new(FRAME);
    let window = hann(FRAME);
    let bin_hz = rate / FRAME as f64;
    let top = MEL_HZ.1.min(rate / 2.0);
    let (low, high) = (mel(MEL_HZ.0), mel(top));
    let edge = |k: usize| {
        let m = low + (high - low) * k as f64 / (MEL_BANDS + 1) as f64;
        700.0 * (10f64.powf(m / 2_595.0) - 1.0)
    };
    // The triangle of each band over the FFT bins.
    let bands: Vec<Vec<(usize, f64)>> = (0..MEL_BANDS)
        .map(|b| {
            let (left, center, right) = (edge(b), edge(b + 1), edge(b + 2));
            (1..FRAME / 2)
                .filter_map(|k| {
                    let hz = k as f64 * bin_hz;
                    let w = if hz <= left || hz >= right {
                        0.0
                    } else if hz <= center {
                        (hz - left) / (center - left)
                    } else {
                        (right - hz) / (right - center)
                    };
                    (w > 0.0).then_some((k, w))
                })
                .collect()
        })
        .collect();
    let rms: Vec<f64> = (0..signal.len().saturating_sub(FRAME) / HOP + 1)
        .map(|f| {
            let part = &signal[f * HOP..(f * HOP + FRAME).min(signal.len())];
            part.iter()
                .map(|x| f64::from(*x) * f64::from(*x))
                .sum::<f64>()
                / FRAME as f64
        })
        .collect();
    let loudest = rms.iter().copied().fold(0.0, f64::max);
    if loudest <= 1e-12 {
        return None;
    }
    let floor = loudest * 10f64.powf(-BODY_DB / 10.0);
    let (mut re, mut im) = (vec![0.0; FRAME], vec![0.0; FRAME]);
    let mut sum = [0.0; COEFFICIENTS];
    let mut frames = 0;
    for (f, _) in rms.iter().enumerate().filter(|(_, r)| **r >= floor) {
        for i in 0..FRAME {
            re[i] = signal.get(f * HOP + i).copied().unwrap_or(0.0) * window[i];
            im[i] = 0.0;
        }
        fft.forward(&mut re, &mut im);
        let levels: Vec<f64> = bands
            .iter()
            .map(|band| {
                let power: f64 = band
                    .iter()
                    .map(|(k, w)| f64::from(re[*k] * re[*k] + im[*k] * im[*k]) * w)
                    .sum();
                10.0 * (power + 1e-10).log10()
            })
            .collect();
        // Bands more than 60 dB under the loudest band count at that floor:
        // the empty bands of a dark sound do not set its envelope.
        let floor = levels.iter().copied().fold(f64::MIN, f64::max) - MEL_RANGE_DB;
        let levels: Vec<f64> = levels.into_iter().map(|l| l.max(floor)).collect();
        let n = MEL_BANDS as f64;
        for (c, value) in sum.iter_mut().enumerate() {
            let order = (c + 1) as f64;
            *value += (2.0 / n).sqrt()
                * levels
                    .iter()
                    .enumerate()
                    .map(|(b, l)| l * (std::f64::consts::PI * order * (b as f64 + 0.5) / n).cos())
                    .sum::<f64>();
        }
        frames += 1;
    }
    (frames > 0).then(|| sum.map(|s| s / f64::from(frames)))
}

/// Give the distance of two MFCC sets: the RMS of the differences of the
/// coefficients, in dB.
fn mfcc_distance(a: &[f64; COEFFICIENTS], b: &[f64; COEFFICIENTS]) -> f64 {
    (a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f64>() / COEFFICIENTS as f64).sqrt()
}

/// What the subject needs to come near the reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    Brighter,
    Darker,
    SharperAttack,
    SofterAttack,
    MoreNoise,
    LessNoise,
    Wider,
    Narrower,
}

impl Need {
    /// The parameter words of this need, and if the value goes up.
    fn params(self) -> (&'static [&'static str], bool) {
        match self {
            Self::Brighter => (&["cutoff", "drive"], true),
            Self::Darker => (&["cutoff"], false),
            Self::SharperAttack => (&["attack"], false),
            Self::SofterAttack => (&["attack"], true),
            Self::MoreNoise => (&["noise"], true),
            Self::LessNoise => (&["noise"], false),
            Self::Wider => (&["unison voices", "detune", "spread", "width"], true),
            Self::Narrower => (&["unison voices", "detune", "spread", "width"], false),
        }
    }

    /// The reason for people.
    fn reason(self) -> &'static str {
        match self {
            Self::Brighter => "darker than the reference",
            Self::Darker => "brighter than the reference",
            Self::SharperAttack => "a softer attack than the reference",
            Self::SofterAttack => "a sharper attack than the reference",
            Self::MoreNoise => "cleaner than the reference",
            Self::LessNoise => "noisier than the reference",
            Self::Wider => "narrower than the reference",
            Self::Narrower => "wider than the reference",
        }
    }
}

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

/// A parameter that a suggestion can name.
struct Knob {
    /// The owner for the answer: `{"track": n}`, `{"device": n}` or `{"preset": name}`.
    owner: Value,
    info: &'static ParamInfo,
    value: f32,
    /// Tells if the knob is of the instrument (the attack and the noise
    /// are only there: a compressor attack is another thing).
    instrument: bool,
}

/// Give the knobs of an instrument model for `owner`.
fn instrument_knobs(model: &InstrumentModel, owner: &Value) -> Vec<Knob> {
    let infos = sounder_engine::instrument_model_params(model);
    infos
        .iter()
        .enumerate()
        .map(|(i, info)| Knob {
            owner: owner.clone(),
            info,
            value: model.params.get(i).copied().unwrap_or(info.default),
            instrument: true,
        })
        .collect()
}

/// Give the knobs of the instrument and the devices of a track.
fn track_knobs(c: &Controller, track: TrackId) -> Vec<Knob> {
    let Some(t) = c.project().track(track) else {
        return Vec::new();
    };
    let mut knobs = t.instrument.as_ref().map_or_else(Vec::new, |model| {
        instrument_knobs(model, &json!({ "track": track.0 }))
    });
    for device in &t.devices {
        let infos = sounder_engine::model_params(device);
        knobs.extend(infos.iter().enumerate().map(|(i, info)| Knob {
            owner: json!({ "device": device.id.0, "device_name": device.name() }),
            info,
            value: device.params.get(i).copied().unwrap_or(info.default),
            instrument: false,
        }));
    }
    knobs
}

/// Tell if a knob is a parameter for the word of a need: its name has the
/// word, it is not a parameter of a modulator, and the attack and the noise
/// are parameters of the instrument (a compressor attack is another thing).
fn knob_fits(knob: &Knob, word: &str) -> bool {
    let name = knob.info.name.to_lowercase();
    let modulator = |words: &[&str]| words.iter().any(|w| name.contains(w));
    let other = match word {
        // The attack of a filter, a pitch or a mod envelope is not the attack of the sound.
        "attack" => modulator(&["filter", "mod", "lfo", "pitch"]),
        _ => modulator(&["filter env", "mod env", "lfo"]),
    };
    let instrument_only = matches!(word, "attack" | "noise" | "unison voices");
    let stepped_ok = knob.info.steps.is_empty() || word == "unison voices";
    name.contains(word) && !other && stepped_ok && (knob.instrument || !instrument_only)
}

/// Give the parameters that most likely close the gaps: for each need (the
/// largest gap first) at most two parameters whose name has a word of the
/// need and that are not at their limit in the needed direction.
fn suggestions(needs: &[(Need, f64)], knobs: &[Knob]) -> Vec<Value> {
    let mut list = Vec::new();
    for (need, _) in needs {
        let (words, up) = need.params();
        let fitting = words
            .iter()
            .flat_map(|word| knobs.iter().filter(move |k| knob_fits(k, word)))
            .filter(|k| {
                if up {
                    k.value < k.info.max - 1e-6
                } else {
                    k.value > k.info.min + 1e-6
                }
            })
            .take(2);
        for knob in fitting {
            let mut item = json!({
                "param": knob.info.name,
                "now": knob.info.format(knob.value),
                "direction": if up { "raise" } else { "lower" },
                "reason": need.reason(),
            });
            if let (Value::Object(map), Value::Object(owner)) = (&mut item, &knob.owner) {
                map.extend(owner.clone());
            }
            list.push(item);
        }
    }
    list.truncate(MAX_SUGGESTIONS);
    list
}

/// Change a parameter value in the direction of a need. `gap` is the size
/// of the gap (in octaves of the spectral centroid for the brightness): a
/// log parameter moves by the gap in octaves (0.5 to 3), a linear one by
/// 10 % to 40 % of its range, a whole number or a step by at least one.
fn nudge(info: &ParamInfo, value: f32, up: bool, gap: f32) -> f32 {
    let sign = if up { 1.0 } else { -1.0 };
    let new = if info.log && info.min > 0.0 {
        value.max(info.min) * 2f32.powf(sign * gap.clamp(0.5, 3.0))
    } else {
        value + sign * (0.1 + 0.3 * gap.clamp(0.0, 1.0)) * (info.max - info.min)
    };
    let new = if info.steps.is_empty() && info.unit != sounder_dsp::param::Unit::Integer {
        new
    } else if up {
        new.round().max(value + 1.0)
    } else {
        new.round().min(value - 1.0)
    };
    info.clamp(new)
}

/// The settings of the kit envelope that a "brighter" move puts on the
/// cutoff: a fast attack and a short decay to a low sustain.
const BRIGHT_ENVELOPE: EnvDef = EnvDef {
    delay: 0.0,
    attack: 0.003,
    hold: 0.0,
    decay: 0.35,
    sustain: 0.25,
    release: 0.3,
    attack_curve: 0.0,
    decay_curve: 0.0,
    release_curve: 0.0,
};

/// The most moves of one answer: `render_variants` takes 6 variants.
const MAX_MOVES: usize = 6;

/// Give the concrete moves for the synth of a track that most likely close
/// the gaps: for each need (the largest gap first) a new value of up to two
/// fitting parameters, and the effect chain or a kit envelope route of the
/// new synth features.
fn moves(base: &MoveBase, needs: &[(Need, f64)]) -> Vec<Value> {
    let knobs: Vec<(usize, Knob)> = base
        .infos
        .iter()
        .enumerate()
        .map(|(i, info)| {
            let knob = Knob {
                owner: Value::Null,
                info,
                value: base.value(i),
                instrument: true,
            };
            (i, knob)
        })
        .collect();
    let mut list = Vec::new();
    for &(need, gap) in needs {
        let (words, up) = need.params();
        let fitting = words
            .iter()
            .flat_map(|word| knobs.iter().filter(move |(_, k)| knob_fits(k, word)))
            .filter_map(|(i, k)| {
                let value = nudge(k.info, k.value, up, gap as f32);
                ((value - k.value).abs() > 1e-6).then_some((*i, value))
            })
            .take(2);
        for (index, value) in fitting {
            list.push(base.param_move(index, value, need.reason()));
        }
        let cutoff = knobs
            .iter()
            .find(|(_, k)| knob_fits(k, "cutoff"))
            .map(|(i, _)| *i);
        let extra = match need {
            Need::Brighter => vec![
                base.fx_move(Fx::Distortion, true, need.reason()),
                cutoff.and_then(|i| base.envelope_move(i, 0.35, BRIGHT_ENVELOPE, need.reason())),
            ],
            Need::Darker => vec![base.fx_move(Fx::Distortion, false, need.reason())],
            Need::Wider => vec![base.fx_move(Fx::Hyper, true, need.reason())],
            Need::Narrower => vec![base.fx_move(Fx::Hyper, false, need.reason())],
            _ => Vec::new(),
        };
        list.extend(extra.into_iter().flatten());
    }
    list.truncate(MAX_MOVES);
    list
}

/// Add the moves for the synth of a track and a ready `render_variants`
/// call with the moves as variants to the answer `value`.
fn add_moves(
    value: &mut Value,
    base: &MoveBase,
    needs: &[(Need, f64)],
    reference: &AgentPath,
    range: Option<&str>,
) {
    let moves = moves(base, needs);
    if moves.is_empty() {
        return;
    }
    let mut patches: Vec<Value> = moves.iter().map(|m| m["patch"].clone()).collect();
    if patches.len() == 1 {
        // `render_variants` needs two variants: the second one changes nothing.
        patches.push(json!({ "label": "no change" }));
    }
    value["try"] = json!({
        "tool": "render_variants",
        "args": {
            "change": "patch",
            "track": base.track,
            "range": range.unwrap_or("all"),
            "values": patches,
            "reference": reference,
        },
    });
    value["moves"] = json!(moves);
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
