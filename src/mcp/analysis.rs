//! The ear of an agent: numbers that describe a rendered audio file.
//!
//! An agent cannot hear. After a render it gets the level, the loudness, the
//! balance of the frequency bands, the transients, the tempo and the main
//! pitch of the file. The functions allocate: never call them from the audio
//! thread.

use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use sounder_core::buffer::AudioBuffer;
use sounder_core::level::gain_to_db;
use sounder_dsp::analysis::{
    LOUDNESS_FLOOR, detect_pitch, integrated_loudness, max_momentary_loudness, peak, rms,
};
use sounder_dsp::fft::{Fft, hann};
use sounder_dsp::loudness::LoudnessMeter;
use sounder_dsp::onset;
use sounder_dsp::param::note_name;
use sounder_io::import::{ImportOptions, ImportedSource, import_audio_file};

/// The size of the spectrum frames.
const FFT_SIZE: usize = 4_096;

/// The most transient times in an analysis.
const MAX_ONSETS: usize = 64;

/// The frequency bands of the spectrum: name, low edge and high edge in Hz.
const BANDS: [(&str, f32, f32); 7] = [
    ("sub 20-60 Hz", 20.0, 60.0),
    ("bass 60-250 Hz", 60.0, 250.0),
    ("low mid 250-500 Hz", 250.0, 500.0),
    ("mid 500-2000 Hz", 500.0, 2_000.0),
    ("high mid 2-4 kHz", 2_000.0, 4_000.0),
    ("presence 4-6 kHz", 4_000.0, 6_000.0),
    ("air 6-20 kHz", 6_000.0, 20_000.0),
];

/// The level of a level-less signal in dB.
const SILENCE_DB: f64 = -120.0;

/// The share of the energy in one frequency band.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Band {
    /// The name of the band with its range.
    pub band: String,
    /// The share of the energy in percent.
    pub percent: f64,
}

/// The analysis of one audio file.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Analysis {
    /// The length in seconds.
    pub seconds: f64,
    /// The sample rate in Hz.
    pub sample_rate: u32,
    /// The number of channels.
    pub channels: usize,
    /// The highest sample level in dBFS.
    pub peak_dbfs: f64,
    /// The RMS level of all channels in dBFS.
    pub rms_dbfs: f64,
    /// The integrated loudness in LUFS (EBU R 128). A file shorter than
    /// 0.4 s has no block for it and gives -70: see `momentary_max_lufs`.
    pub loudness_lufs: f64,
    /// The loudness of the loudest 400 ms in LUFS (the highest momentary
    /// value). It is the loudness value for a one-shot such as a drum hit.
    pub momentary_max_lufs: f64,
    /// A note when the integrated loudness does not apply (a one-shot).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loudness_note: Option<String>,
    /// The true peak in dBTP: the peak of the 4 times oversampled signal
    /// (ITU-R BS.1770). Streaming services want it under -1 dBTP.
    pub true_peak_dbtp: f64,
    /// The loudness range in LU (EBU Tech 3342): the spread of the short-term loudness.
    pub loudness_range_lu: f64,
    /// The number of samples at or above full scale.
    pub clipped_samples: usize,
    /// The mean value of all samples (DC offset).
    pub dc_offset: f64,
    /// The correlation of left and right from -1 to 1 (1 is mono), or `None` for one channel.
    pub stereo_correlation: Option<f64>,
    /// The share of the energy in each frequency band, in percent.
    pub bands: Vec<Band>,
    /// The share of the energy under 100 Hz in percent. Over 50 %, the
    /// LUFS reads the sound lower than a person hears it.
    pub under_100hz_percent: f64,
    /// The times of the first transients in seconds.
    pub onsets_seconds: Vec<f64>,
    /// The number of transients.
    pub onset_count: usize,
    /// The tempo in BPM, or `None` if the file has no clear beat. With a
    /// known project tempo it is the candidate nearest to that tempo (see
    /// [`Analysis::fit_tempo`]).
    pub tempo_bpm: Option<f64>,
    /// The detected tempo and its half or double: a beat detection often
    /// finds half or double the tempo (D101). Empty without a clear beat.
    pub tempo_candidates: Vec<f64>,
    /// The pitch of the loudest second in Hz, or `None` for noise, chords or silence.
    pub pitch_hz: Option<f64>,
    /// The note name of the pitch, for example `A3`.
    pub pitch_note: Option<String>,
    /// The time of the first sound in seconds (above -60 dBFS), or `None` for silence.
    pub sound_start_seconds: Option<f64>,
    /// The time of the last sound in seconds (above -60 dBFS), or `None` for silence.
    pub sound_end_seconds: Option<f64>,
}

