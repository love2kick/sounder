//! The interface between the shared plugin code and the sound of one synth.

use std::ffi::CStr;

use sounder_dsp::TransportInfo;

use crate::expression::Expression;
use crate::params::ParamSpec;

/// The description of a synth plugin.
pub trait SynthDef: 'static {
    /// The CLAP plugin ID, for example `org.sounder.sketch`.
    const ID: &'static str;
    /// The name for people.
    const NAME: &'static str;
    /// The plugin version.
    const VERSION: &'static str;
    /// A short description.
    const DESCRIPTION: &'static str;
    /// The CLAP feature words. A synth has `instrument` and `synthesizer`.
    const FEATURES: &'static [&'static CStr] = &[c"instrument", c"synthesizer", c"stereo"];
    /// The parameters. The index in this list is the index for [`SynthEngine::set_param`].
    const PARAMS: &'static [ParamSpec];

    /// The sound engine.
    type Engine: SynthEngine;

    /// Make the engine for a sample rate in Hz with the default parameter values.
    ///
    /// The plugin calls it when the host activates the plugin, not in the
    /// audio thread: it can allocate.
    fn engine(sample_rate: f32) -> Self::Engine;
}

/// The sound of a synth. All methods run in the audio thread: no allocation, no locks, no I/O.
pub trait SynthEngine: Send + 'static {
    /// Change parameter `index` of [`SynthDef::PARAMS`] to `value` (in the units of the spec).
    fn set_param(&mut self, index: usize, value: f32);

    /// Start a note. `velocity` goes from 0 to 1.
    fn note_on(&mut self, key: u8, velocity: f32);

    /// End a note. The shared code holds note ends while the sustain pedal is down.
    fn note_off(&mut self, key: u8);

    /// Use the new controller values (pitch bend, mod wheel, pressure).
    fn set_expression(&mut self, expression: &Expression);

    /// Write the next frames into `left` and `right` (both have the same length).
    ///
    /// `transport` is the transport at the first frame.
    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo);

    /// Stop all sound at once and clear the state.
    fn reset(&mut self);
}
