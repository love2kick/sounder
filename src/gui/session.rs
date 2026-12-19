//! The Session view: a grid of clip slots. Tracks are columns, scenes are rows.
//! The first column has the scene buttons, so they are visible without a scroll.
//!
//! A full slot has two parts:
//!
//! - The launch button (the state mark on the left). A press sends a press to
//!   the engine, the release sends a release. Thus the gate and repeat launch
//!   modes work with the mouse.
//! - The clip name. A click selects the slot, a double-click opens the clip
//!   editor, a drag moves the clip to another slot (with Ctrl: copies it), a
//!   right-click opens the slot menu.
//!
//! A press on an empty slot stops the track. A MIDI track has an arm button
//! (●). A click on an empty slot of the armed MIDI track records into the
//! slot (after the count-in, if the transport stops). A second click ends the
//! recording. The slot shows the count-in beats and the recorded bars. A
//! double-click on an empty slot of a MIDI track makes an empty clip of one
//! bar: the second press of the double-click does not press the slot, and
//! the double-click cancels the recording that the first click started.
//!
//! A scene has the same two parts: the launch button launches the scene, the
//! name selects it (click), renames it (double-click), moves it (drag) and
//! opens the scene menu (right-click). The arrow keys select the scene above
//! or below, Enter launches the selected scene.
//!
//! A click on a track header selects the track. A right-click on it opens the
//! track menu. A right-click on the empty area adds a track.

use eframe::egui::{
    self, Button, Color32, ComboBox, DragValue, Key, Label, Pos2, Rect, Response, RichText,
    ScrollArea, Sense, Slider, Stroke, Ui, vec2,
};
use sounder_core::time::TimeSignature;
use sounder_engine::{ChannelTarget, LaunchMode, Quantization, TrackId};
use sounder_model::{
    ChainRef, FollowAction, FollowKind, Project, SceneModel, SlotState, TrackModel,
};

use super::actions::Action;
use super::menus;
use crate::controller::{ClipRef, Controller, LearnTarget, Place};
use crate::gui::info::Hint;

/// The width of a slot cell in points. Eight track columns and the scene
/// column fit a window of 1400 points with the browser open, and the track
/// header keeps room for the start of the name.
const CELL_WIDTH: f32 = 120.0;

/// The height of a slot cell in points. It leaves room for the note or step
/// picture under the clip name.
const CELL_HEIGHT: f32 = 30.0;

/// The width of the launch button of a full slot in points.
const LAUNCH_WIDTH: f32 = 24.0;

/// The height of the note or step picture at the bottom of a MIDI slot.
const PICTURE_HEIGHT: f32 = 5.0;

/// The time of one blink of a queued slot, in seconds.
const BLINK_SECONDS: f64 = 0.25;

/// The denominators of the time signature menu.
const DENOMINATORS: [u8; 4] = [2, 4, 8, 16];

/// A slot (track, scene index).
type Cell = (TrackId, usize);

/// The drag payload of a scene (scene index).
struct SceneDrag(usize);

/// The state of the Session view between frames.
#[derive(Default)]
pub struct SessionUi {
    /// The slot that the user holds down with the primary mouse button.
    held: Option<Cell>,
    /// The slot cells of the last frame, for a file drop on a slot.
    slot_rects: Vec<(Rect, TrackId, usize)>,
    /// The selected slot: the target of the slot keys.
    selected_slot: Option<Cell>,
    /// The scene of the open scene settings window.
    scene_window: Option<usize>,
    /// The slot of the open clip launch window.
    launch_window: Option<Cell>,
    /// The track whose header the grid scrolls into view in the next frame.
    scroll_to: Option<TrackId>,
    /// The selected track of this frame, or the armed track without a selection.
    selected_track: Option<TrackId>,
    /// The empty slot that the last press hit, for the double-click.
    empty_press: Option<Cell>,
    /// The empty slot and the time of the last release on it. A press on the
    /// same slot soon after is the second click of a double-click.
    empty_release: Option<(Cell, f64)>,
    /// The press of an empty slot of an unarmed MIDI track and its time. Its
    /// stop of the track waits for the double-click time: a double-click
    /// makes a clip and does not stop the track.
    pending_stop: Option<(Cell, f64)>,
    /// Tells if the computer keyboard piano plays notes: W is then a note, not the warp key.
    pub keyboard_piano: bool,
    /// The height of a track header in the last frame: a header out of view
    /// keeps this place.
    header_height: f32,
}

impl SessionUi {
    /// Give the slot (track, scene index) under a window position, or `None`.
    pub fn slot_at(&self, position: egui::Pos2) -> Option<Cell> {
        self.slot_rects
            .iter()
            .find(|(rect, ..)| rect.contains(position))
            .map(|&(_, track, scene)| (track, scene))
    }

    /// Scroll the grid so that the header of `track` is visible in the next frame.
    pub fn scroll_to(&mut self, track: TrackId) {
        self.scroll_to = Some(track);
    }

    /// Tell if a slot is selected: then the Delete key clears it, not the track.
    pub fn has_selected_slot(&self) -> bool {
        self.selected_slot.is_some()
    }
}

