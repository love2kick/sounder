//! The buttons of the user table of an oscillator: import, make from a clip, factory tables, edit
//! and remove. Synth v2 and the synth plugins with a user table show them.

use eframe::egui::{RichText, Ui};
use sounder_engine::TrackId;

use super::actions::{Action, DialogAction, ShowAction, SynthAction};
use super::wave_editor;
use crate::controller::Controller;
use crate::gui::info::Hint;

/// The hints of the buttons, in the words of the synth.
pub struct TableHints {
    /// The hint of the import from a file.
    pub import: &'static str,
    /// The hint of the menu of the audio clips.
    pub clip: &'static str,
    /// The hint of the wavetable editor.
    pub edit: &'static str,
}

/// Show the buttons for the user table of oscillator `osc` of `track`. With
/// `has_table` the last one removes the table.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    (track, osc): (TrackId, usize),
    hints: &TableHints,
    has_table: bool,
    actions: &mut Vec<Action>,
) {
    if ui.small_button("Import…").hint(hints.import).clicked() {
        actions.push(DialogAction::Wavetable(track, osc).into());
    }
    ui.menu_button(RichText::new("Clip").small(), |ui| {
        clip_menu(ui, controller, (track, osc), actions);
    })
    .response
    .hint(hints.clip);
    wave_editor::factory_menu(ui, track, osc, actions);
    if ui.small_button("Edit…").hint(hints.edit).clicked() {
        actions.push(ShowAction::WaveEditor(track, osc).into());
    }
    if has_table && ui.small_button("✕").hint("Remove the user table").clicked() {
        actions.push(SynthAction::ClearWavetable(track, osc).into());
    }
}

/// Show the audio clips of the project: a click makes the table from the clip.
fn clip_menu(
    ui: &mut Ui,
    controller: &Controller,
    (track, osc): (TrackId, usize),
    actions: &mut Vec<Action>,
) {
    let clips = controller.audio_clips();
    if clips.is_empty() {
        ui.label("The project has no audio clips");
    }
    for (clip, clip_track, name) in clips {
        if ui.button(format!("{name} (track {clip_track})")).clicked() {
            actions.push(SynthAction::WavetableFromClip(track, osc, clip).into());
            ui.close();
        }
    }
}
