//! Sounder application: starts the threads and connects the crates.

use tracing_subscriber::EnvFilter;

/// The log filter when `RUST_LOG` is not set.
const DEFAULT_LOG_FILTER: &str = "info";

fn main() {
    init_logging();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "Sounder starts");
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
