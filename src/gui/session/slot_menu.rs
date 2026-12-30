//! The menu of a slot.

use eframe::egui::{self, Button, RichText, Ui};
use sounder_engine::LaunchMode;
use sounder_model::{SlotModel, SlotState};

use super::cell_text::{bars_text, record_text};
use super::edits::{block_cells, duplicate, new_clip};
use super::line_items::{LENGTHS, to_arrangement_items};
use super::repeat::repeat_items;
use super::selection::SlotSelection;
use super::slot_cell::Slot;
use super::toolbar::learn_items;
use super::{Block, Cell, SessionUi};
use crate::controller::{GridPart, LearnTarget};
use crate::gui::actions::{
    Action, AskNameAction, ClipAction, DialogAction, ShowAction, SlotAction,
};
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, Shortcut, menu_button};
use crate::gui::{audio_panel, menus};
use crate::settings::ViewTab;

/// The hint of the overdub in the menu of a clip.
const OVERDUB_HINT: &str = "Overdub: the clip plays, and the notes that you play go into this \
     clip only. A second click ends it. No track gets the arm.";

/// The hint of the end of an overdub.
pub(super) const END_OVERDUB_HINT: &str = "End the overdub. The clip continues to play.";

/// The least width of the slot menu in points: the names of the "Duplicate" item differ.
const MENU_WIDTH: f32 = 200.0;

/// Show the lengths of the clip in a slot.
fn clip_length_items(ui: &mut Ui, at: Slot<'_>, midi: bool, actions: &mut Vec<Action>) {
    let (controller, (track, scene)) = (at.controller, at.cell());
    let now = controller.slot_bars(track, scene).unwrap_or(0.0);
    let line = controller.line_bars(scene);
    for bars in LENGTHS {
        let mut text = bars_text(f64::from(bars), 4);
        if bars == line {
            text.push_str(" (as the line)");
        }
        let current = (now - f64::from(bars)).abs() < 0.02;
        if ui.radio(current, text).clicked() {
            actions.push(SlotAction::Bars(track, scene, bars).into());
            ui.close();
        }
    }
    ui.separator();
    ui.weak(if midi {
        "The notes after the end stay in the clip."
    } else {
        "Warp changes the speed to this length."
    });
}

/// Show a menu item with its keys. Tell if the user clicked it.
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

/// Show the menu of a slot: the usual actions first, all others under "More".
pub(super) fn slot_menu(
    ui: &mut Ui,
    at: Slot<'_>,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    ui.set_min_width(MENU_WIDTH);
    match at.model() {
        Some(slot) => full_menu(ui, at, slot, state, actions),
        None => {
            let slot_state = at.state();
            match record_text(at.controller, at.track.id, slot_state) {
                Some(_) => record_menu(ui, at.cell(), slot_state, actions),
                None => empty_menu(ui, at, state, actions),
            }
        }
    }
}

/// The menu of a slot with the clip `slot`.
fn full_menu(
    ui: &mut Ui,
    at: Slot<'_>,
    slot: &SlotModel,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(&slot.name).strong());
    clip_items(ui, at, slot, &state.selection, actions);
    ui.separator();
    // The edits act on all selected slots when this slot is one of them.
    let block = state.selection.block_with(at.cell());
    let several = block.is_some();
    let block = block.unwrap_or_else(|| (vec![at.track.id], at.scene..at.scene + 1));
    block_items(ui, at, (&block, several), state, actions);
    ui.separator();
    let part = GridPart::Cells(block_cells(at.controller, &block.0, &block.1));
    to_arrangement_items(ui, true, &part, actions);
    ui.separator();
    ui.menu_button("More", |ui| {
        ui.set_min_width(MENU_WIDTH);
        launch_items(ui, at, slot, &mut state.windows.launch, actions);
        ui.separator();
        open_items(ui, at, slot, actions);
        ui.separator();
        source_items(ui, at, slot, actions);
        if item(ui, "Cut", KeyCommand::Cut) {
            actions.push(SlotAction::CutBlock(block.0, block.1).into());
        }
    });
}

