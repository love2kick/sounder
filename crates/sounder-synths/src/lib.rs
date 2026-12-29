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
//! - [`kit`]: the Mod kit in a synth: the routes in the state and the
//!   modulation of the voices.
//! - [`waves`]: the wavetables in the state and their band-limited banks.
//! - [`mailbox`]: the hand-over of a value to the audio thread.
//! - [`live_step`]: the step that a sequencer plays now, for the window.
//! - [`live_view`]: values that change with the sound, for live pictures in the window.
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
pub mod kit;
pub mod live_step;
pub mod live_view;
pub mod mailbox;
pub use sounder_dsp::glide;
pub mod params;
pub mod plugin;
pub mod testing;
pub mod voices;
pub mod waves;

pub use engine::{StateData, SynthDef, SynthEngine};
pub use expression::Expression;
pub use glide::Glide;
pub use params::{ParamSpec, Params};
pub use plugin::{SynthEntry, SynthPlugin};
pub use voices::{VoiceAction, VoiceAllocator, VoiceMode};

/// Give the frequency in Hz of a MIDI note number (A4 = 69 = 440 Hz). Fractions are allowed.
pub fn note_frequency(note: f32) -> f32 {
    440.0 * ((note - 69.0) / 12.0).exp2()
}

/// The last note of a voice and its frequency in Hz.
///
/// The note of a voice often stays the same from one frame to the next. Then
/// the memo gives the frequency without the `exp2`. The result is the same as
/// [`note_frequency`], to the bit.
#[derive(Debug, Clone, Copy)]
pub struct NoteFrequency {
    note: f32,
    frequency: f32,
}

impl Default for NoteFrequency {
    fn default() -> Self {
        // NaN is not equal to a note, so the first call calculates.
        Self {
            note: f32::NAN,
            frequency: 0.0,
        }
    }
}

impl NoteFrequency {
    /// Give [`note_frequency`] of `note`.
    pub fn of(&mut self, note: f32) -> f32 {
        if note != self.note {
            self.note = note;
            self.frequency = note_frequency(note);
        }
        self.frequency
    }
}

/// Set the target of a smoothed value: with its ramp while voices play, else at once.
///
/// A preset load sets all values before the first note. Without the jump, the
/// first notes would play with the old value for one ramp time.
pub fn set_smoothed(value: &mut sounder_dsp::SmoothedValue, target: f32, silent: bool) {
    if silent {
        value.set_target_in(target, 0);
    } else {
        value.set_target(target);
    }
}

/// Give the linear gain for a level in dB.
pub fn db_to_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

/// Export the CLAP entry of the synth `$def` (a type that implements [`SynthDef`]).
///
/// Use it one time in a `cdylib` crate of its own (the `crates/sounder-<name>-clap` crates). A
/// library that other crates link must not use it: the `clap_entry` symbols of
/// two synths clash in one program.
#[macro_export]
macro_rules! export_synth {
    ($def:ty) => {
        $crate::plugin::clack_plugin::clack_export_entry!($crate::SynthEntry<$def>);
    };
}
