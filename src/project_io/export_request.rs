//! The settings of an export.

use std::path::{Path, PathBuf};

use sounder_io::export::{FileType, WavFormat};
use sounder_io::mp3::{MP3_RATES, Mp3Bitrate, Mp3Settings, Mp3Tags};
use sounder_model::Project;

use super::loudness::LoudnessTarget;

/// The range of an export.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ExportRange {
    /// From the start of the timeline to the end of the last clip.
    #[default]
    Arrangement,
    /// The loop range of the transport.
    Loop,
    /// From the start of the first bar to the end of the last bar (bars from 1).
    Bars(u64, u64),
    /// From a start to an end in ticks. A copy of a project with fewer
    /// tracks keeps the range of the full project with it.
    Ticks(f64, f64),
}

impl ExportRange {
    /// Read a range: `all` (or `arrangement`), `loop`, or bars `5-8`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "all" | "arrangement" => Some(Self::Arrangement),
            "loop" => Some(Self::Loop),
            _ => {
                let (first, last) = text.split_once('-')?;
                let (first, last) = (first.trim().parse().ok()?, last.trim().parse().ok()?);
                (first >= 1 && last >= first && last <= sounder_model::MAX_BARS)
                    .then_some(Self::Bars(first, last))
            }
        }
    }
}

/// The settings of an export.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportRequest {
    /// The file of the mix. The stems and the session clips go next to it:
    /// `<name>-01-<track>.<ext>` and `<name>-<track>-S1-<clip>.<ext>`.
    pub path: PathBuf,
    /// The file type.
    pub file_type: FileType,
    /// The sample format.
    pub format: WavFormat,
    /// Tells if integer formats get TPDF dither.
    pub dither: bool,
    /// The range. Session clips ignore it: each file has the length of its clip.
    pub range: ExportRange,
    /// The tail after the range in seconds: the end of the reverb and the delay.
    pub tail_seconds: f64,
    /// What the export renders.
    pub content: ExportContent,
    /// The settings of an MP3 export. Other file types ignore them.
    pub mp3: Mp3Options,
    /// The loudness of the file, or `None` for the level of the mix. The stems
    /// get the gain of the mix. Session clips cannot have a target. With a
    /// target, the margin of an MP3 has no effect: the limit of the true peak
    /// is for the decoded file.
    pub target: Option<LoudnessTarget>,
}

/// The settings of an MP3 export.
#[derive(Debug, Clone, PartialEq)]
pub struct Mp3Options {
    /// The bit rate.
    pub bitrate: Mp3Bitrate,
    /// The sample rate of the render in Hz, one of [`MP3_RATES`]. It can be
    /// different from the rate of the audio output.
    pub sample_rate: u32,
    /// The title tag of the mix. Empty gives the file name. Stems and session
    /// clips always get their file name.
    pub title: String,
    /// The artist tag. Empty writes no tag.
    pub artist: String,
    /// The album tag. Empty writes no tag.
    pub album: String,
    /// The margin in dB, from 0 to [`MAX_MP3_MARGIN_DB`]: the mix goes this
    /// much lower into the encoder. The encoder adds peaks over the limiter
    /// ceiling (D118). The margin keeps the true peak of the MP3 lower.
    pub margin_db: f32,
}

/// The largest margin of an MP3 export in dB.
pub const MAX_MP3_MARGIN_DB: f32 = 6.0;

/// The true peak in dBTP over which a lossy file can clip in a player: an
/// MP3 export over it, and over its own input, gets a warning.
pub(super) const LOSSY_TRUE_PEAK_DBTP: f32 = -1.0;

impl Default for Mp3Options {
    fn default() -> Self {
        Self {
            bitrate: Mp3Bitrate::default(),
            sample_rate: MP3_RATES[0],
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            margin_db: 0.0,
        }
    }
}

impl Mp3Options {
    /// The margin in dB in its range.
    pub(super) fn margin(&self) -> f32 {
        self.margin_db.clamp(0.0, MAX_MP3_MARGIN_DB)
    }

    /// Give the MP3 settings of the file at `path`: the bit rate and the tags
    /// with the tempo and the key of the project.
    pub(super) fn settings(
        &self,
        path: &Path,
        content: ExportContent,
        project: &Project,
        tempo: f64,
    ) -> Mp3Settings {
        let file_name = || {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let title = if content == ExportContent::Mix && !self.title.is_empty() {
            self.title.clone()
        } else {
            file_name()
        };
        Mp3Settings {
            bitrate: self.bitrate,
            tags: Mp3Tags {
                title,
                artist: self.artist.clone(),
                album: self.album.clone(),
                bpm: Some(tempo.round() as u32),
                key: project.song().scale.and_then(id3_key),
            },
        }
    }
}

/// Give the key of a project scale in the ID3 notation: the root and `m` for
/// a scale with a minor third, for example `Am` or `F#`. Gives `None` for a
/// scale without one third (chromatic).
fn id3_key(scale: sounder_model::ProjectScale) -> Option<String> {
    let mask = scale.scale.mask();
    let root = sounder_core::midi::NOTE_NAMES[usize::from(scale.root % 12)];
    match (mask & (1 << 3) != 0, mask & (1 << 4) != 0) {
        (true, false) => Some(format!("{root}m")),
        (false, true) => Some(root.to_owned()),
        _ => None,
    }
}

/// What an export renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportContent {
    /// One file with the mix, without the output limiter: a render of a
    /// track (freeze, bounce) keeps its level.
    Track,
    /// One file with the mix of the arrangement.
    #[default]
    Mix,
    /// One file for each track (stems).
    Stems,
    /// One file for each clip of the Session view: the clip plays one time on
    /// its track, with the effects of the track.
    SessionClips,
}
