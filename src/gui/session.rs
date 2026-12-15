//! The Session view: a grid of clip slots. Tracks are columns, scenes are rows.
//! The first column has the scene buttons, so they are visible without a scroll.
//!
//! A press on a slot sends a press to the engine, the release sends a release.
//! Thus the gate and repeat launch modes work with the mouse. A right click
//! on a slot opens its menu: launch mode, loop, load and clear.
//!
//! A MIDI track has an arm button (●). A click on an empty slot of the armed
//! MIDI track records into the slot. A second click ends the recording.
//!
//! A click on a track header selects the track. A right-click on it opens the
//! track menu. A right-click on the empty area adds a track.

use eframe::egui::{Button, Color32, ComboBox, Label, Rect, RichText, ScrollArea, Sense, Ui, vec2};
use sounder_engine::{LaunchMode, Quantization, TrackId};
use sounder_model::{SlotState, TrackModel};

use super::actions::Action;
use super::menus;
use crate::controller::{ClipRef, Controller};

/// The width of a slot cell in points.
const CELL_WIDTH: f32 = 130.0;

/// The height of a slot cell in points.
const CELL_HEIGHT: f32 = 26.0;

/// The time of one blink of a queued slot, in seconds.
const BLINK_SECONDS: f64 = 0.25;

/// The state of the Session view between frames.
#[derive(Default)]
pub struct SessionUi {
    /// The slot that the user holds down with the primary mouse button.
    held: Option<(TrackId, usize)>,
    /// The slot cells of the last frame, for a file drop on a slot.
    slot_rects: Vec<(Rect, TrackId, usize)>,
}

impl SessionUi {
    /// Give the slot (track, scene index) under a window position, or `None`.
    pub fn slot_at(&self, position: eframe::egui::Pos2) -> Option<(TrackId, usize)> {
        self.slot_rects
            .iter()
            .find(|(rect, ..)| rect.contains(position))
            .map(|&(_, track, scene)| (track, scene))
    }
}

/// Show the toolbar and the grid. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut SessionUi,
    selected: Option<TrackId>,
    actions: &mut Vec<Action>,
) {
    toolbar(ui, controller, actions);
    ui.separator();

    let project = controller.project();
    if project.tracks().is_empty() || project.scenes().is_empty() {
        ui.label("Add tracks (load files) and scenes (\"+ Scene\") to use the Session view.");
    }

    state.slot_rects.clear();
    let mut down_now = None;

    ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // The background takes the right-clicks on the empty area. The
            // grid cells are on top of it.
            let background = menus::clickable(ui, "session background", |ui| {
                ui.set_min_size(ui.available_size());
                grid(ui, controller, state, selected, &mut down_now, actions);
            });
            background.context_menu(|ui| menus::add_menu(ui, controller, actions));
        });

    // The release of the slot that the user held: the gate and repeat modes need it.
    if state.held != down_now
        && let Some((track, scene)) = state.held
    {
        actions.push(Action::ReleaseSlot(track, scene));
    }
    state.held = down_now;
}

/// Show the grid: the track headers, the scene buttons, the slots and the stop
/// buttons. Set `down_now` to the slot that the primary button holds.
fn grid(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut SessionUi,
    selected: Option<TrackId>,
    down_now: &mut Option<(TrackId, usize)>,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let time = ui.input(|input| input.time);
    let primary_down = ui.input(|input| input.pointer.primary_down());
    eframe::egui::Grid::new("session_grid")
        .spacing(vec2(4.0, 4.0))
        .show(ui, |ui| {
            ui.label(RichText::new("Scenes").strong());
            for (index, track) in project.tracks().iter().enumerate() {
                let is_selected = selected == Some(track.id);
                track_header(ui, controller, track, index, is_selected, actions);
            }
            ui.end_row();

            for (scene, scene_model) in project.scenes().iter().enumerate() {
                scene_button(ui, scene, &scene_model.name, actions);
                for track in project.tracks() {
                    let cell = (track.id, scene);
                    let response = slot_cell(ui, controller, track, scene, time, actions);
                    if response.is_pointer_button_down_on() && primary_down {
                        *down_now = Some(cell);
                        if state.held != Some(cell) {
                            actions.push(press_action(controller, track, scene));
                        }
                    }
                    state.slot_rects.push((response.rect, track.id, scene));
                }
                ui.end_row();
            }

            if !project.scenes().is_empty() {
                ui.label("Stop clip");
                for track in project.tracks() {
                    if ui
                        .add_sized([CELL_WIDTH, CELL_HEIGHT], Button::new("■"))
                        .on_hover_text("Stop the session clip of this track")
                        .clicked()
                    {
                        actions.push(Action::StopClips(Some(track.id)));
                    }
                }
                ui.end_row();
            }
        });
}

