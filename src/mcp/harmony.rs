//! The harmony of the audio for agents: the chord of each bar and the key
//! from a chroma of the render, next to the chords of the MIDI notes of
//! `music_check`.
//!
//! The notes say what a part should play. The render says what it plays: a
//! preset with another oscillator pitch, a pitch effect or a sample in
//! another key plays other chords than the notes. The chroma counts the
//! spectral peaks of each pitch class and leaves out the overtones of a
//! lower peak (the 3rd, 5th, 6th, 7th, 9th and 10th harmonic), so one
//! bright note does not read as a chord.

use serde_json::{Value, json};
use sounder_dsp::fft::{Fft, hann};
use sounder_model::ProjectScale;

use super::analysis;
use super::checks::{level_at, mono};
use super::ears::{Pictures, Task, cache_folder, cached_export, clock_at, range_of, rate_of};
use super::music::{self, Bar, Chord, Part};
use super::tools::MusicCheckArgs;
use crate::controller::{Controller, Stem};
use crate::project_io::ExportContent;

/// The frame size of the spectral peaks: 8192 samples (5.9 Hz bins at 48 kHz).
const SIZE: usize = 8_192;
/// The range of the spectral peaks in Hz.
const LOWEST_HZ: f64 = 30.0;
const HIGHEST_HZ: f64 = 6_000.0;
/// The peaks of the chroma: higher peaks are mostly overtones.
const CHROMA_HZ: (f64, f64) = (50.0, 2_100.0);
/// A peak counts when it is at most this many dB under the loudest peak of its frame.
const PEAK_RANGE_DB: f64 = 50.0;
/// A peak this many semitones or less from a note of the equal scale counts for its pitch class.
const PITCH_CLASS_TOLERANCE: f64 = 0.4;
/// The harmonics that are not an octave of the fundamental: an overtone of
/// a lower peak at one of them does not count in the chroma.
const OVERTONES: [f64; 6] = [3.0, 5.0, 6.0, 7.0, 9.0, 10.0];
/// A bar is silent when each part is under this RMS level in dBFS.
const SILENT_DB: f64 = -60.0;
/// A pitch class takes part in a chord comparison with this share of the bar or more.
const CLEAR_SHARE: f64 = 0.1;
/// The most bars that the summary names.
const MAX_NAMED: usize = 4;

/// A spectral peak: the frequency in Hz and the magnitude.
pub(super) type Peak = (f64, f64);

