//! Command line flags.

use std::path::PathBuf;

use clap::Parser;
use sounder_io::export::WavFormat;
use sounder_io::mp3::Mp3Bitrate;

use crate::project_io::ExportRange;

/// Sounder: audio sequencer and DAW.
#[derive(Debug, Parser)]
#[command(version, about)]
pub struct Cli {
    /// Output device ID. Use --list-devices to see the IDs.
    #[arg(long, value_name = "ID")]
    pub device: Option<String>,

    /// Block size in frames. Without this flag, the settings or the driver select the size.
    #[arg(long, value_name = "FRAMES", value_parser = clap::value_parser!(u32).range(16..=8192))]
    pub block_size: Option<u32>,

    /// Sample rate of the output in Hz. Without this flag, the settings or the device select it.
    #[arg(long, value_name = "HZ", value_parser = clap::value_parser!(u32).range(8_000..=384_000))]
    pub sample_rate: Option<u32>,

    /// Worker threads for the tracks (0 = only the audio thread). Without this
    /// flag, the settings select the number.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u16).range(0..=16))]
    pub threads: Option<u16>,

    /// Read the plugin descriptions of one CLAP file and stop. The plugin scan
    /// starts Sounder with this flag in a child process.
    #[arg(long = "clap-scan", value_name = "FILE", hide = true)]
    pub clap_scan: Option<PathBuf>,

    /// Run one isolated plugin and stop. Sounder starts itself with this flag
    /// in a child process for each plugin that runs in its own process. `FILE`
    /// is the shared memory of the plugin.
    #[arg(long = "plugin-host", value_name = "FILE", hide = true)]
    pub plugin_host: Option<PathBuf>,

    /// Show the output devices and stop.
    #[arg(long)]
    pub list_devices: bool,

    /// Use text commands in the console instead of the window.
    #[arg(long)]
    pub console: bool,

    /// Run an MCP server for AI agents on the standard input and output,
    /// without a window. The project starts empty (no demo).
    #[arg(long, conflicts_with = "console")]
    pub mcp: bool,

    /// With `--mcp`: do not open an audio output. Renders work, playback and file imports do not.
    #[arg(long, requires = "mcp")]
    pub no_audio: bool,

    /// With `--mcp`: a folder that agents can read and write, in addition to
    /// the project folder and the data folder. Give the flag again for more folders.
    #[arg(long, value_name = "PATH", requires = "mcp")]
    pub allow_path: Vec<PathBuf>,

    /// A project file (.sounder) to open, and audio files to load into new
    /// tracks. Without files, Sounder opens the demo project.
    #[arg(value_name = "FILE")]
    pub files: Vec<PathBuf>,

    /// Render the project to this WAV, FLAC or MP3 file and stop. No audio device is necessary.
    #[arg(long, value_name = "PATH")]
    pub export: Option<PathBuf>,

    /// The sample format of the export: 16, 24 or 32f.
    #[arg(long, value_name = "FORMAT", default_value = "24", value_parser = parse_format)]
    pub format: WavFormat,

    /// The bit rate of an MP3 export: 128, 192, 256, 320, v0 or v2.
    #[arg(long, value_name = "RATE", default_value = "320", value_parser = parse_bitrate)]
    pub bitrate: Mp3Bitrate,

    /// The margin of an MP3 export in dB (0 to 6): the mix goes this much lower
    /// into the encoder, so the true peak of the MP3 stays under the limiter ceiling.
    #[arg(long, value_name = "DB", default_value_t = 0.0, value_parser = parse_margin)]
    pub mp3_margin: f32,

    /// The loudness of the export in LUFS (-36 to -3), for example -9: one gain
    /// for the full file. The stems get the gain of the mix.
    #[arg(long, value_name = "LUFS", allow_negative_numbers = true)]
    pub lufs: Option<f32>,

