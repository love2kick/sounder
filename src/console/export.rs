//! The options of `export`.

use std::path::PathBuf;

use sounder_io::export::{FileType, WavFormat};
use sounder_io::mp3::Mp3Bitrate;

use crate::project_io::{
    ExportContent, ExportRange, ExportRequest, LoudnessTarget, MAX_MP3_MARGIN_DB, Mp3Options,
};

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  export [wav|flac|mp3] [16|24|32f] [128|192|256|320|v0|v2] [44.1k|48k] [all|loop|A-B]
         [dither] [tail=SECONDS] [stems|session] [title=T] [artist=A] [album=B]
         [margin=DB] [lufs=LUFS] [tp=DBTP] <PATH>
                      Render the arrangement (all), the loop range or bars A to B. The file
                      type word or the path extension `.wav`, `.flac` or `.mp3` gives the
                      file type. The default is 24-bit, all, a tail of 2 seconds. `dither`
                      adds TPDF dither to 16 and 24 bits. `stems` makes one file for each
                      track, `session` one file for each clip of the Session view.
                      MP3: the bit rate (default 320 kbps, `v0` and `v2` are VBR), the
                      sample rate (default 44.1k, MP3 only: WAV and FLAC use the rate of
                      the audio engine) and the tags. Put a tag with spaces in
                      quotes: artist=\"The Band\". The title of the mix is the project name
                      if not set. The file has the tempo and the key of the project.
                      The answer gives the true peak of the decoded MP3. The encoder can
                      put it over the limiter ceiling: `margin=0.5` sends the mix 0.5 dB
                      lower into the encoder (0 to 6 dB).
                      Loudness: `lufs=-9` brings the mix to -9 LUFS (-36 to -3) with one gain
                      for the full file, `tp=-1` is the limit of the true peak in dBTP (-12 to
                      0, the default is -1). The true peak wins: the answer tells how much
                      loudness is missing. Stems get the gain of the mix. Not with `margin=`
                      or `session`.
";

/// The default tail of an export in seconds.
pub(crate) const DEFAULT_EXPORT_TAIL: f64 = 2.0;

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

/// The options of `export` before the path.
struct Options<'a> {
    /// The export with the options that need no other option.
    request: ExportRequest,
    /// The loudness target in LUFS.
    lufs: Option<f32>,
    /// The true peak limit in dBTP.
    true_peak: Option<f32>,
    /// The file type that the line names.
    file_type: Option<FileType>,
    /// The last option that only an MP3 file has.
    mp3_option: Option<&'a str>,
}

impl<'a> Options<'a> {
    /// Read the options at the start of `text`. Gives them and the rest of the text.
    fn read(text: &'a str) -> Result<(Self, &'a str), String> {
        let mut options = Self {
            request: ExportRequest {
                path: PathBuf::new(),
                file_type: FileType::Wav,
                format: WavFormat::default(),
                dither: false,
                range: ExportRange::default(),
                tail_seconds: DEFAULT_EXPORT_TAIL,
                content: ExportContent::Mix,
                mp3: Mp3Options::default(),
                target: None,
            },
            lufs: None,
            true_peak: None,
            file_type: None,
            mp3_option: None,
        };
        let mut rest = text.trim();
        loop {
            if let Some(after) = options.read_tag(rest) {
                rest = after.trim_start();
                continue;
            }
            let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            if !options.read_choice(word) && !options.read_number(word)? {
                return Ok((options, rest));
            }
            rest = after.trim_start();
        }
    }

