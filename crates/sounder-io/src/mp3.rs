//! MP3 files for the export of a render.
//!
//! The encoder is `rusty_mp3` (pure Rust, MPEG-1 Layer III, joint stereo).
//! A file starts with an ID3v2.3 tag, then the LAME-style Info/Xing frame with
//! the encoder delay and the padding, then the audio frames. Players that read
//! the Info frame (FFmpeg, symphonia, foobar2000) remove the delay and the
//! padding, so the file plays gapless and has the length of the render.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use rusty_mp3::{Mp3Encoder, Mp3EncoderConfig, StereoMode};

use crate::export::temp_path;

/// The sample rates of an MP3 export, in Hz. MPEG-1 Layer III also has
/// 32 kHz, but music files use 44.1 or 48 kHz.
pub const MP3_RATES: [u32; 2] = [44_100, 48_000];

/// The bit rate of an MP3 export: a constant bit rate (CBR) or a variable
/// bit rate (VBR) of a quality level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Mp3Bitrate {
    /// 128 kbps CBR.
    Cbr128,
    /// 192 kbps CBR.
    Cbr192,
    /// 256 kbps CBR.
    Cbr256,
    /// 320 kbps CBR: the highest MP3 bit rate.
    #[default]
    Cbr320,
    /// VBR of the best quality, about 245 kbps on average.
    V0,
    /// VBR of high quality, about 190 kbps on average.
    V2,
}

impl Mp3Bitrate {
    /// All bit rates, in the order of the menu.
    pub const ALL: [Self; 6] = [
        Self::Cbr128,
        Self::Cbr192,
        Self::Cbr256,
        Self::Cbr320,
        Self::V0,
        Self::V2,
    ];

    /// The short name: `128`, `192`, `256`, `320`, `v0` or `v2`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Cbr128 => "128",
            Self::Cbr192 => "192",
            Self::Cbr256 => "256",
            Self::Cbr320 => "320",
            Self::V0 => "v0",
            Self::V2 => "v2",
        }
    }

    /// Read a short name (see [`Mp3Bitrate::label`]). Upper case `V0` is also valid.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|b| b.label().eq_ignore_ascii_case(text.trim()))
    }

    fn config(self) -> Mp3EncoderConfig {
        let (bitrate_kbps, vbr_quality) = match self {
            Self::Cbr128 => (128, None),
            Self::Cbr192 => (192, None),
            Self::Cbr256 => (256, None),
            Self::Cbr320 => (320, None),
            Self::V0 => (0, Some(rusty_mp3::vbr_quality_index(0.0))),
            Self::V2 => (0, Some(rusty_mp3::vbr_quality_index(2.0))),
        };
        Mp3EncoderConfig {
            bitrate_kbps,
            vbr_quality,
        }
    }
}

impl fmt::Display for Mp3Bitrate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::V0 => write!(f, "VBR V0"),
            Self::V2 => write!(f, "VBR V2"),
            cbr => write!(f, "{} kbps", cbr.label()),
        }
    }
}

/// The settings of an MP3 file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mp3Settings {
    /// The bit rate.
    pub bitrate: Mp3Bitrate,
    /// The tags.
    pub tags: Mp3Tags,
}

/// The ID3v2 tags of an MP3 file. Empty texts and `None` values are not written.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mp3Tags {
    /// The title (`TIT2`).
    pub title: String,
    /// The artist (`TPE1`).
    pub artist: String,
    /// The album (`TALB`).
    pub album: String,
    /// The tempo in beats per minute (`TBPM`).
    pub bpm: Option<u32>,
    /// The key in the ID3 notation, for example `Am` or `F#` (`TKEY`).
    pub key: Option<String>,
}

impl Mp3Tags {
    /// Give the ID3v2.3 tag of the values: the header and one text frame for
    /// each value. ASCII texts are ISO-8859-1, other texts UTF-16 with a BOM.
    pub fn id3v2(&self) -> Vec<u8> {
        let bpm = self.bpm.map(|b| b.to_string());
        let frames = [
            (b"TIT2", Some(self.title.as_str())),
            (b"TPE1", Some(self.artist.as_str())),
            (b"TALB", Some(self.album.as_str())),
            (b"TBPM", bpm.as_deref()),
            (b"TKEY", self.key.as_deref()),
        ];
        let mut body = Vec::new();
        for (id, text) in frames {
            if let Some(text) = text.filter(|t| !t.is_empty()) {
                let data = text_frame_data(text);
                body.extend_from_slice(id);
                // ID3v2.3 frame sizes are plain 32-bit numbers, not sync-safe.
                body.extend_from_slice(&(data.len() as u32).to_be_bytes());
                body.extend_from_slice(&[0, 0]);
                body.extend_from_slice(&data);
            }
        }
        if body.is_empty() {
            return body;
        }
        let mut tag = b"ID3\x03\x00\x00".to_vec();
        tag.extend_from_slice(&sync_safe(body.len() as u32));
        tag.extend_from_slice(&body);
        tag
    }
}

