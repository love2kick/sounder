//! The keys of the Arrangement view.

use eframe::egui::{self, Key, Ui};
use sounder_core::time::{TICKS_PER_QUARTER, TimeSignature};

use super::ArrangementUi;
use super::toolbar::warp_toggle;
use crate::controller::Controller;
use crate::gui::actions::{
    Action, ClipAction, EditAction, MidiClipAction, RangeEdit, SectionEdit, SongAction,
};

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
    let settings = controller.settings();
    let (delete, duplicate, copy, cut, paste, split, consolidate) = ui.input(|input| {
        let command = input.modifiers.command;
        let plain = !input.modifiers.any();
        (
            !command && (input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace)),
            command && input.key_pressed(Key::D),
            command && input.key_pressed(Key::C),
            command && input.key_pressed(Key::X),
            command && input.key_pressed(Key::V),
            (command && input.key_pressed(Key::E))
                || (plain && !keyboard_piano && input.key_pressed(Key::S)),
            command && input.key_pressed(Key::J),
        )
    });
    if delete && state.lanes.has_selection() {
        actions.extend(state.lanes.take_delete());
        return;
    }
    // W turns warp of the selected audio clips on or off, as the main clip
    // shows it. The computer keyboard piano plays W as a note.
    let warp_key = !keyboard_piano && ui.input(|i| !i.modifiers.any() && i.key_pressed(Key::W));
    if warp_key {
        actions.extend(warp_toggle(controller, &state.selection()));
    }
    // Z zooms to the time selection or the selected clips. The piano has Z for
    // the octave.
    if !keyboard_piano && ui.input(|i| !i.modifiers.any() && i.key_pressed(Key::Z)) {
        state.zoom_to_selection(controller);
    }
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        state.clear_selection();
        state.lanes.clear();
    }
    if delete && let Some(index) = state.selected_section(&controller.sections()) {
        actions.push(SongAction::Section(SectionEdit::Delete(index)).into());
        return;
    }
    // Ctrl+Delete: delete the time selection on all tracks and close the gap.
    let delete_time = ui.input(|input| {
        input.modifiers.command && !input.modifiers.shift && input.key_pressed(Key::Delete)
    });
    if delete_time && let Some(range) = &state.range {
        actions.push(Action::Clip(ClipAction::Range(
            RangeEdit::DeleteTime,
            range.tracks.clone(),
            range.start,
            range.end,
        )));
    }
    nudge_keys(ui, state, settings.time_signature, actions);
    let (insert_clip, insert_time) = ui.input(|input| {
        let insert = input.key_pressed(Key::Insert);
        (
            insert && !input.modifiers.any(),
            insert && input.modifiers.matches_exact(egui::Modifiers::SHIFT),
        )
    });
    let at = state.paste_position(settings.position);
    let signature = settings.time_signature;
    if insert_time {
        // Silence of the time selection, else one bar at the insert marker.
        let (tracks, start, end) = match &state.range {
            Some(range) => (range.tracks.clone(), range.start, range.end),
            None => {
                let bar = f64::from(signature.ticks_per_bar());
                (state.selected_track.into_iter().collect(), at, at + bar)
            }
        };
        actions.push(ClipAction::Range(RangeEdit::InsertTime, tracks, start, end).into());
    }
    if insert_clip
        && let Some(track) = state.selected_track
        && controller
            .project()
            .track(track)
            .is_some_and(|t| t.is_midi())
    {
        // A clip in the time selection, else a new clip at the insert marker.
        let range = state.range.as_ref();
        let range = range.filter(|range| range.tracks.contains(&track));
        let (at, length) = range.map_or_else(
            || (at, state.new_clip_length(signature)),
            |range| (range.start, range.end - range.start),
        );
        actions.push(MidiClipAction::InsertOnTimeline(track, at, length).into());
    }
    if let Some(range) = &state.range {
        let edit = if delete {
            Some(RangeEdit::Delete)
        } else if duplicate {
            Some(RangeEdit::Duplicate)
        } else if copy {
            Some(RangeEdit::Copy)
        } else if cut {
            Some(RangeEdit::Cut)
        } else {
            None
        };
        if let Some(edit) = edit {
            actions
                .push(ClipAction::Range(edit, range.tracks.clone(), range.start, range.end).into());
        }
    } else if delete && state.ripple && state.selected.is_some() {
        actions.push(ClipAction::RippleDelete(state.selection()).into());
    } else if !state.extra.is_empty() {
        if delete {
            actions.push(ClipAction::DeleteAll(state.selection()).into());
        }
        if duplicate {
            actions.push(ClipAction::DuplicateAll(state.selection()).into());
        }
    } else if let Some(clip) = state.selected {
        if delete {
            actions.push(ClipAction::Delete(clip).into());
        }
        if duplicate {
            actions.push(ClipAction::Duplicate(clip).into());
        }
    }
    if state.range.is_none() && state.selected.is_some() {
        if copy {
            actions.push(ClipAction::Copy(state.selection()).into());
        }
        if cut {
            actions.push(ClipAction::Cut(state.selection()).into());
        }
    }
    if let Some(clip) = state.selected {
        if split {
            actions.push(ClipAction::Split(clip, settings.position).into());
        }
        if consolidate && let Some((track, model)) = controller.project().clip(clip) {
            let range = (model.start(), model.end(settings.tempo));
            actions.push(Action::Edit(EditAction::Consolidate(
                track, range.0, range.1,
            )));
        }
    }
    if paste && let Some(track) = state.selected_track {
        actions.push(ClipAction::Paste(track, state.paste_position(settings.position)).into());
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
    if !(left || right) || state.selected.is_none() {
        return;
    }
    let step = if shift {
        f64::from(signature.ticks_per_bar())
    } else {
        state
            .snap
            .ticks(signature)
            .unwrap_or(f64::from(TICKS_PER_QUARTER) / 4.0)
    };
    let ticks = if left { -step } else { step };
    actions.push(ClipAction::Nudge(state.selection(), ticks, state.ripple).into());
}
