//! The options of `export`.

use std::path::PathBuf;

use sounder_io::export::{FileType, WavFormat};
use sounder_io::mp3::Mp3Bitrate;

use super::ConsoleCommand;
use crate::project_io::{
    ExportContent, ExportRange, ExportRequest, LoudnessTarget, MAX_MP3_MARGIN_DB, Mp3Options,
};

/// The default tail of an export in seconds.
pub const DEFAULT_EXPORT_TAIL: f64 = 2.0;

/// Read an option `name=value` or `name="a value"` at the start of `text`.
/// Gives the value and the rest of the text.
fn text_option<'a>(text: &'a str, name: &str) -> Option<(String, &'a str)> {
    let value = text.strip_prefix(name)?.strip_prefix('=')?;
    let (value, rest) = match value.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?,
        None => value.split_once(char::is_whitespace).unwrap_or((value, "")),
    };
    Some((value.to_owned(), rest))
}

/// Read the options and the path of `export`.
pub(super) fn parse_export(text: &str) -> Result<ConsoleCommand, String> {
    let mut request = ExportRequest {
        path: PathBuf::new(),
        file_type: FileType::Wav,
        format: WavFormat::default(),
        dither: false,
        range: ExportRange::default(),
        tail_seconds: DEFAULT_EXPORT_TAIL,
        content: ExportContent::Mix,
        mp3: Mp3Options::default(),
        target: None,
    };
    let (mut lufs, mut true_peak) = (None, None);
    let mut file_type = None;
    let mut mp3_option = None;
    let mut rest = text.trim();
    loop {
        if let Some((value, after)) = text_option(rest, "title") {
            request.mp3.title = value;
            rest = after.trim_start();
            continue;
        }
        if let Some((value, after)) = text_option(rest, "artist") {
            request.mp3.artist = value;
            rest = after.trim_start();
            continue;
        }
        if let Some((value, after)) = text_option(rest, "album") {
            request.mp3.album = value;
            rest = after.trim_start();
            continue;
        }
        let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if let Some(format) = WavFormat::parse(word) {
            request.format = format;
        } else if let Some(bitrate) = Mp3Bitrate::parse(word) {
            request.mp3.bitrate = bitrate;
            mp3_option = Some(word);
        } else if let Some(rate) = mp3_rate(word) {
            request.mp3.sample_rate = rate;
            mp3_option = Some(word);
        } else if let Some(choice) = FileType::parse(word) {
            file_type = Some(choice);
        } else if let Some(range) = ExportRange::parse(word) {
            request.range = range;
        } else if word == "stems" {
            request.content = ExportContent::Stems;
        } else if word == "session" {
            request.content = ExportContent::SessionClips;
        } else if word == "dither" {
            request.dither = true;
        } else if let Some(margin) = word.strip_prefix("margin=") {
            request.mp3.margin_db = margin
                .trim_end_matches("dB")
                .parse::<f32>()
                .ok()
                .filter(|m| (0.0..=MAX_MP3_MARGIN_DB).contains(m))
                .ok_or("The MP3 margin must be 0 to 6 dB, for example `margin=0.5`.")?;
            mp3_option = Some(word);
        } else if let Some(value) = word.strip_prefix("lufs=") {
            lufs = Some(level_option(value, "lufs=-9")?);
        } else if let Some(value) = word.strip_prefix("tp=") {
            true_peak = Some(level_option(value, "tp=-1")?);
        } else if let Some(seconds) = word.strip_prefix("tail=") {
            request.tail_seconds = seconds
                .parse::<f64>()
                .ok()
                .filter(|s| (0.0..=60.0).contains(s))
                .ok_or("The tail must be 0 to 60 seconds, for example `tail=2`.")?;
        } else {
            break;
        }
        rest = after.trim_start();
    }
    let path = rest.trim_matches(|c| c == '"' || c == '\'');
    if path.is_empty() {
        return Err("`export` needs the path of a WAV, FLAC or MP3 file.".into());
    }
    request.path = PathBuf::from(path);
    request.target = LoudnessTarget::from_values(lufs, true_peak)?;
    if request.target.is_some() && request.content == ExportContent::SessionClips {
        return Err("`lufs=` works for the mix and the stems, not with `session`.".into());
    }
    if request.target.is_some() && request.mp3.margin_db > 0.0 {
        return Err("Use `margin=` or `lufs=`, not both: `tp=` limits the decoded MP3.".into());
    }
    // A bit rate without a file type or a known extension gives an MP3 file.
    request.file_type = file_type
        .or_else(|| FileType::of_path(&request.path))
        .or(mp3_option.map(|_| FileType::Mp3))
        .unwrap_or_default();
    if request.file_type == FileType::Flac && request.format == WavFormat::Float32 {
        return Err("FLAC has no 32-bit float samples: use 16 or 24.".into());
    }
    if let Some(word) = mp3_option
        && request.file_type != FileType::Mp3
    {
        return Err(format!(
            "`{word}` is for MP3 files: add `mp3` or use a path that ends in `.mp3`. \
             WAV and FLAC files use the sample rate of the audio engine."
        ));
    }
    Ok(ConsoleCommand::Export(request))
}

/// Read the level of an export option. `example` is for the message.
fn level_option(value: &str, example: &str) -> Result<f32, String> {
    value
        .parse()
        .map_err(|_| format!("The option needs a number, for example `{example}`."))
}

/// Read an MP3 sample rate: `44.1k` or `48k`.
fn mp3_rate(word: &str) -> Option<u32> {
    match word {
        "44.1k" => Some(44_100),
        "48k" => Some(48_000),
        _ => None,
    }
}
