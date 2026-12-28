//! The quantization of the notes and its settings window.

use eframe::egui::{self, Button, ComboBox, Slider, Ui};
use sounder_model::Quantization;

use super::again::NoteCommand;
use super::open_clip::OpenClip;
use super::snap::grid_menu;
use super::{ClipEditorUi, again};
use crate::controller::Controller;
use crate::gui::actions::{Action, TransportAction};
use crate::gui::info::Hint;

/// The settings of the quantization.
pub(super) struct QuantizeUi {
    /// The strength from 0 to 1.
    strength: f32,
    /// The swing from 0 to 1.
    swing: f32,
    /// Tells if the quantization also moves the note ends.
    ends: bool,
    /// Tells if the settings window is open.
    pub(super) window: bool,
    /// A quantize that the command palette asks for: it runs in the next frame.
    pub(super) request: bool,
}

impl Default for QuantizeUi {
    fn default() -> Self {
        Self {
            strength: 1.0,
            swing: 0.0,
            ends: false,
            window: false,
            request: false,
        }
    }
}

/// Quantize the selected notes, or all notes without a selection, with the
/// settings of the toolbar.
pub(super) fn quantize_selection(
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    let Some(step) = state.step(clip.signature) else {
        return;
    };
    let command = NoteCommand::Quantize {
        step,
        strength: state.quantize.strength,
        swing: state.quantize.swing,
        ends: state.quantize.ends,
    };
    state.report.message = Some(
        match again::run(state, clip.id, clip.midi, command, 0, actions) {
            None => "Quantize: the clip has no notes.".to_owned(),
            Some(count) => quantize_text(count),
        },
    );
}

/// Give the toast of a quantize: "Quantize: 12 notes moved" or "Quantize: no note moved".
fn quantize_text(count: usize) -> String {
    match count {
        0 => "Quantize: no note moved".to_owned(),
        1 => "Quantize: 1 note moved".to_owned(),
        n => format!("Quantize: {n} notes moved"),
    }
}

/// The strength, swing and ends of the quantization.
pub(super) fn quantize_controls(ui: &mut Ui, quantize: &mut QuantizeUi) {
    let percent = |v: f64, _| format!("{:.0} %", v * 100.0);
    let strength = Slider::new(&mut quantize.strength, 0.0..=1.0)
        .custom_formatter(percent)
        .text("strength");
    sounder_ui::cell::slider_box(ui, strength, 5).hint("How far the notes move toward the grid");
    let swing = Slider::new(&mut quantize.swing, 0.0..=1.0)
        .custom_formatter(percent)
        .text("swing");
    sounder_ui::cell::slider_box(ui, swing, 5)
        .hint("Move each second grid step later, up to half a step");
    ui.checkbox(&mut quantize.ends, "Note ends")
        .hint("Also move the note ends to the grid");
}

/// The quantize settings window (Ctrl+Shift+U): grid, strength, swing, ends
/// and the quantization of MIDI recordings.
pub(super) fn quantize_window(
    ui: &Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    let mut open = state.quantize.window;
    if !open {
        return;
    }
    egui::Window::new("Quantize settings")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show(ui.ctx(), |ui| {
            grid_menu(ui, state, "quantize window grid");
            quantize_controls(ui, &mut state.quantize);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Also when you record");
                let mut quantization = controller.record_quantization();
                ComboBox::from_id_salt("record_quantization")
                    .selected_text(quantization.to_string())
                    .show_ui(ui, |ui| {
                        for value in Quantization::ALL {
                            if ui
                                .selectable_value(&mut quantization, value, value.to_string())
                                .clicked()
                            {
                                actions
                                    .push(TransportAction::RecordQuantization(quantization).into());
                            }
                        }
                    })
                    .response
                    .hint("Move the recorded notes to this grid when a MIDI recording ends");
            });
            ui.separator();
            if ui
                .add_enabled(
                    state.step(clip.signature).is_some() && !clip.midi.notes().is_empty(),
                    Button::new("Quantize now"),
                )
                .why("Quantize now: set a grid and add notes first")
                .clicked()
            {
                quantize_selection(state, clip, actions);
            }
        });
    state.quantize.window = open;
}

#[cfg(test)]
mod tests;