/// Give the data of an ID3v2.3 text frame: the encoding byte and the text.
fn text_frame_data(text: &str) -> Vec<u8> {
    if text.is_ascii() {
        let mut data = vec![0];
        data.extend_from_slice(text.as_bytes());
        data
    } else {
        let mut data = vec![1, 0xFF, 0xFE];
        data.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        data
    }
}

/// Give a size as an ID3v2 sync-safe number: 7 bits in each byte.
fn sync_safe(size: u32) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| ((size >> shift) & 0x7F) as u8)
}

/// An MP3 file that an export writes. The encoder runs in the thread that
/// calls [`Mp3Export::write`]: the export thread, never the audio thread.
pub struct Mp3Export {
    /// The encoder state is about 9 kB: a box keeps [`crate::export::AudioExport`] small.
    encoder: Box<Mp3Encoder>,
    file: Option<BufWriter<File>>,
    /// The position of the Info frame: the length of the ID3v2 tag.
    info_frame: u64,
    channels: u16,
    sample_rate: u32,
    temp: PathBuf,
    path: PathBuf,
}

impl Mp3Export {
    /// Start an MP3 file at `path`. The file appears at `path` only
    /// after [`Mp3Export::finish`].
    ///
    /// # Errors
    ///
    /// Gives an error for a sample rate that is not in [`MP3_RATES`], more than
    /// two channels, or a file that cannot be made.
    pub fn create(
        path: &Path,
        settings: &Mp3Settings,
        sample_rate: u32,
        channels: u16,
    ) -> io::Result<Self> {
        if !MP3_RATES.contains(&sample_rate) || !(1..=2).contains(&channels) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "MP3 needs 1 or 2 channels at 44100 or 48000 Hz, not {channels} at {sample_rate} Hz"
                ),
            ));
        }
        let temp = temp_path(path)?;
        let tag = settings.tags.id3v2();
        let mut file = BufWriter::new(File::create(&temp)?);
        if let Err(error) = file.write_all(&tag) {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        Ok(Self {
            encoder: Box::new(
                Mp3Encoder::new(settings.bitrate.config()).with_stereo_mode(StereoMode::Joint),
            ),
            file: Some(file),
            info_frame: tag.len() as u64,
            channels,
            sample_rate,
            temp,
            path: path.to_owned(),
        })
    }

    /// Encode interleaved samples and write the frames that are ready.
    ///
    /// # Errors
    ///
    /// Gives an error if the write fails.
    pub fn write(&mut self, samples: &[f32]) -> io::Result<()> {
        self.encoder
            .push_pcm_f32(samples, self.channels, self.sample_rate)
            .map_err(mp3_error)?;
        self.write_frames()
    }

    /// Encode the last frames, complete the Info frame and move the file to its path.
    ///
    /// # Errors
    ///
    /// Gives an error if the file cannot be completed or renamed.
    pub fn finish(mut self) -> io::Result<()> {
        // An empty push fixes the stream format if the render had no frames:
        // the file then has silent frames and is still valid.
        self.encoder
            .push_pcm_f32(&[], self.channels, self.sample_rate)
            .map_err(mp3_error)?;
        self.encoder.finish();
        self.write_frames()?;
        // The encoder knows the frame count and the padding only now: write
        // the complete Info frame over its placeholder.
        if let (Some(file), Some(info)) = (&mut self.file, self.encoder.lame_tag_frame()) {
            file.seek(SeekFrom::Start(self.info_frame))?;
            file.write_all(info)?;
            file.flush()?;
        }
        self.file = None;
        fs::rename(&self.temp, &self.path).inspect_err(|_| {
            let _ = fs::remove_file(&self.temp);
        })
    }

    /// Write the encoded frames to the file.
    fn write_frames(&mut self) -> io::Result<()> {
        let Some(file) = &mut self.file else {
            return Ok(());
        };
        loop {
            match self.encoder.next_packet() {
                Ok(frame) => file.write_all(&frame)?,
                Err(rusty_mp3::Error::Again | rusty_mp3::Error::Eof) => return Ok(()),
                Err(error) => return Err(mp3_error(error)),
            }
        }
    }
}

impl Drop for Mp3Export {
    fn drop(&mut self) {
        // Without `finish`, the export stopped: remove the temporary file.
        if self.file.take().is_some() {
            let _ = fs::remove_file(&self.temp);
        }
    }
}

fn mp3_error(error: rusty_mp3::Error) -> io::Error {
    io::Error::other(format!("MP3 encoder: {error}"))
}

#[cfg(test)]
mod tests;
