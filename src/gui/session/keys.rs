//! The keys of the Session view.

use eframe::egui::{Event, InputState, Key, Ui};
use sounder_engine::TrackId;
use sounder_model::{SlotState, TrackModel};

use super::edits::{duplicate, new_clip};
use super::grid::row_count;
use super::selection::SlotSelection;
use super::{Block, SessionUi};
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, DialogAction, SceneAction, SlotAction};
use crate::gui::audio_panel;

/// The letter keys that the computer keyboard piano takes from the view.
#[derive(Debug, Clone, Copy, Default)]
pub struct PianoKeys {
    /// Tells if the computer keyboard piano plays notes: W is then a note, not the warp key.
    pub on: bool,
    /// Tells if R is a note ("Keys in scale"), not the record key.
    pub plays_r: bool,
}

/// The Session keys that a frame got.
struct SlotKeys {
    /// The arrow key as a step (column, row), or `None`.
    step: Option<(isize, isize)>,
    /// Shift is down: the arrow key makes a rectangle.
    extend: bool,
    enter: bool,
    copy: bool,
    cut: bool,
    paste: bool,
    duplicate: bool,
    delete: bool,
    /// N: make a clip in the selected slot.
    new: bool,
    /// R: record into the selected slot, or end its recording.
    record: bool,
}

/// Tell if `key` went down in this frame. The repeats of a key that stays down do not count.
fn first_press(input: &InputState, key: Key) -> bool {
    input.events.iter().any(|event| {
        matches!(event, Event::Key { key: pressed, pressed: true, repeat: false, .. } if *pressed == key)
    })
}

impl SlotKeys {
    /// Read the keys of this frame.
    fn read(ui: &Ui, piano: PianoKeys) -> Self {
        ui.input(|input| {
            let modifiers = input.modifiers;
            // Shift is allowed: Shift and an arrow make a rectangle.
            let arrows = !modifiers.command && !modifiers.alt;
            let step =
                |key: Key, step: (isize, isize)| (arrows && input.key_pressed(key)).then_some(step);
            let command = |key: Key| modifiers.command && input.key_pressed(key);
            Self {
                step: step(Key::ArrowUp, (0, -1))
                    .or_else(|| step(Key::ArrowDown, (0, 1)))
                    .or_else(|| step(Key::ArrowLeft, (-1, 0)))
                    .or_else(|| step(Key::ArrowRight, (1, 0))),
                extend: modifiers.shift,
                enter: !modifiers.any() && first_press(input, Key::Enter),
                copy: command(Key::C),
                cut: command(Key::X),
                paste: command(Key::V),
                duplicate: command(Key::D),
                delete: input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace),
                new: !modifiers.any() && input.key_pressed(Key::N),
                record: !modifiers.any() && !piano.plays_r && first_press(input, Key::R),
            }
        })
    }
}

/// The keys of the Session view: the slot and scene selection, the launch,
/// the edits of the selected block, W for warp. `shown` is the tracks of the
/// grid in their order.
pub(super) fn keys(
    ui: &Ui,
    controller: &Controller,
    state: &mut SessionUi,
    shown: &[TrackId],
    actions: &mut Vec<Action>,
) {
    // The release of Enter ends a gate or repeat launch, also after a focus change.
    if ui.input(|i| i.key_released(Key::Enter))
        && let Some((track, scene)) = state.presses.release_enter()
    {
        actions.push(SlotAction::Release(track, scene).into());
    }
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    // The computer keyboard piano plays W as a note.
    if !state.piano.on && ui.input(|i| !i.modifiers.any() && i.key_pressed(Key::W)) {
        actions.extend(warp_key(controller, &state.selection));
    }
    let keys = SlotKeys::read(ui, state.piano);
    if let Some(step) = keys.step {
        move_selection(controller, state, shown, (step, keys.extend), actions);
    }
    if keys.enter {
        enter_key(controller, state, actions);
    }
    if keys.new || keys.record {
        clip_key(controller, &mut state.selection, keys.new, actions);
    }
    if let Some(block) = state.selection.block().cloned() {
        block_keys(controller, state, &keys, &block, actions);
    }
}

/// W turns warp of the audio clip of the selected slot on or off.
fn warp_key(controller: &Controller, selection: &SlotSelection) -> Option<Action> {
    let (track, scene) = selection.slot()?;
    let audio = controller.project().slot(track, scene)?.clip.audio()?;
    let clip = ClipRef::Slot(track, scene);
    Some(audio_panel::warp_action(clip, audio.warp.is_none()))
}

/// Enter launches the selected slot, or the selected scene in the scene column.
fn enter_key(controller: &Controller, state: &mut SessionUi, actions: &mut Vec<Action>) {
    let Some((track, scene)) = state.selection.slot() else {
        actions.push(SceneAction::LaunchSelected.into());
        return;
    };
    if scene < controller.project().scenes().len()
        && let Some(model) = controller.project().track(track)
    {
        actions.push(press_action(controller, model, scene));
        state.presses.press_enter((track, scene));
    }
}

