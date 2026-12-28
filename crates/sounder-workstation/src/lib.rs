//! Workstation: a sample-based synth plugin with programs and combis.
//!
//! The reference for the sound and the controls is a sample-based workstation
//! synth of the late 1980s (see `dev_plan.md`, phase 22). Workstation has:
//!
//! - Multisamples with key and velocity zones and loops ([`samples`]). The
//!   samples are CC0 recordings and synthesized sounds, not the samples of
//!   the reference: see `samples/SOURCES.md`.
//! - A program: one or two oscillators (single, double), each with a
//!   multisample, a pitch envelope, a low-pass filter with an envelope and
//!   key tracking, an amp envelope, velocity and key scaling, and an LFO for
//!   the pitch and the filter.
//! - Two effects with a serial or a parallel routing ([`effects`]).
//! - A combi: up to 8 timbres, each a program with a key zone, a velocity
//!   zone, a MIDI channel, a transpose, a level and a pan.
//! - 16 to 64 voices.
//! - Phase 110: the user multisample "User" (sample zones with key and
//!   velocity ranges, round robin groups and loops in the plugin state, see
//!   [`samples::UserBank`] and [`sounder_core::zones`]), the filter types of
//!   the synths in place of the classic low pass, and the Mod kit for the
//!   voices of the Edit program.
//!
//! Combi design: the parameters of the plugin are one program (the "Edit"
//! program), the effects, the mode and 8 timbres. A timbre plays the Edit
//! program or one of the factory programs ([`programs::PROGRAMS`]), which
//! are fixed. In combi mode the effects of the plugin replace the effects of
//! the programs, as in the reference. A combi preset sets the mode, the
//! timbres and the effects.

pub mod effects;
mod engine;
mod params;
pub mod programs;
pub mod samples;
pub mod zone_presets;

use sounder_core::zones::{ZONES_WORD, decode_zones};
use sounder_synths::params::{ParamSpec, encode_state, preset_values};
use sounder_synths::{StateData, SynthDef};

pub use engine::{Engine, Program};
pub use params::{
    ENVELOPE_NAMES, FILTER_STEPS, FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, MOD_TARGETS, PARAM_COUNT,
    PARAMS, TIMBRES, VOICE_COUNTS, index,
};

use crate::samples::{UserBank, shared_bank};

/// The plugin ID.
pub const ID: &str = "org.sounder.workstation";

/// The Workstation synth.
pub struct Workstation;

impl SynthDef for Workstation {
    const ID: &'static str = ID;
    const NAME: &'static str = "Workstation";
    const VERSION: &'static str = "1.0.0";
    const DESCRIPTION: &'static str = "A sample-based synth with programs of one or two oscillators, two effects and combis of 8 timbres.";
    const PARAMS: &'static [ParamSpec] = &PARAMS;
    const GROUPS: &'static [(usize, &'static str)] = &[
        (0, "Oscillators"),
        (10, "Pitch envelope"),
        (14, "Filter"),
        (20, "Filter envelope"),
        (24, "Amp envelope"),
        (30, "LFO"),
        (35, "Performance"),
        (40, "Effects"),
        (49, "Mode"),
        (51, "Timbre 1"),
        (60, "Timbre 2"),
        (69, "Timbre 3"),
        (78, "Timbre 4"),
        (87, "Timbre 5"),
        (96, "Timbre 6"),
        (105, "Timbre 7"),
        (114, "Timbre 8"),
        (index::FILTER_TYPE, "Filter types"),
    ];
    const KIT: bool = true;
    const DATA: Option<StateData> = Some(StateData {
        word: ZONES_WORD,
        prepare: |line| Box::new(UserBank::load(&decode_zones(line))),
    });
    type Engine = Engine;

    fn engine(sample_rate: f32) -> Engine {
        Engine::new(sample_rate, shared_bank())
    }

    fn set_bundle_path(path: &std::path::Path) {
        samples::set_bundle_path(path);
    }
}

/// Give the state text of a factory preset (a program or a combi).
pub fn preset_state(changes: &[(u32, f64)]) -> String {
    encode_state(&PARAMS, &preset_values(&PARAMS, changes))
}

/// Give the parameter values (one for each parameter) of a factory preset.
pub fn preset_parameter_values(changes: &[(u32, f64)]) -> Vec<f64> {
    preset_values(&PARAMS, changes)
}

#[cfg(test)]
mod tests;
