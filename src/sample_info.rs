//! Facts about an audio file for the browser: length, sample rate, a tempo
//! guess and a small waveform.
//!
//! [`read`] decodes the whole file: call it from a worker thread.

use std::path::Path;

use sounder_core::buffer::AudioBuffer;
use sounder_io::import::{ImportOptions, ImportedSource, import_audio_file};

/// The number of points of the waveform.
pub const PEAKS: usize = 96;

/// The sample rate of the decode in Hz.
const DECODE_RATE: u32 = 48_000;

/// The largest file in bytes that the browser decodes.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// The longest file in seconds that gets a tempo guess. Longer files are songs, not loops.
const MAX_TEMPO_SECONDS: f64 = 60.0;

/// The tempo range in BPM of a number in a file name.
const NAME_TEMPO: std::ops::RangeInclusive<f64> = 50.0..=250.0;

/// The shortest loop in beats.
const MIN_LOOP_BEATS: f64 = 2.0;

/// The shortest loop in beats with a guessed tempo: one bar of 4/4.
const MIN_GUESSED_BEATS: f64 = 4.0;

/// The range in BPM of a guessed loop tempo. A guess out of it is often a
/// half or double tempo, or a one-shot.
const GUESSED_TEMPO: std::ops::RangeInclusive<f64> = 60.0..=180.0;

/// The largest distance in beats between the length of a loop and a whole number of beats.
const BEAT_TOLERANCE: f64 = 0.05;

/// Facts about an audio file.
#[derive(Debug, Clone, PartialEq)]
pub struct SampleInfo {
    /// The length in seconds.
    pub seconds: f64,
    /// The sample rate of the file in Hz, or `None` if the decode did not tell it.
    pub rate: Option<u32>,
    /// The number of channels: 1 or 2.
    pub channels: usize,
    /// The tempo guess in BPM, or `None` for a file with no clear beat or a long file.
    pub tempo: Option<f64>,
    /// The highest level of each part of the file, from 0 to 1, [`PEAKS`] values.
    pub peaks: Vec<f32>,
}

impl SampleInfo {
    /// Give one line for people: `2.0 s · 44.1 kHz · stereo · about 120 BPM`.
    pub fn summary(&self) -> String {
        let mut parts = vec![format!("{:.1} s", self.seconds)];
        if let Some(rate) = self.rate {
            parts.push(format!("{:.1} kHz", f64::from(rate) / 1000.0));
        }
        parts.push(if self.channels == 1 { "mono" } else { "stereo" }.to_owned());
        if let Some(tempo) = self.tempo {
            parts.push(format!("about {tempo:.0} BPM"));
        }
        parts.join(" · ")
    }
}

/// Read an audio file and give its facts.
///
/// # Errors
///
/// Gives a message if the file is too large, cannot be read or is not audio.
pub fn read(path: &Path) -> Result<SampleInfo, String> {
    let bytes = std::fs::metadata(path)
        .map_err(|e| format!("Cannot read {}: {e}", path.display()))?
        .len();
    if bytes > MAX_BYTES {
        return Err(format!(
            "The file is {} MB: too large for a preview.",
            bytes / (1024 * 1024)
        ));
    }
    // With no frame limit the audio stays in memory, so nothing goes into the cache folder.
    let options = ImportOptions {
        sample_rate: DECODE_RATE,
        cache_dir: std::env::temp_dir().join("sounder-browser"),
        stream_threshold: u64::MAX,
    };
    let imported = import_audio_file(path, &options).map_err(|e| e.to_string())?;
    let ImportedSource::Memory(buffer) = imported.source else {
        return Err("The file is too long for a preview.".to_owned());
    };
    let seconds = buffer.frames() as f64 / f64::from(buffer.sample_rate());
    let tempo = (seconds <= MAX_TEMPO_SECONDS)
        .then(|| sounder_dsp::onset::tempo(&buffer))
        .flatten();
    Ok(SampleInfo {
        seconds,
        rate: imported.source_rate,
        channels: imported.channels,
        tempo,
        peaks: peaks(&buffer, PEAKS),
    })
}

/// Give the tempo of a loop in BPM, or `None` for a one-shot or a long file.
///
/// The tempo comes from the file name (`drums_120.wav`, `bass 92bpm.wav`) or
/// from a guess of the audio. A loop is at most [`MAX_TEMPO_SECONDS`] long
/// and has at least [`MIN_LOOP_BEATS`]. A guessed tempo needs more: a tempo
/// in [`GUESSED_TEMPO`] and a whole number of beats, at least
/// [`MIN_GUESSED_BEATS`].
pub fn loop_tempo(path: &Path, buffer: &AudioBuffer) -> Option<f64> {
    let seconds = buffer.frames() as f64 / f64::from(buffer.sample_rate());
    if seconds > MAX_TEMPO_SECONDS {
        return None;
    }
    let beats = |tempo: f64| seconds * tempo / 60.0;
    let named = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .and_then(name_tempo);
    if let Some(tempo) = named {
        return (beats(tempo) >= MIN_LOOP_BEATS - BEAT_TOLERANCE).then_some(tempo);
    }
    let tempo = sounder_dsp::onset::tempo(buffer).filter(|t| GUESSED_TEMPO.contains(t))?;
    let count = beats(tempo);
    let whole = (count - count.round()).abs() < BEAT_TOLERANCE;
    (whole && count >= MIN_GUESSED_BEATS - BEAT_TOLERANCE).then_some(tempo)
}