/// The FFT and the buffers for the spectral peaks of many frames.
pub(super) struct Spectra {
    fft: Fft,
    window: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Spectra {
    /// Make the FFT and its buffers.
    pub(super) fn new() -> Self {
        Self {
            fft: Fft::new(SIZE),
            window: hann(SIZE),
            re: vec![0.0; SIZE],
            im: vec![0.0; SIZE],
        }
    }

    /// Give the spectral peaks from 30 Hz to 6 kHz of the Hann frame of
    /// `signal` that starts at sample `start` (zeros after the end), with a
    /// parabola through the three bins of each peak for its frequency.
    pub(super) fn peaks(&mut self, signal: &[f32], start: usize, rate: f64) -> Vec<Peak> {
        for i in 0..SIZE {
            self.re[i] = signal.get(start + i).copied().unwrap_or(0.0) * self.window[i];
            self.im[i] = 0.0;
        }
        self.fft.forward(&mut self.re, &mut self.im);
        let bin_hz = rate / SIZE as f64;
        let (low, high) = (
            ((LOWEST_HZ / bin_hz) as usize).max(1),
            ((HIGHEST_HZ / bin_hz) as usize).min(SIZE / 2 - 1),
        );
        let magnitude: Vec<f64> = (0..=high + 1)
            .map(|k| f64::from(self.re[k].hypot(self.im[k])))
            .collect();
        let loudest = magnitude[low..=high].iter().copied().fold(0.0, f64::max);
        if loudest <= 1e-9 {
            return Vec::new();
        }
        let floor = loudest * 10f64.powf(-PEAK_RANGE_DB / 20.0);
        (low..=high)
            .filter(|&k| {
                magnitude[k] > floor
                    && magnitude[k] > magnitude[k - 1]
                    && magnitude[k] >= magnitude[k + 1]
            })
            .map(|k| {
                let db = |k: usize| 20.0 * magnitude[k].max(1e-12).log10();
                let (a, b, c) = (db(k - 1), db(k), db(k + 1));
                let curve = a - 2.0 * b + c;
                let shift = if curve.abs() > 1e-9 {
                    (0.5 * (a - c) / curve).clamp(-0.5, 0.5)
                } else {
                    0.0
                };
                ((k as f64 + shift) * bin_hz, magnitude[k])
            })
            .collect()
    }

    /// Give the chroma of the part of `signal` from sample `from` to `to`:
    /// frames of 8192 samples with a step of 4096, at least one frame.
    pub(super) fn chroma(
        &mut self,
        signal: &[f32],
        from: usize,
        to: usize,
        rate: f64,
    ) -> [f64; 12] {
        let mut chroma = [0.0; 12];
        let mut start = from;
        loop {
            let peaks = self.peaks(&signal[..to.min(signal.len())], start, rate);
            for (c, w) in chroma.iter_mut().zip(pitch_classes(&peaks)) {
                *c += w;
            }
            start += SIZE / 2;
            if start + SIZE > to {
                break;
            }
        }
        chroma
    }
}

/// Give the weight of each pitch class of the peaks of one frame. A peak
/// that is an overtone (not an octave) of a lower peak of at least half its
/// magnitude does not count, nor a peak between two notes of the scale.
pub(super) fn pitch_classes(peaks: &[Peak]) -> [f64; 12] {
    let mut weights = [0.0; 12];
    for &(hz, magnitude) in peaks {
        if !(CHROMA_HZ.0..=CHROMA_HZ.1).contains(&hz) {
            continue;
        }
        let overtone = peaks.iter().any(|&(low, m)| {
            low < hz
                && m >= 0.5 * magnitude
                && OVERTONES
                    .iter()
                    .any(|h| (1_200.0 * (hz / (low * h)).log2()).abs() < 30.0)
        });
        let midi = 69.0 + 12.0 * (hz / 440.0).log2();
        if overtone || (midi - midi.round()).abs() > PITCH_CLASS_TOLERANCE {
            continue;
        }
        weights[(midi.round() as i64).rem_euclid(12) as usize] += magnitude;
    }
    weights
}

/// Give the share of the magnitude of the peaks that the harmonics of `f0`
/// explain, from 0 to 1: a peak within a tenth of the harmonic distance
/// and 40 cents of harmonic 1 to 30. The pitch of a sound has a high share. A formant (a
/// strong band of a few harmonics) or noise has a low one.
pub(super) fn harmonic_fit(peaks: &[Peak], f0: f64) -> f64 {
    let total: f64 = peaks.iter().map(|p| p.1).sum();
    if total <= 0.0 || f0 <= 0.0 {
        return 0.0;
    }
    let explained: f64 = peaks
        .iter()
        .filter(|(hz, _)| {
            let ratio = hz / f0;
            let h = ratio.round();
            (1.0..=30.0).contains(&h)
                && (ratio - h).abs() < 0.1
                && (1_200.0 * (ratio / h).log2()).abs() < 40.0
        })
        .map(|p| p.1)
        .sum();
    explained / total
}

/// Give the chroma of a whole signal: the weight of each pitch class.
pub fn chroma(signal: &[f32], rate: f64) -> [f64; 12] {
    Spectra::new().chroma(signal, 0, signal.len(), rate)
}

/// One pitched MIDI part with the mono signal of its render.
pub struct PartSound {
    /// The notes of the part.
    pub part: Part,
    /// The render of the track alone, mono.
    pub signal: Vec<f32>,
}

/// The chord comparison of one bar.
struct BarHarmony {
    bar: u64,
    midi: Option<Chord>,
    audio: Option<Chord>,
    silent: bool,
    /// `Some(true)` when the chords agree, `None` when there is nothing to compare.
    agree: Option<bool>,
}

/// Give the pitch classes with a clear share of the weights.
fn clear_classes(weights: &[f64; 12]) -> Vec<u8> {
    let total: f64 = weights.iter().sum();
    (0..12u8)
        .filter(|pc| total > 0.0 && weights[usize::from(*pc)] >= total * CLEAR_SHARE)
        .collect()
}

/// Tell if the audio chord agrees with the MIDI chord: the same root (and
/// the same third when both have a clear third), or each tone of the audio
/// chord is a clear pitch class of the notes (F m7 and A flat major), or
/// the chords share three tones and the notes play each tone of the audio
/// chord. A chord and its relative seventh chord (A major and F# m7, A maj7
/// and C# m7) are one sound with another name: a loud melody note decides
/// the name (D102).
fn agrees(midi: Chord, audio: Chord, midi_weights: &[f64; 12], audio_weights: &[f64; 12]) -> bool {
    let (notes, sound) = (clear_classes(midi_weights), clear_classes(audio_weights));
    let third = |root: u8, clear: &[u8]| {
        [3, 4]
            .into_iter()
            .find(|i| clear.contains(&((root + i) % 12)))
    };
    if midi.root == audio.root {
        let (a, b) = (third(midi.root, &notes), third(audio.root, &sound));
        return a.is_none() || b.is_none() || a == b;
    }
    let tones: Vec<u8> = (0..12u8).filter(|pc| audio.has(*pc)).collect();
    if tones.iter().all(|pc| notes.contains(pc)) {
        return true;
    }
    let shared = tones.iter().filter(|pc| midi.has(**pc)).count();
    shared >= 3 && tones.iter().all(|pc| midi_weights[usize::from(*pc)] > 0.0)
}

/// Give the cosine of two pitch class vectors, the second rotated up by `shift` semitones.
fn cosine(audio: &[f64; 12], midi: &[f64; 12], shift: usize) -> f64 {
    let rotated = |pc: usize| midi[(pc + 12 - shift) % 12];
    let dot: f64 = (0..12).map(|pc| audio[pc] * rotated(pc)).sum();
    let (a, m) = (
        audio.iter().map(|x| x * x).sum::<f64>().sqrt(),
        midi.iter().map(|x| x * x).sum::<f64>().sqrt(),
    );
    if a <= 0.0 || m <= 0.0 {
        0.0
    } else {
        dot / (a * m)
    }
}

/// The pitch of a part against its notes: the shift in semitones that fits
/// best (0: as written) and the mean fit of the notes as written and with that shift.
struct PartFit {
    shift: i32,
    as_written: f64,
    shifted: f64,
    bars: usize,
}

/// Give the pitch fit of one part over its bars with notes and sound.
fn part_fit(midi: &[[f64; 12]], audio: &[[f64; 12]]) -> Option<PartFit> {
    let pairs: Vec<(&[f64; 12], &[f64; 12])> = midi
        .iter()
        .zip(audio)
        .filter(|(m, a)| m.iter().sum::<f64>() > 0.0 && a.iter().sum::<f64>() > 0.0)
        .collect();
    if pairs.is_empty() {
        return None;
    }
    let mean = |shift: i32| {
        let k = shift.rem_euclid(12) as usize;
        pairs.iter().map(|(m, a)| cosine(a, m, k)).sum::<f64>() / pairs.len() as f64
    };
    let best = (-5..=6)
        .max_by(|a, b| mean(*a).total_cmp(&mean(*b)))
        .unwrap_or(0);
    Some(PartFit {
        shift: best,
        as_written: mean(0),
        shifted: mean(best),
        bars: pairs.len(),
    })
}

/// Tell if a part sounds shifted: the shift fits clearly better than the notes as written.
fn is_shifted(fit: &PartFit) -> bool {
    fit.shift != 0 && fit.shifted >= 0.7 && fit.shifted >= fit.as_written + 0.15
}

/// Give a chord name or `-`.
fn name_of(chord: Option<Chord>) -> String {
    chord.map_or_else(|| "-".to_owned(), Chord::name)
}

/// Give a round percent.
fn percent(share: f64) -> f64 {
    (share * 100.0).round()
}

/// Compare the chords of the audio of the pitched parts with the chords of
/// their notes in each bar. `seconds` gives the time in the renders of a
/// tick from the range start. Gives the `audio` part of `music_check`.
pub fn audio_check(
    parts: &[PartSound],
    rate: f64,
    bars: &[Bar],
    seconds: &dyn Fn(f64) -> f64,
    scale: Option<ProjectScale>,
) -> Value {
    let mut spectra = Spectra::new();
    let sample = |tick: f64| (seconds(tick).max(0.0) * rate) as usize;
    // The chroma, the level and the MIDI weights of each part in each bar.
    let mut audio: Vec<Vec<[f64; 12]>> = Vec::new();
    let mut midi: Vec<Vec<[f64; 12]>> = Vec::new();
    let mut loud: Vec<Vec<bool>> = Vec::new();
    for p in parts {
        let mut a = Vec::new();
        let mut m = Vec::new();
        let mut l = Vec::new();
        for (_, from, to) in bars {
            let level = level_at(&p.signal, rate, seconds(*from), seconds(*to));
            l.push(level > SILENT_DB);
            a.push(if level > SILENT_DB {
                spectra.chroma(&p.signal, sample(*from), sample(*to), rate)
            } else {
                [0.0; 12]
            });
            m.push(music::bar_weights(&p.part.notes, *from, *to).0);
        }
        audio.push(a);
        midi.push(m);
        loud.push(l);
    }
    // The parts from the lowest mean note up: the lowest part that sounds
    // in a bar gives the bass of its chord.
    let mut low_first: Vec<(usize, f64)> = parts
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.part.notes.is_empty())
        .map(|(i, p)| {
            let n = p.part.notes.len() as f64;
            (
                i,
                p.part.notes.iter().map(|n| f64::from(n.pitch)).sum::<f64>() / n,
            )
        })
        .collect();
    low_first.sort_by(|a, b| a.1.total_cmp(&b.1));
    let pitched: Vec<&Part> = parts.iter().map(|p| &p.part).collect();
    let mut total = [0.0; 12];
    let mut rows = Vec::new();
    for (b, (bar, from, to)) in bars.iter().enumerate() {
        let sum = |vectors: &[Vec<[f64; 12]>]| {
            let mut s = [0.0; 12];
            for v in vectors {
                s.iter_mut().zip(v[b]).for_each(|(x, y)| *x += y);
            }
            s
        };
        let (sound, notes) = (sum(&audio), sum(&midi));
        total.iter_mut().zip(sound).for_each(|(x, y)| *x += y);
        let root = low_first
            .iter()
            .map(|(i, _)| &audio[*i][b])
            .find(|c| c.iter().sum::<f64>() > 0.0)
            .and_then(|c| {
                (0..12u8).max_by(|x, y| c[usize::from(*x)].total_cmp(&c[usize::from(*y)]))
            });
        let silent = !loud.iter().any(|l| l[b]);
        let midi_chord = music::bar_chord(&pitched, *from, *to);
        let audio_chord = if silent {
            None
        } else {
            music::find_chord(&sound, root)
        };
        let agree = match (midi_chord, audio_chord) {
            (Some(m), Some(a)) => Some(agrees(m, a, &notes, &sound)),
            (Some(_), None) if silent => Some(false),
            _ => None,
        };
        rows.push(BarHarmony {
            bar: *bar,
            midi: midi_chord,
            audio: audio_chord,
            silent,
            agree,
        });
    }
    let fits: Vec<(String, Option<PartFit>)> = parts
        .iter()
        .zip(audio.iter().zip(&midi))
        .map(|(p, (a, m))| (p.part.name.clone(), part_fit(m, a)))
        .collect();
    answer(&rows, &fits, &total, scale)
}