/// N (`new`) or R on the selected slot.
fn clip_key(
    controller: &Controller,
    selection: &mut SlotSelection,
    new: bool,
    actions: &mut Vec<Action>,
) {
    if let Some((track, scene)) = selection.slot()
        && let Some(track) = controller.project().track(track)
    {
        if new {
            new_key(controller, track, scene, selection, actions);
        } else {
            actions.extend(record_key(controller, track, scene));
        }
    }
}

/// The keys that edit the selected `block`.
fn block_keys(
    controller: &Controller,
    state: &mut SessionUi,
    keys: &SlotKeys,
    block: &Block,
    actions: &mut Vec<Action>,
) {
    let (tracks, rows) = block;
    if keys.copy {
        actions.push(SlotAction::CopyBlock(tracks.clone(), rows.clone()).into());
    }
    if keys.cut {
        actions.push(SlotAction::CutBlock(tracks.clone(), rows.clone()).into());
    }
    if keys.paste {
        actions.push(SlotAction::Paste(tracks[0], rows.start).into());
    }
    if keys.duplicate {
        duplicate(controller, state, block, actions);
    }
    if keys.delete {
        cancel_recordings(controller, block, actions);
        actions.push(SlotAction::ClearBlock(tracks.clone(), rows.clone()).into());
    }
}

/// Delete also cancels the recordings of the selected slots.
fn cancel_recordings(controller: &Controller, (tracks, rows): &Block, actions: &mut Vec<Action>) {
    for &track in tracks {
        let records = |row: usize| {
            let slot_state = controller.slot_state(track, row);
            controller.project().slot(track, row).is_none() && slot_state != SlotState::Empty
        };
        if rows.clone().any(records) {
            actions.push(SlotAction::CancelRecord(track).into());
        }
    }
}

/// N on a slot: make a MIDI clip in an empty slot, or select a file on an audio track.
fn new_key(
    controller: &Controller,
    track: &TrackModel,
    scene: usize,
    selection: &mut SlotSelection,
    actions: &mut Vec<Action>,
) {
    if controller.slot_state(track.id, scene) != SlotState::Empty {
        return;
    }
    if track.is_midi() {
        new_clip((track.id, scene), selection, actions);
    } else if !track.routing.group {
        actions.push(DialogAction::Slot(track.id, scene).into());
    }
}

/// R on a slot of a MIDI track: record into an empty slot, end its recording,
/// or start and end the overdub of a clip.
fn record_key(controller: &Controller, track: &TrackModel, scene: usize) -> Option<Action> {
    if !track.is_midi() {
        return None;
    }
    let id = track.id;
    Some(match controller.slot_state(id, scene) {
        SlotState::Empty => SlotAction::Record(id, scene).into(),
        _ if controller.project().slot(id, scene).is_some() => {
            SlotAction::Overdub(id, scene).into()
        }
        _ => SlotAction::Press(id, scene).into(),
    })
}

/// Give the action of Enter on a slot: a record on an empty slot of an armed
/// MIDI track, else a slot press.
fn press_action(controller: &Controller, track: &TrackModel, scene: usize) -> Action {
    let empty = controller.slot_state(track.id, scene) == SlotState::Empty;
    if empty && track.armed && track.is_midi() {
        Action::Slot(SlotAction::Record(track.id, scene))
    } else {
        Action::Slot(SlotAction::Press(track.id, scene))
    }
}

/// Move the selected slot by `step` (column, row) over the tracks in
/// `shown` and the rows of the grid. Left of the first track is the scene
/// column: then no slot is selected and Up and Down move the selected scene.
/// With `extend`, the slot before the move stays the other corner of a
/// rectangle. The selected scene follows the row, and the grid scrolls to the slot.
fn move_selection(
    controller: &Controller,
    state: &mut SessionUi,
    shown: &[TrackId],
    ((columns, rows), extend): ((isize, isize), bool),
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let row_total = row_count(project);
    let scenes = project.scenes().len();
    if row_total == 0 {
        return;
    }
    // The column -1 is the scene column.
    let selected = state.selection.slot();
    let column = selected
        .and_then(|(track, _)| shown.iter().position(|&t| t == track))
        .map_or(-1, |index| index as isize);
    let row = selected.map_or(controller.selected_scene(), |(_, row)| row);
    // A rectangle has no scene cells.
    let first = if extend && column >= 0 { 0 } else { -1 };
    let new_column = (column + columns).clamp(first, shown.len() as isize - 1);
    if new_column < 0 {
        state.selection.clear();
        if rows != 0 {
            actions.push(SceneAction::MoveSelection(rows).into());
        } else if row < scenes {
            actions.push(SceneAction::Select(row).into());
        }
        return;
    }
    let new_row = row.saturating_add_signed(rows).min(row_total - 1);
    let cell = (shown[new_column as usize], new_row);
    if extend {
        state.selection.extend_to(cell);
    } else {
        state.selection.select(cell);
    }
    state.reveal.show_slot(Some(cell));
    if new_row < scenes && new_row != controller.selected_scene() {
        actions.push(SceneAction::Select(new_row).into());
    }
}