fn toolbar(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label("Launch grid");
        let mut quantization = controller.settings().launch_quantization;
        ComboBox::from_id_salt("launch_quantization")
            .width(70.0)
            .selected_text(quantization.to_string())
            .show_ui(ui, |ui| {
                for value in Quantization::ALL {
                    if ui
                        .selectable_value(&mut quantization, value, value.to_string())
                        .changed()
                    {
                        actions.push(Action::Quantization(quantization));
                    }
                }
            });
        if ui
            .button("■ Stop all clips")
            .on_hover_text("Stop the session clips of all tracks at the next grid step")
            .clicked()
        {
            actions.push(Action::StopClips(None));
        }
        let off = controller.is_off_arrangement();
        let back = Button::new("Back to arrangement").selected(off);
        if ui
            .add_enabled(off, back)
            .on_hover_text("Stop all session clips and play the arrangement clips again")
            .clicked()
        {
            actions.push(Action::BackToArrangement);
        }
        if ui.button("+ Scene").clicked() {
            actions.push(Action::AddScene);
        }
        ui.separator();
        ui.menu_button("+ Track", |ui| menus::add_menu(ui, controller, actions))
            .response
            .on_hover_text("Add an audio track, a MIDI track or a return track. Right-click the empty area for the same menu.");
    });
}

/// Give the action of a press on a slot: a record on an empty slot of the
/// armed MIDI track, else a slot press.
fn press_action(controller: &Controller, track: &TrackModel, scene: usize) -> Action {
    let empty = controller.slot_state(track.id, scene) == SlotState::Empty;
    if empty && track.armed && track.is_midi() {
        Action::RecordSlot(track.id, scene)
    } else {
        Action::PressSlot(track.id, scene)
    }
}

fn scene_button(ui: &mut Ui, scene: usize, name: &str, actions: &mut Vec<Action>) {
    let label = format!("▶ {} {name}", scene + 1);
    let response = ui
        .add_sized([CELL_WIDTH, CELL_HEIGHT], Button::new(label).truncate())
        .on_hover_text("Launch all clips of this scene. Right-click to remove the scene.");
    if response.clicked() {
        actions.push(Action::LaunchScene(scene));
    }
    response.context_menu(|ui| {
        if ui.button("Remove scene").clicked() {
            actions.push(Action::RemoveScene(scene));
            ui.close();
        }
    });
}

/// Show the header of a track: the color, the arm button and the name, with the track menu.
fn track_header(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    index: usize,
    selected: bool,
    actions: &mut Vec<Action>,
) {
    let off = controller
        .lane_status(track.id)
        .is_some_and(|lane| !lane.arrangement);
    let mut text = RichText::new(format!("{} {}", track.id, track.name)).strong();
    if off {
        text = text.color(Color32::from_rgb(255, 170, 60));
    }
    if selected {
        text = text.background_color(ui.visuals().selection.bg_fill);
    }
    let hover = if off {
        "A session clip took this track. The arrangement clip does not play."
    } else {
        "The track plays its arrangement clip."
    };
    let response = menus::clickable(ui, ("session header", track.id.0), |ui| {
        ui.horizontal(|ui| {
            ui.set_width(CELL_WIDTH);
            let (bar, _) = ui.allocate_exact_size(vec2(4.0, 16.0), Sense::hover());
            ui.painter()
                .rect_filled(bar, 0.0, menus::track_color(track, index));
            header_contents(ui, track, text, hover, actions);
        });
    });
    if response.clicked() {
        actions.push(Action::SelectTrack(track.id));
    }
    response.context_menu(|ui| menus::track_menu(ui, controller, track, actions));
}