/// Show the items for the content, the length, the name and the color of the clip.
fn clip_items(
    ui: &mut Ui,
    at: Slot<'_>,
    slot: &SlotModel,
    selection: &SlotSelection,
    actions: &mut Vec<Action>,
) {
    let clip = at.clip_ref();
    let midi = slot.clip.midi().is_some();
    if item(ui, "Edit", KeyCommand::OpenClip) {
        actions.push(ShowAction::Editor(clip).into());
    }
    if midi {
        overdub_item(ui, at, actions);
    }
    ui.menu_button("Length", |ui| {
        clip_length_items(ui, at, midi, actions);
    });
    ui.menu_button("Loop", |ui| {
        repeat_items(ui, at, slot, selection, actions);
    });
    if item(ui, "Rename…", None) {
        actions.push(AskNameAction::Clip(clip).into());
    }
    ui.menu_button("Color", |ui| {
        menus::color_items(
            ui,
            slot.color,
            "Track color",
            |color| Action::Clip(ClipAction::Color(clip, color)),
            actions,
        );
    });
}

/// Show the item that starts or ends the overdub of the clip.
fn overdub_item(ui: &mut Ui, at: Slot<'_>, actions: &mut Vec<Action>) {
    let (text, hint) = if at.controller.clip_overdub() == Some(at.cell()) {
        ("End the overdub", END_OVERDUB_HINT)
    } else {
        ("● Overdub", OVERDUB_HINT)
    };
    let button = menu_button(text, KeyCommand::RecordSlot);
    if ui.add(button).hint(hint).clicked() {
        actions.push(SlotAction::Overdub(at.track.id, at.scene).into());
        ui.close();
    }
}

/// Show the items that copy, paste, duplicate and delete the slots of `block`. `several` tells
/// if it is the selected block.
fn block_items(
    ui: &mut Ui,
    at: Slot<'_>,
    (block, several): (&Block, bool),
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let (tracks, rows) = block;
    if item(ui, "Copy", KeyCommand::Copy) {
        actions.push(SlotAction::CopyBlock(tracks.clone(), rows.clone()).into());
    }
    paste_item(ui, at, actions);
    // The copy replaces no clip and makes no line between others: the text tells
    // the line that it gets.
    let to = at.controller.duplicate_row(tracks, rows.clone());
    let new = if to >= at.controller.project().scenes().len() {
        "new "
    } else {
        ""
    };
    if item(
        ui,
        format!("Duplicate to {new}line {}", to + 1),
        KeyCommand::Duplicate,
    ) {
        duplicate(at.controller, state, block, actions);
    }
    let text = if several { "Delete clips" } else { "Delete" };
    if item(ui, text, KeyCommand::Delete) {
        actions.push(SlotAction::ClearBlock(tracks.clone(), rows.clone()).into());
    }
}

/// Show the items for the launch of the clip. `window` gets the slot whose settings window opens.
fn launch_items(
    ui: &mut Ui,
    at: Slot<'_>,
    slot: &SlotModel,
    window: &mut Option<Cell>,
    actions: &mut Vec<Action>,
) {
    let (track, scene) = at.cell();
    ui.menu_button("Launch mode", |ui| {
        for mode in LaunchMode::ALL {
            if ui.radio(slot.mode == mode, mode.label()).clicked() {
                actions.push(SlotAction::Mode(track, scene, mode).into());
                ui.close();
            }
        }
    });
    if ui
        .button("Launch settings…")
        .hint("Launch grid, legato, velocity and follow action of the clip")
        .clicked()
    {
        *window = Some(at.cell());
        ui.close();
    }
    learn_items(
        ui,
        at.controller,
        LearnTarget::LaunchSlot(track, scene),
        "MIDI learn: launch this slot",
        actions,
    );
}

/// Show the items for the warp, the tab and the freeze of the clip.
fn open_items(ui: &mut Ui, at: Slot<'_>, slot: &SlotModel, actions: &mut Vec<Action>) {
    let clip = at.clip_ref();
    if let Some(audio) = slot.clip.audio() {
        let on = audio.warp.is_none();
        if item(
            ui,
            if on { "Warp on" } else { "Warp off" },
            KeyCommand::Warp,
        ) {
            actions.push(audio_panel::warp_action(clip, on));
        }
        if item(ui, "Open in the Clip tab", Shortcut::ClipSettings) {
            actions.push(ShowAction::Editor(clip).into());
        }
    }
    let tab = ViewTab::SlotClip(at.track.id, at.scene);
    menus::open_tab_item(ui, "Open as a tab", tab, actions);
    if slot.clip.midi().is_some() {
        menus::freeze_clip_item(ui, at.controller, at.track.id, actions);
    }
}