/// The largest file that the analysis reads. A render of 600 s with a tail
/// (Float32, two channels, 48 kHz) is about 240 MB.
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// Read an audio file and analyze it.
///
/// # Errors
///
/// Gives a message if the file cannot be read.
pub fn analyze_file(path: &Path, options: &ImportOptions) -> Result<Analysis, String> {
    read_file(path, options).map(|buffer| analyze(&buffer))
}

/// Read an audio file into memory for an analysis.
///
/// # Errors
///
/// Gives a message if the file cannot be read or is too large.
pub fn read_file(path: &Path, options: &ImportOptions) -> Result<Arc<AudioBuffer>, String> {
    // The analysis holds all samples in memory: check the size before the load.
    check_size(path)?;
    let options = ImportOptions {
        stream_threshold: u64::MAX,
        ..options.clone()
    };
    let imported = import_audio_file(path, &options)
        .map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    match imported.source {
        ImportedSource::Memory(buffer) => Ok(buffer),
        _ => Err(format!("{} is too long to analyze.", path.display())),
    }
}

/// Check that a file exists and is at most [`MAX_FILE_BYTES`] large.
///
/// # Errors
///
/// Gives a message if the file cannot be read or is too large.
pub fn check_size(path: &Path) -> Result<(), String> {
    let bytes = std::fs::metadata(path)
        .map_err(|e| format!("Cannot read {}: {e}", path.display()))?
        .len();
    if bytes > MAX_FILE_BYTES {
        return Err(format!(
            "{} is too large to analyze ({} MB). At most {} MB.",
            path.display(),
            bytes / (1024 * 1024),
            MAX_FILE_BYTES / (1024 * 1024)
        ));
    }
    Ok(())
}

/// Analyze a buffer.
pub fn analyze(buffer: &AudioBuffer) -> Analysis {
    let rate = buffer.sample_rate();
    let channels: Vec<&[f32]> = (0..buffer.channel_count())
        .filter_map(|c| buffer.channel(c))
        .collect();
    let all: Vec<f32> = channels.iter().flat_map(|c| c.iter().copied()).collect();
    let mono = mono(&channels);
    let onsets = onset::transients(buffer, 0.5);
    let pitch_hz = loudest_second(&mono, rate as usize)
        .and_then(|part| detect_pitch(part, rate as f32))
        .map(|hz| round(f64::from(hz), 1));
    let (sound_start, sound_end) = sound_range(&mono);
    let seconds = |frame: usize| frame as f64 / f64::from(rate);
    // One channel goes to both sides of the meter: the true peak and the range
    // do not change with the level of the sum.
    let (left, right) = match channels.as_slice() {
        [left, right, ..] => (*left, *right),
        [one] => (*one, *one),
        [] => (&[][..], &[][..]),
    };
    let meter = LoudnessMeter::measure(left, right, rate as f32);
    let (band_list, under_100hz_percent) = bands(&mono, rate as f32);
    let tempo = onset::tempo(buffer);
    let loudness_lufs = round(integrated_loudness(&channels, rate as f32), 1);
    Analysis {
        seconds: seconds(buffer.frames()),
        sample_rate: rate,
        channels: channels.len(),
        peak_dbfs: db(peak(&all)),
        rms_dbfs: db(rms(&all)),
        loudness_lufs,
        momentary_max_lufs: round(max_momentary_loudness(&channels, rate as f32), 1),
        loudness_note: one_shot_note(loudness_lufs, buffer.frames(), rate, sound_start),
        true_peak_dbtp: if meter.true_peak.is_finite() {
            round(f64::from(meter.true_peak), 1)
        } else {
            SILENCE_DB
        },
        loudness_range_lu: round(f64::from(meter.range), 1),
        clipped_samples: all.iter().filter(|x| x.abs() >= 1.0).count(),
        dc_offset: round(
            f64::from(all.iter().sum::<f32>()) / all.len().max(1) as f64,
            5,
        ),
        stereo_correlation: (channels.len() == 2).then(|| correlation(channels[0], channels[1])),
        bands: band_list,
        under_100hz_percent,
        onsets_seconds: onsets
            .iter()
            .take(MAX_ONSETS)
            .map(|frame| round(seconds(*frame as usize), 3))
            .collect(),
        onset_count: onsets.len(),
        tempo_bpm: tempo.map(|bpm| round(bpm, 1)),
        tempo_candidates: tempo.map_or_else(Vec::new, tempo_candidates),
        pitch_hz,
        pitch_note: pitch_hz.map(|hz| {
            note_name(
                (69.0 + 12.0 * (hz / 440.0).log2())
                    .round()
                    .clamp(0.0, 127.0) as u8,
            )
        }),
        sound_start_seconds: sound_start.map(|f| round(seconds(f), 3)),
        sound_end_seconds: sound_end.map(|f| round(seconds(f), 3)),
    }
}

