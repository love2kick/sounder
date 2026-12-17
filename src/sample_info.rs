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
}
