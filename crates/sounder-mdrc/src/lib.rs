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
//! - The [`FrameTables`]: lists of waves, pitches, pulse widths and cutoffs that play on the frames
//!   of the frame clock.
//! - The Mod kit ([`sounder_synths::kit`]) with one set of modulators for each chip and the targets
//!   of [`MOD_TARGETS`].
//!
//! For the window: the [`LiveSound`] with short pieces of the waves (`probe.rs`), and the calculated
//! pictures [`WavePicture`] and [`FilterPicture`].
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
mod frame_tables;
mod line;
mod live;
mod model;
mod noise;
mod oscillator;
mod output;
mod params;
mod picture;
mod presets;
mod probe;
mod rate_converter;
mod tables;
mod volume;
mod waves;

use sounder_synths::kit::replace_kit;
use sounder_synths::params::{ParamSpec, encode_state, preset_values};
use sounder_synths::{StateData, SynthDef};

pub use bank::ChipBank;
pub use chip::{Chip, VOICES, VoiceRegisters};
pub use clock::{CYCLES_PER_SAMPLE, Clock};
pub use engine::MdrcEngine;
pub use frame_tables::{
    ALL_OSCILLATORS, CutoffStep, FRAME_TABLES_WORD, FrameTables, MAX_MOVES, MAX_OFFSET, MAX_SPEED,
    MAX_STEPS, PitchStep, PulseStep, RampChange, RampStep, Table, TableSettings, TableStep,
    WaveStep, decode_frame_tables, encode_frame_tables, replace_frame_tables,
};
pub use live::LiveSound;
pub use output::OutputRegisters;
pub use params::{
    ENVELOPE_NAMES, FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, MOD_TARGETS, PARAM_COUNT, PARAMS,
    WAVE_NAMES, index,
};
pub use picture::{FilterPicture, WavePicture};
pub use presets::{PRESETS, Preset};
pub use probe::SCOPE_POINTS;
pub use rate_converter::RateConverter;
pub use tables::Version;
pub use waves::Waves;

/// The plugin ID. It stays, also if the name changes: projects and presets save it.
pub const ID: &str = "org.sounder.chip";

/// Give the state text of a factory preset.
pub fn preset_state(preset: &Preset) -> String {
    let values = encode_state(&PARAMS, &preset_values(&PARAMS, preset.changes));
    let with_tables = replace_frame_tables(&values, &preset.frame_tables());
    replace_kit(&with_tables, &preset.mod_patch())
}

/// The plugin description of MDRC.
pub struct Mdrc;

impl SynthDef for Mdrc {
    const ID: &'static str = ID;
    const NAME: &'static str = "MDRC";
    const VERSION: &'static str = "1.0.0";
    const DESCRIPTION: &'static str = "Three-voice chip synth of the early 1980s";
    const PARAMS: &'static [ParamSpec] = &PARAMS;
    const KIT: bool = true;
    const DATA: Option<StateData> = Some(StateData {
        word: FRAME_TABLES_WORD,
        prepare: |line| Box::new(decode_frame_tables(line)),
    });
    const LIVE_VALUES: usize = LiveSound::VALUES;
    const GROUPS: &'static [(usize, &'static str)] = &params::GROUPS;
    type Engine = MdrcEngine;

    fn engine(sample_rate: f32) -> MdrcEngine {
        MdrcEngine::new(sample_rate)
    }
}

#[cfg(test)]
mod tests;
