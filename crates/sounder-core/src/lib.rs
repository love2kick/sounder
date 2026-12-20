//! Shared types of Sounder: time, tempo map, warp settings, sample buffers, MIDI events, IDs, errors
//! and the data of the user wavetables.
//!
//! All other crates of the workspace use this crate.

pub mod buffer;
pub mod denormal;
pub mod input;
pub mod level;
pub mod midi;
pub mod stream;
pub mod time;
pub mod transport;
pub mod wake;
pub mod warp;
pub mod wave;
pub mod wavefactory;