/// Show the toolbar, the grid and the settings windows. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut SessionUi,
    selected: Option<TrackId>,
    actions: &mut Vec<Action>,
) {
    // Without a selection the device panel shows the armed track: the hint follows it.
    state.selected_track = selected.or_else(|| controller.armed_track());
    // A slot that is now empty or gone is not selected.
    state.selected_slot = state
        .selected_slot
        .filter(|&(track, scene)| controller.project().slot(track, scene).is_some());
    toolbar(ui, controller, actions);
    ui.separator();

    if let Some(hint) = empty_hint(controller.project()) {
        ui.weak(hint);
    }

    state.slot_rects.clear();
    let mut down_now = None;

    // A solid scroll bar: a person sees that more tracks are to the right.
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // The background takes the right-clicks on the empty area. The
            // grid cells are on top of it.
            let view = ui.clip_rect();
            let background = menus::clickable(ui, "session background", |ui| {
                ui.set_min_size(ui.available_size());
                grid(ui, controller, state, selected, &mut down_now, actions);
            });
            super::browser::accept_drop(ui, &background, controller, Place::NewTrack, actions);
            background.context_menu(|ui| menus::add_menu(ui, controller, actions));
            // The free area under the grid and right of it: the scope above
            // covers the grid only (D57).
            let grid_rect = background.rect;
            let free = [
                Rect::from_min_max(Pos2::new(view.left(), grid_rect.bottom()), view.max),
                Rect::from_min_max(
                    Pos2::new(grid_rect.right(), view.top()),
                    Pos2::new(view.right(), grid_rect.bottom()),
                ),
            ];
            for (index, rect) in free.into_iter().enumerate() {
                if rect.width() < 1.0 || rect.height() < 1.0 {
                    continue;
                }
                let area = ui.interact(
                    rect,
                    egui::Id::unique(("session free area", index)),
                    Sense::click(),
                );
                super::browser::accept_drop(ui, &area, controller, Place::NewTrack, actions);
                area.context_menu(|ui| menus::add_menu(ui, controller, actions));
            }
        });

    // A single press of an empty slot of an unarmed MIDI track stops the
    // track when no second press came in the double-click time.
    let now = ui.input(|input| input.time);
    let double_click = ui.ctx().options(|o| o.input_options.max_double_click_delay);
    if let Some(((track, scene), at)) = state.pending_stop {
        if now - at > double_click {
            state.pending_stop = None;
            actions.push(Action::PressSlot(track, scene));
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(double_click));
        }
    }

    // The release of the slot that the user held: the gate and repeat modes need it.
    if state.held != down_now
        && let Some((track, scene)) = state.held
    {
        actions.push(Action::ReleaseSlot(track, scene));
        if state.empty_press == Some((track, scene)) {
            state.empty_release = Some(((track, scene), ui.input(|input| input.time)));
        }
    }
    state.held = down_now;

    keys(ui, controller, state, actions);
    scene_window(ui.ctx(), controller, state, actions);
    launch_window(ui.ctx(), controller, state, actions);
}

/// Show the grid: the track headers, the scene buttons, the slots and the stop
/// buttons. Set `down_now` to the slot that the primary button holds.
fn grid(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut SessionUi,
    selected: Option<TrackId>,
    down_now: &mut Option<Cell>,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let time = ui.input(|input| input.time);
    let primary_down = ui.input(|input| input.pointer.primary_down());
    let double_click = ui.ctx().options(|o| o.input_options.max_double_click_delay);
    // The routing scan of each track once for each frame, not once for each slot.
    let shown: Vec<&TrackModel> = project
        .tracks()
        .iter()
        .filter(|t| !project.is_hidden(t.id))
        .collect();
    egui::Grid::new("session_grid")
        .spacing(vec2(4.0, 4.0))
        .show(ui, |ui| {
            ui.label(RichText::new("Scenes").strong());
            let view = ui.clip_rect();
            for (index, track) in project.tracks().iter().enumerate() {
                if !shown.iter().any(|t| t.id == track.id) {
                    continue;
                }
                // A header out of view keeps its place: its width is the
                // width of the column, so the grid keeps the column widths.
                // Before the first header shows, a usual header height.
                let height = if state.header_height > 0.0 {
                    state.header_height
                } else {
                    24.0
                };
                let place = egui::Rect::from_min_size(ui.cursor().min, vec2(CELL_WIDTH, height));
                let is_selected = selected == Some(track.id);
                let header = if ui.is_rect_visible(place) {
                    let header = track_header(ui, controller, track, index, is_selected, actions);
                    state.header_height = header.rect.height();
                    header
                } else {
                    ui.allocate_exact_size(place.size(), Sense::hover()).1
                };
                if state.scroll_to == Some(track.id) {
                    header.scroll_to_me(None);
                    state.scroll_to = None;
                }
            }
            ui.end_row();

            for (scene, scene_model) in project.scenes().iter().enumerate() {
                // A row out of view keeps its height with one empty cell: the
                // grid takes the column widths from the other rows. A big
                // grid costs only the rows that show.
                let top = ui.cursor().min.y;
                let held_here = state.held.is_some_and(|(_, row)| row == scene);
                if (top > view.bottom() || top + CELL_HEIGHT < view.top()) && !held_here {
                    ui.allocate_exact_size(vec2(1.0, CELL_HEIGHT), Sense::hover());
                    ui.end_row();
                    continue;
                }
                scene_cell(ui, controller, scene, scene_model, time, state, actions);
                for &track in &shown {
                    let cell = (track.id, scene);
                    // The slots right of the view: nothing of the row shows there.
                    if ui.cursor().min.x > view.right() && state.held != Some(cell) {
                        break;
                    }
                    // A slot out of view keeps its place and skips its
                    // texts and widgets: a big grid costs only what shows.
                    let place =
                        egui::Rect::from_min_size(ui.cursor().min, vec2(CELL_WIDTH, CELL_HEIGHT));
                    if !ui.is_rect_visible(place) && state.held != Some(cell) {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(CELL_WIDTH, CELL_HEIGHT), Sense::hover());
                        state.slot_rects.push((rect, track.id, scene));
                        continue;
                    }
                    let (press, rect) =
                        slot_cell(ui, controller, track, scene, time, state, actions);
                    if press.is_pointer_button_down_on() && primary_down {
                        *down_now = Some(cell);
                        if state.held != Some(cell) {
                            let empty = project.slot(track.id, scene).is_none();
                            // The second press of a double-click on an empty
                            // slot does not press it: the double-click makes a clip.
                            let second = empty
                                && state.empty_release.is_some_and(|(last, at)| {
                                    last == cell && time - at <= double_click
                                });
                            let waits = empty && track.is_midi() && !track.armed;
                            if second {
                                state.pending_stop = None;
                            } else if waits {
                                state.pending_stop = Some((cell, time));
                            } else {
                                actions.push(press_action(controller, track, scene));
                            }
                            state.empty_press = empty.then_some(cell);
                        }
                    }
                    state.slot_rects.push((rect, track.id, scene));
                }
                ui.end_row();
            }

            if !project.scenes().is_empty() {
                ui.label("Stop clip");
                for &track in &shown {
                    if ui.cursor().min.x > view.right() {
                        break;
                    }
                    if ui
                        .add_sized([CELL_WIDTH, CELL_HEIGHT], Button::new("■"))
                        .hint("Stop the session clip of this track at the next grid step")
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
        let label = ui.label("Launch grid");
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
            })
            .response
            .labelled_by(label.id);
        if ui
            .button("■ Stop all clips")
            .hint("Stop the session clips of all tracks at the next grid step")
            .clicked()
        {
            actions.push(Action::StopClips(None));
        }
        let off = controller.is_off_arrangement();
        let back = Button::new("Back to arrangement").selected(off);
        if ui
            .add_enabled(off, back)
            .why("Back to arrangement: the arrangement plays already")
            .hint("Stop all session clips and play the arrangement clips again")
            .clicked()
        {
            actions.push(Action::BackToArrangement);
        }
        let recording = controller.is_arrangement_recording();
        if ui
            .add(Button::new("● Record to the arrangement").selected(recording))
            .hint(
                "Record the clips that you launch into the arrangement (Ctrl+R). \
                 Click again to stop the recording.",
            )
            .clicked()
        {
            actions.push(Action::ArrangementRecord(!recording));
        }
        if ui.button("+ Scene").clicked() {
            actions.push(Action::AddScene);
        }
        if ui
            .button("Capture scene")
            .hint(
                "Capture and insert scene: a new scene below the selected scene gets the clips that play now",
            )
            .clicked()
        {
            actions.push(Action::CaptureScene);
        }
        ui.menu_button("Scene keys", |ui| scene_keys_menu(ui, controller, actions))
            .response
            .hint("The keys and the MIDI buttons for the scene launch and the scene selection");
        ui.separator();
        ui.menu_button("+ Track", |ui| menus::add_menu(ui, controller, actions))
            .response
            .hint("Add an audio track, a MIDI track or a return track. Right-click the empty area for the same menu.");
    });
}