/// Give the `audio` answer of `music_check`.
fn answer(
    rows: &[BarHarmony],
    fits: &[(String, Option<PartFit>)],
    total: &[f64; 12],
    scale: Option<ProjectScale>,
) -> Value {
    let compared = rows.iter().filter(|r| r.agree.is_some()).count();
    let differ: Vec<&BarHarmony> = rows.iter().filter(|r| r.agree == Some(false)).collect();
    let mut table = String::from("bar | MIDI chord | audio chord | compare\n");
    for r in rows {
        let compare = match r.agree {
            Some(true) => "same",
            Some(false) if r.silent => "silent",
            Some(false) => "differs",
            None => "-",
        };
        table.push_str(&format!(
            "{} | {} | {} | {compare}\n",
            r.bar,
            name_of(r.midi),
            name_of(r.audio)
        ));
    }
    let difference_text = |r: &BarHarmony| {
        if r.silent {
            format!(
                "bar {}: the MIDI says {}, the audio is silent",
                r.bar,
                name_of(r.midi)
            )
        } else {
            format!(
                "bar {}: the MIDI says {}, the audio sounds like {}",
                r.bar,
                name_of(r.midi),
                name_of(r.audio)
            )
        }
    };
    let mut summary = Vec::new();
    let key = music::find_key_near(total, scale);
    if let Some(key) = key {
        summary.push(format!("The audio fits {}.", key.text()));
    }
    if compared == 0 {
        summary.push("No bar has a chord in the notes and in the audio to compare.".to_owned());
    } else if differ.is_empty() {
        summary.push(format!(
            "The audio plays the chords of the notes in all {compared} bars with a chord."
        ));
    } else {
        let named: Vec<String> = differ
            .iter()
            .take(MAX_NAMED)
            .map(|r| difference_text(r))
            .collect();
        summary.push(format!(
            "The audio differs from the notes in {} of {compared} bars: {}{}.",
            differ.len(),
            named.join("; "),
            if differ.len() > MAX_NAMED {
                "; ..."
            } else {
                ""
            }
        ));
    }
    let mut parts = Vec::new();
    for (name, fit) in fits {
        let Some(fit) = fit else {
            continue;
        };
        let text = if is_shifted(fit) {
            let text = format!(
                "{name} sounds {} semitone{} {} than its notes: check the pitch of its sound (oscillator semi or octave, a pitch effect, the key of a sample).",
                fit.shift.abs(),
                if fit.shift.abs() == 1 { "" } else { "s" },
                if fit.shift > 0 { "higher" } else { "lower" }
            );
            summary.push(text.clone());
            text
        } else if fit.as_written < 0.5 {
            format!(
                "{name} fits its notes only {} %: a noise sound, a formant or many overtones.",
                percent(fit.as_written)
            )
        } else {
            format!(
                "{name} sounds as its notes ({} %).",
                percent(fit.as_written)
            )
        };
        parts.push(json!({
            "part": name,
            "fit_percent": percent(fit.as_written),
            "shift_semitones": if is_shifted(fit) { fit.shift } else { 0 },
            "shifted_fit_percent": percent(fit.shifted),
            "bars": fit.bars,
            "text": text,
        }));
    }
    json!({
        "summary": summary.join(" "),
        "key": key.map(|k| k.json()),
        "compared_bars": compared,
        "differing_bars": differ.len(),
        "differences": differ.iter().map(|r| json!({
            "bar": r.bar,
            "midi": name_of(r.midi),
            "audio": name_of(r.audio),
            "text": difference_text(r),
        })).collect::<Vec<_>>(),
        "parts": parts,
        "bars": rows.iter().map(|r| json!({
            "bar": r.bar,
            "midi": r.midi.map(Chord::name),
            "audio": r.audio.map(Chord::name),
            "agree": r.agree,
        })).collect::<Vec<_>>(),
        "table": table,
        "note": "The audio chords come from a chroma of the render of each pitched MIDI track \
                 alone (no drums, no audio tracks, no returns), without the overtones of lower \
                 peaks. A part fit is the mean cosine of its notes and its chroma in its bars. \
                 A part that sounds shifted plays other pitches than its notes.",
    })
}