/// The note for a sound with no integrated loudness: a file shorter than one
/// block of 400 ms, or a short hit in silence under the gate (D110).
fn one_shot_note(lufs: f64, frames: usize, rate: u32, start: Option<usize>) -> Option<String> {
    let short = (frames as f64) < 0.4 * f64::from(rate);
    (start.is_some() && (short || lufs <= LOUDNESS_FLOOR)).then(|| {
        "A one-shot: the integrated loudness needs 0.4 s of sound. Use momentary_max_lufs \
         (the loudest 400 ms) and the peak."
            .to_string()
    })
}

/// The largest difference in percent between a tempo candidate and the
/// project tempo for [`Analysis::fit_tempo`].
const TEMPO_FIT_PERCENT: f64 = 4.0;

impl Analysis {
    /// Take the tempo candidate that is nearest to `project_bpm`, the tempo
    /// of the project, if it is within [`TEMPO_FIT_PERCENT`]. A render of the
    /// project at 180 BPM then reads 180 BPM and not 90 BPM.
    pub fn fit_tempo(&mut self, project_bpm: f64) {
        let off = |bpm: f64| (bpm / project_bpm - 1.0).abs() * 100.0;
        if let Some(bpm) = (self.tempo_candidates.iter().copied())
            .filter(|bpm| off(*bpm) <= TEMPO_FIT_PERCENT)
            .min_by(|a, b| off(*a).total_cmp(&off(*b)))
        {
            self.tempo_bpm = Some(bpm);
        }
    }
}

/// Give the candidates of a detected tempo, the slower first: the tempo and
/// its double under 120 BPM, else its half and the tempo.
fn tempo_candidates(bpm: f64) -> Vec<f64> {
    if bpm < 120.0 {
        vec![round(bpm, 1), round(2.0 * bpm, 1)]
    } else {
        vec![round(bpm / 2.0, 1), round(bpm, 1)]
    }
}

/// Give a level in dB, with [`SILENCE_DB`] for silence.
fn db(gain: f32) -> f64 {
    let db = f64::from(gain_to_db(gain));
    if db.is_finite() {
        round(db, 1)
    } else {
        SILENCE_DB
    }
}

/// Round a value to `places` decimals.
fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}

/// Give the mean of the channels.
fn mono(channels: &[&[f32]]) -> Vec<f32> {
    let frames = channels.iter().map(|c| c.len()).min().unwrap_or(0);
    let scale = 1.0 / channels.len().max(1) as f32;
    (0..frames)
        .map(|i| channels.iter().map(|c| c[i]).sum::<f32>() * scale)
        .collect()
}

/// Give the second (or the whole signal, if shorter) with the highest RMS level.
fn loudest_second(signal: &[f32], rate: usize) -> Option<&[f32]> {
    if signal.is_empty() || rate == 0 {
        return None;
    }
    if signal.len() <= rate {
        return Some(signal);
    }
    signal
        .chunks(rate / 2)
        .enumerate()
        .map(|(k, _)| &signal[k * rate / 2..(k * rate / 2 + rate).min(signal.len())])
        .filter(|part| part.len() == rate)
        .max_by(|a, b| rms(a).total_cmp(&rms(b)))
}

