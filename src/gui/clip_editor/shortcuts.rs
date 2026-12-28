//! The keys of the piano roll.

use eframe::egui::{Key, Modifiers, Ui};
use sounder_model::Note;

use super::edits::NoteEdit;
use super::note_commands::{
    apply_edit, delete_selection, duplicate_selection, paste, replace_notes,
};
use super::note_drag::{NoteDrag, NoteDragKind, moved_notes};
use super::note_grid::Place;
use super::open_clip::OpenClip;
use super::quantize::quantize_selection;
use super::step_input::{StepKeys, step_keys};
use super::{ClipEditorUi, edits, midi_tools};
use crate::gui::actions::Action;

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

/// Tell if a key was pressed, and take it out of the input. The plain keys also match with
/// Shift or Alt.
fn take(ui: &Ui, modifiers: Modifiers, key: Key) -> bool {
    ui.input_mut(|i| i.consume_key(modifiers, key))
}

/// The keys with Ctrl that were pressed in this frame.
struct EditKeys {
    quantize: bool,
    all: bool,
    copy: bool,
    paste: bool,
    duplicate: bool,
    split: bool,
    set_loop: bool,
}

impl EditKeys {
    fn take(ui: &Ui) -> Self {
        let take = |key| take(ui, Modifiers::COMMAND, key);
        Self {
            quantize: take(Key::U),
            all: take(Key::A),
            copy: take(Key::C),
            paste: take(Key::V),
            duplicate: take(Key::D),
            split: take(Key::E),
            set_loop: take(Key::L),
        }
    }
}

/// The keys without Ctrl that were pressed in this frame.
struct PlainKeys {
    delete: bool,
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    tab: bool,
    escape: bool,
    /// The digit of a velocity.
    digit: Option<u8>,
}

impl PlainKeys {
    fn take(ui: &Ui) -> Self {
        let take = |key| take(ui, Modifiers::NONE, key);
        Self {
            delete: take(Key::Delete) | take(Key::Backspace),
            up: take(Key::ArrowUp),
            down: take(Key::ArrowDown),
            left: take(Key::ArrowLeft),
            right: take(Key::ArrowRight),
            tab: take(Key::Tab),
            escape: take(Key::Escape),
            digit: (DIGITS.into_iter())
                .find(|(key, _)| take(*key))
                .map(|(_, digit)| digit),
        }
    }
}

/// The keys of the piano roll: delete, select all, copy, paste, duplicate,
/// transpose, move, length, quantize, split, velocity digits, next note,
/// draw mode and Esc.
///
/// The editor takes its keys out of the input: the Session and the
/// Arrangement view do not use them again. Ctrl+Left and Ctrl+Right stay for the locators.
pub(super) fn shortcuts(
    ui: &Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    if !state.keyboard.focused || ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    // The longer shortcuts first: Ctrl+U also matches Ctrl+Shift+U.
    window_keys(ui, state, clip);
    let edit = EditKeys::take(ui);
    if state.steps.on && step_input_keys(ui, state, clip, actions) {
        return;
    }
    let plain = PlainKeys::take(ui);
    // Single-letter keys belong to the computer keyboard piano while it is on.
    if !state.keyboard.piano && take(ui, Modifiers::NONE, Key::B) {
        state.draw = !state.draw;
    }
    if plain.escape {
        state.selection.clear();
    }
    if plain.tab {
        select_next(state, clip, !ui.input(|i| i.modifiers.shift));
    }
    if run_edit_keys(state, clip, &edit, actions) || state.selection.is_empty() {
        return;
    }
    change_selection(ui, state, clip, (&plain, edit.duplicate), actions);
}

/// Ctrl+Shift+U opens the quantize settings, Ctrl+Shift+E turns the step input on or off
/// (Ctrl+Shift+I adds a scene).
fn window_keys(ui: &Ui, state: &mut ClipEditorUi, clip: OpenClip<'_>) {
    if take(ui, Modifiers::COMMAND | Modifiers::SHIFT, Key::U) {
        state.quantize.window = true;
    }
    if take(ui, Modifiers::COMMAND | Modifiers::SHIFT, Key::E) {
        state.steps.on = !state.steps.on;
        if state.steps.on && state.insert >= clip.midi.length() {
            state.insert = 0.0;
        }
    }
}