/// Show the scene keys and the MIDI learn items for the scene buttons.
fn scene_keys_menu(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    ui.label("Up and Down: select the scene above or below.");
    ui.label("Enter: launch the selected scene.");
    ui.separator();
    let targets = [
        (
            LearnTarget::LaunchSelectedScene,
            "MIDI learn: launch the selected scene",
        ),
        (LearnTarget::SceneUp, "MIDI learn: scene up"),
        (LearnTarget::SceneDown, "MIDI learn: scene down"),
    ];
    for (target, text) in targets {
        learn_items(ui, controller, target, text, actions);
    }
}

/// Show a MIDI learn item for a target, and an item that removes its connection.
pub(super) fn learn_items(
    ui: &mut Ui,
    controller: &Controller,
    target: LearnTarget,
    text: &str,
    actions: &mut Vec<Action>,
) {
    let waiting = controller.learn_waiting() == Some(target);
    let text = if waiting {
        format!("{text} (press a MIDI button…)")
    } else {
        text.to_owned()
    };
    if ui.button(text).clicked() {
        actions.push(Action::Learn(target));
        ui.close();
    }
    if controller.learned().iter().any(|(_, t)| *t == target)
        && ui.button("Remove the MIDI connection").clicked()
    {
        actions.push(Action::ForgetLearn(target));
        ui.close();
    }
    super::params::key_items(ui, controller, target, actions);
}

/// The keys of the Session view: scene selection, scene launch and the
/// selected slot (copy, paste, duplicate, clear, W for warp).
fn keys(ui: &Ui, controller: &Controller, state: &SessionUi, actions: &mut Vec<Action>) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    // W turns warp of the audio clip of the selected slot on or off. The
    // computer keyboard piano plays W as a note.
    if !state.keyboard_piano
        && ui.input(|i| !i.modifiers.any() && i.key_pressed(Key::W))
        && let Some((track, scene)) = state.selected_slot
        && let Some(audio) = controller
            .project()
            .slot(track, scene)
            .and_then(|s| s.clip.audio())
    {
        let clip = ClipRef::Slot(track, scene);
        actions.push(super::audio_panel::warp_action(clip, audio.warp.is_none()));
    }
    let (up, down, enter, copy, paste, duplicate, delete) = ui.input(|input| {
        let command = input.modifiers.command;
        let plain = !input.modifiers.any();
        (
            plain && input.key_pressed(Key::ArrowUp),
            plain && input.key_pressed(Key::ArrowDown),
            plain && input.key_pressed(Key::Enter),
            command && input.key_pressed(Key::C),
            command && input.key_pressed(Key::V),
            command && input.key_pressed(Key::D),
            input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace),
        )
    });
    if up {
        actions.push(Action::MoveSceneSelection(-1));
    }
    if down {
        actions.push(Action::MoveSceneSelection(1));
    }
    if enter {
        actions.push(Action::LaunchSelectedScene);
    }
    let Some((track, scene)) = state.selected_slot else {
        return;
    };
    if copy {
        actions.push(Action::CopySlot(track, scene));
    }
    if paste {
        actions.push(Action::PasteSlot(track, scene));
    }
    if duplicate {
        actions.push(Action::DuplicateSlot(track, scene));
    }
    if delete {
        actions.push(Action::ClearSlot(track, scene));
    }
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

/// Show the button of a scene with its color, state and menu.
fn scene_cell(
    ui: &mut Ui,
    controller: &Controller,
    scene: usize,
    model: &SceneModel,
    time: f64,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let status = controller.scene_status();
    let selected = controller.selected_scene() == scene;
    let (mark, fill) = if status.queued == Some(scene) {
        ("◌", slot_fill(SlotState::Queued, time))
    } else if status.playing == Some(scene) {
        ("▶", slot_fill(SlotState::Playing, time))
    } else {
        ("▷", None)
    };
    // The tempo and the meter of the launch come before the name: a person
    // sees them without a hover, also when the name is cut.
    let mut label = format!("{}", scene + 1);
    if let Some(tempo) = model.tempo {
        label.push_str(&format!(" {}", trim_tempo(tempo)));
    }
    if let Some(signature) = model.time_signature() {
        label.push_str(&format!(
            " {}/{}",
            signature.numerator(),
            signature.denominator()
        ));
    }
    if model.tempo.is_some() || model.signature.is_some() {
        label.push_str(" ·");
    }
    label.push_str(&format!(" {}", model.name));
    if model.follow.is_some() {
        label.push_str(" ⚙");
    }
    let mut launch = Button::new(mark);
    let mut name = Button::new(label)
        .truncate()
        .selected(selected)
        .sense(Sense::click_and_drag());
    if let Some(fill) = fill {
        launch = launch.fill(fill);
        name = name.fill(fill);
    }
    let (launch, name) = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let (bar, _) = ui.allocate_exact_size(vec2(4.0, CELL_HEIGHT), Sense::hover());
            if let Some(color) = model.color {
                let color = menus::TRACK_COLORS[usize::from(color) % menus::TRACK_COLORS.len()];
                ui.painter().rect_filled(bar, 0.0, color);
            }
            let launch = ui
                .add_sized([LAUNCH_WIDTH, CELL_HEIGHT], launch)
                .hint("Launch all clips of the scene. A track with an empty slot stops.");
            let name = ui
                .add_sized([CELL_WIDTH - LAUNCH_WIDTH - 8.0, CELL_HEIGHT], name)
                .hint(scene_hover(controller, model));
            (launch, name)
        })
        .inner;
    if launch.clicked() {
        actions.push(Action::LaunchScene(scene));
    }
    if name.double_clicked() {
        actions.push(Action::OpenSceneRename(scene));
    } else if name.clicked() {
        actions.push(Action::SelectScene(scene));
    }
    name.dnd_set_drag_payload(SceneDrag(scene));
    let whole = launch.union(name);
    if let Some(from) = super::dnd::take::<SceneDrag>(&whole) {
        actions.push(Action::MoveScene(from.0, scene));
    }
    if whole.dnd_hover_payload::<SceneDrag>().is_some() {
        ui.painter().rect_stroke(
            whole.rect,
            2.0,
            Stroke::new(2.0, Color32::LIGHT_BLUE),
            egui::StrokeKind::Inside,
        );
    }
    whole.context_menu(|ui| scene_menu(ui, controller, scene, model, state, actions));
}

