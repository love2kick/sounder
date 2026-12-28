//! Supernova: a polyphonic virtual analog synth plugin with a supersaw.
//!
//! The reference for the sound and the controls is a virtual analog synth of
//! the late 1990s with a supersaw oscillator (see `dev_plan.md`, phase 20).
//! Supernova has:
//!
//! - Oscillator 1 with supersaw, feedback, triangle mod, noise, square and
//!   saw, and oscillator 2 with ring modulation, cross modulation and hard
//!   sync ([`osc`]).
//! - A low pass, band pass or high pass filter, 12 or 24 dB/octave ([`filter`]).
//! - Pitch, filter and amplifier envelopes, and two LFOs with tempo sync.
//! - 16 voices: poly, mono or legato play, unison, glide, and the tone modes
//!   single, dual (two layers) and split. Layer B is the same patch with its
//!   own transpose, detune, oscillator 1 wave, cutoff offset and level.
//! - Motion control: two sets that record the movement of one parameter in a
//!   loop and play it again ([`motion`]). The recordings are part of the state.
//! - An arpeggiator with tempo sync (shared with Mono), a chorus or flanger,
//!   and a delay with tempo sync.
//! - The Mod kit ([`sounder_synths::kit`]): routes from LFO 1 and 2, the
//!   envelopes (amp, filter, pitch), LFOs 3 to 8, envelopes 4 to 6, the lanes
//!   and the controllers to the parameters of [`MOD_TARGETS`], per voice. The
//!   routes are in the plugin state.
//! - A wavetable oscillator next to the oscillators 1 and 2 with up to 16
//!   unison copies ([`table`]): the built-in tables of Synth v2 or a user
//!   table (a factory table or an import) in the plugin state.
//! - Two insert effects in each voice after the filter, the inserts of
//!   Synth v2 ([`sounder_dsp::synth2::insert`]).

mod engine;
pub mod filter;
mod kit_presets;
pub mod motion;
pub mod osc;
mod params;
mod presets;
pub mod table;

use sounder_synths::SynthDef;
use sounder_synths::params::{ParamSpec, encode_state, preset_values};

pub use engine::{SupernovaEngine, VOICES};
pub use kit_presets::kit_presets;
pub use params::{
    ENVELOPE_NAMES, FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, INSERTS, MOD_TARGETS, MOTION_TARGETS,
    PARAM_COUNT, PARAMS, TONE_MODES, index,
};
pub use presets::PRESETS;

/// The plugin ID.
pub const ID: &str = "org.sounder.supernova";

/// The number of extra state values: the data of the two motion sets.
pub const EXTRA_STATE: usize = 2 * motion::SET_LEN;

/// Give the state text of a factory preset.
pub fn preset_state(changes: &[(u32, f64)]) -> String {
    encode_state(&PARAMS, &preset_values(&PARAMS, changes))
}

/// The plugin description of Supernova.
pub struct Supernova;

impl SynthDef for Supernova {
    const ID: &'static str = ID;
    const NAME: &'static str = "Supernova";
    const VERSION: &'static str = "1.0.0";
    const DESCRIPTION: &'static str = "A virtual analog synth with a supersaw.";
    const PARAMS: &'static [ParamSpec] = &PARAMS;
    const GROUPS: &'static [(usize, &'static str)] = &[
        (0, "Oscillators"),
        (10, "Pitch envelope"),
        (14, "Filter"),
        (20, "Filter envelope"),
        (24, "Amp envelope"),
        (30, "LFO 1"),
        (37, "LFO 2"),
        (43, "Voices"),
        (49, "Layers"),
        (57, "Arpeggiator"),
        (62, "Motion"),
        (68, "Effects"),
        (76, "Output"),
        (77, "Wavetable"),
        (85, "Inserts"),
    ];
    const EXTRA_STATE: usize = EXTRA_STATE;
    const KIT: bool = true;
    const WAVES: bool = true;
    type Engine = SupernovaEngine;

    fn engine(sample_rate: f32) -> SupernovaEngine {
        SupernovaEngine::new(sample_rate)
    }
}

#[cfg(test)]
mod tests;