/// Give the first and the last frame above -60 dBFS.
fn sound_range(signal: &[f32]) -> (Option<usize>, Option<usize>) {
    const THRESHOLD: f32 = 0.001;
    (
        signal.iter().position(|x| x.abs() > THRESHOLD),
        signal.iter().rposition(|x| x.abs() > THRESHOLD),
    )
}

/// Give the correlation of two channels from -1 to 1. Silence gives 1.
fn correlation(left: &[f32], right: &[f32]) -> f64 {
    let (mut lr, mut ll, mut rr) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (l, r) in left.iter().zip(right) {
        let (l, r) = (f64::from(*l), f64::from(*r));
        lr += l * r;
        ll += l * l;
        rr += r * r;
    }
    if ll * rr <= 0.0 {
        return 1.0;
    }
    round(lr / (ll * rr).sqrt(), 2)
}

/// Give the share of the energy in each band of [`BANDS`] in percent, and
/// the share of the energy under 100 Hz in percent.
fn bands(signal: &[f32], rate: f32) -> (Vec<Band>, f64) {
    let fft = Fft::new(FFT_SIZE);
    let window = hann(FFT_SIZE);
    let mut power = vec![0.0_f64; FFT_SIZE / 2];
    let (mut re, mut im) = (vec![0.0; FFT_SIZE], vec![0.0; FFT_SIZE]);
    // Frames with half overlap. A signal shorter than one frame gets one
    // frame with zeros after it.
    let starts = (0..signal.len().saturating_sub(FFT_SIZE).max(1)).step_by(FFT_SIZE / 2);
    for start in starts {
        let frame = &signal[start..(start + FFT_SIZE).min(signal.len())];
        for (i, (r, x)) in re.iter_mut().zip(im.iter_mut()).enumerate() {
            *r = frame.get(i).copied().unwrap_or(0.0) * window[i];
            *x = 0.0;
        }
        fft.forward(&mut re, &mut im);
        for (bin, p) in power.iter_mut().enumerate() {
            *p += f64::from(re[bin].hypot(im[bin])).powi(2);
        }
    }
    let bin_hz = rate / FFT_SIZE as f32;
    let energy: Vec<f64> = BANDS
        .iter()
        .map(|(_, low, high)| {
            power
                .iter()
                .enumerate()
                .filter(|(bin, _)| (*low..*high).contains(&(*bin as f32 * bin_hz)))
                .map(|(_, p)| p)
                .sum()
        })
        .collect();
    let total: f64 = energy.iter().sum();
    let under: f64 = power
        .iter()
        .enumerate()
        .filter(|(bin, _)| (20.0..100.0).contains(&(*bin as f32 * bin_hz)))
        .map(|(_, p)| p)
        .sum();
    let share = |e: f64| if total > 0.0 { 100.0 * e / total } else { 0.0 };
    let list = BANDS
        .iter()
        .zip(energy)
        .map(|((name, ..), e)| Band {
            band: (*name).to_owned(),
            percent: round(share(e), 1),
        })
        .collect();
    (list, round(share(under).min(100.0), 1))
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    const RATE: u32 = 48_000;

    fn tone(frequency: f32, amplitude: f32, seconds: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .map(|i| amplitude * (2.0 * PI * frequency * i as f32 / RATE as f32).sin())
            .collect()
    }

    #[test]
    fn a_short_hit_gives_a_momentary_loudness_and_a_note() {
        // D110: a hit of 0.15 s has no integrated loudness.
        let mut hit = tone(1_000.0, 0.5, 0.15);
        let fade = hit.len() as f32;
        hit.iter_mut()
            .enumerate()
            .for_each(|(i, x)| *x *= 1.0 - i as f32 / fade);
        let analysis = analyze(&AudioBuffer::new(RATE, vec![hit.clone(), hit]));
        assert_eq!(analysis.loudness_lufs, -70.0);
        assert!(analysis.momentary_max_lufs > -25.0, "{analysis:?}");
        assert!(analysis.peak_dbfs > -7.0);
        assert!(analysis.loudness_note.is_some());
        let long = tone(1_000.0, 0.5, 2.0);
        let analysis = analyze(&AudioBuffer::new(RATE, vec![long.clone(), long]));
        assert!((analysis.momentary_max_lufs - analysis.loudness_lufs).abs() < 0.3);
        assert_eq!(analysis.loudness_note, None);
    }

    #[test]
    fn sine_gives_level_pitch_and_band() {
        let signal = tone(220.0, 0.5, 2.0);
        let analysis = analyze(&AudioBuffer::new(RATE, vec![signal.clone(), signal]));
        assert!(
            (analysis.peak_dbfs + 6.0).abs() < 0.1,
            "{}",
            analysis.peak_dbfs
        );
        assert!(
            (analysis.rms_dbfs + 9.0).abs() < 0.1,
            "{}",
            analysis.rms_dbfs
        );
        assert_eq!(analysis.stereo_correlation, Some(1.0));
        assert_eq!(analysis.pitch_note.as_deref(), Some("A3"));
        assert_eq!(analysis.clipped_samples, 0);
        let bass = &analysis.bands[1];
        assert!(bass.percent > 95.0, "{bass:?}");
        assert!((analysis.seconds - 2.0).abs() < 1e-9);
        assert_eq!(analysis.sound_start_seconds, Some(0.0));
        // A low sine: the true peak is the sample peak.
        assert!(
            (analysis.true_peak_dbtp + 6.0).abs() < 0.2,
            "{}",
            analysis.true_peak_dbtp
        );
        assert!(analysis.loudness_range_lu < 0.5);
    }

    #[test]
    fn clicks_give_onsets_and_silence_gives_floor() {
        let mut signal = vec![0.0; RATE as usize * 2];
        for start in [12_000, 36_000, 60_000, 84_000] {
            for (i, x) in signal[start..start + 2_000].iter_mut().enumerate() {
                *x = (1.0 - i as f32 / 2_000.0) * if i % 2 == 0 { 0.8 } else { -0.8 };
            }
        }
        let analysis = analyze(&AudioBuffer::new(RATE, vec![signal]));
        assert_eq!(analysis.onset_count, 4, "{:?}", analysis.onsets_seconds);
        assert_eq!(analysis.stereo_correlation, None);
        let silent = analyze(&AudioBuffer::new(RATE, vec![vec![0.0; 4_800]]));
        assert_eq!(silent.peak_dbfs, SILENCE_DB);
        assert_eq!(silent.true_peak_dbtp, SILENCE_DB);
        assert_eq!(silent.sound_start_seconds, None);
        assert_eq!(silent.pitch_hz, None);
    }

    #[test]
    fn the_tempo_has_two_candidates_and_follows_the_project_tempo() {
        // A click each 2/3 s: 90 BPM, or 180 BPM with a hit on each second beat.
        let mut signal = vec![0.0; RATE as usize * 12];
        for start in (0..signal.len() - 2_000).step_by(RATE as usize * 2 / 3) {
            for (i, x) in signal[start..start + 2_000].iter_mut().enumerate() {
                *x = (1.0 - i as f32 / 2_000.0) * if i % 2 == 0 { 0.8 } else { -0.8 };
            }
        }
        let analysis = analyze(&AudioBuffer::new(RATE, vec![signal]));
        assert_eq!(analysis.tempo_bpm, Some(90.0));
        assert_eq!(analysis.tempo_candidates, vec![90.0, 180.0]);
        let mut fitted = analysis.clone();
        fitted.fit_tempo(180.0);
        assert_eq!(fitted.tempo_bpm, Some(180.0));
        // A project tempo that fits no candidate keeps the detection.
        let mut other = analysis;
        other.fit_tempo(140.0);
        assert_eq!(other.tempo_bpm, Some(90.0));
    }

    #[test]
    fn a_big_file_is_refused_before_the_load() {
        let dir = std::env::temp_dir().join("sounder-analysis-big");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("big.wav");
        // A sparse file: the size is large, the disk holds almost nothing.
        std::fs::File::create(&file)
            .unwrap()
            .set_len(MAX_FILE_BYTES + 1)
            .unwrap();
        let options = ImportOptions {
            sample_rate: RATE,
            cache_dir: dir.clone(),
            stream_threshold: u64::MAX,
        };
        let error = analyze_file(&file, &options).unwrap_err();
        assert!(error.contains("too large"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
