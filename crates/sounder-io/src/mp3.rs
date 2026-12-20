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
mod tests {
    use std::fs::File;

    use symphonia::core::codecs::CodecParameters;
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
    use symphonia::core::meta::{MetadataOptions, StandardTag};

    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("sounder-test-mp3-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A stereo test signal: two tones and a beat of noise bursts.
    fn signal(frames: usize, rate: u32) -> Vec<f32> {
        let mut noise = 1_u32;
        (0..frames)
            .flat_map(|n| {
                let t = n as f32 / rate as f32;
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let burst = if n % (rate as usize / 4) < 2_000 {
                    (noise >> 8) as f32 / (1 << 24) as f32 - 0.5
                } else {
                    0.0
                };
                let a = 0.3 * (std::f32::consts::TAU * 220.0 * t).sin();
                let b = 0.2 * (std::f32::consts::TAU * 1_760.0 * t).sin();
                [a + 0.3 * burst, b + 0.3 * burst]
            })
            .collect()
    }

    /// The decoded samples (interleaved), the channels, the rate and the
    /// standard tags of a file, with symphonia as in the importer.
    fn decode(path: &Path) -> (Vec<f32>, usize, u32, Vec<StandardTag>) {
        let mut hint = Hint::new();
        hint.with_extension("mp3");
        let stream = MediaSourceStream::new(
            Box::new(File::open(path).unwrap()),
            MediaSourceStreamOptions::default(),
        );
        let mut format = symphonia::default::get_probe()
            .probe(
                &hint,
                stream,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .unwrap();
        let tags = format
            .metadata()
            .skip_to_latest()
            .map(|r| r.media.tags.iter().filter_map(|t| t.std.clone()).collect())
            .unwrap_or_default();
        let track = format.default_track(TrackType::Audio).unwrap();
        let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else {
            panic!("no audio track");
        };
        let mut decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .unwrap();
        let (mut samples, mut channels, mut rate) = (Vec::new(), 0, 0);
        let mut buffer = Vec::new();
        while let Ok(Some(packet)) = format.next_packet() {
            let decoded = decoder.decode(&packet).unwrap();
            channels = decoded.spec().channels().count();
            rate = decoded.spec().rate();
            buffer.resize(decoded.samples_interleaved(), 0.0);
            decoded.copy_to_slice_interleaved(&mut buffer);
            samples.extend_from_slice(&buffer);
        }
        (samples, channels, rate, tags)
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    fn export(path: &Path, settings: &Mp3Settings, samples: &[f32], rate: u32) {
        let mut export = Mp3Export::create(path, settings, rate, 2).unwrap();
        // Blocks of the size of a render block, as in an export.
        for block in samples.chunks(1_024) {
            export.write(block).unwrap();
        }
        export.finish().unwrap();
    }

    #[test]
    fn mp3_is_gapless_and_keeps_the_level_and_the_tags() {
        let dir = dir("gapless");
        let path = dir.join("mix.mp3");
        let frames = 3 * 44_100 + 777;
        let input = signal(frames, 44_100);
        let settings = Mp3Settings {
            bitrate: Mp3Bitrate::Cbr320,
            tags: Mp3Tags {
                title: "Neon Ümlaut".into(),
                artist: "Sounder".into(),
                album: String::new(),
                bpm: Some(174),
                key: Some("F#m".into()),
            },
        };
        export(&path, &settings, &input, 44_100);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no temporary file");
        let (output, channels, rate, tags) = decode(&path);
        assert_eq!((channels, rate), (2, 44_100));
        // The Info frame gives the delay and the padding: the exact length.
        assert_eq!(output.len(), input.len());
        // The samples line up: the difference is the coding noise only.
        let error: Vec<f32> = output.iter().zip(&input).map(|(o, i)| o - i).collect();
        let snr = 20.0 * (rms(&input) / rms(&error)).log10();
        assert!(snr > 20.0, "signal to noise {snr:.1} dB");
        let level = 20.0 * (rms(&output) / rms(&input)).log10();
        assert!(level.abs() < 0.1, "level change {level:.2} dB");
        let peak = output.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
        assert!(peak < 1.0, "peak {peak}");

        let text = |t: &StandardTag| match t {
            StandardTag::TrackTitle(s) => Some(("title", s.to_string())),
            StandardTag::Artist(s) => Some(("artist", s.to_string())),
            StandardTag::Album(s) => Some(("album", s.to_string())),
            StandardTag::Bpm(b) => Some(("bpm", b.to_string())),
            StandardTag::InitialKey(s) => Some(("key", s.to_string())),
            _ => None,
        };
        let mut found: Vec<_> = tags.iter().filter_map(text).collect();
        found.sort();
        assert_eq!(
            found,
            [
                ("artist", "Sounder".to_owned()),
                ("bpm", "174".to_owned()),
                ("key", "F#m".to_owned()),
                ("title", "Neon Ümlaut".to_owned()),
            ]
        );
    }

    #[test]
    fn each_bit_rate_gives_a_file_of_the_range_length() {
        let dir = dir("rates");
        let frames = 44_100 / 2 + 5;
        for rate in MP3_RATES {
            let input = signal(frames, rate);
            for bitrate in Mp3Bitrate::ALL {
                let path = dir.join(format!("{}-{rate}.mp3", bitrate.label()));
                let settings = Mp3Settings {
                    bitrate,
                    tags: Mp3Tags::default(),
                };
                export(&path, &settings, &input, rate);
                let (output, _, decoded_rate, _) = decode(&path);
                assert_eq!(decoded_rate, rate);
                assert_eq!(output.len(), input.len(), "{bitrate} at {rate} Hz");
            }
        }
        // A higher bit rate gives a larger file.
        let size = |label: &str| {
            fs::metadata(dir.join(format!("{label}-44100.mp3")))
                .unwrap()
                .len()
        };
        assert!(size("128") < size("192") && size("192") < size("320"));
    }

    #[test]
    fn an_empty_render_gives_a_valid_file() {
        let dir = dir("empty");
        let path = dir.join("empty.mp3");
        export(&path, &Mp3Settings::default(), &[], 48_000);
        let (output, channels, _, _) = decode(&path);
        assert_eq!(channels, 2);
        assert!(output.is_empty());
    }

    #[test]
    fn wrong_settings_and_a_stop_leave_no_file() {
        let dir = dir("errors");
        let path = dir.join("x.mp3");
        let settings = Mp3Settings::default();
        assert!(Mp3Export::create(&path, &settings, 96_000, 2).is_err());
        assert!(Mp3Export::create(&path, &settings, 44_100, 6).is_err());
        let mut export = Mp3Export::create(&path, &settings, 44_100, 2).unwrap();
        export.write(&signal(10_000, 44_100)).unwrap();
        drop(export);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    }

    #[test]
    fn tags_and_bit_rates_have_their_bytes_and_names() {
        assert_eq!(sync_safe(0x0FFF_FFFF), [0x7F; 4]);
        assert_eq!(sync_safe(200), [0, 0, 1, 0x48]);
        assert!(Mp3Tags::default().id3v2().is_empty());
        let tag = Mp3Tags {
            title: "A".into(),
            ..Mp3Tags::default()
        }
        .id3v2();
        assert_eq!(&tag[..10], b"ID3\x03\x00\x00\x00\x00\x00\x0C");
        assert_eq!(&tag[10..], b"TIT2\x00\x00\x00\x02\x00\x00\x00A");
        for bitrate in Mp3Bitrate::ALL {
            assert_eq!(Mp3Bitrate::parse(bitrate.label()), Some(bitrate));
        }
        assert_eq!(Mp3Bitrate::parse("V0"), Some(Mp3Bitrate::V0));
        assert_eq!(Mp3Bitrate::parse("24"), None);
        assert_eq!(Mp3Bitrate::Cbr320.to_string(), "320 kbps");
    }
}