/// Show the arm button of a MIDI track and the name of a track.
fn header_contents(
    ui: &mut Ui,
    track: &TrackModel,
    text: RichText,
    hover: &str,
    actions: &mut Vec<Action>,
) {
    if track.is_midi() {
        let arm = RichText::new("●").color(if track.armed {
            Color32::from_rgb(230, 60, 60)
        } else {
            Color32::GRAY
        });
        if ui
            .selectable_label(track.armed, arm)
            .on_hover_text("Arm: the track gets the MIDI input and records into an empty slot")
            .clicked()
        {
            actions.push(Action::Arm(track.id, !track.armed));
        }
    }
    // A selectable label takes the clicks: the header background must get them.
    ui.add(Label::new(text).truncate().selectable(false))
        .on_hover_text(hover);
}

/// Show one slot cell with its menu. Give the response of the cell.
fn slot_cell(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    scene: usize,
    time: f64,
    actions: &mut Vec<Action>,
) -> eframe::egui::Response {
    let track = track_model.id;
    let slot = controller.project().slot(track, scene);
    let state = controller.slot_state(track, scene);
    let record_hint = track_model.armed && track_model.is_midi();
    let text = match slot {
        Some(slot) => {
            let mode = match slot.mode {
                LaunchMode::Trigger => "",
                LaunchMode::Gate => " [G]",
                LaunchMode::Toggle => " [T]",
                LaunchMode::Repeat => " [R]",
            };
            format!("{} {}{mode}", state_mark(state), slot.name)
        }
        None if state != SlotState::Empty => format!("{} Recording", state_mark(state)),
        None if record_hint => "○ rec".to_owned(),
        None => String::new(),
    };
    let mut button = Button::new(RichText::new(text).color(Color32::WHITE)).truncate();
    if let Some(fill) = slot_fill(state, time) {
        button = button.fill(fill);
    }
    let hover = match slot {
        Some(slot) => format!(
            "{}: {}. Mode: {}. {}",
            slot.name,
            state_text(state),
            slot.mode.label(),
            if slot.clip.looped() {
                "Looped."
            } else {
                "One time."
            }
        ),
        None if record_hint => {
            "Empty slot. A click records MIDI from the next grid step. A second click ends the recording."
                .to_owned()
        }
        None => "Empty slot. A click stops the track. Right-click to load a file.".to_owned(),
    };
    let response = ui
        .add_sized([CELL_WIDTH, CELL_HEIGHT], button)
        .on_hover_text(hover);

    response.context_menu(|ui| {
        if let Some(slot) = slot {
            ui.label(RichText::new(&slot.name).strong());
            for mode in LaunchMode::ALL {
                if ui.radio(slot.mode == mode, mode.label()).clicked() {
                    actions.push(Action::SlotMode(track, scene, mode));
                    ui.close();
                }
            }
            let mut looped = slot.clip.looped();
            if ui.checkbox(&mut looped, "Loop").changed() {
                actions.push(Action::SlotLoop(track, scene, looped));
            }
            if slot.clip.midi().is_some()
                && ui
                    .button("Put on timeline (bar 1, 4 times)")
                    .on_hover_text("Copy the clip to the arrangement of the track")
                    .clicked()
            {
                actions.push(Action::PutOnTimeline(track, scene));
                ui.close();
            }
            ui.separator();
        } else if track_model.is_midi() && ui.button("Record here").clicked() {
            actions.push(Action::RecordSlot(track, scene));
            ui.close();
        }
        if slot.is_some()
            && ui
                .button("Edit clip…")
                .on_hover_text(
                    "Open the clip editor: the notes of a MIDI clip and the clip envelopes",
                )
                .clicked()
        {
            actions.push(Action::OpenEditor(ClipRef::Slot(track, scene)));
            ui.close();
        }
        if ui.button("Load file…").clicked() {
            actions.push(Action::OpenSlotDialog(track, scene));
            ui.close();
        }
        if slot.is_some() && ui.button("Clear slot").clicked() {
            actions.push(Action::ClearSlot(track, scene));
            ui.close();
        }
    });
    response
}

