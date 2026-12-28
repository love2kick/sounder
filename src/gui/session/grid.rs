//! The grid: its header row, the lines, and the rows under them.

use eframe::egui::{self, Button, Rect, Response, RichText, Sense, Ui, vec2};
use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::{Project, TrackModel};

use super::cell_paint::{CELL_HEIGHT, CELL_WIDTH, Plate, cell_rect, mark_color, paint_plate};
use super::group_frames::GroupFrames;
use super::scene_cell::{free_scene_cell, scene_cell};
use super::slot_cell::slot_cell;
use super::slot_drops::block_drop_frames;
use super::track_header::track_header;
use super::{Cell, SessionUi};
use crate::controller::Controller;
use crate::gui::actions::{Action, SceneAction, ShowAction, SlotAction};
use crate::gui::info::Hint;
use crate::gui::{groups, track_controls};

/// The least height of the buttons over the lines.
const CORNER_BUTTON_HEIGHT: f32 = 16.0;

/// The least number of rows of the grid of a project with tracks:
/// the rows under the last scene are free rows.
pub(in crate::gui) const MIN_ROWS: usize = 8;

/// The space between two cells in points.
pub(super) const SPACING: f32 = 4.0;

/// Give the tracks that the grid shows: the tracks of folded groups do not show.
pub(super) fn shown_tracks(project: &Project) -> Vec<TrackId> {
    project
        .tracks()
        .iter()
        .filter(|t| !project.is_hidden(t.id))
        .map(|t| t.id)
        .collect()
}

/// Give the number of rows of the grid: the scenes, and free rows under them
/// up to [`MIN_ROWS`] when the project has tracks.
pub(super) fn row_count(project: &Project) -> usize {
    if project.tracks().is_empty() {
        project.scenes().len()
    } else {
        project.scenes().len().max(MIN_ROWS)
    }
}

/// Show the grid: the track headers, the scene buttons, the slots and the stop
/// buttons. Set `down_now` to the slot that the primary button holds.
pub(super) fn grid(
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
    let rows = row_count(project);
    let mut frames = GroupFrames::new(ui, project);
    let area = egui::Grid::new("session_grid")
        .spacing(vec2(SPACING, SPACING))
        // The space around a frame is a narrow column.
        .min_col_width(0.0)
        .min_row_height(0.0)
        .show(ui, |ui| {
            if frames.levels > 0 {
                let height = frames.levels as f32 * groups::BAND - SPACING;
                ui.allocate_exact_size(vec2(1.0, height), Sense::hover());
                ui.end_row();
            }
            corner_cell(ui, controller, actions);
            let view = ui.clip_rect();
            for (index, track) in project.tracks().iter().enumerate() {
                if !shown.iter().any(|t| t.id == track.id) {
                    continue;
                }
                let column = frames.columns.len();
                frames.space(ui, column);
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
                    let (header, drop) =
                        track_header(ui, controller, track, index, is_selected, actions);
                    frames.target = drop.map(|drop| (column, drop)).or(frames.target);
                    state.header_height = header.rect.height();
                    header
                } else {
                    ui.allocate_exact_size(place.size(), Sense::hover()).1
                };
                frames.columns.push(header.rect);
                if state.scroll_to == Some(track.id) {
                    header.scroll_to_me(None);
                    state.scroll_to = None;
                }
                if header.clicked() {
                    // The Delete key then removes the track, not the clips of a slot.
                    state.select_none();
                }
            }
            // The space for the frame of the last group.
            frames.space(ui, shown.len());
            ui.end_row();

            for scene in 0..rows {
                // A row out of view keeps its height with one empty cell: the
                // grid takes the column widths from the other rows. A big
                // grid costs only the rows that show.
                let top = ui.cursor().min.y;
                let held_here = state.held.is_some_and(|(_, row)| row == scene);
                // The row of the slot that the keys selected: the grid scrolls to it.
                let target_here = state.scroll_to_slot.is_some_and(|(_, row)| row == scene);
                if (top > view.bottom() || top + CELL_HEIGHT < view.top()) && !held_here {
                    let (rect, _) = ui.allocate_exact_size(vec2(1.0, CELL_HEIGHT), Sense::hover());
                    if target_here {
                        // The next frame shows the row and scrolls to the slot.
                        ui.scroll_to_rect(rect, None);
                    }
                    ui.end_row();
                    continue;
                }
                match project.scenes().get(scene) {
                    Some(model) => scene_cell(ui, controller, scene, model, state, actions),
                    None => {
                        let first = scene == project.scenes().len();
                        free_scene_cell(ui, scene, first, state, actions);
                    }
                }
                for (column, &track) in shown.iter().enumerate() {
                    let cell = (track.id, scene);
                    // The slots right of the view: nothing of the row shows there.
                    if ui.cursor().min.x > view.right() && state.held != Some(cell) && !target_here
                    {
                        break;
                    }
                    frames.space(ui, column);
                    if state.scroll_to_slot == Some(cell) {
                        let place = egui::Rect::from_min_size(
                            ui.cursor().min,
                            vec2(CELL_WIDTH, CELL_HEIGHT),
                        );
                        ui.scroll_to_rect(place, None);
                        state.scroll_to_slot = None;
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
                    let (press, rect) = slot_cell(ui, controller, track, scene, state, actions);
                    if let Some(action) = press
                        && primary_down
                    {
                        *down_now = Some(cell);
                        if state.held != Some(cell) {
                            let empty = project.slot(track.id, scene).is_none();
                            // The second press of a double-click on an empty
                            // slot does not press it: the first one started the recording.
                            let second = empty
                                && state.empty_release.is_some_and(|(last, at)| {
                                    last == cell && time - at <= double_click
                                });
                            if !second {
                                actions.push(action);
                            }
                            state.empty_press = empty.then_some(cell);
                        }
                    }
                    state.slot_rects.push((rect, track.id, scene));
                }
                ui.end_row();
            }

            if rows > 0 {
                ui.label("Stop clip");
                for (column, &track) in shown.iter().enumerate() {
                    if ui.cursor().min.x > view.right() {
                        break;
                    }
                    frames.space(ui, column);
                    if stop_cell(ui, track.id).clicked() {
                        actions.push(SlotAction::StopClips(Some(track.id)).into());
                    }
                }
                ui.end_row();
            }
            block_drop_frames(ui, controller, state);
            if state.mixer_row && !shown.is_empty() {
                mixer_row(ui, controller, &shown, &frames, view, actions);
            }
        })
        .response
        .rect;
    #[cfg(test)]
    {
        let runs = frames.runs.all.iter();
        state.group_rects = runs.map(|r| (r.group, frames.rect(r, area))).collect();
    }
    frames.show(ui, controller, area, actions);
}

