//! Built-in devices of Sounder: instruments and effects.
//!
//! All code in this crate runs in the audio thread. It must not allocate
//! memory, lock a mutex or do I/O.

pub mod click;
pub mod delay;
pub mod limiter;
pub mod oscillator;
pub mod pan;
pub mod smoothed;

pub use click::ClickVoice;
pub use delay::DelayLine;
pub use limiter::{DEFAULT_CEILING, Limiter};
pub use oscillator::SineOscillator;
pub use pan::constant_power_pan;
pub use smoothed::SmoothedValue;
