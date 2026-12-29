//! The interface between the shared plugin code and the sound of one synth.

use std::any::Any;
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
    /// The number of extra state values (see [`SynthEngine::extra_state`]). 0 for none.
    const EXTRA_STATE: usize = 0;
    /// Tells if the synth has the Mod kit: its state then keeps the routes
    /// (see [`crate::kit`]) and the engine gets them in [`SynthEngine::swap_kit`].
    const KIT: bool = false;
    /// Tells if the synth has user wavetables: its state then keeps the
    /// tables (see [`crate::waves`]) and the engine gets their banks in
    /// [`SynthEngine::swap_waves`].
    const WAVES: bool = false;
    /// The data line of the state of the synth (Workstation: the sample
    /// zones), or `None`. The engine gets the prepared data in
    /// [`SynthEngine::swap_data`].
    const DATA: Option<StateData> = None;
    /// The number of live values for the pictures in the window (see
    /// [`SynthEngine::live_values`]). 0 for none.
    const LIVE_VALUES: usize = 0;
    /// The sections of [`SynthDef::PARAMS`] for the host panel: the index of
    /// the first parameter of each section and its name, in the order of the
    /// list. A section goes to the start of the next one. Empty for no sections.
    const GROUPS: &'static [(usize, &'static str)] = &[];

    /// The sound engine.
    type Engine: SynthEngine;

    /// Tell the synth the path of its plugin file, when the host loads the file.
    ///
    /// A synth with data files next to the plugin file (for example samples)
    /// finds them from this path. The default does nothing.
    fn set_bundle_path(_path: &std::path::Path) {}

    /// Make the engine for a sample rate in Hz with the default parameter values.
    ///
    /// The plugin calls it when the host activates the plugin, not in the
    /// audio thread: it can allocate.
    fn engine(sample_rate: f32) -> Self::Engine;
}

/// The data of a state line of one synth (see [`SynthDef::DATA`]).
#[derive(Debug, Clone, Copy)]
pub struct StateData {
    /// The first word of the line.
    pub word: &'static str,
    /// Make the data for the audio thread from the line (with its first
    /// word), or from an empty text for a state without the line. It runs
    /// in the main thread at a state load: it can read files. A load with
    /// the same line as the load before does not call it again.
    pub prepare: fn(&str) -> Box<dyn Any + Send>,
}

/// The sound of a synth. All methods run in the audio thread: no allocation, no locks, no I/O.
pub trait SynthEngine: Send + 'static {
    /// Change parameter `index` of [`SynthDef::PARAMS`] to `value` (in the units of the spec).
    fn set_param(&mut self, index: usize, value: f32);

    /// Start a note. `velocity` goes from 0 to 1.
    fn note_on(&mut self, key: u8, velocity: f32);

    /// End a note. The shared code holds note ends while the sustain pedal is down.
    fn note_off(&mut self, key: u8);

    /// Keep the release velocity (0 to 1) of `key` for its next note end.
    /// The plugin calls it at each note end, also while the sustain pedal
    /// holds the end. The default ignores it.
    fn set_release_velocity(&mut self, _key: u8, _velocity: f32) {}

    /// Start a note on MIDI channel `channel` (0 to 15). The default ignores the channel.
    fn note_on_channel(&mut self, _channel: u8, key: u8, velocity: f32) {
        self.note_on(key, velocity);
    }

    /// End a note on MIDI channel `channel` (0 to 15). The default ignores the channel.
    fn note_off_channel(&mut self, _channel: u8, key: u8) {
        self.note_off(key);
    }

    /// Use the new controller values (pitch bend, mod wheel, pressure).
    fn set_expression(&mut self, expression: &Expression);

    /// Write the next frames into `left` and `right` (both have the same length).
    ///
    /// `transport` is the transport at the first frame.
    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo);

    /// Stop all sound at once and clear the state.
    fn reset(&mut self);

    /// The extra state that the plugin saves with the parameters, for example recorded motion.
    ///
    /// The slice has [`SynthDef::EXTRA_STATE`] values. The default is empty.
    fn extra_state(&self) -> &[f32] {
        &[]
    }

    /// Replace the extra state after a state load. `values` has [`SynthDef::EXTRA_STATE`] values.
    fn load_extra_state(&mut self, _values: &[f32]) {}

    /// Exchange the Mod kit of the engine with `kit` (after a state load).
    /// Only a synth with [`SynthDef::KIT`] gets it. The default does nothing.
    fn swap_kit(&mut self, _kit: &mut sounder_modkit::Kit) {}

    /// Exchange the wavetable banks of the engine with `banks` (after a
    /// state load). Only a synth with [`SynthDef::WAVES`] gets them. The
    /// default does nothing.
    fn swap_waves(&mut self, _banks: &mut crate::waves::WaveBanks) {}

    /// Exchange the data of the state line of [`SynthDef::DATA`] with `data`
    /// (after a state load). The engine keeps the old data in `data`: the
    /// main thread frees it. The default does nothing.
    fn swap_data(&mut self, _data: &mut Box<dyn Any + Send>) {}

    /// Give the step that a sequencer of the synth plays now, for a picture in
    /// the window (see [`crate::live_step`]). The default is `None`.
    fn live_step(&self) -> Option<usize> {
        None
    }

    /// Tell the engine if a window looks at the live values. The first call comes with the first
    /// look. The default does nothing.
    fn watch(&mut self, _on: bool) {}

    /// Write the live values for the pictures in the window (see [`crate::live_view`]) into `out`,
    /// which has [`SynthDef::LIVE_VALUES`] places. The plugin calls it only while a window looks,
    /// about 100 times in one second. The sound must not change. The default writes nothing.
    fn live_values(&mut self, _out: &mut [f32]) {}

    /// Tell if the extra state changed since the last call: then the plugin copies it for a save.
    fn take_extra_state_change(&mut self) -> bool {
        false
    }
}

/// Give the section of parameter `index` in `groups` (see [`SynthDef::GROUPS`]).
/// Empty if `index` comes before the first section.
pub fn group_of(groups: &[(usize, &'static str)], index: usize) -> &'static str {
    groups
        .iter()
        .take_while(|(first, _)| *first <= index)
        .last()
        .map_or("", |(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_goes_to_the_next_section() {
        let groups = [(0, "Osc"), (3, "Filter"), (5, "Amp")];
        assert_eq!(group_of(&groups, 0), "Osc");
        assert_eq!(group_of(&groups, 2), "Osc");
        assert_eq!(group_of(&groups, 3), "Filter");
        assert_eq!(group_of(&groups, 99), "Amp");
        assert_eq!(group_of(&[(2, "Late")], 1), "");
        assert_eq!(group_of(&[], 4), "");
    }
}
