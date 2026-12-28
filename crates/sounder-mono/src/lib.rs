//! Mono: a monophonic synth plugin of the analog type.
//!
//! The reference for the sound and the controls is a small monophonic analog
//! synth with one oscillator (see `dev_plan.md`, phase 19). Mono has:
//!
//! - An oscillator mixer: saw with "ultrasaw", pulse with PWM, triangle with
//!   the "metalizer" wave folder, sub oscillator, noise ([`osc`]).
//! - A 12 dB/octave multimode filter with self-oscillation and drive ([`filter`]).
//! - "Brute factor": the filter output goes back into the filter input.
//! - Two ADSR envelopes (filter and amplifier), two LFOs (one for vibrato).
//! - One voice with a note priority, legato and glide, and an arpeggiator
//!   with tempo sync, octaves and swing ([`arp`], shared with the other synths).
//!
//! The drive, the brute factor and the filter run at twice the sample rate.
//!
//! The Mod kit ([`sounder_synths::kit`]) adds routes from LFO 1 and 2, the
//! amp and filter envelopes, LFOs 3 to 8, envelopes 3 to 6, the lanes and
//! the controllers to the parameters of [`MOD_TARGETS`]. The routes are in
//! the plugin state.
//!
//! Phase 110 adds a note sequencer ([`sequencer`]: a kit lane in the note
//! mode plays the voice) and a second filter with all filter types of the
//! synths ([`sounder_dsp::filter::kind`]), in series or parallel. Both are
//! off in older states: the old sound stays.

mod engine;
pub mod filter;
mod kit_presets;
pub mod osc;
mod params;
mod presets;
pub mod sequencer;

pub use sounder_synths::arp;

use sounder_synths::SynthDef;
use sounder_synths::params::{ParamSpec, encode_state, preset_values};

pub use engine::MonoEngine;
pub use kit_presets::kit_presets;
pub use params::{
    ENVELOPE_NAMES, FILTER2_TYPES, FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, MOD_TARGETS, PARAM_COUNT,
    PARAMS, index,
};
pub use presets::PRESETS;

/// The plugin ID.
pub const ID: &str = "org.sounder.mono";

/// Give the state text of a factory preset.
pub fn preset_state(changes: &[(u32, f64)]) -> String {
    encode_state(&PARAMS, &preset_values(&PARAMS, changes))
}

/// The plugin description of Mono.
pub struct Mono;

impl SynthDef for Mono {
    const ID: &'static str = ID;
    const NAME: &'static str = "Mono";
    const VERSION: &'static str = "1.0.0";
    const DESCRIPTION: &'static str = "A monophonic analog type synth with a multimode filter.";
    const FEATURES: &'static [&'static std::ffi::CStr] =
        &[c"instrument", c"synthesizer", c"mono", c"stereo"];
    const PARAMS: &'static [ParamSpec] = &PARAMS;
    const KIT: bool = true;
    const GROUPS: &'static [(usize, &'static str)] = &[
        (0, "Oscillator"),
        (11, "Filter"),
        (19, "Filter envelope"),
        (23, "Amp envelope"),
        (28, "LFO 1"),
        (36, "LFO 2"),
        (41, "Modulation"),
        (43, "Voice"),
        (47, "Arpeggiator"),
        (52, "Output"),
        (54, "Sequencer"),
        (58, "Filter 2"),
    ];
    type Engine = MonoEngine;

    fn engine(sample_rate: f32) -> MonoEngine {
        MonoEngine::new(sample_rate)
    }
}

#[cfg(test)]
mod tests;
