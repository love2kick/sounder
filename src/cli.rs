//! Command line flags.

use std::path::PathBuf;

use clap::Parser;

/// Sounder: audio sequencer and DAW.
#[derive(Debug, Parser)]
#[command(version, about)]
pub struct Cli {
    /// Output device ID. Use --list-devices to see the IDs.
    #[arg(long, value_name = "ID")]
    pub device: Option<String>,

    /// Block size in frames. Without this flag, the driver selects the size.
    #[arg(long, value_name = "FRAMES", value_parser = clap::value_parser!(u32).range(16..=8192))]
    pub block_size: Option<u32>,

    /// Show the output devices and stop.
    #[arg(long)]
    pub list_devices: bool,

    /// Use text commands in the console instead of the window.
    #[arg(long)]
    pub console: bool,

    /// Audio files to load into new tracks at the start. Without files, Sounder loads the demo project.
    #[arg(value_name = "FILE")]
    pub files: Vec<PathBuf>,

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

    /// Audio files longer than this stream from disk.
    #[arg(long, value_name = "SECONDS", default_value_t = 60.0, value_parser = parse_seconds)]
    pub stream_threshold: f64,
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