/// Give a tempo for a scene button: no decimals for a whole number.
fn trim_tempo(tempo: f64) -> String {
    if tempo.fract() == 0.0 {
        format!("{tempo:.0}")
    } else {
        format!("{tempo:.1}")
    }
}

/// Give the hover text of a scene button: the settings of the scene.
fn scene_hover(controller: &Controller, model: &SceneModel) -> String {
    let mut text = format!(
        "{}. A click selects the scene, a double-click renames it, a drag moves it. Right-click for the scene menu.",
        model.name
    );
    if let Some(tempo) = model.tempo {
        text.push_str(&format!("\nTempo: {tempo} BPM."));
    }
    if let Some(signature) = model.time_signature() {
        text.push_str(&format!(
            "\nTime signature: {}/{}.",
            signature.numerator(),
            signature.denominator()
        ));
    }
    if let Some(follow) = &model.follow {
        let signature = controller.settings().time_signature;
        text.push_str(&format!(
            "\nFollow action: {}.",
            crate::views::follow_text(follow, signature)
        ));
    }
    text
}

/// Show the menu of a scene.
fn scene_menu(
    ui: &mut Ui,
    controller: &Controller,
    scene: usize,
    model: &SceneModel,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(format!("Scene {} {}", scene + 1, model.name)).strong());
    let count = controller.project().scenes().len();
    let mut item = |ui: &mut Ui, enabled: bool, text: &str, action: Action| {
        if ui.add_enabled(enabled, Button::new(text)).clicked() {
            actions.push(action);
            ui.close();
        }
    };
    item(ui, true, "Launch", Action::LaunchScene(scene));
    item(ui, true, "Select", Action::SelectScene(scene));
    let full: Vec<(TrackId, usize)> = controller
        .project()
        .tracks()
        .iter()
        .filter(|t| controller.project().slot(t.id, scene).is_some())
        .map(|t| (t.id, scene))
        .collect();
    item(
        ui,
        !full.is_empty(),
        "Copy to the arrangement at the play head",
        Action::CopyToArrangement(full),
    );
    ui.separator();
    item(ui, true, "Insert scene above", Action::InsertScene(scene));
    item(
        ui,
        true,
        "Insert scene below",
        Action::InsertScene(scene + 1),
    );
    item(ui, true, "Duplicate scene", Action::DuplicateScene(scene));
    item(
        ui,
        scene > 0,
        "Move up",
        Action::MoveScene(scene, scene.saturating_sub(1)),
    );
    item(
        ui,
        scene + 1 < count,
        "Move down",
        Action::MoveScene(scene, scene + 1),
    );
    item(ui, true, "Rename…", Action::OpenSceneRename(scene));
    ui.menu_button("Color", |ui| {
        menus::color_items(
            ui,
            model.color,
            "No color",
            |color| Action::SceneColor(scene, color),
            actions,
        );
    });
    if ui
        .button("Tempo, time signature and follow action…")
        .clicked()
    {
        state.scene_window = Some(scene);
        ui.close();
    }
    learn_items(
        ui,
        controller,
        LearnTarget::LaunchScene(scene),
        "MIDI learn: launch this scene",
        actions,
    );
    ui.separator();
    if ui.button("Remove scene").clicked() {
        actions.push(Action::RemoveScene(scene));
        ui.close();
    }
}

/// Show the header of a track: the color, the arm button and the name, with the track menu.
/// A selected header has the track color as its background. Give the response of the header.
fn track_header(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    index: usize,
    selected: bool,
    actions: &mut Vec<Action>,
) -> Response {
    let off = controller
        .lane_status(track.id)
        .is_some_and(|lane| !lane.arrangement);
    let mut text = RichText::new(format!("{} {}", track.id, track.name)).strong();
    if off {
        text = text.color(Color32::from_rgb(255, 170, 60));
    }
    let color = menus::track_color(track, index);
    let hover = if off {
        "A session clip took this track. The arrangement clip does not play."
    } else {
        "The track plays its arrangement clip."
    };
    let response = menus::clickable(ui, ("session header", track.id.0), |ui| {
        let frame = if selected {
            egui::Frame::new()
                .fill(color.gamma_multiply(0.45))
                .stroke(egui::Stroke::new(1.5, color))
                .corner_radius(3.0)
        } else {
            egui::Frame::new()
        };
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_width(CELL_WIDTH - 2.0);
                let (bar, _) = ui.allocate_exact_size(vec2(4.0, 16.0), Sense::hover());
                ui.painter().rect_filled(bar, 0.0, color);
                super::mixer::drag_handle(ui, controller, track, actions);
                if track.routing.group {
                    let fold = if track.routing.folded { "▸" } else { "▾" };
                    if ui
                        .small_button(fold)
                        .hint("Fold or unfold the tracks of the group")
                        .clicked()
                    {
                        actions.push(Action::Routing(super::actions::RoutingAction::Fold(
                            track.id,
                            !track.routing.folded,
                        )));
                    }
                }
                header_contents(ui, controller, track, text, hover, actions);
            });
        });
    });
    if response.clicked() {
        actions.push(Action::SelectTrack(track.id));
    }
    response.context_menu(|ui| menus::track_menu(ui, controller, track, actions));
    super::devices::accept_device_drop(
        ui,
        &response,
        controller,
        ChannelTarget::Track(track.id),
        actions,
    );
    super::mixer::accept_track_drop(ui, &response, index, actions);
    response
}

