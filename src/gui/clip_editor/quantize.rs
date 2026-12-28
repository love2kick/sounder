//! The quantization of the notes and its settings window.

use eframe::egui::{self, Button, ComboBox, Slider, Ui};
use sounder_core::time::TimeSignature;
use sounder_model::{MidiClip, Quantization};

use super::again::NoteCommand;
use super::snap::grid_menu;
use super::{ClipEditorUi, again};
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, TransportAction};
use crate::gui::info::Hint;

/// Quantize the selected notes, or all notes without a selection, with the
/// settings of the toolbar.
pub(super) fn quantize_selection(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let Some(step) = state.step(signature) else {
        return;
    };
    let command = NoteCommand::Quantize {
        step,
        strength: state.strength,
        swing: state.swing,
        ends: state.ends,
    };
    state.message = Some(match again::run(state, clip, midi, command, 0, actions) {
        None => "Quantize: the clip has no notes.".to_owned(),
        Some(count) => quantize_text(count),
    });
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
pub(super) fn quantize_controls(ui: &mut Ui, state: &mut ClipEditorUi) {
    let percent = |v: f64, _| format!("{:.0} %", v * 100.0);
    let strength = Slider::new(&mut state.strength, 0.0..=1.0)
        .custom_formatter(percent)
        .text("strength");
    sounder_ui::cell::slider_box(ui, strength, 5).hint("How far the notes move toward the grid");
    let swing = Slider::new(&mut state.swing, 0.0..=1.0)
        .custom_formatter(percent)
        .text("swing");
    sounder_ui::cell::slider_box(ui, swing, 5)
        .hint("Move each second grid step later, up to half a step");
    ui.checkbox(&mut state.ends, "Note ends")
        .hint("Also move the note ends to the grid");
}

/// The quantize settings window (Ctrl+Shift+U): grid, strength, swing, ends
/// and the quantization of MIDI recordings.
pub(super) fn quantize_window(
    ui: &Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let mut open = state.quantize_window;
    if !open {
        return;
    }
    egui::Window::new("Quantize settings")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show(ui.ctx(), |ui| {
            grid_menu(ui, state, "quantize window grid");
            quantize_controls(ui, state);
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
                    state.step(signature).is_some() && !midi.notes().is_empty(),
                    Button::new("Quantize now"),
                )
                .why("Quantize now: set a grid and add notes first")
                .clicked()
            {
                quantize_selection(state, clip, midi, signature, actions);
            }
        });
    state.quantize_window = open;
}

#[cfg(test)]
mod tests;
