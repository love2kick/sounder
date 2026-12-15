//! Shared code of the Sounder synth plugins.
//!
//! A synth plugin implements [`SynthDef`] (the description and the parameter
//! list) and [`SynthEngine`] (the sound). [`export_synth!`] makes the CLAP
//! entry. The shared code does the rest:
//!
//! - [`arp`]: the held keys with a note priority, and the arpeggiator.
//! - [`plugin`]: the CLAP plugin, the parameter and state extensions, the
//!   event handling at the exact frame, and the sustain pedal.
//! - [`params`]: the parameter table that the threads share, and the state format.
//! - [`voices`]: voice allocation for poly, mono, legato and unison play.
//! - [`expression`]: pitch bend, mod wheel, pressure and sustain from MIDI.
//! - [`glide`]: the pitch glide (portamento).
//! - [`testing`]: offline render and measurements for the synth tests.
//!
//! The rules for the synth plugins are in `dev_plan.md` ("v2.0 phases"): own
//! names, own presets and samples, no copied firmware, no GPL code.

pub mod arp;
pub mod engine;
pub mod expression;
pub mod glide;
pub mod params;
pub mod plugin;
pub mod testing;
pub mod voices;

pub use engine::{SynthDef, SynthEngine};
pub use expression::Expression;
pub use glide::Glide;
pub use params::{ParamSpec, Params};
pub use plugin::{SynthEntry, SynthPlugin};
pub use voices::{VoiceAction, VoiceAllocator, VoiceMode};

/// Give the frequency in Hz of a MIDI note number (A4 = 69 = 440 Hz). Fractions are allowed.
pub fn note_frequency(note: f32) -> f32 {
    440.0 * ((note - 69.0) / 12.0).exp2()
}

/// Give the linear gain for a level in dB.
pub fn db_to_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

/// Export the CLAP entry of the synth `$def` (a type that implements [`SynthDef`]).
///
/// Use it one time in the library of a plugin crate (`crate-type = ["cdylib", "rlib"]`).
#[macro_export]
macro_rules! export_synth {
    ($def:ty) => {
        $crate::plugin::clack_plugin::clack_export_entry!($crate::SynthEntry<$def>);
    };
}
