//! The menu of a slot.

use eframe::egui::{self, Button, RichText, Ui};
use sounder_engine::LaunchMode;
use sounder_model::{SlotState, TrackModel};

use super::cell_text::{bars_text, record_text};
use super::edits::{block_cells, duplicate, new_clip};
use super::line_items::{LENGTHS, to_arrangement_items};
use super::repeat::repeat_items;
use super::toolbar::learn_items;
use super::{Cell, SessionUi};
use crate::controller::{ClipRef, Controller, GridPart, LearnTarget};
use crate::gui::actions::{
    Action, AskNameAction, ClipAction, DialogAction, ShowAction, SlotAction,
};
use crate::gui::info::Hint;
use crate::gui::{audio_panel, menus};

/// The hint of the overdub in the menu of a clip.
const OVERDUB_HINT: &str = "Overdub: the clip plays, and the notes that you play go into this \
     clip only. A second click ends it. No track gets the arm.";

/// The hint of the end of an overdub.
pub(super) const END_OVERDUB_HINT: &str = "End the overdub. The clip continues to play.";

/// The least width of the slot menu in points: the names of the "Duplicate" item differ.
const MENU_WIDTH: f32 = 200.0;

/// Show the lengths of the clip in a slot.
fn clip_length_items(
    ui: &mut Ui,
    controller: &Controller,
    (track, scene): Cell,
    midi: bool,
    actions: &mut Vec<Action>,
) {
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
fn item(ui: &mut Ui, text: impl Into<egui::WidgetText>, keys: &str) -> bool {
    let clicked = ui.add(Button::new(text).shortcut_text(keys)).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Show the menu of a slot: the usual actions first, all others under "More".
pub(super) fn slot_menu(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    scene: usize,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    ui.set_min_width(MENU_WIDTH);
    let cell = (track_model.id, scene);
    match controller.project().slot(cell.0, scene) {
        Some(slot) => full_menu(ui, controller, track_model, cell, slot, state, actions),
        None => {
            let slot_state = controller.slot_state(cell.0, scene);
            match record_text(controller, cell.0, slot_state) {
                Some(_) => record_menu(ui, cell, slot_state, actions),
                None => empty_menu(ui, controller, track_model, cell, state, actions),
            }
        }
    }
}

/// The menu of a slot with a clip.
fn full_menu(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    cell: Cell,
    slot: &sounder_model::SlotModel,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let (track, scene) = cell;
    let clip = ClipRef::Slot(track, scene);
    let midi = slot.clip.midi().is_some();
    ui.label(RichText::new(&slot.name).strong());
    if item(ui, "Edit", "") {
        actions.push(ShowAction::Editor(clip).into());
    }
    if midi {
        let (text, hint) = if controller.clip_overdub() == Some(cell) {
            ("End the overdub", END_OVERDUB_HINT)
        } else {
            ("● Overdub", OVERDUB_HINT)
        };
        let button = Button::new(text).shortcut_text("R");
        if ui.add(button).hint(hint).clicked() {
            actions.push(SlotAction::Overdub(track, scene).into());
            ui.close();
        }
    }
    ui.menu_button("Length", |ui| {
        clip_length_items(ui, controller, cell, midi, actions);
    });
    ui.menu_button("Loop", |ui| {
        repeat_items(ui, controller, cell, slot, state, actions);
    });
    if item(ui, "Rename…", "") {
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
    ui.separator();
    // The edits act on all selected slots when this slot is one of them.
    let block = state.block_with(cell);
    let several = block.is_some();
    let (tracks, rows) = block.unwrap_or_else(|| (vec![track], scene..scene + 1));
    if item(ui, "Copy", "Ctrl+C") {
        actions.push(SlotAction::CopyBlock(tracks.clone(), rows.clone()).into());
    }
    paste_item(ui, controller, cell, actions);
    // The copy replaces no clip and makes no line between others: the text tells
    // the line that it gets.
    let to = controller.duplicate_row(&tracks, rows.clone());
    let new = if to >= controller.project().scenes().len() {
        "new "
    } else {
        ""
    };
    if item(ui, format!("Duplicate to {new}line {}", to + 1), "Ctrl+D") {
        duplicate(controller, state, &tracks, &rows, actions);
    }
    let text = if several { "Delete clips" } else { "Delete" };
    if item(ui, text, "Del") {
        actions.push(SlotAction::ClearBlock(tracks.clone(), rows.clone()).into());
    }
    ui.separator();
    let part = GridPart::Cells(block_cells(controller, &tracks, &rows));
    to_arrangement_items(ui, true, &part, actions);
    ui.separator();
    ui.menu_button("More", |ui| {
        ui.set_min_width(MENU_WIDTH);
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
            state.launch_window = Some(cell);
            ui.close();
        }
        learn_items(
            ui,
            controller,
            LearnTarget::LaunchSlot(track, scene),
            "MIDI learn: launch this slot",
            actions,
        );
        ui.separator();
        if let Some(audio) = slot.clip.audio() {
            let on = audio.warp.is_none();
            if item(ui, if on { "Warp on" } else { "Warp off" }, "W") {
                actions.push(audio_panel::warp_action(clip, on));
            }
            if item(ui, "Open in the Clip tab", "Ctrl+Shift+W") {
                actions.push(ShowAction::Editor(clip).into());
            }
        }
        menus::open_tab_item(
            ui,
            "Open as a tab",
            crate::settings::ViewTab::SlotClip(track, scene),
            actions,
        );
        if midi {
            menus::freeze_clip_item(ui, controller, track, actions);
        }
        ui.separator();
        if midi
            && ui
                .button("Put on timeline (bar 1, 4 times)")
                .hint("Copy the clip to the arrangement of the track")
                .clicked()
        {
            actions.push(SlotAction::PutOnTimeline(track, scene).into());
            ui.close();
        }
        from_arrangement_item(ui, controller, track_model, scene, actions);
        if item(ui, "Load another file…", "") {
            actions.push(DialogAction::Slot(track, scene).into());
        }
        if item(ui, "Cut", "Ctrl+X") {
            actions.push(SlotAction::CutBlock(tracks, rows).into());
        }
    });
}

/// The menu of an empty slot that records or waits for it.
fn record_menu(
    ui: &mut Ui,
    (track, scene): Cell,
    slot_state: SlotState,
    actions: &mut Vec<Action>,
) {
    if slot_state == SlotState::Recording && item(ui, "End at the next bar", "R") {
        actions.push(SlotAction::Press(track, scene).into());
    }
    if item(ui, "Cancel the recording", "Del") {
        actions.push(SlotAction::CancelRecord(track).into());
    }
}

/// The menu of an empty slot.
fn empty_menu(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    cell: Cell,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let (track, scene) = cell;
    let midi = track_model.is_midi();
    if track_model.routing.group {
        ui.weak("A group has no clips.");
        if item(ui, "Stop the group", "") {
            actions.push(SlotAction::StopClips(Some(track)).into());
        }
        return;
    }
    if midi {
        let length = bars_text(f64::from(controller.line_bars(scene)), 4);
        if item(ui, format!("New clip, {length}"), "N") {
            new_clip(cell, state, actions);
        }
        if item(ui, format!("● Record {length}"), "R") {
            state.select(cell);
            actions.push(SlotAction::Record(track, scene).into());
        }
    }
    let keys = if midi { "" } else { "N" };
    if item(ui, "Load sample or MIDI file…", keys) {
        actions.push(DialogAction::Slot(track, scene).into());
    }
    paste_item(ui, controller, cell, actions);
    ui.separator();
    ui.menu_button("More", |ui| {
        ui.set_min_width(MENU_WIDTH);
        if midi {
            if ui
                .button("Record without a length")
                .hint("Record until you click the cell again. The other clips of the line do not start.")
                .clicked()
            {
                state.select(cell);
                actions.push(SlotAction::RecordOpen(track, scene).into());
                ui.close();
            }
            if ui
                .button("Capture MIDI here")
                .hint("Make a clip of the notes that you played on this track while the transport ran")
                .clicked()
            {
                actions.push(SlotAction::CaptureMidi(track, scene).into());
                actions.push(ShowAction::Editor(ClipRef::Slot(track, scene)).into());
                ui.close();
            }
        }
        from_arrangement_item(ui, controller, track_model, scene, actions);
    });
}

fn paste_item(
    ui: &mut Ui,
    controller: &Controller,
    (track, scene): Cell,
    actions: &mut Vec<Action>,
) {
    if ui
        .add_enabled(
            controller.has_slot_clipboard(),
            Button::new("Paste").shortcut_text("Ctrl+V"),
        )
        .why("Paste: no clip is copied. Copy a clip first (Ctrl+C)")
        .clicked()
    {
        actions.push(SlotAction::Paste(track, scene).into());
        ui.close();
    }
}

fn from_arrangement_item(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    scene: usize,
    actions: &mut Vec<Action>,
) {
    let at = controller.settings().position;
    let tempo = controller.settings().tempo;
    let under_head = track_model
        .clips
        .iter()
        .any(|c| c.start() <= at && at < c.end(tempo));
    if ui
        .add_enabled(under_head, Button::new("Copy from the Arrangement"))
        .why("Copy from the Arrangement: the track has no clip at the play head. Move the play head onto a clip first")
        .hint("Put a copy of the timeline clip under the play head into this slot")
        .clicked()
    {
        actions.push(SlotAction::FromArrangement(track_model.id, scene).into());
        ui.close();
    }
}
