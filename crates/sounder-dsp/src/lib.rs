//! Built-in devices of Sounder: instruments and effects.
//!
//! All code in this crate runs in the audio thread. It must not allocate
//! memory, lock a mutex or do I/O.

pub mod click;
pub mod delay;
pub mod envelope;
pub mod filter;
pub mod instrument;
pub mod limiter;
pub mod oscillator;
pub mod pan;
pub mod param;
pub mod sampler;
pub mod smoothed;
pub mod synth;

pub use click::ClickVoice;
pub use delay::DelayLine;
pub use envelope::Adsr;
pub use filter::SvfLowPass;
pub use instrument::Instrument;
pub use limiter::{DEFAULT_CEILING, Limiter};
pub use oscillator::{SineOscillator, WaveOscillator, Waveform};
pub use pan::constant_power_pan;
pub use param::{ParamInfo, Unit};
pub use sampler::Sampler;
pub use smoothed::SmoothedValue;
pub use synth::Synth;