/// Show the arm button of a MIDI track and the name of a track.
fn header_contents(
    ui: &mut Ui,
    controller: &Controller,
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
            .hint("Arm: the track records its MIDI input. Ctrl+click arms more than one track.")
            .clicked()
        {
            actions.push(super::routing::arm_action(ui, track));
        }
        sounder_ui::widgets::activity_dot(ui, controller.midi_activity(track.id))
            .hint("MIDI activity: lights up when a note starts");
    }
    // A selectable label takes the clicks: the header background must get them.
    ui.add(Label::new(text).truncate().selectable(false))
        .hint(hover);
}

/// Give the hint of a Session view without tracks or without scenes, or `None`.
///
/// Files that open at the start make tracks with clips on the timeline, but no
/// scene: then the hint names the scene key and the Arrangement view.
fn empty_hint(project: &Project) -> Option<&'static str> {
    match (project.tracks().is_empty(), project.scenes().is_empty()) {
        (true, true) => Some(
            "No tracks or scenes. Ctrl+Shift+T adds a MIDI track, Ctrl+T an audio track, \
             Ctrl+I loads files, Ctrl+Shift+I adds a scene.",
        ),
        (true, false) => Some(
            "No tracks. Ctrl+Shift+T adds a MIDI track, Ctrl+T an audio track, Ctrl+I loads files.",
        ),
        (false, true) => Some(
            "No scenes: the clips are on the timeline of the Arrangement view (Tab). \
             Ctrl+Shift+I adds a scene with slots for clips.",
        ),
        (false, false) => None,
    }
}

/// Show one slot cell with its menu. Give the response that presses the slot
/// (the launch button of a full slot, the full cell of an empty slot) and the
/// rectangle of the cell.
fn slot_cell(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    scene: usize,
    time: f64,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) -> (Response, Rect) {
    let track = track_model.id;
    let cell = (track, scene);
    let slot = controller.project().slot(track, scene);
    let slot_state = controller.slot_state(track, scene);
    let fill = match (slot_state, slot.and_then(|s| s.color)) {
        (SlotState::Stopped, Some(color)) => Some(super::menus::clip_fill(color)),
        _ => slot_fill(slot_state, time),
    };
    let (press, area) = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            match slot {
                Some(slot) => {
                    let mut launch = Button::new(RichText::new(state_mark(slot_state)).color(Color32::WHITE));
                    let mut name = Button::new(slot_label(slot, ui.style()))
                        .truncate()
                        .sense(Sense::click_and_drag());
                    if let Some(fill) = fill {
                        launch = launch.fill(fill);
                        name = name.fill(fill);
                    }
                    if state.selected_slot == Some(cell) {
                        name = name.stroke(Stroke::new(2.0, Color32::WHITE));
                    }
                    let press = ui
                        .add_sized([LAUNCH_WIDTH, CELL_HEIGHT], launch)
                        .hint(launch_hover(slot_state));
                    let name = ui.add_sized([CELL_WIDTH - LAUNCH_WIDTH - 2.0, CELL_HEIGHT], name);
                    // The render state only for the slot under the pointer.
                    let render = slot
                        .clip
                        .audio()
                        .filter(|_| name.hovered())
                        .map(|audio| {
                            super::audio_panel::render_state(
                                controller,
                                ClipRef::Slot(track, scene),
                                audio,
                            )
                        })
                        .unwrap_or_default();
                    let name = name.hint_with(|| slot_hover(slot, slot_state, render));
                    if let sounder_model::SlotClip::Midi(midi) = &slot.clip {
                        let pads = controller.pad_notes(track);
                        let picture = Rect::from_min_max(
                            egui::pos2(name.rect.left() + 4.0, name.rect.bottom() - PICTURE_HEIGHT - 2.0),
                            egui::pos2(name.rect.right() - 4.0, name.rect.bottom() - 2.0),
                        );
                        super::drums::clip_picture(
                            ui.painter(),
                            picture,
                            midi,
                            pads.as_ref(),
                            Color32::from_white_alpha(110),
                        );
                    }
                    (press, Some(name))
                }
                None => {
                    let button = empty_slot_button(controller, track_model, scene, slot_state, state, fill);
                    let hover = if !track_model.is_midi() {
                        "Empty slot. A click stops the track. Drag a clip here, or right-click to load a file."
                    } else if track_model.armed {
                        "Empty slot. A click records MIDI from the next grid step (after the count-in from stop). A second click ends the recording. A double-click makes an empty clip."
                    } else {
                        "Empty slot. A double-click makes an empty MIDI clip of one bar. A click stops the track. Right-click for more."
                    };
                    let press = ui
                        .add_sized([CELL_WIDTH, CELL_HEIGHT], button)
                        .hint(hover);
                    if press.double_clicked() && track_model.is_midi() {
                        if track_model.armed {
                            actions.push(Action::CancelSlotRecord(track));
                        }
                        actions.push(Action::InsertMidiClip(track, scene));
                        actions.push(Action::OpenEditor(ClipRef::Slot(track, scene)));
                        state.selected_slot = Some(cell);
                    }
                    (press, None)
                }
            }
        })
        .inner;

    let whole = area
        .as_ref()
        .map_or_else(|| press.clone(), |name| press.union(name.clone()));
    if let Some(name) = &area {
        if name.double_clicked() {
            actions.push(Action::OpenEditor(ClipRef::Slot(track, scene)));
        } else if name.clicked() {
            state.selected_slot = Some(cell);
            actions.push(Action::SelectClip(ClipRef::Slot(track, scene)));
        }
        name.dnd_set_drag_payload(cell);
    }
    if let Some(from) = super::dnd::take::<Cell>(&whole) {
        let copy = ui.input(|input| input.modifiers.command);
        actions.push(Action::MoveSlot(*from, cell, copy));
        state.selected_slot = Some(cell);
    }
    if whole.dnd_hover_payload::<Cell>().is_some() {
        ui.painter().rect_stroke(
            whole.rect,
            2.0,
            Stroke::new(2.0, Color32::LIGHT_BLUE),
            egui::StrokeKind::Inside,
        );
    }
    super::browser::accept_drop(ui, &whole, controller, Place::Slot(track, scene), actions);
    // A device dropped on a slot goes to the end of the device chain of its track.
    super::dnd::device_target(
        ui,
        &whole,
        controller,
        ChainRef::Channel(ChannelTarget::Track(track)),
        None,
        actions,
    );
    whole.context_menu(|ui| slot_menu(ui, controller, track_model, scene, state, actions));
    (press, whole.rect)
}