/// During the step input, Right is a rest, Left moves back and Backspace goes back and removes
/// the notes of the step. The chord that the step input selects does not take these keys. Give
/// `true` after such a key.
fn step_input_keys(
    ui: &Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) -> bool {
    let keys = StepKeys {
        rest: take(ui, Modifiers::NONE, Key::ArrowRight),
        left: take(ui, Modifiers::NONE, Key::ArrowLeft),
        back: take(ui, Modifiers::NONE, Key::Backspace),
    };
    let pressed = keys.rest || keys.left || keys.back;
    if pressed {
        step_keys(state, clip, keys, actions);
    }
    pressed
}

/// Select the note after the selected note, or the note before it.
fn select_next(state: &mut ClipEditorUi, clip: OpenClip<'_>, forward: bool) {
    let current = (state.selection.len() == 1).then(|| state.selection[0]);
    if let Some(index) = edits::next_note(clip.midi.notes(), current.as_ref(), forward) {
        let note = clip.midi.notes()[index];
        state.selection = vec![note];
        state.insert = note.start;
    }
}

/// Run the Ctrl keys that work without a selection too. Give `true` if the other keys of this
/// frame do nothing.
fn run_edit_keys(
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    keys: &EditKeys,
    actions: &mut Vec<Action>,
) -> bool {
    if keys.quantize {
        quantize_selection(state, clip, actions);
        return true;
    }
    if keys.all {
        state.selection = clip.midi.notes().to_vec();
    }
    if keys.copy && !state.selection.is_empty() {
        copy_selection(state);
    }
    if keys.paste {
        paste(state, clip, actions);
    }
    if keys.split {
        apply_edit(state, clip, NoteEdit::Split(state.insert), actions);
        return true;
    }
    if keys.set_loop {
        midi_tools::loop_to_selection(state, clip, actions);
        return true;
    }
    false
}

/// Copy the selected notes, with the first one at tick 0.
fn copy_selection(state: &mut ClipEditorUi) {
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

/// Run the first of the keys that change the selected notes.
fn change_selection(
    ui: &Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    (keys, duplicate): (&PlainKeys, bool),
    actions: &mut Vec<Action>,
) {
    let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
    if let Some(digit) = keys.digit {
        let velocity = edits::digit_velocity(digit);
        apply_edit(state, clip, NoteEdit::Velocity(velocity), actions);
    } else if keys.delete {
        delete_selection(state, clip, actions);
    } else if duplicate {
        duplicate_selection(state, clip, actions);
    } else if keys.up || keys.down {
        let step = if shift { 12 } else { 1 };
        let semitones = if keys.up { step } else { -step };
        apply_edit(state, clip, NoteEdit::Transpose(semitones), actions);
    } else if keys.left || keys.right {
        let step = if shift && !alt {
            f64::from(clip.signature.ticks_per_bar())
        } else {
            state.move_step(clip.signature)
        };
        let ticks = if keys.right { step } else { -step };
        let (kind, label) = if alt {
            (NoteDragKind::Length, "Change note length")
        } else {
            (NoteDragKind::Move, "Move notes")
        };
        move_selection(state, clip, (kind, ticks), label, actions);
    }
}

/// Move the selected notes by `ticks`, or change their lengths.
fn move_selection(
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    (kind, ticks): (NoteDragKind, f64),
    label: &str,
    actions: &mut Vec<Action>,
) {
    let drag = NoteDrag {
        kind,
        origin: Place::default(),
        ticks,
        pitch: 0,
        velocity: 0,
        copy: false,
    };
    let moved = moved_notes(&state.selection, drag, clip.midi.length());
    let notes = replace_notes(clip.midi.notes(), &state.selection, &moved);
    state.selection = moved;
    actions.push(clip.set_notes(notes, label));
}
