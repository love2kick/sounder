//! MDRC: a synth with the sound of a home computer chip of the 1980s.
//!
//! "The chip" is the sound chip MOS 6581 or its later version 8580. A "chip cycle" is one clock
//! of the chip, about 1 µs. This crate has the instrument ([`Mdrc`], [`MdrcEngine`]), the whole
//! chip and the way to the sample rate of the project:
//!
//! - Three voices with whole numbers at each chip cycle: phase, waves, ring modulation, hard
//!   sync, noise and envelope ([`Chip`]).
//! - The digital-to-analog converters of both versions, and our own model of the combined waves.
//! - The filter of both versions, the volume with its steps, the noise floor and the output filter
//!   of the computer ([`OutputRegisters`]). The own numbers of these parts are in `model.rs`.
//! - One rate converter for the sum of all chips ([`RateConverter`]).
//!
//! - The notes on up to eight chips in four voice modes, with glide, vibrato and hard restart, and
//!   the [`PARAMS`]. The registers follow them at control blocks ([`MdrcEngine`]).
//!
//! The numbers come from public descriptions: the data sheet of the 6581, US patent 4,677,890, an
//! interview with its designer, a register page, a service manual and forum posts with circuit
//! studies. The comment at each number names its origin. "Own value" is a number of our model.

mod bank;
mod chip;
mod clock;
mod combined;
mod cutoff;
mod dac;
mod engine;
mod envelope;
mod filter;
mod line;
mod model;
mod noise;
mod oscillator;
mod output;
mod params;
mod presets;
mod rate_converter;
mod tables;
mod volume;
mod waves;

use sounder_synths::SynthDef;
use sounder_synths::params::{ParamSpec, encode_state, preset_values};

pub use bank::ChipBank;
pub use chip::{Chip, VOICES, VoiceRegisters};
pub use clock::{CYCLES_PER_SAMPLE, Clock};
pub use engine::MdrcEngine;
pub use output::OutputRegisters;
pub use params::{PARAM_COUNT, PARAMS, WAVE_NAMES, index};
pub use presets::PRESETS;
pub use rate_converter::RateConverter;
pub use tables::Version;
pub use waves::Waves;

/// The plugin ID. It stays, also if the name changes: projects and presets save it.
pub const ID: &str = "org.sounder.chip";

/// Give the state text of a factory preset.
pub fn preset_state(changes: &[(u32, f64)]) -> String {
    encode_state(&PARAMS, &preset_values(&PARAMS, changes))
}

/// The plugin description of MDRC.
pub struct Mdrc;

impl SynthDef for Mdrc {
    const ID: &'static str = ID;
    const NAME: &'static str = "MDRC";
    const VERSION: &'static str = "1.0.0";
    const DESCRIPTION: &'static str = "Three-voice chip synth of the early 1980s";
    const PARAMS: &'static [ParamSpec] = &PARAMS;
    const GROUPS: &'static [(usize, &'static str)] = &params::GROUPS;
    type Engine = MdrcEngine;

    fn engine(sample_rate: f32) -> MdrcEngine {
        MdrcEngine::new(sample_rate)
    }
}

#[cfg(test)]
mod tests;