/// Give the label of a slot button: the name with its launch mode mark, and
/// a small "W" first for a warped audio clip (it follows the project tempo).
/// The "W" is grey for a clip that streams from disk.
fn slot_label(slot: &sounder_model::SlotModel, style: &egui::Style) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = egui::TextStyle::Button.resolve(style);
    if let Some(audio) = slot.clip.audio().filter(|a| a.warp.is_some()) {
        let small = egui::FontId::proportional(font.size * 0.75);
        let alpha = if streams_with_warp(audio) { 80 } else { 170 };
        job.append(
            "W ",
            0.0,
            egui::TextFormat::simple(small, Color32::from_white_alpha(alpha)),
        );
    }
    // An audio slot of an opened project is grey until its audio comes.
    let loading = slot
        .clip
        .audio()
        .is_some_and(|a| a.clip.source.is_placeholder());
    let color = if loading {
        Color32::from_white_alpha(110)
    } else {
        Color32::WHITE
    };
    job.append(&slot_name(slot), 0.0, egui::TextFormat::simple(font, color));
    job
}

/// Tell if `audio` has warp and streams from disk: it gets no render and
/// plays a real-time stretch of less quality.
pub(super) fn streams_with_warp(audio: &sounder_model::AudioTimelineClip) -> bool {
    audio.warp.is_some() && matches!(audio.clip.source, sounder_model::ClipSource::Stream(_))
}

/// The hover text of a warped clip that streams from disk.
pub(super) const STREAM_WARP_HINT: &str = "Warp needs a clip in memory for the best sound: this clip streams from disk and plays a real-time stretch.";

/// Draw the small "W" of a warped audio clip with its top right corner at
/// `corner`: the clip follows the project tempo.
pub(super) fn warp_mark(painter: &egui::Painter, corner: egui::Pos2, color: Color32) {
    painter.text(
        corner,
        egui::Align2::RIGHT_TOP,
        "W",
        egui::FontId::proportional(9.0),
        color,
    );
}

/// Make the button of an empty slot. It shows the state of a recording: the
/// count-in beats ("3…"), the wait for the grid, the recorded bars ("● 3
/// bars"). An armed MIDI track shows "○ rec". The first slot of the selected
/// MIDI track without clips shows how to make a clip ("2×" is a double-click:
/// the full text is too long for the cell).
fn empty_slot_button<'a>(
    controller: &Controller,
    track: &TrackModel,
    scene: usize,
    slot_state: SlotState,
    state: &SessionUi,
    fill: Option<Color32>,
) -> Button<'a> {
    let beats = controller.count_in_beats();
    let text = match slot_state {
        SlotState::Recording => {
            let bar = f64::from(controller.settings().time_signature.ticks_per_bar());
            let length = controller.slot_record_length(track.id).unwrap_or(0.0);
            record_bars_text(length, bar)
        }
        SlotState::Queued if beats > 0 => format!("{beats}…"),
        SlotState::Queued => "◌ Record at grid".to_owned(),
        _ => String::new(),
    };
    let first_hint = text.is_empty()
        && scene == 0
        && track.is_midi()
        && state.selected_track == Some(track.id)
        && track.slots.iter().all(Option::is_none);
    let text = if !text.is_empty() {
        RichText::new(text).color(Color32::WHITE)
    } else if first_hint && track.armed {
        RichText::new("○ rec · 2×: new clip").weak().small()
    } else if first_hint {
        RichText::new("Double-click: new clip").weak().small()
    } else if track.armed && track.is_midi() {
        RichText::new("○ rec").color(Color32::WHITE)
    } else {
        RichText::new("")
    };
    let mut button = Button::new(text).truncate();
    if let Some(fill) = fill {
        button = button.fill(fill);
    }
    button
}

/// Give the text of a slot recording of `length` ticks: the bar that records, "● 3 bars".
fn record_bars_text(length: f64, bar: f64) -> String {
    let bars = (length / bar).floor() as u64 + 1;
    if bars == 1 {
        "● 1 bar".to_owned()
    } else {
        format!("● {bars} bars")
    }
}

/// Give the name of a slot with its launch mode mark.
fn slot_name(slot: &sounder_model::SlotModel) -> String {
    let mode = match slot.mode {
        LaunchMode::Trigger => "",
        LaunchMode::Gate => " [G]",
        LaunchMode::Toggle => " [T]",
        LaunchMode::Repeat => " [R]",
    };
    let follow = if slot.launch.follow.is_some() {
        " ↻"
    } else {
        ""
    };
    format!("{}{mode}{follow}", slot.name)
}

/// Give the hover text of the launch button of a full slot.
fn launch_hover(state: SlotState) -> String {
    format!("Launch the clip. The clip is {}.", state_text(state))
}

/// Give the hover text of the clip name of a full slot.
fn slot_hover(
    slot: &sounder_model::SlotModel,
    state: SlotState,
    rendering: super::audio_panel::RenderState,
) -> String {
    let warp = slot
        .clip
        .audio()
        .map(|a| {
            let stream = if streams_with_warp(a) {
                format!(" {STREAM_WARP_HINT}")
            } else if matches!(a.clip.source, sounder_model::ClipSource::Stream(_)) {
                " The clip streams from disk.".to_owned()
            } else {
                String::new()
            };
            format!(" {}.{stream}", super::audio_panel::warp_line(a, rendering))
        })
        .unwrap_or_default();
    format!(
        "{}: {}. Mode: {}. {}{warp} A click selects the clip, a double-click edits it, a drag moves it (Ctrl+drag copies it).",
        slot.name,
        state_text(state),
        slot.mode.label(),
        if slot.clip.looped() {
            "Looped."
        } else {
            "One time."
        }
    )
}

