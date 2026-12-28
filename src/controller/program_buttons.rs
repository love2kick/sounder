//! The buttons of the program with a MIDI connection or a key: play, stop, record and others.
//!
//! A press waits in a list. The window takes it and does what a click on its button does, because
//! some buttons act by the shown view. Without a window the controller runs the press itself.
//!
//! The mappings of these buttons hold for all projects: the settings keep them, the project file
//! does not.

use std::time::Instant;

use sounder_model::{KeyMapping, LearnTarget, MidiMapping, ProgramButton};

use super::Controller;

impl Controller {
    /// The MIDI connections of the program buttons, for the settings.
    pub fn program_midi(&self) -> impl Iterator<Item = MidiMapping> + '_ {
        self.learn
            .map
            .iter()
            .filter(|(_, target)| target.is_program())
            .map(|&(source, target)| MidiMapping { source, target })
    }

    /// The keys of the program buttons, for the settings.
    pub fn program_keys(&self) -> impl Iterator<Item = KeyMapping> + '_ {
        self.learn
            .keys
            .iter()
            .filter(|(_, target)| target.is_program())
            .map(|(key, target)| KeyMapping {
                key: key.clone(),
                target: *target,
            })
    }

    /// Use the mappings of the program buttons from the settings.
    pub fn set_program_mappings(&mut self, midi: &[MidiMapping], keys: &[KeyMapping]) {
        self.learn.map.retain(|(_, target)| !target.is_program());
        self.learn.keys.retain(|(_, target)| !target.is_program());
        let midi = midi.iter().filter(|m| m.target.is_program());
        let keys = keys.iter().filter(|m| m.target.is_program());
        self.learn.map.extend(midi.map(|m| (m.source, m.target)));
        self.learn
            .keys
            .extend(keys.map(|m| (m.key.clone(), m.target)));
        self.tell_midi_input();
    }

    /// Give the target of this project that uses the MIDI source of the program button `button`,
    /// or its key. The button waits then.
    pub fn program_button_waits(&self, button: ProgramButton) -> Option<LearnTarget> {
        let program = LearnTarget::Program(button);
        let source = self.midi_source(program);
        let key = self.mapped_key(program);
        let midi = self.learn.map.iter().map(|(s, t)| (Some(*s) == source, *t));
        let keys = self.learn.keys.iter();
        let keys = keys.map(|(k, t)| (Some(k.as_str()) == key, *t));
        midi.chain(keys)
            .find(|(same, target)| *same && !target.is_program())
            .map(|(_, target)| target)
    }

    /// Remove the mappings of a key. An agent removes only the ones of the project: the others
    /// are settings of the person. Give the number of the removed mappings.
    pub fn unmap_key(&mut self, key: &str) -> usize {
        let agent = self.agents.is_editing();
        let count = self.learn.keys.len();
        self.learn
            .keys
            .retain(|(k, target)| k != key || (agent && target.is_program()));
        count - self.learn.keys.len()
    }

    /// Keep a press of a program button until the window or [`Self::run_program_presses`] runs it.
    pub(super) fn press_program(&mut self, button: ProgramButton) {
        self.learn.presses.push(button);
    }

    /// Give the presses of program buttons since the last call, the oldest first.
    pub fn take_program_presses(&mut self) -> Vec<ProgramButton> {
        std::mem::take(&mut self.learn.presses)
    }

    /// Run the presses of the program buttons if Sounder has no window.
    pub(super) fn run_presses_without_window(&mut self) {
        if !self.has_surface_waker() {
            self.run_program_presses();
        }
    }

    /// Run the presses of the program buttons without the window: play goes on with what played
    /// last, and a recording goes into the arrangement.
    pub fn run_program_presses(&mut self) {
        for button in self.take_program_presses() {
            if let Err(text) = self.run_program_button(button) {
                tracing::debug!(text, "A program button did nothing");
            }
        }
    }

    fn run_program_button(&mut self, button: ProgramButton) -> Result<(), String> {
        let runs = self.wants_play() || self.count_in_beats() > 0;
        match button {
            ProgramButton::Play if runs => {}
            ProgramButton::PlayStop if runs => self.stop(),
            ProgramButton::Play | ProgramButton::PlayStop => self.play_last_source(),
            ProgramButton::Stop => self.stop(),
            ProgramButton::Record => {
                self.set_arrangement_record(!self.is_arrangement_recording())?;
            }
            ProgramButton::ToStart => self.locate_bar(1),
            ProgramButton::Loop => self.set_loop_enabled(!self.settings.loop_enabled),
            ProgramButton::Metronome => self.set_metronome(!self.settings.metronome),
            ProgramButton::TapTempo => {
                self.tap_tempo(Instant::now());
            }
            ProgramButton::Undo => {
                self.undo()?;
            }
            ProgramButton::PreviousTrack | ProgramButton::NextTrack => {
                return Err("Only the window has a selected track.".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
