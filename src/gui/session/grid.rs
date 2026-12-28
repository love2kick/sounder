//! The grid: its header row, the lines, and the rows under them.

use eframe::egui::{self, Button, Rect, Response, RichText, Sense, Ui, vec2};
use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::{Project, TrackModel};

use super::SessionUi;
use super::cell_paint::{CELL_HEIGHT, CELL_WIDTH, Plate, cell_rect, mark_color, paint_plate};
use super::group_frames::GroupFrames;
use super::presses::Pointer;
use super::scene_cell::{Line, free_scene_cell, scene_cell};
use super::slot_cell::{Slot, slot_cell};
use super::slot_drops::block_drop_frames;
use super::track_header::{Header, track_header};
use crate::controller::Controller;
use crate::gui::actions::{Action, SceneAction, ShowAction, SlotAction};
use crate::gui::info::Hint;
use crate::gui::track_controls;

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

/// Show the grid: the track headers, the scene buttons, the slots, the stop
/// buttons and the mixer row. `selected` is the selected track.
pub(super) fn grid(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut SessionUi,
    selected: Option<TrackId>,
    actions: &mut Vec<Action>,
) {
    let mut pass = GridPass::new(ui, controller);
    let area = egui::Grid::new("session_grid")
        .spacing(vec2(SPACING, SPACING))
        // The space around a frame is a narrow column.
        .min_col_width(0.0)
        .min_row_height(0.0)
        .show(ui, |ui| pass.show(ui, state, selected, actions))
        .response
        .rect;
    #[cfg(test)]
    {
        state.places.groups = pass.frames.rects(area);
    }
    pass.frames.show(ui, controller, area, actions);
}

/// The pass over the rows of the grid in a frame.
struct GridPass<'a> {
    controller: &'a Controller,
    /// The visible tracks with their places in the project. The scan is once for each frame, not
    /// once for each slot.
    tracks: Vec<(usize, &'a TrackModel)>,
    frames: GroupFrames,
    /// The part of the grid that shows.
    view: Rect,
    pointer: Pointer,
}

impl<'a> GridPass<'a> {
    fn new(ui: &Ui, controller: &'a Controller) -> Self {
        let project = controller.project();
        let tracks = project.tracks().iter().enumerate();
        Self {
            controller,
            tracks: tracks.filter(|(_, t)| !project.is_hidden(t.id)).collect(),
            frames: GroupFrames::new(ui, project),
            view: ui.clip_rect(),
            pointer: Pointer::of(ui),
        }
    }

    /// Show the rows from the top to the bottom.
    fn show(
        &mut self,
        ui: &mut Ui,
        state: &mut SessionUi,
        selected: Option<TrackId>,
        actions: &mut Vec<Action>,
    ) {
        self.frames.band_row(ui);
        corner_cell(ui, self.controller, actions);
        self.headers(ui, state, selected, actions);
        let rows = row_count(self.controller.project());
        for scene in 0..rows {
            self.line(ui, state, scene, actions);
        }
        if rows > 0 {
            self.stop_row(ui, actions);
        }
        block_drop_frames(ui, self.controller, state);
        if state.mixer_row && !self.tracks.is_empty() {
            self.mixer_row(ui, actions);
        }
    }

    /// Show the headers of the tracks.
    fn headers(
        &mut self,
        ui: &mut Ui,
        state: &mut SessionUi,
        selected: Option<TrackId>,
        actions: &mut Vec<Action>,
    ) {
        for (column, &(index, track)) in self.tracks.iter().enumerate() {
            self.frames.space(ui, column);
            // A header out of view keeps its place: its width is the
            // width of the column, so the grid keeps the column widths.
            let size = vec2(CELL_WIDTH, state.places.header_place());
            let place = Rect::from_min_size(ui.cursor().min, size);
            let response = if ui.is_rect_visible(place) {
                let header = Header {
                    track,
                    index,
                    selected: selected == Some(track.id),
                };
                let (response, target) = track_header(ui, self.controller, header, actions);
                self.frames.set_target(column, target);
                state.places.header_height = response.rect.height();
                response
            } else {
                ui.allocate_exact_size(place.size(), Sense::hover()).1
            };
            self.frames.add_column(response.rect);
            if state.reveal.take_track(track.id) {
                response.scroll_to_me(None);
            }
            if response.clicked() {
                // The Delete key then removes the track, not the clips of a slot.
                state.selection.clear();
            }
        }
        // The space for the frame of the last group.
        self.frames.space(ui, self.tracks.len());
        ui.end_row();
    }

