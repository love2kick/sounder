//! The keys of the Arrangement view.

use eframe::egui::{Key, Modifiers, Ui};
use sounder_core::time::TimeSignature;

use super::ArrangementUi;
use super::toolbar::warp_toggle;
use crate::controller::Controller;
use crate::gui::actions::{
    Action, ClipAction, EditAction, MidiClipAction, RangeEdit, SectionEdit, SongAction,
};

/// The keys that act on the clips and the time selection.
#[derive(Clone, Copy)]
struct EditKeys {
    delete: bool,
    duplicate: bool,
    copy: bool,
    cut: bool,
    paste: bool,
    split: bool,
    consolidate: bool,
}

impl EditKeys {
    /// Read the keys of this frame. With `piano` S plays a note.
    fn read(ui: &Ui, piano: bool) -> Self {
        ui.input(|input| {
            let command = |key: Key| input.modifiers.command && input.key_pressed(key);
            let plain = |key: Key| !input.modifiers.any() && input.key_pressed(key);
            Self {
                delete: !input.modifiers.command
                    && (input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace)),
                duplicate: command(Key::D),
                copy: command(Key::C),
                cut: command(Key::X),
                paste: command(Key::V),
                split: command(Key::E) || (!piano && plain(Key::S)),
                consolidate: command(Key::J),
            }
        })
    }

    /// The edit of the time selection for these keys, or `None`.
    fn range_edit(self) -> Option<RangeEdit> {
        if self.delete {
            Some(RangeEdit::Delete)
        } else if self.duplicate {
            Some(RangeEdit::Duplicate)
        } else if self.copy {
            Some(RangeEdit::Copy)
        } else if self.cut {
            Some(RangeEdit::Cut)
        } else {
            None
        }
    }
}

/// The keys of the Arrangement view.
///
/// Delete removes the selected clip. Ctrl+D duplicates it, Ctrl+C copies it,
/// Ctrl+V pastes on the selected track at the play position. S (when the
/// computer keyboard does not play notes) and Ctrl+E split at the play position.
/// W (also without the piano) turns warp of the selected audio clips on or off.
/// Ctrl+J consolidates the clips in the range of the selected clip.
pub(super) fn keyboard(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    keyboard_piano: bool,
    actions: &mut Vec<Action>,
) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let keys = EditKeys::read(ui, keyboard_piano);
    if keys.delete && state.lanes.has_selection() {
        actions.extend(state.lanes.take_delete());
        return;
    }
    view_keys(ui, controller, state, keyboard_piano, actions);
    if keys.delete
        && let Some(index) = state.selection.section_index(&controller.sections())
    {
        actions.push(SongAction::Section(SectionEdit::Delete(index)).into());
        return;
    }
    delete_time_key(ui, state, actions);
    let signature = controller.settings().time_signature;
    nudge_keys(ui, state, signature, actions);
    insert_keys(ui, controller, state, actions);
    if let Some(range) = &state.selection.range {
        actions.extend(keys.range_edit().map(|edit| {
            ClipAction::Range(edit, range.tracks.clone(), range.start, range.end).into()
        }));
    } else {
        clip_keys(state, keys, actions);
    }
    main_clip_keys(controller, state, keys, actions);
    if keys.paste
        && let Some(track) = state.selection.track
    {
        let at = (state.selection).paste_position(controller.settings().position);
        actions.push(ClipAction::Paste(track, at).into());
    }
}

/// W, Z and Escape: warp, zoom and no selection. The computer keyboard piano plays W as a
/// note and has Z for the octave.
fn view_keys(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    keyboard_piano: bool,
    actions: &mut Vec<Action>,
) {
    let plain =
        |key: Key| !keyboard_piano && ui.input(|i| !i.modifiers.any() && i.key_pressed(key));
    // W turns warp of the selected audio clips on or off, as the main clip shows it.
    if plain(Key::W) {
        actions.extend(warp_toggle(controller, &state.selection.clips()));
    }
    // Z zooms to the time selection or the selected clips.
    if plain(Key::Z) {
        state.zoom_to_selection(controller);
    }
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        state.selection.clear();
        state.lanes.clear();
    }
}

/// Ctrl+Delete deletes the time selection on all tracks and closes the gap.
fn delete_time_key(ui: &Ui, state: &ArrangementUi, actions: &mut Vec<Action>) {
    let pressed = ui.input(|input| {
        input.modifiers.command && !input.modifiers.shift && input.key_pressed(Key::Delete)
    });
    if pressed && let Some(range) = &state.selection.range {
        let tracks = range.tracks.clone();
        let edit = ClipAction::Range(RangeEdit::DeleteTime, tracks, range.start, range.end);
        actions.push(edit.into());
    }
}