/// Give the original tempo of audio from the file `name` in BPM: the tempo in
/// the name, or a guess of the audio rounded to 0.01 BPM. Gives `None` for
/// audio with no clear beat.
pub fn audio_tempo(name: &str, buffer: &AudioBuffer) -> Option<f64> {
    let stem = Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(name);
    name_tempo(stem)
        .or_else(|| sounder_dsp::onset::tempo(buffer).map(|bpm| (bpm * 100.0).round() / 100.0))
}

/// Give the tempo in a file name: a number with `bpm` after it, or else the
/// last number in [`NAME_TEMPO`] (`drums_main_120`).
fn name_tempo(name: &str) -> Option<f64> {
    let lower = name.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let number = |word: &str| {
        (!word.is_empty() && word.bytes().all(|b| b.is_ascii_digit()))
            .then(|| word.parse::<f64>().ok())
            .flatten()
            .filter(|value| NAME_TEMPO.contains(value))
    };
    let with_bpm = words.iter().enumerate().find_map(|(index, word)| {
        let before = word.strip_suffix("bpm")?;
        if before.is_empty() {
            number(words.get(index.checked_sub(1)?)?)
        } else {
            number(before)
        }
    });
    with_bpm.or_else(|| words.iter().rev().find_map(|word| number(word)))
}

/// Give the warp mode for a loop with the file name `name`: Beats for drums,
/// Complex for the rest.
pub fn loop_warp_mode(name: &str) -> sounder_core::warp::WarpMode {
    const DRUM_WORDS: [&str; 10] = [
        "drum", "beat", "perc", "hat", "kick", "snare", "clap", "break", "groove", "cymbal",
    ];
    let lower = name.to_ascii_lowercase();
    if DRUM_WORDS.iter().any(|word| lower.contains(word)) {
        sounder_core::warp::WarpMode::Beats
    } else {
        sounder_core::warp::WarpMode::Complex
    }
}

/// Give the highest level of all channels in each of `count` equal parts of the buffer.
pub fn peaks(buffer: &AudioBuffer, count: usize) -> Vec<f32> {
    let frames = buffer.frames();
    if frames == 0 || count == 0 {
        return vec![0.0; count];
    }
    (0..count)
        .map(|part| {
            let start = part * frames / count;
            let end = ((part + 1) * frames / count).max(start + 1).min(frames);
            (0..buffer.channel_count())
                .filter_map(|c| buffer.channel(c))
                .flat_map(|samples| &samples[start..end])
                .fold(0.0_f32, |peak, s| peak.max(s.abs()))
                .min(1.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_follow_the_level_of_each_part() {
        let mut samples = vec![0.0_f32; 400];
        samples[50] = -0.5;
        samples[350] = 0.25;
        let buffer = AudioBuffer::new(48_000, vec![samples]);
        assert_eq!(peaks(&buffer, 4), vec![0.5, 0.0, 0.0, 0.25]);
        assert_eq!(
            peaks(&AudioBuffer::new(48_000, vec![vec![]]), 3),
            vec![0.0; 3]
        );
    }

    #[test]
    fn read_gives_length_rate_channels_and_waveform() {
        let dir = std::env::temp_dir().join(format!("sounder-sample-info-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        let samples: Vec<f32> = (0..44_100).map(|i| 0.5 * (i as f32 * 0.05).sin()).collect();
        crate::audio_edit::write_wav(
            &path,
            &AudioBuffer::new(44_100, vec![samples.clone(), samples]),
        )
        .unwrap();
        let info = read(&path).unwrap();
        assert!((info.seconds - 1.0).abs() < 0.01, "{}", info.seconds);
        assert_eq!(info.rate, Some(44_100));
        assert_eq!(info.channels, 2);
        assert_eq!(info.peaks.len(), PEAKS);
        assert!(info.peaks.iter().all(|p| (0.4..=0.51).contains(p)));
        assert!(info.summary().starts_with("1.0 s · 44.1 kHz · stereo"));
        assert!(read(&dir.join("missing.wav")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn name_tempo_reads_the_tempo_of_a_loop_name() {
        assert_eq!(name_tempo("drums_main_120"), Some(120.0));
        assert_eq!(name_tempo("Bass 92bpm"), Some(92.0));
        assert_eq!(name_tempo("pad_174_BPM_take2"), Some(174.0));
        assert_eq!(name_tempo("kick_808"), None);
        assert_eq!(name_tempo("vocal_word_up"), None);
    }

    #[test]
    fn loop_warp_mode_is_beats_for_drums() {
        use sounder_core::warp::WarpMode;
        assert_eq!(loop_warp_mode("hats_filtered_120"), WarpMode::Beats);
        assert_eq!(loop_warp_mode("bass_sounder_120"), WarpMode::Complex);
    }
}
