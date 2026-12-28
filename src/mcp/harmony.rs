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
use sounder_core::time::TempoTimeline;
use sounder_dsp::fft::{Fft, hann};
use sounder_io::import::ImportOptions;
use sounder_model::ProjectScale;

use super::analysis;
use super::checks::{level_at, mono};
use super::ears::request::check_render_length;
use super::ears::{
    Export, Pictures, Task, cache_folder, cached_export, clock_at, range_of, rate_of,
};
use super::hearing::BarClock;
use super::music::{self, Bar, Chord, Part};
use super::tools::checks::MusicCheckArgs;
use crate::controller::{Controller, Stem};
use crate::mcp::ears::run_exports;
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
    for row in rows {
        table.push_str(&row.table_row());
    }
    let mut summary = Vec::new();
    let key = music::find_key_near(total, scale);
    if let Some(key) = key {
        summary.push(format!("The audio fits {}.", key.text()));
    }
    summary.push(chords_text(compared, &differ));
    let mut parts = Vec::new();
    for (name, fit) in fits {
        let Some(fit) = fit else {
            continue;
        };
        let text = fit.text(name);
        parts.push(json!({
            "part": name,
            "fit_percent": percent(fit.as_written),
            "shift_semitones": if is_shifted(fit) { fit.shift } else { 0 },
            "shifted_fit_percent": percent(fit.shifted),
            "bars": fit.bars,
            "text": text,
        }));
        if is_shifted(fit) {
            summary.push(text);
        }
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
            "text": r.difference(),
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

impl BarHarmony {
    /// Give the row of the bar in the table.
    fn table_row(&self) -> String {
        let compare = match self.agree {
            Some(true) => "same",
            Some(false) if self.silent => "silent",
            Some(false) => "differs",
            None => "-",
        };
        let (midi, audio) = (name_of(self.midi), name_of(self.audio));
        format!("{} | {midi} | {audio} | {compare}\n", self.bar)
    }

    /// Tell how the audio of the bar differs from its notes.
    fn difference(&self) -> String {
        let (bar, midi) = (self.bar, name_of(self.midi));
        if self.silent {
            format!("bar {bar}: the MIDI says {midi}, the audio is silent")
        } else {
            let audio = name_of(self.audio);
            format!("bar {bar}: the MIDI says {midi}, the audio sounds like {audio}")
        }
    }
}

/// Tell in how many of the `compared` bars the audio plays the chords of the notes. `differ`
/// has the other bars.
fn chords_text(compared: usize, differ: &[&BarHarmony]) -> String {
    if compared == 0 {
        return "No bar has a chord in the notes and in the audio to compare.".to_owned();
    }
    if differ.is_empty() {
        return format!(
            "The audio plays the chords of the notes in all {compared} bars with a chord."
        );
    }
    let named: Vec<String> = differ
        .iter()
        .take(MAX_NAMED)
        .map(|r| r.difference())
        .collect();
    let more = if differ.len() > MAX_NAMED {
        "; ..."
    } else {
        ""
    };
    format!(
        "The audio differs from the notes in {} of {compared} bars: {}{more}.",
        differ.len(),
        named.join("; "),
    )
}

impl PartFit {
    /// Tell how the part `name` fits its notes.
    fn text(&self, name: &str) -> String {
        let fit = percent(self.as_written);
        if is_shifted(self) {
            format!(
                "{name} sounds {} semitone{} {} than its notes: check the pitch of its sound (oscillator semi or octave, a pitch effect, the key of a sample).",
                self.shift.abs(),
                if self.shift.abs() == 1 { "" } else { "s" },
                if self.shift > 0 { "higher" } else { "lower" }
            )
        } else if self.as_written < 0.5 {
            format!(
                "{name} fits its notes only {fit} %: a noise sound, a formant or many overtones."
            )
        } else {
            format!("{name} sounds as its notes ({fit} %).")
        }
    }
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
    check_render_length(c, range, ExportContent::Mix, 0.0)?;
    let notes = music::range_of(c, args.range.as_deref())?;
    let parts: Vec<Part> = notes
        .parts
        .iter()
        .filter(|p| !p.drums && !p.notes.is_empty())
        .cloned()
        .collect();
    c.store_plugin_states();
    let dir = cache_folder(c)?;
    let settings = *c.settings();
    let mut exports = Exports::new();
    for p in &parts {
        let project = c
            .stem_project(Stem::Track(p.track))
            .ok_or_else(|| format!("Track {} does not exist.", p.track.0))?;
        exports.push((
            p.name.clone(),
            cached_export(c, &dir, project, settings, range, 0.0),
        ));
    }
    let check = AudioCheck {
        clock: clock_at(c, notes.start),
        timeline: c.tempo_timeline(f64::from(crate::project_io::EXPORT_RATE)),
        scale: c.project().song().scale,
        rate: f64::from(rate_of(c)),
        options: c.import_options(rate_of(c)),
        notes,
    };
    Ok(Box::new(move || {
        Ok((check.run(value, parts, exports)?, Pictures::new()))
    }))
}

/// The renders to make, with the names of their parts.
type Exports = Vec<(String, Export)>;

/// The audio part of `music_check`: the notes of the range and the clocks.
struct AudioCheck {
    notes: music::Range,
    /// The clock of the renders.
    clock: BarClock,
    /// The clock of the places in the answer.
    timeline: TempoTimeline,
    scale: Option<ProjectScale>,
    /// The sample rate without a render.
    rate: f64,
    options: ImportOptions,
}

/// The renders of the parts, all with the sample rate `rate`.
struct Renders {
    parts: Vec<PartSound>,
    rate: f64,
}

impl AudioCheck {
    /// Render the parts and give the check of the notes `value` with the check of the audio.
    fn run(self, mut value: Value, parts: Vec<Part>, exports: Exports) -> Result<Value, String> {
        let mut sounds = Renders {
            parts: Vec::new(),
            rate: self.rate,
        };
        for (part, (_, summary)) in parts.into_iter().zip(run_exports(exports)) {
            let summary = summary?;
            let file = summary.files.first().ok_or("The render gave no file.")?;
            let buffer = analysis::read_file(file, &self.options)?;
            sounds.rate = f64::from(buffer.sample_rate());
            sounds.parts.push(PartSound {
                part,
                signal: mono(&buffer),
            });
        }
        let mut audio = self.audio(&sounds);
        // D124: a part without a clear pitch (speech, noise) has notes that
        // only trigger it. Its notes leave the key, chord and clash checks.
        let unpitched = unpitched_parts(&audio);
        if !unpitched.is_empty() {
            audio = self.audio_without(&audio, sounds, &unpitched);
            value = self.notes_without(&unpitched);
        }
        let text = format!(
            "{} {}",
            value["summary"].as_str().unwrap_or_default(),
            audio["summary"].as_str().unwrap_or_default()
        );
        value["summary"] = json!(text.trim());
        value["audio"] = audio;
        Ok(value)
    }

    /// Compare the renders with their notes.
    fn audio(&self, sounds: &Renders) -> Value {
        if sounds.parts.is_empty() {
            return json!({ "summary": "No pitched MIDI part plays in the range." });
        }
        let seconds = |tick: f64| self.clock.seconds_at(self.notes.start + tick);
        audio_check(
            &sounds.parts,
            sounds.rate,
            &self.notes.bars,
            &seconds,
            self.scale,
        )
    }

    /// Compare again without the parts `unpitched`. Their fits stay in the list of the parts.
    fn audio_without(&self, before: &Value, mut sounds: Renders, unpitched: &[String]) -> Value {
        let skipped: Vec<Value> = before["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| unpitched.iter().any(|u| p["part"] == u.as_str()))
            .cloned()
            .collect();
        sounds.parts.retain(|s| !unpitched.contains(&s.part.name));
        let mut audio = self.audio(&sounds);
        if sounds.parts.is_empty() {
            audio["parts"] = json!([]);
        }
        if let Some(list) = audio["parts"].as_array_mut() {
            list.extend(skipped);
        }
        audio
    }

    /// Check the notes again without the parts `unpitched`.
    fn notes_without(&self, unpitched: &[String]) -> Value {
        let kept: Vec<Part> = self
            .notes
            .parts
            .iter()
            .filter(|p| !unpitched.contains(&p.name))
            .cloned()
            .collect();
        let place = |tick: f64| {
            let p = self.timeline.position(self.notes.start + tick);
            format!("{}.{}", p.bar, p.beat)
        };
        let mut value = music::music_check(&kept, &self.notes.bars, self.scale, &place);
        value["range"] = json!(self.notes.name);
        let mut notices: Vec<String> = self.notes.notices.iter().map(|(_, n)| n.clone()).collect();
        let one = unpitched.len() == 1;
        notices.push(format!(
            "{} {} no clear pitch in the render: {} notes are not in the key, chord and \
             clash checks.",
            unpitched.join(", "),
            if one { "has" } else { "have" },
            if one { "its" } else { "their" },
        ));
        music::add_notices(&mut value, &notices);
        value["unpitched_parts"] = json!(unpitched);
        value
    }
}

#[cfg(test)]
mod tests;
