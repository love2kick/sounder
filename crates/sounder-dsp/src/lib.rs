//! Built-in devices of Sounder: instruments and effects.
//!
//! All code in this crate runs in the audio thread. It must not allocate
//! memory, lock a mutex or do I/O.

pub mod analysis;
pub mod click;
pub mod delay;
pub mod device;
pub mod drums;
pub mod effects;
pub mod envelope;
pub mod fft;
pub mod filter;
pub mod instrument;
pub mod lfo;
pub mod limiter;
pub mod onset;
pub mod oscillator;
pub mod oversample;
pub mod pan;
pub mod param;
pub mod rack;
pub mod sampler;
pub mod smoothed;
pub mod synth;
pub mod transport;
pub mod warp;

pub use click::ClickVoice;
pub use delay::DelayLine;
pub use device::{Device, load_params};
pub use drums::DrumMachine;
pub use effects::chorus::Chorus;
pub use effects::compressor::Compressor;
pub use effects::echo::Echo;
pub use effects::eq::Eq;
pub use effects::filter::FilterEffect;
pub use effects::gate::Gate;
pub use effects::reverb::Reverb;
pub use effects::utility::Utility;
pub use envelope::Adsr;
pub use filter::{Svf, SvfOutput};
pub use instrument::Instrument;
pub use lfo::{Lfo, LfoShape};
pub use limiter::{DEFAULT_CEILING, Limiter};
pub use oscillator::{SineOscillator, WaveOscillator, Waveform};
pub use oversample::Oversampler2x;
pub use pan::constant_power_pan;
pub use param::{ParamInfo, Unit};
pub use sampler::Sampler;
pub use smoothed::SmoothedValue;
pub use synth::Synth;
pub use transport::TransportInfo;
pub use warp::stretch;
