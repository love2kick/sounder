//! Built-in devices of Sounder: instruments and effects.
//!
//! All code in this crate runs in the audio thread. It must not allocate
//! memory, lock a mutex or do I/O.

pub mod click;
pub mod oscillator;
pub mod smoothed;

pub use click::ClickVoice;
pub use oscillator::SineOscillator;
pub use smoothed::SmoothedValue;