    /// The limit of the true peak in dBTP (-12 to 0) for `--lufs`. The default
    /// is -1. It wins over the loudness.
    #[arg(
        long,
        value_name = "DBTP",
        allow_negative_numbers = true,
        requires = "lufs"
    )]
    pub true_peak: Option<f32>,

    /// The range of the export: all (the arrangement), loop, or bars A-B (for example 5-8).
    #[arg(long, value_name = "RANGE", default_value = "all", value_parser = parse_range)]
    pub range: ExportRange,

    /// The tail of the export after the range, in seconds.
    #[arg(long, value_name = "SECONDS", default_value_t = 2.0, value_parser = parse_seconds)]
    pub tail: f64,

    /// Add TPDF dither to 16-bit and 24-bit samples.
    #[arg(long)]
    pub dither: bool,

    /// Export one file for each track (stems) instead of the mix.
    #[arg(long)]
    pub stems: bool,

    /// The sample rate of the export in Hz.
    #[arg(long, value_name = "HZ", default_value_t = 48_000, value_parser = clap::value_parser!(u32).range(8_000..=384_000))]
    pub export_rate: u32,

    /// Folder for audio recordings. The default is `Sounder/Recordings` in the home folder.
    #[arg(long, value_name = "PATH")]
    pub record_dir: Option<PathBuf>,

    /// Input device ID for audio recordings. Without this flag, Sounder uses the default input device.
    #[arg(long, value_name = "ID")]
    pub input_device: Option<String>,

    /// Start with an empty project instead of the demo project.
    #[arg(long)]
    pub no_demo: bool,

    /// Folder for the cache files of long audio files. The default is a folder in the system temporary folder.
    #[arg(long, value_name = "PATH")]
    pub cache_dir: Option<PathBuf>,

    /// Audio files longer than this stream from disk. Without this flag, the
    /// settings give the value (default 60).
    #[arg(long, value_name = "SECONDS", value_parser = parse_seconds)]
    pub stream_threshold: Option<f64>,
}

impl Cli {
    /// Check that each file of the command line exists.
    ///
    /// # Errors
    ///
    /// Gives a message with the first file that does not exist.
    pub fn check_files(&self) -> Result<(), String> {
        match self.files.iter().find(|file| !file.exists()) {
            Some(file) => Err(format!(
                "There is no file {}. Give a project file (.sounder) or an audio file. \
                 `sounder --help` shows the options.",
                file.display()
            )),
            None => Ok(()),
        }
    }

    /// Tell if this start opens the window: no text mode, no export and no process for plugins.
    pub fn opens_window(&self) -> bool {
        !self.mcp
            && !self.console
            && !self.list_devices
            && self.export.is_none()
            && self.clap_scan.is_none()
            && self.plugin_host.is_none()
    }
}

fn parse_format(value: &str) -> Result<WavFormat, String> {
    WavFormat::parse(value).ok_or_else(|| "the format must be 16, 24 or 32f".to_owned())
}

fn parse_bitrate(value: &str) -> Result<Mp3Bitrate, String> {
    Mp3Bitrate::parse(value)
        .ok_or_else(|| "the bit rate must be 128, 192, 256, 320, v0 or v2".to_owned())
}

fn parse_margin(value: &str) -> Result<f32, String> {
    value
        .trim_end_matches("dB")
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|m| (0.0..=crate::project_io::MAX_MP3_MARGIN_DB).contains(m))
        .ok_or_else(|| "the MP3 margin must be 0 to 6 dB".to_owned())
}

fn parse_range(value: &str) -> Result<ExportRange, String> {
    ExportRange::parse(value).ok_or_else(|| "the range must be all, loop or bars A-B".to_owned())
}

/// Read a number of seconds that is 0 or more.
fn parse_seconds(value: &str) -> Result<f64, String> {
    let seconds: f64 = value
        .parse()
        .map_err(|_| format!("`{value}` is not a number"))?;
    if seconds.is_nan() || seconds < 0.0 {
        return Err("the value must be 0 or more".into());
    }
    Ok(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_does_not_exist_is_an_error() {
        let dir = sounder_test_dir::TestDir::new("cli-files");
        let song = dir.join("my song.sounder");
        std::fs::write(&song, "").unwrap();
        let read = |files: &[&std::path::Path]| {
            let words = files.iter().map(|file| file.as_os_str());
            Cli::parse_from(std::iter::once("sounder".as_ref()).chain(words)).check_files()
        };
        assert_eq!(read(&[]), Ok(()));
        assert_eq!(read(&[&song]), Ok(()));
        let error = read(&[&song, &dir.join("halp")]).unwrap_err();
        assert!(error.contains("There is no file") && error.contains("halp"));
    }
}
