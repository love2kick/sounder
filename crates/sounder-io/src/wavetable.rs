//! Read wavetable files: WAV files with frames of single-cycle waves.
//!
//! The samples stay at the rate of the file: a frame is a number of samples,
//! not a time. Serum writes the frame size in a `clm ` chunk with the text
//! `<!>2048 …`. [`read_wavetable_file`] gives the mono samples and that size.

use std::io::Cursor;
use std::path::Path;

/// An error of a wavetable file.
#[derive(Debug, thiserror::Error)]
pub enum WavetableFileError {
    /// The file cannot be read.
    #[error("cannot read the file: {0}")]
    Io(#[from] std::io::Error),
    /// The file is not a WAV file that the reader knows.
    #[error("the file is not a correct WAV file: {0}")]
    Wav(#[from] hound::Error),
    /// The file has no samples.
    #[error("the file has no audio")]
    Empty,
}

/// The audio of a wavetable file.
#[derive(Debug, Clone, PartialEq)]
pub struct WavetableFile {
    /// The samples, the mean of the channels.
    pub samples: Vec<f32>,
    /// The sample rate of the file in Hz.
    pub sample_rate: u32,
    /// The frame size of the `clm ` chunk, or `None`.
    pub clm_frame: Option<usize>,
}

/// Read a WAV wavetable file (PCM of 8 to 32 bits or 32-bit float).
///
/// # Errors
///
/// Gives an error if the file cannot be read, is not a WAV file or has no samples.
pub fn read_wavetable_file(path: &Path) -> Result<WavetableFile, WavetableFileError> {
    let bytes = std::fs::read(path)?;
    let mut reader = hound::WavReader::new(Cursor::new(bytes.as_slice()))?;
    let spec = reader.spec();
    let channels = usize::from(spec.channels.max(1));
    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1_i64 << (spec.bits_per_sample.clamp(8, 32) - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 * scale))
                .collect::<Result<_, _>>()?
        }
    };
    if interleaved.len() < channels {
        return Err(WavetableFileError::Empty);
    }
    let samples = interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect();
    Ok(WavetableFile {
        samples,
        sample_rate: spec.sample_rate,
        clm_frame: clm_frame_size(&bytes),
    })
}

/// Give the frame size in the `clm ` chunk of a RIFF WAVE file, or `None`.
pub fn clm_frame_size(bytes: &[u8]) -> Option<usize> {
    if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut at = 12;
    while let Some(header) = bytes.get(at..at + 8) {
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let body = bytes.get(at + 8..(at + 8).saturating_add(size).min(bytes.len()))?;
        if &header[..4] == b"clm " {
            let text = String::from_utf8_lossy(body);
            let digits: String = text
                .strip_prefix("<!>")?
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            return digits.parse().ok();
        }
        // Chunks have an even size: an odd chunk has a pad byte.
        at = at.checked_add(8 + size + (size & 1))?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Give a WAV file of 16-bit mono samples with an optional `clm ` chunk.
    fn wav(samples: &[i16], clm: Option<&str>) -> Vec<u8> {
        let mut file = Cursor::new(Vec::new());
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::new(&mut file, spec).unwrap();
        for sample in samples {
            writer.write_sample(*sample).unwrap();
        }
        writer.finalize().unwrap();
        let mut bytes = file.into_inner();
        if let Some(text) = clm {
            // Put the chunk at the end and grow the RIFF size.
            let mut chunk = b"clm ".to_vec();
            chunk.extend((text.len() as u32).to_le_bytes());
            chunk.extend(text.as_bytes());
            if text.len() % 2 == 1 {
                chunk.push(0);
            }
            bytes.extend(&chunk);
            let size = (bytes.len() - 8) as u32;
            bytes[4..8].copy_from_slice(&size.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn reads_samples_and_the_clm_size() {
        let folder = std::env::temp_dir().join(format!("sounder-wt-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("table.wav");
        let samples: Vec<i16> = (0..1024).map(|n| (n * 16) as i16).collect();
        std::fs::write(&path, wav(&samples, Some("<!>512 10000000 wavetable (x)"))).unwrap();
        let file = read_wavetable_file(&path).unwrap();
        assert_eq!(file.samples.len(), 1024);
        assert_eq!(file.sample_rate, 44_100);
        assert_eq!(file.clm_frame, Some(512));
        assert!((file.samples[1023] - 1023.0 * 16.0 / 32_768.0).abs() < 1e-6);
        std::fs::write(&path, wav(&samples, None)).unwrap();
        assert_eq!(read_wavetable_file(&path).unwrap().clm_frame, None);
        std::fs::write(&path, b"not a wav").unwrap();
        assert!(read_wavetable_file(&path).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_broken_chunk_list_gives_no_size() {
        assert_eq!(
            clm_frame_size(b"RIFF\0\0\0\0WAVEclm \xff\xff\xff\xff<!>"),
            None
        );
        assert_eq!(clm_frame_size(b"RIFX"), None);
        assert_eq!(clm_frame_size(&wav(&[0; 4], Some("<!>abc"))), None);
    }
}