/// Show the items that copy the clip to the timeline or put another clip into the slot.
fn source_items(ui: &mut Ui, at: Slot<'_>, slot: &SlotModel, actions: &mut Vec<Action>) {
    let (track, scene) = at.cell();
    if slot.clip.midi().is_some()
        && ui
            .button("Put on timeline (bar 1, 4 times)")
            .hint("Copy the clip to the arrangement of the track")
            .clicked()
    {
        actions.push(SlotAction::PutOnTimeline(track, scene).into());
        ui.close();
    }
    from_arrangement_item(ui, at, actions);
    if item(ui, "Load another file…", None) {
        actions.push(DialogAction::Slot(track, scene).into());
    }
}

/// The menu of an empty slot that records or waits for it.
fn record_menu(
    ui: &mut Ui,
    (track, scene): Cell,
    slot_state: SlotState,
    actions: &mut Vec<Action>,
) {
    if slot_state == SlotState::Recording && item(ui, "End at the next bar", KeyCommand::RecordSlot)
    {
        actions.push(SlotAction::Press(track, scene).into());
    }
    if item(ui, "Cancel the recording", KeyCommand::Delete) {
        actions.push(SlotAction::CancelRecord(track).into());
    }
}

/// The menu of an empty slot.
fn empty_menu(ui: &mut Ui, at: Slot<'_>, state: &mut SessionUi, actions: &mut Vec<Action>) {
    let (track, scene) = at.cell();
    let midi = at.track.is_midi();
    if at.track.routing.group {
        ui.weak("A group has no clips.");
        if item(ui, "Stop the group", None) {
            actions.push(SlotAction::StopClips(Some(track)).into());
        }
        return;
    }
    if midi {
        let length = bars_text(f64::from(at.controller.line_bars(scene)), 4);
        if item(ui, format!("New clip, {length}"), KeyCommand::NewClip) {
            new_clip(at.cell(), &mut state.selection, actions);
        }
        if item(ui, format!("● Record {length}"), KeyCommand::RecordSlot) {
            state.selection.select(at.cell());
            actions.push(SlotAction::Record(track, scene).into());
        }
    }
    let keys = (!midi).then_some(KeyCommand::NewClip);
    if item(ui, "Load sample or MIDI file…", keys) {
        actions.push(DialogAction::Slot(track, scene).into());
    }
    paste_item(ui, at, actions);
    ui.separator();
    ui.menu_button("More", |ui| {
        ui.set_min_width(MENU_WIDTH);
        if midi {
            capture_items(ui, at, &mut state.selection, actions);
        }
        from_arrangement_item(ui, at, actions);
    });
}

/// Show the items that fill an empty slot of a MIDI track with played notes.
fn capture_items(
    ui: &mut Ui,
    at: Slot<'_>,
    selection: &mut SlotSelection,
    actions: &mut Vec<Action>,
) {
    let (track, scene) = at.cell();
    if ui
        .button("Record without a length")
        .hint("Record until you click the cell again. The other clips of the line do not start.")
        .clicked()
    {
        selection.select(at.cell());
        actions.push(SlotAction::RecordOpen(track, scene).into());
        ui.close();
    }
    if ui
        .button("Capture MIDI here")
        .hint("Make a clip of the notes that you played on this track while the transport ran")
        .clicked()
    {
        actions.push(SlotAction::CaptureMidi(track, scene).into());
        actions.push(ShowAction::Editor(at.clip_ref()).into());
        ui.close();
    }
}

/// Show the item that pastes the copied slots.
fn paste_item(ui: &mut Ui, at: Slot<'_>, actions: &mut Vec<Action>) {
    if ui
        .add_enabled(
            at.controller.has_slot_clipboard(),
            menu_button("Paste", KeyCommand::Paste),
        )
        .why("Paste: no clip is copied. Copy a clip first (Ctrl+C)")
        .clicked()
    {
        actions.push(SlotAction::Paste(at.track.id, at.scene).into());
        ui.close();
    }
}

/// Show the item that copies the timeline clip under the play head into the slot.
fn from_arrangement_item(ui: &mut Ui, at: Slot<'_>, actions: &mut Vec<Action>) {
    let position = at.controller.settings().position;
    let tempo = at.controller.settings().tempo;
    let under_head = at
        .track
        .clips
        .iter()
        .any(|c| c.start() <= position && position < c.end(tempo));
    if ui
        .add_enabled(under_head, Button::new("Copy from the Arrangement"))
        .why("Copy from the Arrangement: the track has no clip at the play head. Move the play head onto a clip first")
        .hint("Put a copy of the timeline clip under the play head into this slot")
        .clicked()
    {
        actions.push(SlotAction::FromArrangement(at.track.id, at.scene).into());
        ui.close();
    }
}
