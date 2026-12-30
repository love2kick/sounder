//! The right-click menus of the notes and the "Transform" menu.

use eframe::egui::{self, Ui};

use super::again::NoteCommand;
use super::edits::NoteEdit;
use super::note_commands::{apply_edit, delete_selection, duplicate_selection, paste};
use super::open_clip::OpenClip;
use super::quantize::quantize_selection;
use super::{ClipEditorUi, again, midi_tools};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, menu_button};

/// Show a menu button with its keys, and close the menu after a click.
fn item<'a>(
    ui: &mut Ui,
    text: impl egui::IntoAtoms<'a>,
    command: impl Into<Option<KeyCommand>>,
) -> bool {
    let clicked = ui.add(menu_button(text, command)).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// The items of the "Transform" menu.
pub(super) fn transform_items(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    let mut edit = None;
    if item(ui, "Legato", None) {
        edit = Some(NoteEdit::Legato);
    }
    ui.horizontal(|ui| {
        if ui
            .button("Humanize")
            .hint("Move the notes and change their velocities by chance")
            .clicked()
        {
            humanize(ui, state, clip, actions);
            ui.close();
        }
        ui.add(
            egui::DragValue::new(&mut state.tools.menu_humanize.0)
                .range(0.0..=240.0)
                .suffix(" ticks"),
        )
        .hint("The largest time change of a humanize (960 ticks are a quarter note)");
        ui.add(
            egui::DragValue::new(&mut state.tools.menu_humanize.1)
                .range(0..=64)
                .prefix("vel ±"),
        )
        .hint("The largest velocity change of a humanize");
    });
    ui.separator();
    if item(ui, "Length × 2", None) {
        edit = Some(NoteEdit::ScaleLength(2.0));
    }
    if item(ui, "Length ÷ 2", None) {
        edit = Some(NoteEdit::ScaleLength(0.5));
    }
    if item(ui, "Octave up", KeyCommand::OctaveUp) {
        edit = Some(NoteEdit::Transpose(12));
    }
    if item(ui, "Octave down", KeyCommand::OctaveDown) {
        edit = Some(NoteEdit::Transpose(-12));
    }
    if item(ui, "Split at the insert marker", KeyCommand::SplitNotes) {
        edit = Some(NoteEdit::Split(state.insert));
    }
    if let Some(edit) = edit {
        apply_edit(state, clip, edit, actions);
    }
    ui.separator();
    midi_tools::transform_items(ui, state, clip, actions);
}

/// Humanize the selected notes, or all notes without a selection.
pub(super) fn humanize(
    ui: &Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    let seed = ui.input(|i| i.time.to_bits());
    let (timing, velocity) = state.tools.menu_humanize;
    let command = NoteCommand::Humanize { timing, velocity };
    again::run(state, clip.id, clip.midi, command, seed, actions);
}

/// The right-click menu of a note or of the selected notes.
pub(super) fn note_menu(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    let mut edit = None;
    if item(ui, "Quantize", KeyCommand::Quantize) {
        quantize_selection(state, clip, actions);
    }
    if item(ui, "Quantize settings…", KeyCommand::QuantizeSettings) {
        state.quantize.window = true;
    }
    if item(ui, "Legato", None) {
        edit = Some(NoteEdit::Legato);
    }
    if item(ui, "Duplicate", KeyCommand::Duplicate) {
        duplicate_selection(state, clip, actions);
    }
    if item(ui, "Delete", KeyCommand::Delete) {
        delete_selection(state, clip, actions);
    }
    let muted = !state.selection.is_empty() && state.selection.iter().all(|n| n.muted);
    if item(
        ui,
        if muted { "Unmute" } else { "Mute" },
        KeyCommand::MuteNotes,
    ) {
        midi_tools::apply_tool(
            ui,
            state,
            clip,
            crate::controller::NoteTool::Mute(!muted),
            actions,
        );
    }
    ui.separator();
    if let Some(value) = value_menus(ui) {
        edit = Some(value);
    }
    ui.menu_button("Transform", |ui| transform_items(ui, state, clip, actions));
    if let Some(edit) = edit {
        apply_edit(state, clip, edit, actions);
    }
}

/// The submenus with the velocities, the chances, the lengths and the octaves. Give the edit
/// of a click.
fn value_menus(ui: &mut Ui) -> Option<NoteEdit> {
    let mut edit = None;
    ui.menu_button("Velocity", |ui| {
        for velocity in [127, 100, 80, 64, 40] {
            if item(ui, format!("Set {velocity}"), None) {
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
            if item(ui, format!("Scale {text}"), None) {
                edit = Some(NoteEdit::ScaleVelocity(factor));
            }
        }
        ui.weak("Keys 1 to 9 and 0 also set the velocity.");
    });
    ui.menu_button("Chance", |ui| {
        for chance in [100, 75, 50, 25, 10] {
            if item(ui, format!("{chance} %"), None) {
                edit = Some(NoteEdit::Chance(chance));
            }
        }
    });
    ui.menu_button("Length", |ui| {
        if item(ui, "× 2", None) {
            edit = Some(NoteEdit::ScaleLength(2.0));
        }
        if item(ui, "÷ 2", None) {
            edit = Some(NoteEdit::ScaleLength(0.5));
        }
    });
    ui.menu_button("Transpose", |ui| {
        if item(ui, "Octave up", KeyCommand::OctaveUp) {
            edit = Some(NoteEdit::Transpose(12));
        }
        if item(ui, "Octave down", KeyCommand::OctaveDown) {
            edit = Some(NoteEdit::Transpose(-12));
        }
    });
    edit
}

/// The right-click menu of an empty place of the piano roll.
pub(super) fn empty_menu(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    if ui
        .add_enabled(
            !state.clipboard.is_empty(),
            menu_button("Paste here", KeyCommand::Paste),
        )
        .why("Paste: no notes are copied. Copy notes first (Ctrl+C)")
        .clicked()
    {
        paste(state, clip, actions);
        ui.close();
    }
    if item(ui, "Select all", KeyCommand::SelectAll) {
        state.selection = clip.midi.notes().to_vec();
    }
    if item(ui, "Quantize all notes", None) {
        state.selection.clear();
        quantize_selection(state, clip, actions);
    }
    if item(ui, "Quantize settings…", KeyCommand::QuantizeSettings) {
        state.quantize.window = true;
    }
    if item(ui, "Generate…", None) {
        state.generate.open = true;
    }
}
