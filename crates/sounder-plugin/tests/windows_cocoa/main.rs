//! Tests of the plugin bundles and the plugin windows on macOS.
//!
//! AppKit works only on the main thread, and the standard test program runs each test on
//! another thread. So this file has its own `main` with a list of tests. On the other systems
//! it does nothing.

#[cfg(target_os = "macos")]
mod cases;
#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "../common/mod.rs"]
mod common;

fn main() {
    #[cfg(target_os = "macos")]
    cases::run();
}