/// Show the menu of a slot: launch mode, loop, launch settings, copy and paste, load and clear.
fn slot_menu(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    scene: usize,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let track = track_model.id;
    let slot = controller.project().slot(track, scene);
    if let Some(slot) = slot {
        ui.label(RichText::new(&slot.name).strong());
        menus::ask_agent_item(
            ui,
            crate::mcp::companion::AskTarget::Clip(ClipRef::Slot(track, scene)),
            actions,
        );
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
        if ui
            .button("Launch settings…")
            .hint("Launch grid, legato, velocity and follow action of the clip")
            .clicked()
        {
            state.launch_window = Some((track, scene));
            ui.close();
        }
        learn_items(
            ui,
            controller,
            LearnTarget::LaunchSlot(track, scene),
            "MIDI learn: launch this slot",
            actions,
        );
        if matches!(slot.clip, sounder_model::SlotClip::Midi(_)) {
            super::menus::freeze_clip_item(ui, controller, track, actions);
        }
        if let Some(audio) = slot.clip.audio() {
            let on = audio.warp.is_none();
            let text = if on { "Warp on" } else { "Warp off" };
            if ui.add(Button::new(text).shortcut_text("W")).clicked() {
                actions.push(super::audio_panel::warp_action(
                    ClipRef::Slot(track, scene),
                    on,
                ));
                ui.close();
            }
            if ui
                .add(Button::new("Open in the Clip tab").shortcut_text("Ctrl+Shift+W"))
                .clicked()
            {
                actions.push(Action::OpenEditor(ClipRef::Slot(track, scene)));
                ui.close();
            }
        }
        if ui
            .button("Copy to the arrangement at the play head")
            .hint("Put one pass of the clip on the timeline of the track, at the play position")
            .clicked()
        {
            actions.push(Action::CopyToArrangement(vec![(track, scene)]));
            ui.close();
        }
        if slot.clip.midi().is_some()
            && ui
                .button("Put on timeline (bar 1, 4 times)")
                .hint("Copy the clip to the arrangement of the track")
                .clicked()
        {
            actions.push(Action::PutOnTimeline(track, scene));
            ui.close();
        }
        ui.separator();
        let mut item = |ui: &mut Ui, text: &str, keys: &str, action: Action| {
            if ui.add(Button::new(text).shortcut_text(keys)).clicked() {
                actions.push(action);
                ui.close();
            }
        };
        item(ui, "Copy", "Ctrl+C", Action::CopySlot(track, scene));
        item(
            ui,
            "Duplicate",
            "Ctrl+D",
            Action::DuplicateSlot(track, scene),
        );
    } else if track_model.is_midi() {
        if ui.button("Record here").clicked() {
            actions.push(Action::RecordSlot(track, scene));
            ui.close();
        }
        if ui.button("Insert MIDI clip").clicked() {
            actions.push(Action::InsertMidiClip(track, scene));
            actions.push(Action::OpenEditor(ClipRef::Slot(track, scene)));
            ui.close();
        }
        if ui
            .button("Capture MIDI here")
            .hint("Make a clip of the notes that the armed track played while the transport ran")
            .clicked()
        {
            actions.push(Action::CaptureMidiToSlot(track, scene));
            actions.push(Action::OpenEditor(ClipRef::Slot(track, scene)));
            ui.close();
        }
    }
    if ui
        .add_enabled(
            controller.has_slot_clipboard(),
            Button::new("Paste").shortcut_text("Ctrl+V"),
        )
        .why("Paste: no clip is copied. Copy a clip first (Ctrl+C)")
        .clicked()
    {
        actions.push(Action::PasteSlot(track, scene));
        ui.close();
    }
    if slot.is_some()
        && ui
            .button("Edit clip…")
            .hint("Open the clip editor: the notes of a MIDI clip and the clip envelopes")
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
}

/// Show the window with the tempo, the time signature and the follow action of a scene.
fn scene_window(
    ctx: &egui::Context,
    controller: &Controller,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let Some(scene) = state.scene_window else {
        return;
    };
    let Some(model) = controller.project().scenes().get(scene) else {
        state.scene_window = None;
        return;
    };
    let signature = controller.settings().time_signature;
    let mut open = true;
    egui::Window::new(format!("Scene {} {}", scene + 1, model.name))
        .id(egui::Id::unique("scene settings"))
        .open(&mut open)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label("A launch of the scene sets these values at the launch grid step.");
            ui.horizontal(|ui| {
                let mut on = model.tempo.is_some();
                let mut bpm = model.tempo.unwrap_or(controller.settings().tempo);
                let changed = ui.checkbox(&mut on, "Tempo").changed()
                    | ui.add_enabled(
                        on,
                        DragValue::new(&mut bpm).range(20.0..=999.0).suffix(" BPM"),
                    )
                    .changed();
                if changed {
                    actions.push(Action::SceneTempo(scene, on.then_some(bpm)));
                }
            });
            ui.horizontal(|ui| {
                let current = model.time_signature().unwrap_or(signature);
                let mut on = model.signature.is_some();
                let (mut numerator, mut denominator) = (current.numerator(), current.denominator());
                let mut changed = ui.checkbox(&mut on, "Time signature").changed();
                ui.add_enabled_ui(on, |ui| {
                    changed |= ui
                        .add(DragValue::new(&mut numerator).range(1..=TimeSignature::MAX_NUMERATOR))
                        .changed();
                    ui.label("/");
                    ComboBox::from_id_salt("scene denominator")
                        .width(40.0)
                        .selected_text(denominator.to_string())
                        .show_ui(ui, |ui| {
                            for value in DENOMINATORS {
                                changed |= ui
                                    .selectable_value(&mut denominator, value, value.to_string())
                                    .changed();
                            }
                        });
                });
                if changed {
                    let value = TimeSignature::new(numerator, denominator).filter(|_| on);
                    actions.push(Action::SceneSignature(scene, value));
                }
            });
            ui.separator();
            if let Some(follow) =
                follow_editor(ui, model.follow, signature, "the longest clip of the scene")
            {
                actions.push(Action::SceneFollow(scene, follow));
            }
        });
    if !open {
        state.scene_window = None;
    }
}