    /// Read a tag of an MP3 file. Its value can have spaces. Gives the rest of the text,
    /// or `None` if the text starts with no tag.
    fn read_tag(&mut self, text: &'a str) -> Option<&'a str> {
        let mp3 = &mut self.request.mp3;
        for (name, tag) in [
            ("title", &mut mp3.title),
            ("artist", &mut mp3.artist),
            ("album", &mut mp3.album),
        ] {
            if let Some((value, after)) = text_option(text, name) {
                *tag = value;
                return Some(after);
            }
        }
        None
    }

    /// Read an option that is one word: a format, a range or the content. Tells if `word` is one.
    fn read_choice(&mut self, word: &'a str) -> bool {
        let request = &mut self.request;
        if let Some(format) = WavFormat::parse(word) {
            request.format = format;
        } else if let Some(bitrate) = Mp3Bitrate::parse(word) {
            request.mp3.bitrate = bitrate;
            self.mp3_option = Some(word);
        } else if let Some(rate) = mp3_rate(word) {
            request.mp3.sample_rate = rate;
            self.mp3_option = Some(word);
        } else if let Some(choice) = FileType::parse(word) {
            self.file_type = Some(choice);
        } else if let Some(range) = ExportRange::parse(word) {
            request.range = range;
        } else {
            match word {
                "stems" => request.content = ExportContent::Stems,
                "session" => request.content = ExportContent::SessionClips,
                "dither" => request.dither = true,
                _ => return false,
            }
        }
        true
    }

    /// Read an option `name=number`. Tells if `word` is one.
    fn read_number(&mut self, word: &'a str) -> Result<bool, String> {
        if let Some(margin) = word.strip_prefix("margin=") {
            self.request.mp3.margin_db = margin
                .trim_end_matches("dB")
                .parse::<f32>()
                .ok()
                .filter(|m| (0.0..=MAX_MP3_MARGIN_DB).contains(m))
                .ok_or("The MP3 margin must be 0 to 6 dB, for example `margin=0.5`.")?;
            self.mp3_option = Some(word);
        } else if let Some(value) = word.strip_prefix("lufs=") {
            self.lufs = Some(level_option(value, "lufs=-9")?);
        } else if let Some(value) = word.strip_prefix("tp=") {
            self.true_peak = Some(level_option(value, "tp=-1")?);
        } else if let Some(seconds) = word.strip_prefix("tail=") {
            self.request.tail_seconds = seconds
                .parse::<f64>()
                .ok()
                .filter(|s| (0.0..=60.0).contains(s))
                .ok_or("The tail must be 0 to 60 seconds, for example `tail=2`.")?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// Give the export into the file `path`.
    ///
    /// # Errors
    ///
    /// Gives a message for options that do not go together.
    fn request(self, path: &str) -> Result<ExportRequest, String> {
        let mut request = self.request;
        request.path = PathBuf::from(path);
        request.target = LoudnessTarget::from_values(self.lufs, self.true_peak)?;
        if request.target.is_some() && request.content == ExportContent::SessionClips {
            return Err("`lufs=` works for the mix and the stems, not with `session`.".into());
        }
        if request.target.is_some() && request.mp3.margin_db > 0.0 {
            return Err("Use `margin=` or `lufs=`, not both: `tp=` limits the decoded MP3.".into());
        }
        // A bit rate without a file type or a known extension gives an MP3 file.
        request.file_type = self
            .file_type
            .or_else(|| FileType::of_path(&request.path))
            .or(self.mp3_option.map(|_| FileType::Mp3))
            .unwrap_or_default();
        if request.file_type == FileType::Flac && request.format == WavFormat::Float32 {
            return Err("FLAC has no 32-bit float samples: use 16 or 24.".into());
        }
        if let Some(word) = self.mp3_option
            && request.file_type != FileType::Mp3
        {
            return Err(format!(
                "`{word}` is for MP3 files: add `mp3` or use a path that ends in `.mp3`. \
                 WAV and FLAC files use the sample rate of the audio engine."
            ));
        }
        Ok(request)
    }
}

/// Read the options and the path of `export`.
pub(super) fn parse_export(text: &str) -> Result<ExportRequest, String> {
    let (options, rest) = Options::read(text)?;
    let path = rest.trim_matches(|c| c == '"' || c == '\'');
    if path.is_empty() {
        return Err("`export` needs the path of a WAV, FLAC or MP3 file.".into());
    }
    options.request(path)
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
