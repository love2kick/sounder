//! The keys of the piano roll.

use eframe::egui::{Key, Modifiers, Ui};
use sounder_core::time::TimeSignature;
use sounder_model::{MidiClip, Note};

use super::edits::NoteEdit;
use super::note_commands::{
    apply_edit, delete_selection, duplicate_selection, paste, replace_notes,
};
use super::note_drag::{NoteDrag, NoteDragKind, moved_notes};
use super::note_grid::Place;
use super::quantize::quantize_selection;
use super::step_input::{StepKeys, step_keys};
use super::{ClipEditorUi, edits, midi_tools};
use crate::controller::ClipRef;
use crate::gui::actions::{Action, MidiClipAction};

/// The keys that the editor takes before the global shortcuts while it has
/// the keys (see [`ClipEditorUi::takes_keys`]): Tab and Shift+Tab select notes.
pub const OWN_KEYS: [(Modifiers, Key); 3] = [
    (Modifiers::NONE, Key::Tab),
    (Modifiers::SHIFT, Key::Tab),
    (Modifiers::COMMAND, Key::L),
];

/// The digit keys and their velocity digits.
const DIGITS: [(Key, u8); 10] = [
    (Key::Num0, 0),
    (Key::Num1, 1),
    (Key::Num2, 2),
    (Key::Num3, 3),
    (Key::Num4, 4),
    (Key::Num5, 5),
    (Key::Num6, 6),
    (Key::Num7, 7),
    (Key::Num8, 8),
    (Key::Num9, 9),
];

/// The keys of the piano roll: delete, select all, copy, paste, duplicate,
/// transpose, move, length, quantize, split, velocity digits, next note,
/// draw mode and Esc.
pub(super) fn shortcuts(
    ui: &Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    if !state.focused || ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    // The editor takes its keys out of the input: the Session and the
    // Arrangement view do not use them again. The plain keys also match with
    // Shift or Alt. Ctrl+Left and Ctrl+Right stay for the locators.
    let take = |modifiers: Modifiers, key: Key| ui.input_mut(|i| i.consume_key(modifiers, key));
    let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
    // The longer shortcuts first: Ctrl+U also matches Ctrl+Shift+U.
    if take(Modifiers::COMMAND | Modifiers::SHIFT, Key::U) {
        state.quantize_window = true;
    }
    // Ctrl+Shift+I adds a scene, thus the step input uses Ctrl+Shift+E.
    if take(Modifiers::COMMAND | Modifiers::SHIFT, Key::E) {
        state.step_input = !state.step_input;
        if state.step_input && state.insert >= midi.length() {
            state.insert = 0.0;
        }
    }
    let quantize = take(Modifiers::COMMAND, Key::U);
    let all = take(Modifiers::COMMAND, Key::A);
    let copy = take(Modifiers::COMMAND, Key::C);
    let paste_key = take(Modifiers::COMMAND, Key::V);
    let duplicate = take(Modifiers::COMMAND, Key::D);
    let split = take(Modifiers::COMMAND, Key::E);
    let loop_key = take(Modifiers::COMMAND, Key::L);
    // During the step input, Right is a rest, Left moves back and Backspace
    // goes back and removes the notes of the step. The chord that the step
    // input selects does not take these keys.
    if state.step_input {
        let keys = StepKeys {
            rest: take(Modifiers::NONE, Key::ArrowRight),
            left: take(Modifiers::NONE, Key::ArrowLeft),
            back: take(Modifiers::NONE, Key::Backspace),
        };
        if keys.rest || keys.left || keys.back {
            let step = state.new_length(signature);
            step_keys(state, clip, midi, step, keys, actions);
            return;
        }
    }
    let delete = take(Modifiers::NONE, Key::Delete) | take(Modifiers::NONE, Key::Backspace);
    let up = take(Modifiers::NONE, Key::ArrowUp);
    let down = take(Modifiers::NONE, Key::ArrowDown);
    let left = take(Modifiers::NONE, Key::ArrowLeft);
    let right = take(Modifiers::NONE, Key::ArrowRight);
    let tab = take(Modifiers::NONE, Key::Tab);
    let escape = take(Modifiers::NONE, Key::Escape);
    let digit = DIGITS
        .into_iter()
        .find(|(key, _)| take(Modifiers::NONE, *key))
        .map(|(_, digit)| digit);
    // Single-letter keys belong to the computer keyboard piano while it is on.
    if !state.piano && take(Modifiers::NONE, Key::B) {
        state.draw = !state.draw;
    }
    if escape {
        state.selection.clear();
    }
    if tab {
        let current = (state.selection.len() == 1).then(|| state.selection[0]);
        if let Some(index) = edits::next_note(midi.notes(), current.as_ref(), !shift) {
            let note = midi.notes()[index];
            state.selection = vec![note];
            state.insert = note.start;
        }
    }
    if quantize {
        quantize_selection(state, clip, midi, signature, actions);
        return;
    }
    if all {
        state.selection = midi.notes().to_vec();
    }
    if copy && !state.selection.is_empty() {
        let first = state
            .selection
            .iter()
            .map(|n| n.start)
            .fold(f64::MAX, f64::min);
        state.clipboard = state
            .selection
            .iter()
            .map(|n| Note {
                start: n.start - first,
                ..*n
            })
            .collect();
    }
    if paste_key {
        paste(state, clip, midi, actions);
    }
    if split {
        apply_edit(state, clip, midi, NoteEdit::Split(state.insert), actions);
        return;
    }
    if loop_key {
        midi_tools::loop_to_selection(state, clip, signature, actions);
        return;
    }
    if state.selection.is_empty() {
        return;
    }
    if let Some(digit) = digit {
        let velocity = edits::digit_velocity(digit);
        apply_edit(state, clip, midi, NoteEdit::Velocity(velocity), actions);
        return;
    }
    if delete {
        delete_selection(state, clip, midi, actions);
        return;
    }
    if duplicate {
        duplicate_selection(state, clip, midi, signature, actions);
        return;
    }
    if up || down {
        let step = if shift { 12 } else { 1 };
        let semitones = if up { step } else { -step };
        apply_edit(state, clip, midi, NoteEdit::Transpose(semitones), actions);
        return;
    }
    if left || right {
        let step = if shift && !alt {
            f64::from(signature.ticks_per_bar())
        } else {
            state.move_step(signature)
        };
        let ticks = if right { step } else { -step };
        let (kind, label) = if alt {
            (NoteDragKind::Length, "Change note length")
        } else {
            (NoteDragKind::Move, "Move notes")
        };
        let drag = NoteDrag {
            kind,
            origin: Place::default(),
            ticks,
            pitch: 0,
            velocity: 0,
            copy: false,
        };
        let moved = moved_notes(&state.selection, drag, midi.length());
        let notes = replace_notes(midi.notes(), &state.selection, &moved);
        state.selection = moved;
        actions.push(MidiClipAction::SetNotes(clip, notes, label.into()).into());
    }
}