/// Give the state mark before a clip name.
fn state_mark(state: SlotState) -> &'static str {
    match state {
        SlotState::Empty => "",
        SlotState::Stopped => "▷",
        SlotState::Queued => "◌",
        SlotState::Playing => "▶",
        SlotState::Stopping => "■",
        SlotState::Recording => "●",
    }
}

/// Give the state of a slot for people.
fn state_text(state: SlotState) -> &'static str {
    match state {
        SlotState::Empty => "empty",
        SlotState::Stopped => "stopped",
        SlotState::Queued => "starts at the next grid step",
        SlotState::Playing => "playing",
        SlotState::Stopping => "stops at the next grid step",
        SlotState::Recording => "recording",
    }
}

/// Give the cell color of a slot state, or `None` for the default color.
///
/// A queued slot blinks: `time` (in seconds) selects the blink phase.
fn slot_fill(state: SlotState, time: f64) -> Option<Color32> {
    let blink_on = ((time / BLINK_SECONDS) as u64).is_multiple_of(2);
    match state {
        SlotState::Empty => None,
        SlotState::Stopped => Some(Color32::from_gray(75)),
        SlotState::Queued if blink_on => Some(Color32::from_rgb(170, 150, 40)),
        SlotState::Queued => Some(Color32::from_gray(75)),
        SlotState::Playing => Some(Color32::from_rgb(40, 140, 60)),
        SlotState::Stopping => Some(Color32::from_rgb(190, 110, 30)),
        SlotState::Recording => Some(Color32::from_rgb(180, 40, 40)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATES: [SlotState; 6] = [
        SlotState::Empty,
        SlotState::Stopped,
        SlotState::Queued,
        SlotState::Playing,
        SlotState::Stopping,
        SlotState::Recording,
    ];

    #[test]
    fn queued_slot_blinks() {
        let on = slot_fill(SlotState::Queued, 0.0);
        let off = slot_fill(SlotState::Queued, BLINK_SECONDS * 1.5);
        assert_ne!(on, off);
        assert_eq!(
            slot_fill(SlotState::Playing, 0.0),
            slot_fill(SlotState::Playing, 0.3)
        );
    }

    #[test]
    fn each_state_has_its_own_mark_and_color() {
        let marks: std::collections::HashSet<_> = STATES.into_iter().map(state_mark).collect();
        assert_eq!(marks.len(), STATES.len());
        let colors: std::collections::HashSet<_> =
            STATES.into_iter().map(|s| slot_fill(s, 0.0)).collect();
        assert_eq!(colors.len(), STATES.len());
    }

    #[test]
    fn slot_at_finds_the_cell() {
        let mut ui = SessionUi::default();
        let rect = Rect::from_min_size(eframe::egui::pos2(10.0, 10.0), vec2(100.0, 20.0));
        ui.slot_rects.push((rect, TrackId(3), 1));
        assert_eq!(
            ui.slot_at(eframe::egui::pos2(50.0, 20.0)),
            Some((TrackId(3), 1))
        );
        assert_eq!(ui.slot_at(eframe::egui::pos2(5.0, 5.0)), None);
    }
}