/// Show the cell over the lines: the title, and the two commands for all lines.
fn corner_cell(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new("Scenes").strong());
        let project = controller.project();
        let any = (0..project.scenes().len()).any(|scene| project.line_plays(scene));
        let on = controller.line_order().is_some();
        let button = |text: &str| {
            let text = RichText::new(text).small();
            Button::new(text).min_size(vec2(CELL_WIDTH - 2.0, CORNER_BUTTON_HEIGHT))
        };
        let none = "The lines have no clips. Click + in a cell.";
        let hint = "Play the lines in order: each line plays its length and its repeats, then \
                    the next one starts. The last line stops the playback. During the order the \
                    follow actions wait. A second click ends the order: the line goes on in a loop.";
        if ui
            .add_enabled(any || on, button("▶ In order").selected(on))
            .hint(hint)
            .why(none)
            .clicked()
        {
            actions.push(if on {
                Action::Scene(SceneAction::LeaveLineOrder)
            } else {
                Action::Scene(SceneAction::PlayLines(None))
            });
        }
        let hint = "Make the song: copy all lines one after the other into the arrangement, with \
                    their repeats and a locator for each line. The Session does not change.";
        if ui
            .add_enabled(any, button("Make song"))
            .hint(hint)
            .why(none)
            .clicked()
        {
            actions.push(ShowAction::MakeSong.into());
        }
    });
}

/// Show the stop button of a track under the grid.
fn stop_cell(ui: &mut Ui, track: TrackId) -> Response {
    let rect = cell_rect(ui);
    let response = ui
        .interact(
            rect,
            egui::Id::unique(("session stop", track.0)),
            Sense::click(),
        )
        .hint("Stop the session clip of this track at the next grid step");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "■ Stop clip"));
    let plate = Plate::empty(ui, response.hovered());
    paint_plate(ui.painter(), rect, plate);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "■",
        egui::TextStyle::Button.resolve(ui.style()),
        mark_color(ui, response.hovered()),
    );
    response
}

/// Show the mixer row under the grid: a volume and a pan slider for each column.
pub(super) fn mixer_row(
    ui: &mut Ui,
    controller: &Controller,
    shown: &[&TrackModel],
    frames: &GroupFrames,
    view: Rect,
    actions: &mut Vec<Action>,
) {
    ui.label("Mixer");
    for (column, track) in shown.iter().enumerate() {
        if ui.cursor().min.x > view.right() {
            break;
        }
        frames.space(ui, column);
        ui.vertical(|ui| {
            ui.set_width(CELL_WIDTH);
            ui.spacing_mut().item_spacing.y = 2.0;
            let target = ChannelTarget::Track(track.id);
            track_controls::mix_sliders(
                ui,
                controller,
                target,
                &track.channel,
                CELL_WIDTH,
                actions,
            );
        });
    }
    ui.end_row();
}
