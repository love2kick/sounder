//! Sounder application: starts the threads and connects the crates.

mod app;
mod cli;
mod console;
mod importer;
mod views;

use clap::Parser;
use tracing_subscriber::EnvFilter;

/// The log filter when `RUST_LOG` is not set.
const DEFAULT_LOG_FILTER: &str = "info";

// In debug builds, an allocation inside `assert_no_alloc` stops the program.
// The audio callback runs inside `assert_no_alloc`.
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn main() -> anyhow::Result<()> {
    let cli = cli::Cli::parse();
    init_logging();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "Sounder starts");
    app::run(cli)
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
