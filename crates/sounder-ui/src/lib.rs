//! User interface parts of Sounder: widgets and display logic for `egui`.
//!
//! The UI thread runs the code of this crate. It must never wait for the
//! audio thread.
//!
//! This crate has no engine types. The window code in the `sounder` binary
//! connects these widgets to the controller.

pub mod analyzer;
pub mod cell;
pub mod format;
pub mod graphs;
pub mod handle;
pub mod knob;
pub mod level;
pub mod snap;
pub mod spectrum;
pub mod wheel;
pub mod widgets;
