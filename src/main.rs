//! Sounder application: starts the threads and connects the crates.

mod cli;
mod console;
mod console_app;
mod controller;
mod gui;
mod importer;
mod views;

use anyhow::Context;
use clap::Parser;
use sounder_io::audio::OutputRequest;
use tracing_subscriber::EnvFilter;

use crate::controller::Controller;
use crate::importer::Importer;

/// The log filter when `RUST_LOG` is not set.
const DEFAULT_LOG_FILTER: &str = "info";

/// The name of the cache folder in the system temporary folder.
const CACHE_DIR_NAME: &str = "sounder-cache";

// In debug builds, an allocation inside `assert_no_alloc` stops the program.
// The audio callback runs inside `assert_no_alloc`.
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn main() -> anyhow::Result<()> {
    let cli = cli::Cli::parse();
    init_logging();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "Sounder starts");

    if cli.list_devices {
        return console_app::print_devices();
    }

    let request = OutputRequest {
        device_id: cli.device,
        block_size: cli.block_size,
    };
    let cache_dir = cli
        .cache_dir
        .unwrap_or_else(|| std::env::temp_dir().join(CACHE_DIR_NAME));
    let importer =
        Importer::new(cache_dir, cli.stream_threshold).context("cannot start the disk thread")?;
    let mut controller = Controller::new(request, importer);
    controller
        .start_audio()
        .context("cannot start the audio output")?;
    for file in cli.files {
        // The audio output runs, so a load cannot fail here.
        if let Err(message) = controller.load(file) {
            tracing::warn!(message, "Cannot load a file");
        }
    }

    if cli.console {
        console_app::run(controller);
        Ok(())
    } else {
        gui::run(controller)
    }
}

/// Configure the global log output.
///
/// The `RUST_LOG` environment variable sets the filter, for example
/// `RUST_LOG=sounder_engine=debug`. Without it, the filter is `info`.
fn init_logging() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}
