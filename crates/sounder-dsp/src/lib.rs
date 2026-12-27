//! Built-in devices of Sounder: instruments and effects.
//!
//! All code in this crate runs in the audio thread. It must not allocate
//! memory, lock a mutex or do I/O.

pub mod analysis;
pub mod approx;
pub mod click;
pub mod delay;
pub mod device;
pub mod drums;
pub mod effects;
pub mod envelope;
pub mod external;
pub mod fft;
pub mod filter;
pub mod glide;
pub mod instrument;
pub mod lfo;
pub mod limiter;
pub mod loudness;
pub mod modulator;
pub mod onset;
pub mod oscillator;
pub mod oversample;
pub mod pan;
pub mod param;
pub mod pitch;
pub mod rack;
pub mod sampler;
pub mod silence;
pub mod smoothed;
pub mod spectrogram;
pub mod synth;
pub mod synth2;
pub mod trace;
pub use sounder_core::transport;
pub mod warp;
pub mod wavebank;
pub use sounder_core::wavedit;
pub use sounder_core::wavefactory;
pub mod wavetable;

pub use click::ClickVoice;
pub use delay::DelayLine;
pub use device::{Device, load_params};
pub use drums::DrumMachine;
pub use effects::auto_filter::AutoFilter;
pub use effects::auto_pan::AutoPan;
pub use effects::beat_repeat::BeatRepeat;
pub use effects::chorus::Chorus;
pub use effects::clipper::Clipper;
pub use effects::compressor::Compressor;
pub use effects::convolution::Convolution;
pub use effects::distortion::Distortion;
pub use effects::echo::Echo;
pub use effects::ensemble::Ensemble;
pub use effects::eq::Eq;
pub use effects::filter::FilterEffect;
pub use effects::filter::Shape as FilterShape;
pub use effects::filter_delay::FilterDelay;
pub use effects::gate::Gate;
pub use effects::glue::Glue;
pub use effects::grain_delay::GrainDelay;
pub use effects::limiter::LimiterEffect;
pub use effects::multiband::Multiband;
pub use effects::overdrive::Overdrive;
pub use effects::phaser::Phaser;
pub use effects::redux::Redux;
pub use effects::reverb::Reverb;
pub use effects::saturator::Saturator;
pub use effects::side_lfo::LfoWave;
pub use effects::time_shaper::TimeShaper;
pub use effects::tools::{LoudnessDevice, PassThrough, TunerDevice};
pub use effects::utility::Utility;
pub use effects::vocoder::Vocoder;
pub use envelope::Adsr;
pub use external::ExternalInstrument;
pub use filter::{Ladder, LadderCoefficients, StackedSvf, Svf, SvfCoefficients, SvfOutput, SvfTap};
pub use instrument::Instrument;
pub use lfo::{Lfo, LfoShape};
pub use limiter::{DEFAULT_CEILING, Limiter};
pub use modulator::{EnvelopeFollower, LfoModulator, RandomModulator, StepModulator};
pub use oscillator::{SineOscillator, WaveOscillator, Waveform};
pub use oversample::Oversampler2x;
pub use pan::constant_power_pan;
pub use param::{ParamInfo, Unit};
pub use sampler::{Sampler, Zone as SamplerZone};
pub use smoothed::{SmoothedValue, Switch};
pub use synth::Synth;
pub use synth2::Synth2;
pub use trace::{
    BANK_BANDS, BandLevel, BankLevels, GateState, Grain, ModulatorTrace, Movement, Playback,
    ReadHead, RepeatState, RunningRepeat, STEREO_BANDS, STEREO_POINTS, SidePowers, SmallLevel,
    SoundParts, SoundPoints, StereoParts, TRACE_BANDS, TRACE_GRAINS, TracePoint, stereo_band_hz,
    stereo_band_range,
};
pub use transport::TransportInfo;
pub use warp::stretch;
