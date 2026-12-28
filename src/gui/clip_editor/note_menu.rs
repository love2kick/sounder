//! The right-click menus of the notes and the "Transform" menu.

use eframe::egui::{self, Button, Ui};
use sounder_core::time::TimeSignature;
use sounder_model::MidiClip;

use super::again::NoteCommand;
use super::edits::NoteEdit;
use super::note_commands::{apply_edit, delete_selection, duplicate_selection, paste};
use super::quantize::quantize_selection;
use super::{ClipEditorUi, again, midi_tools};
use crate::controller::ClipRef;
use crate::gui::actions::Action;
use crate::gui::info::Hint;

/// Show a menu button and close the menu after a click.
fn item(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> bool {
    let clicked = ui.button(text).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// The items of the "Transform" menu.
pub(super) fn transform_items(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let mut edit = None;
    if item(ui, "Legato") {
        edit = Some(NoteEdit::Legato);
    }
    ui.horizontal(|ui| {
        if ui
            .button("Humanize")
            .hint("Move the notes and change their velocities by chance")
            .clicked()
        {
            humanize(ui, state, clip, midi, actions);
            ui.close();
        }
        ui.add(
            egui::DragValue::new(&mut state.humanize.0)
                .range(0.0..=240.0)
                .suffix(" ticks"),
        )
        .hint("The largest time change of a humanize (960 ticks are a quarter note)");
        ui.add(
            egui::DragValue::new(&mut state.humanize.1)
                .range(0..=64)
                .prefix("vel ±"),
        )
        .hint("The largest velocity change of a humanize");
    });
    ui.separator();
    if item(ui, "Length × 2") {
        edit = Some(NoteEdit::ScaleLength(2.0));
    }
    if item(ui, "Length ÷ 2") {
        edit = Some(NoteEdit::ScaleLength(0.5));
    }
    if item(ui, "Octave up (Shift+Up)") {
        edit = Some(NoteEdit::Transpose(12));
    }
    if item(ui, "Octave down (Shift+Down)") {
        edit = Some(NoteEdit::Transpose(-12));
    }
    if item(ui, "Split at the insert marker (Ctrl+E)") {
        edit = Some(NoteEdit::Split(state.insert));
    }
    if let Some(edit) = edit {
        apply_edit(state, clip, midi, edit, actions);
    }
    ui.separator();
    midi_tools::transform_items(ui, state, clip, midi, actions);
}

/// Humanize the selected notes, or all notes without a selection.
pub(super) fn humanize(
    ui: &Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let seed = ui.input(|i| i.time.to_bits());
    let (timing, velocity) = state.humanize;
    let command = NoteCommand::Humanize { timing, velocity };
    again::run(state, clip, midi, command, seed, actions);
}

/// The right-click menu of a note or of the selected notes.
pub(super) fn note_menu(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let mut edit = None;
    if item(ui, "Quantize (Ctrl+U)") {
        quantize_selection(state, clip, midi, signature, actions);
    }
    if item(ui, "Quantize settings… (Ctrl+Shift+U)") {
        state.quantize_window = true;
    }
    if item(ui, "Legato") {
        edit = Some(NoteEdit::Legato);
    }
    if item(ui, "Duplicate (Ctrl+D)") {
        duplicate_selection(state, clip, midi, signature, actions);
    }
    if item(ui, "Delete (Delete)") {
        delete_selection(state, clip, midi, actions);
    }
    let muted = !state.selection.is_empty() && state.selection.iter().all(|n| n.muted);
    if item(
        ui,
        if muted {
            "Unmute (Alt+click)"
        } else {
            "Mute (Alt+click)"
        },
    ) {
        midi_tools::apply_tool(
            ui,
            state,
            clip,
            midi,
            crate::controller::NoteTool::Mute(!muted),
            actions,
        );
    }
    ui.separator();
    ui.menu_button("Velocity", |ui| {
        for velocity in [127, 100, 80, 64, 40] {
            if item(ui, format!("Set {velocity}")) {
                edit = Some(NoteEdit::Velocity(velocity));
            }
        }
        ui.separator();
        for (factor, text) in [
            (0.5, "50 %"),
            (0.75, "75 %"),
            (1.25, "125 %"),
            (1.5, "150 %"),
        ] {
            if item(ui, format!("Scale {text}")) {
                edit = Some(NoteEdit::ScaleVelocity(factor));
            }
        }
        ui.weak("Keys 1 to 9 and 0 also set the velocity.");
    });
    ui.menu_button("Chance", |ui| {
        for chance in [100, 75, 50, 25, 10] {
            if item(ui, format!("{chance} %")) {
                edit = Some(NoteEdit::Chance(chance));
            }
        }
    });
    ui.menu_button("Length", |ui| {
        if item(ui, "× 2") {
            edit = Some(NoteEdit::ScaleLength(2.0));
        }
        if item(ui, "÷ 2") {
            edit = Some(NoteEdit::ScaleLength(0.5));
        }
    });
    ui.menu_button("Transpose", |ui| {
        if item(ui, "Octave up") {
            edit = Some(NoteEdit::Transpose(12));
        }
        if item(ui, "Octave down") {
            edit = Some(NoteEdit::Transpose(-12));
        }
    });
    ui.menu_button("Transform", |ui| {
        transform_items(ui, state, clip, midi, actions)
    });
    if let Some(edit) = edit {
        apply_edit(state, clip, midi, edit, actions);
    }
}

/// The right-click menu of an empty place of the piano roll.
pub(super) fn empty_menu(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    if ui
        .add_enabled(
            !state.clipboard.is_empty(),
            Button::new("Paste here (Ctrl+V)"),
        )
        .why("Paste: no notes are copied. Copy notes first (Ctrl+C)")
        .clicked()
    {
        paste(state, clip, midi, actions);
        ui.close();
    }
    if item(ui, "Select all (Ctrl+A)") {
        state.selection = midi.notes().to_vec();
    }
    if item(ui, "Quantize all notes") {
        state.selection.clear();
        quantize_selection(state, clip, midi, signature, actions);
    }
    if item(ui, "Quantize settings… (Ctrl+Shift+U)") {
        state.quantize_window = true;
    }
    if item(ui, "Generate…") {
        state.generate.open = true;
    }
}
