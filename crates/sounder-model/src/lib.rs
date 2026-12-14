//! Project model of Sounder: tracks, clips, devices and automation.
//!
//! The UI thread owns the model and changes it. The engine never reads the
//! model directly. It gets a compiled render graph instead.