/// The fit of the notes in percent under which a part has no clear pitch.
const UNPITCHED_FIT_PERCENT: f64 = 40.0;

/// Give the names of the parts of an `audio` answer that have no clear
/// pitch: a low fit to their notes and no shift that fits.
fn unpitched_parts(audio: &Value) -> Vec<String> {
    audio["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| {
            p["fit_percent"].as_f64().unwrap_or(100.0) < UNPITCHED_FIT_PERCENT
                && p["shift_semitones"].as_i64() == Some(0)
        })
        .filter_map(|p| p["part"].as_str().map(str::to_owned))
        .collect()
}

/// Prepare `music_check`: the check of the notes, and with `audio` (the
/// default) the chords of the render of each pitched MIDI track next to
/// the chords of the notes.
///
/// # Errors
///
/// Gives a message for an incorrect range or a render that is too long.
pub fn music_check(c: &mut Controller, args: MusicCheckArgs) -> Result<Task, String> {
    let value = music::check_tool(c, args.range.as_deref())?;
    if !args.audio.unwrap_or(true) {
        return Ok(Box::new(move || Ok((value, Pictures::new()))));
    }
    let (range, _) = range_of(args.range.as_deref())?;
    super::agent::check_render_length(c, range, ExportContent::Mix, 0.0)?;
    let r = music::range_of(c, args.range.as_deref())?;
    // The note check runs again without the parts that have no clear pitch.
    let all_parts = r.parts.clone();
    let notices: Vec<String> = r.notices.iter().map(|(_, n)| n.clone()).collect();
    let range_name = r.name.clone();
    let timeline = c.tempo_timeline(f64::from(crate::project_io::EXPORT_RATE));
    let place = move |tick: f64| {
        let p = timeline.position(r.start + tick);
        format!("{}.{}", p.bar, p.beat)
    };
    let parts: Vec<Part> = r
        .parts
        .into_iter()
        .filter(|p| !p.drums && !p.notes.is_empty())
        .collect();
    c.store_plugin_states();
    let dir = cache_folder(c)?;
    let settings = *c.settings();
    let mut exports = Vec::new();
    for p in &parts {
        let project = c
            .stem_project(Stem::Track(p.track))
            .ok_or_else(|| format!("Track {} does not exist.", p.track.0))?;
        exports.push((
            p.name.clone(),
            cached_export(c, &dir, project, settings, range, 0.0),
        ));
    }
    let clock = clock_at(c, r.start);
    let (start, bars) = (r.start, r.bars);
    let scale = c.project().song().scale;
    let mut rate = f64::from(rate_of(c));
    let options = c.import_options(rate_of(c));
    Ok(Box::new(move || {
        let mut value = value;
        let mut sounds = Vec::new();
        for (part, (_, summary)) in parts.into_iter().zip(super::ears::run_exports(exports)) {
            let summary = summary?;
            let file = summary.files.first().ok_or("The render gave no file.")?;
            let buffer = analysis::read_file(file, &options)?;
            rate = f64::from(buffer.sample_rate());
            sounds.push(PartSound {
                part,
                signal: mono(&buffer),
            });
        }
        let seconds = |tick: f64| clock.seconds_at(start + tick);
        let mut audio = if sounds.is_empty() {
            json!({ "summary": "No pitched MIDI part plays in the range." })
        } else {
            audio_check(&sounds, rate, &bars, &seconds, scale)
        };
        // D124: a part without a clear pitch (speech, noise) has notes that
        // only trigger it. Its notes leave the key, chord and clash checks.
        let unpitched = unpitched_parts(&audio);
        if !unpitched.is_empty() {
            let skipped: Vec<Value> = audio["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| unpitched.iter().any(|u| p["part"] == u.as_str()))
                .cloned()
                .collect();
            sounds.retain(|s| !unpitched.contains(&s.part.name));
            audio = if sounds.is_empty() {
                json!({ "summary": "No pitched MIDI part plays in the range.", "parts": [] })
            } else {
                audio_check(&sounds, rate, &bars, &seconds, scale)
            };
            if let Some(list) = audio["parts"].as_array_mut() {
                list.extend(skipped);
            }
            let kept: Vec<Part> = all_parts
                .iter()
                .filter(|p| !unpitched.contains(&p.name))
                .cloned()
                .collect();
            value = music::music_check(&kept, &bars, scale, &place);
            value["range"] = json!(range_name);
            let mut notes = notices.clone();
            notes.push(format!(
                "{} {} no clear pitch in the render: {} notes are not in the key, chord and \
                 clash checks.",
                unpitched.join(", "),
                if unpitched.len() == 1 { "has" } else { "have" },
                if unpitched.len() == 1 { "its" } else { "their" },
            ));
            music::add_notices(&mut value, &notes);
            value["unpitched_parts"] = json!(unpitched);
        }
        let text = format!(
            "{} {}",
            value["summary"].as_str().unwrap_or_default(),
            audio["summary"].as_str().unwrap_or_default()
        );
        value["summary"] = json!(text.trim());
        value["audio"] = audio;
        Ok((value, Pictures::new()))
    }))
}

#[cfg(test)]
mod tests {
    use sounder_core::time::TICKS_PER_QUARTER;
    use sounder_dsp::param::note_frequency;
    use sounder_engine::TrackId;
    use sounder_model::Note;

    use super::*;

    const RATE: f64 = 48_000.0;
    const Q: f64 = TICKS_PER_QUARTER as f64;

    /// A bright tone of `seconds` with 12 harmonics of falling level (like a filtered saw).
    fn rich(pitch: u8, seconds: f64) -> Vec<f32> {
        let hz = f64::from(note_frequency(f32::from(pitch)));
        (0..(seconds * RATE) as usize)
            .map(|i| {
                let t = i as f64 / RATE;
                (1..=12)
                    .map(|h| (std::f64::consts::TAU * hz * f64::from(h) * t).sin() / f64::from(h))
                    .sum::<f64>() as f32
                    * 0.1
            })
            .collect()
    }

    /// The sum of the tones of `pitches`, each `seconds` long.
    fn chord(pitches: &[u8], seconds: f64) -> Vec<f32> {
        let mut sum = vec![0.0_f32; (seconds * RATE) as usize];
        for p in pitches {
            for (x, y) in sum.iter_mut().zip(rich(*p, seconds)) {
                *x += y;
            }
        }
        sum
    }

    /// A part with one chord of `pitches` in each of `bars` bars of 4 beats.
    fn part(pitches: &[u8], bars: usize) -> Part {
        let notes = (0..bars)
            .flat_map(|b| {
                pitches
                    .iter()
                    .map(move |p| Note::new(b as f64 * 4.0 * Q, 4.0 * Q, *p, 100))
            })
            .collect();
        Part {
            track: TrackId(1),
            name: "Keys".into(),
            drums: false,
            notes,
        }
    }

    /// The bars of 4 beats at 120 BPM: 2 seconds each.
    fn bars(count: usize) -> (Vec<Bar>, impl Fn(f64) -> f64) {
        let bars = (0..count)
            .map(|b| (b as u64 + 1, b as f64 * 4.0 * Q, (b + 1) as f64 * 4.0 * Q))
            .collect();
        (bars, |tick: f64| tick / Q * 0.5)
    }

    #[test]
    fn a_bright_single_note_is_one_pitch_class_not_a_chord() {
        let c = chroma(&rich(48, 2.0), RATE);
        let total: f64 = c.iter().sum();
        assert!(c[0] / total > 0.8, "{c:?}");
        assert_eq!(music::find_chord(&c, Some(0)), None, "{c:?}");
    }

    #[test]
    fn the_harmonics_of_the_pitch_explain_a_tone_and_a_wrong_pitch_does_not() {
        let tone = rich(37, 0.2);
        let peaks = Spectra::new().peaks(&tone, 0, RATE);
        let hz = f64::from(note_frequency(37.0));
        assert!(harmonic_fit(&peaks, hz) > 0.9);
        assert!(harmonic_fit(&peaks, hz * 2f64.powf(2.4 / 12.0)) < 0.6);
    }

    #[test]
    fn audio_chords_that_differ_from_the_notes_are_found() {
        // The notes are C major in both bars, the sound of bar 2 is D major.
        let mut signal = chord(&[60, 64, 67], 2.0);
        signal.extend(chord(&[62, 66, 69], 2.0));
        let (bars, seconds) = bars(2);
        let sounds = [PartSound {
            part: part(&[60, 64, 67], 2),
            signal,
        }];
        let v = audio_check(&sounds, RATE, &bars, &seconds, None);
        assert_eq!(v["bars"][0]["audio"], "C major", "{v}");
        assert_eq!(v["bars"][0]["agree"], true, "{v}");
        assert_eq!(v["bars"][1]["audio"], "D major", "{v}");
        assert_eq!(v["differing_bars"], 1, "{v}");
        assert!(
            v["summary"]
                .as_str()
                .unwrap()
                .contains("bar 2: the MIDI says C major, the audio sounds like D major"),
            "{v}"
        );
    }

    /// D102: the notes play A major with a short F# in the melody. The
    /// audio has a loud F# and sounds like F# m7: the same notes.
    #[test]
    fn a_relative_seventh_chord_of_the_same_notes_agrees() {
        let weights = |list: &[(usize, f64)]| {
            let mut w = [0.0; 12];
            for (pc, x) in list {
                w[*pc] = *x;
            }
            w
        };
        let notes = weights(&[(9, 1.0), (1, 1.0), (4, 1.0), (6, 0.1)]);
        let sound = weights(&[(9, 1.0), (1, 1.0), (4, 1.0), (6, 1.5)]);
        let midi = music::find_chord(&notes, Some(9)).unwrap();
        let audio = music::find_chord(&sound, Some(6)).unwrap();
        assert_eq!(
            (midi.name().as_str(), audio.name().as_str()),
            ("A major", "F# m7")
        );
        assert!(agrees(midi, audio, &notes, &sound));
        // The F# is not in the notes: the audio plays another chord.
        let without = weights(&[(9, 1.0), (1, 1.0), (4, 1.0)]);
        assert!(!agrees(midi, audio, &without, &sound));
        // C major notes against a D major sound: two different chords.
        let c = weights(&[(0, 1.0), (4, 1.0), (7, 1.0), (2, 0.1)]);
        let d = weights(&[(2, 1.0), (6, 1.0), (9, 1.0)]);
        let (c_chord, d_chord) = (
            music::find_chord(&c, Some(0)).unwrap(),
            music::find_chord(&d, Some(2)).unwrap(),
        );
        assert!(!agrees(c_chord, d_chord, &c, &d));
    }

    #[test]
    fn a_part_that_sounds_higher_than_its_notes_is_named() {
        // A minor in the notes, B minor in the sound: a preset 2 semitones up.
        let mut signal = chord(&[57, 60, 64], 2.0);
        signal.extend(chord(&[57, 60, 64], 2.0));
        let shifted: Vec<f32> = chord(&[59, 62, 66], 4.0);
        let (bars, seconds) = bars(2);
        let as_written = audio_check(
            &[PartSound {
                part: part(&[57, 60, 64], 2),
                signal,
            }],
            RATE,
            &bars,
            &seconds,
            None,
        );
        assert_eq!(as_written["parts"][0]["shift_semitones"], 0, "{as_written}");
        assert_eq!(as_written["differing_bars"], 0, "{as_written}");
        let v = audio_check(
            &[PartSound {
                part: part(&[57, 60, 64], 2),
                signal: shifted,
            }],
            RATE,
            &bars,
            &seconds,
            None,
        );
        assert_eq!(v["parts"][0]["shift_semitones"], 2, "{v}");
        assert_eq!(v["differing_bars"], 2, "{v}");
        assert!(
            v["summary"]
                .as_str()
                .unwrap()
                .contains("Keys sounds 2 semitones higher than its notes"),
            "{v}"
        );
    }

    #[test]
    fn a_silent_part_is_a_difference() {
        let (bars, seconds) = bars(1);
        let v = audio_check(
            &[PartSound {
                part: part(&[60, 64, 67], 1),
                signal: vec![0.0; 2 * RATE as usize],
            }],
            RATE,
            &bars,
            &seconds,
            None,
        );
        assert_eq!(
            v["differences"][0]["text"], "bar 1: the MIDI says C major, the audio is silent",
            "{v}"
        );
    }

    #[test]
    fn a_noise_part_has_no_clear_pitch_and_a_tone_has() {
        // D124: speech or noise shots on C4 notes. Their notes only trigger them.
        let mut seed = 1_u32;
        let noise: Vec<f32> = (0..(4.0 * RATE) as usize)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 8) as f32 / (1 << 24) as f32 * 0.4 - 0.2
            })
            .collect();
        let mut vox = part(&[60], 2);
        vox.name = "Vox".into();
        let (bars, seconds) = bars(2);
        let v = audio_check(
            &[
                PartSound {
                    part: part(&[57, 60, 64], 2),
                    signal: chord(&[57, 60, 64], 4.0),
                },
                PartSound {
                    part: vox,
                    signal: noise,
                },
            ],
            RATE,
            &bars,
            &seconds,
            None,
        );
        assert_eq!(unpitched_parts(&v), ["Vox"], "{v}");
    }
}