/// Insert adds a MIDI clip on the selected track, Shift+Insert adds silence.
fn insert_keys(ui: &Ui, controller: &Controller, state: &ArrangementUi, actions: &mut Vec<Action>) {
    let (insert_clip, insert_time) = ui.input(|input| {
        let insert = input.key_pressed(Key::Insert);
        (
            insert && !input.modifiers.any(),
            insert && input.modifiers.matches_exact(Modifiers::SHIFT),
        )
    });
    let settings = controller.settings();
    let signature = settings.time_signature;
    let selection = &state.selection;
    let at = selection.paste_position(settings.position);
    if insert_time {
        // Silence of the time selection, else one bar at the insert marker.
        let (tracks, start, end) = match &selection.range {
            Some(range) => (range.tracks.clone(), range.start, range.end),
            None => {
                let bar = f64::from(signature.ticks_per_bar());
                (selection.track.into_iter().collect(), at, at + bar)
            }
        };
        actions.push(ClipAction::Range(RangeEdit::InsertTime, tracks, start, end).into());
    }
    if insert_clip
        && let Some(track) = selection.track
        && (controller.project().track(track)).is_some_and(|t| t.is_midi())
    {
        // A clip in the time selection, else a new clip at the insert marker.
        let range = selection.range.as_ref();
        let range = range.filter(|range| range.tracks.contains(&track));
        let (at, length) = range.map_or_else(
            || (at, state.grid.new_clip_length(signature)),
            |range| (range.start, range.end - range.start),
        );
        actions.push(MidiClipAction::InsertOnTimeline(track, at, length).into());
    }
}

/// Delete, Ctrl+D, Ctrl+C and Ctrl+X on the selected clips.
fn clip_keys(state: &ArrangementUi, keys: EditKeys, actions: &mut Vec<Action>) {
    let Some(clip) = state.selection.clip else {
        // The clips of Ctrl+click can stay without a main clip.
        if !state.selection.extra.is_empty() {
            more_clips_keys(state.selection.clips(), keys, actions);
        }
        return;
    };
    let clips = state.selection.clips();
    if keys.delete && state.ripple {
        actions.push(ClipAction::RippleDelete(clips.clone()).into());
    } else if clips.len() > 1 {
        more_clips_keys(clips.clone(), keys, actions);
    } else {
        if keys.delete {
            actions.push(ClipAction::Delete(clip).into());
        }
        if keys.duplicate {
            actions.push(ClipAction::Duplicate(clip).into());
        }
    }
    if keys.copy {
        actions.push(ClipAction::Copy(clips.clone()).into());
    }
    if keys.cut {
        actions.push(ClipAction::Cut(clips).into());
    }
}

/// Delete and Ctrl+D on two or more clips.
fn more_clips_keys(clips: Vec<sounder_model::ClipId>, keys: EditKeys, actions: &mut Vec<Action>) {
    if keys.delete {
        actions.push(ClipAction::DeleteAll(clips.clone()).into());
    }
    if keys.duplicate {
        actions.push(ClipAction::DuplicateAll(clips).into());
    }
}

/// The split and Ctrl+J on the main clip.
fn main_clip_keys(
    controller: &Controller,
    state: &ArrangementUi,
    keys: EditKeys,
    actions: &mut Vec<Action>,
) {
    let Some(clip) = state.selection.clip else {
        return;
    };
    let settings = controller.settings();
    if keys.split {
        actions.push(ClipAction::Split(clip, settings.position).into());
    }
    if keys.consolidate
        && let Some((track, model)) = controller.project().clip(clip)
    {
        let (start, end) = (model.start(), model.end(settings.tempo));
        actions.push(Action::Edit(EditAction::Consolidate(track, start, end)));
    }
}

/// Alt+Left and Alt+Right move the selected clips by one grid step (one
/// sixteenth note with the snap off), with Shift by one bar.
fn nudge_keys(ui: &Ui, state: &ArrangementUi, signature: TimeSignature, actions: &mut Vec<Action>) {
    let (left, right, shift) = ui.input(|input| {
        let alt = input.modifiers.alt && !input.modifiers.command;
        (
            alt && input.key_pressed(Key::ArrowLeft),
            alt && input.key_pressed(Key::ArrowRight),
            input.modifiers.shift,
        )
    });
    if !(left || right) || state.selection.clip.is_none() {
        return;
    }
    let step = if shift {
        f64::from(signature.ticks_per_bar())
    } else {
        state.grid.nudge_step(signature)
    };
    let ticks = if left { -step } else { step };
    actions.push(ClipAction::Nudge(state.selection.clips(), ticks, state.ripple).into());
}