/// Show the window with the launch settings of a slot clip.
fn launch_window(
    ctx: &egui::Context,
    controller: &Controller,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let Some((track, scene)) = state.launch_window else {
        return;
    };
    let Some(slot) = controller.project().slot(track, scene) else {
        state.launch_window = None;
        return;
    };
    let signature = controller.settings().time_signature;
    let mut launch = slot.launch;
    let mut changed = false;
    let mut open = true;
    egui::Window::new(format!("Launch settings: {}", slot.name))
        .id(egui::Id::unique("clip launch settings"))
        .open(&mut open)
        .resizable(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Launch grid");
                let text = launch
                    .quantization
                    .map_or("Global".to_owned(), |q| q.to_string());
                ComboBox::from_id_salt("clip launch grid")
                    .width(80.0)
                    .selected_text(text)
                    .show_ui(ui, |ui| {
                        changed |= ui
                            .selectable_value(&mut launch.quantization, None, "Global")
                            .changed();
                        for value in Quantization::ALL {
                            changed |= ui
                                .selectable_value(
                                    &mut launch.quantization,
                                    Some(value),
                                    value.to_string(),
                                )
                                .changed();
                        }
                    });
            })
            .response
            .hint("A scene launch always uses the global launch grid");
            changed |= ui
                .checkbox(&mut launch.legato, "Legato")
                .hint("The clip starts at the play position of the clip that it replaces")
                .changed();
            ui.horizontal(|ui| {
                ui.label("Velocity");
                let mut percent = launch.velocity * 100.0;
                if ui
                    .add(Slider::new(&mut percent, 0.0..=100.0).suffix(" %"))
                    .hint("How much the launch velocity (from a MIDI button) sets the clip volume")
                    .changed()
                {
                    launch.velocity = percent / 100.0;
                    changed = true;
                }
            });
            ui.separator();
            if let Some(follow) = follow_editor(ui, launch.follow, signature, "the clip length") {
                launch.follow = follow;
                changed = true;
            }
        });
    if changed {
        actions.push(Action::SlotLaunch(track, scene, launch));
    }
    if !open {
        state.launch_window = None;
    }
}

/// Show the controls of a follow action. Give the new value if the user changed it.
///
/// `linked_text` tells what the linked time is (the clip length or the longest clip).
fn follow_editor(
    ui: &mut Ui,
    follow: Option<FollowAction>,
    signature: TimeSignature,
    linked_text: &str,
) -> Option<Option<FollowAction>> {
    let mut on = follow.is_some();
    let mut value = follow.unwrap_or_default();
    let mut changed = ui
        .checkbox(&mut on, "Follow action")
        .hint("After the time, action A or action B launches another clip or scene by itself")
        .changed();
    ui.add_enabled_ui(on, |ui| {
        egui::Grid::new("follow").num_columns(2).show(ui, |ui| {
            ui.label("Action A");
            changed |= follow_kind_combo(ui, "follow a", &mut value.a);
            ui.end_row();
            ui.label("Action B");
            changed |= follow_kind_combo(ui, "follow b", &mut value.b);
            ui.end_row();
            ui.label("Chance of A");
            let mut percent = value.chance_a * 100.0;
            if ui
                .add(Slider::new(&mut percent, 0.0..=100.0).suffix(" %"))
                .changed()
            {
                value.chance_a = percent / 100.0;
                changed = true;
            }
            ui.end_row();
            ui.label("Time");
            ui.horizontal(|ui| {
                changed |= ui
                    .checkbox(&mut value.linked, "Linked")
                    .hint_with(|| format!("The time is {linked_text}"))
                    .changed();
                ui.add_enabled_ui(!value.linked, |ui| {
                    changed |= follow_time(ui, &mut value.time, signature);
                });
            });
            ui.end_row();
        });
    });
    changed.then_some(on.then_some(value))
}

/// Show a follow action kind as a menu. Give `true` if the user changed it.
fn follow_kind_combo(ui: &mut Ui, id: &str, kind: &mut FollowKind) -> bool {
    let mut changed = false;
    ComboBox::from_id_salt(id)
        .width(90.0)
        .selected_text(kind.label())
        .show_ui(ui, |ui| {
            for value in FollowKind::ALL {
                changed |= ui.selectable_value(kind, value, value.label()).changed();
            }
        });
    changed
}

/// Show a follow time in ticks as bars and beats. Give `true` if the user changed it.
fn follow_time(ui: &mut Ui, ticks: &mut f64, signature: TimeSignature) -> bool {
    let (mut bars, mut beats) = bars_and_beats(*ticks, signature);
    let changed = ui
        .add(DragValue::new(&mut bars).range(0..=999).suffix(" bars"))
        .changed()
        | ui.add(
            DragValue::new(&mut beats)
                .range(0..=u32::from(signature.numerator()) - 1)
                .suffix(" beats"),
        )
        .changed();
    if changed {
        let time = follow_ticks(bars, beats, signature);
        // A time of 0 does not act: keep one beat at least.
        *ticks = if time > 0.0 {
            time
        } else {
            f64::from(signature.ticks_per_beat())
        };
    }
    changed
}

/// Give whole bars and beats for a time in ticks. The rest of a beat is cut.
fn bars_and_beats(ticks: f64, signature: TimeSignature) -> (u32, u32) {
    let beat = f64::from(signature.ticks_per_beat());
    let beats = (ticks / beat).round().max(0.0) as u32;
    let per_bar = u32::from(signature.numerator());
    (beats / per_bar, beats % per_bar)
}

/// Give the time in ticks of bars and beats.
fn follow_ticks(bars: u32, beats: u32, signature: TimeSignature) -> f64 {
    f64::from(bars) * f64::from(signature.ticks_per_bar())
        + f64::from(beats) * f64::from(signature.ticks_per_beat())
}

/// Give the state mark of a clip slot.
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
    fn empty_hint_names_what_is_missing() {
        let mut project = Project::default();
        assert!(
            empty_hint(&project)
                .unwrap()
                .starts_with("No tracks or scenes")
        );
        project.add_track("Drums");
        assert!(empty_hint(&project).unwrap().starts_with("No scenes"));
        project.add_scene("1");
        assert_eq!(empty_hint(&project), None);
    }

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
    fn record_text_counts_the_bar_that_records() {
        assert_eq!(record_bars_text(0.0, 1_920.0), "● 1 bar");
        assert_eq!(record_bars_text(1_919.0, 1_920.0), "● 1 bar");
        assert_eq!(record_bars_text(3_840.0, 1_920.0), "● 3 bars");
    }

    #[test]
    fn slot_at_finds_the_cell() {
        let mut ui = SessionUi::default();
        let rect = Rect::from_min_size(egui::pos2(10.0, 10.0), vec2(100.0, 20.0));
        ui.slot_rects.push((rect, TrackId(3), 1));
        assert_eq!(ui.slot_at(egui::pos2(50.0, 20.0)), Some((TrackId(3), 1)));
        assert_eq!(ui.slot_at(egui::pos2(5.0, 5.0)), None);
    }

    #[test]
    fn follow_time_round_trips_bars_and_beats() {
        let three_four = TimeSignature::new(3, 4).unwrap();
        let ticks = follow_ticks(2, 1, three_four);
        assert_eq!(ticks, 2.0 * 2_880.0 + 960.0);
        assert_eq!(bars_and_beats(ticks, three_four), (2, 1));
        assert_eq!(bars_and_beats(3_840.0, TimeSignature::default()), (1, 0));
    }
}