    /// Show the scene button and the slots of the row `scene`.
    ///
    /// A row out of view keeps its height with one empty cell: the grid takes the column widths
    /// from the other rows. A big grid costs only the rows that show.
    fn line(&self, ui: &mut Ui, state: &mut SessionUi, scene: usize, actions: &mut Vec<Action>) {
        let top = ui.cursor().min.y;
        let shows = top <= self.view.bottom() && top + CELL_HEIGHT >= self.view.top();
        // The row of the slot that the keys selected: the grid scrolls to it.
        let target_here = state.reveal.has_row(scene);
        if !shows && !state.presses.holds_row(scene) {
            let (rect, _) = ui.allocate_exact_size(vec2(1.0, CELL_HEIGHT), Sense::hover());
            if target_here {
                // The next frame shows the row and scrolls to the slot.
                ui.scroll_to_rect(rect, None);
            }
            ui.end_row();
            return;
        }
        self.scene(ui, state, scene, actions);
        for (column, &(_, track)) in self.tracks.iter().enumerate() {
            // The slots right of the view: nothing of the row shows there.
            if ui.cursor().min.x > self.view.right()
                && !state.presses.holds((track.id, scene))
                && !target_here
            {
                break;
            }
            self.frames.space(ui, column);
            let controller = self.controller;
            let at = Slot {
                controller,
                track,
                scene,
            };
            self.slot(ui, at, state, actions);
        }
        ui.end_row();
    }

    /// Show the button of the scene `scene`, or of a free row.
    fn scene(&self, ui: &mut Ui, state: &mut SessionUi, scene: usize, actions: &mut Vec<Action>) {
        let controller = self.controller;
        let scenes = controller.project().scenes();
        if let Some(model) = scenes.get(scene) {
            let line = Line {
                controller,
                scene,
                model,
            };
            scene_cell(ui, line, state, actions);
        } else {
            let first = scene == scenes.len();
            free_scene_cell(ui, (scene, first), &mut state.selection, actions);
        }
    }

    /// Show one slot and send its press. A slot out of view keeps its place and skips its texts
    /// and widgets: a big grid costs only what shows.
    fn slot(&self, ui: &mut Ui, at: Slot<'_>, state: &mut SessionUi, actions: &mut Vec<Action>) {
        let cell = at.cell();
        let place = Rect::from_min_size(ui.cursor().min, vec2(CELL_WIDTH, CELL_HEIGHT));
        if state.reveal.take_slot(cell) {
            ui.scroll_to_rect(place, None);
        }
        if !ui.is_rect_visible(place) && !state.presses.holds(cell) {
            state.places.add_slot(cell_rect(ui), cell);
            return;
        }
        let (press, rect) = slot_cell(ui, at, state, actions);
        if let Some(action) = press
            && self.pointer.down
            && (state.presses).press(cell, at.model().is_none(), self.pointer)
        {
            actions.push(action);
        }
        state.places.add_slot(rect, cell);
    }

    /// Show the stop buttons of the tracks.
    fn stop_row(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.label("Stop clip");
        for (column, (_, track)) in self.tracks.iter().enumerate() {
            if ui.cursor().min.x > self.view.right() {
                break;
            }
            self.frames.space(ui, column);
            if stop_cell(ui, track.id).clicked() {
                actions.push(SlotAction::StopClips(Some(track.id)).into());
            }
        }
        ui.end_row();
    }

    /// Show the mixer row under the grid: a volume and a pan slider for each column.
    fn mixer_row(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.label("Mixer");
        for (column, (_, track)) in self.tracks.iter().enumerate() {
            if ui.cursor().min.x > self.view.right() {
                break;
            }
            self.frames.space(ui, column);
            ui.vertical(|ui| {
                ui.set_width(CELL_WIDTH);
                ui.spacing_mut().item_spacing.y = 2.0;
                let target = ChannelTarget::Track(track.id);
                track_controls::mix_sliders(
                    ui,
                    self.controller,
                    target,
                    &track.channel,
                    CELL_WIDTH,
                    actions,
                );
            });
        }
        ui.end_row();
    }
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
