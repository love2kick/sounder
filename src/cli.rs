//! Command line flags.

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
}
