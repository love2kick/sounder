//! FM6: an FM synth plugin with six operators in the algorithms of the
//! reference and eight operators in a free routing.
//!
//! The reference for the sound and the controls is a six-operator FM synth of
//! the 1980s (see `dev_plan.md`, phase 21). FM6 has:
//!
//! - Six sine operators in the 32 algorithms of the reference, with feedback
//!   ([`algorithms`]).
//! - The routing "Matrix" (phase 110): eight operators with a modulation
//!   level from each operator to each operator (the feedback of an operator
//!   is its modulation of itself) and an output level of each operator. Each
//!   operator plays the sine or a built-in wavetable at a position. A voice
//!   of the reference is the routing "Algorithm" with operators 7 and 8 off.
//! - The Mod kit ([`sounder_synths::kit`]): routes from the LFO, LFOs 2 to 8,
//!   the kit envelopes, the lanes and the controllers to the parameters of
//!   [`MOD_TARGETS`], per voice.
//! - For each operator: ratio or fixed frequency, fine tune, detune, output
//!   level, an envelope with 4 rates and 4 levels, keyboard level and rate
//!   scaling, velocity and amplitude modulation sensitivity.
//! - A pitch envelope, one LFO with 6 waves and a delay, transpose, 16 voices.
//! - The voice format of the reference: the parameters are its values, so a
//!   voice from a SysEx file loads without a conversion ([`sysex`]).
//! - An output with a 12-bit color as an option.
//!
//! [`envelope`] gives the times and the lines of the envelopes for a picture.
//!
//! The levels, rates and scaling curves follow the published emulation in
//! [`tables`].

pub mod algorithms;
pub mod designs;
mod engine;
pub mod envelope;
mod params;
pub mod patches;
mod state;
pub mod sysex;
pub mod tables;

use sounder_synths::SynthDef;
use sounder_synths::params::ParamSpec;

pub use engine::{Fm6Engine, VOICES};
pub use params::{
    FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, LFO_WAVES, MOD_TARGETS, OP_WAVES, PARAM_COUNT, PARAMS,
    ROUTINGS, index,
};
pub use state::{
    matrix_values, name_state, patch_state, state_name, state_voice, values_voice, voice_state,
    voice_values,
};

use crate::sysex::NAME_LENGTH;

/// The plugin ID.
pub const ID: &str = "org.sounder.fm6";

/// The plugin description of FM6.
pub struct Fm6;

impl SynthDef for Fm6 {
    const ID: &'static str = ID;
    const NAME: &'static str = "FM6";
    const VERSION: &'static str = "1.0.0";
    const DESCRIPTION: &'static str = "A six-operator FM synth.";
    const PARAMS: &'static [ParamSpec] = &PARAMS;
    const GROUPS: &'static [(usize, &'static str)] = &[
        (0, "Operator 1"),
        (21, "Operator 2"),
        (42, "Operator 3"),
        (63, "Operator 4"),
        (84, "Operator 5"),
        (105, "Operator 6"),
        (126, "Pitch envelope"),
        (134, "Algorithm"),
        (137, "LFO"),
        (144, "Voice"),
        (150, "Output"),
        (index::OP7, "Operator 7"),
        (index::OP7 + index::OP_SIZE, "Operator 8"),
        (index::ROUTING, "Routing"),
        (index::WAVE1, "Waves"),
        (index::MATRIX, "Matrix"),
        (index::OUT1, "Outputs"),
    ];
    const EXTRA_STATE: usize = NAME_LENGTH;
    const KIT: bool = true;
    type Engine = Fm6Engine;

    fn engine(sample_rate: f32) -> Fm6Engine {
        Fm6Engine::new(sample_rate)
    }
}

#[cfg(test)]
mod tests;
