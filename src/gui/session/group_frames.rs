//! The frames around the columns of the groups.

use eframe::egui::{self, Pos2, Rect, Sense, Ui, vec2};
use sounder_model::Project;

use super::grid::SPACING;
use crate::controller::Controller;
use crate::gui::actions::Action;
use crate::gui::groups::{Run, Runs};
use crate::gui::theme::{GROUP_BACK, Palette};
use crate::gui::{View, groups};

/// The frames around the columns of the groups.
pub(super) struct GroupFrames {
    /// The groups of the visible tracks.
    runs: Runs,
    /// The largest number of frames around a track, with the hidden tracks: the
    /// rows of the bands with the names.
    levels: usize,
    /// The place of each frame in the paint list: under the cells.
    shapes: Vec<egui::layers::ShapeIdx>,
    /// The headers of the visible tracks.
    columns: Vec<Rect>,
    /// The column under a dragged track and the place that takes it.
    target: Option<(usize, groups::Target)>,
}

impl GroupFrames {
    /// Find the frames of `project`. The grid comes after them in the paint list.
    pub(super) fn new(ui: &Ui, project: &Project) -> Self {
        let runs = Runs::of_project(project);
        let place = |_: &Run| ui.painter().add(egui::Shape::Noop);
        Self {
            shapes: runs.all.iter().map(place).collect(),
            levels: groups::levels(project),
            columns: Vec::with_capacity(runs.count()),
            runs,
            target: None,
        }
    }

    /// Make the row over the headers for the bands with the names.
    pub(super) fn band_row(&self, ui: &mut Ui) {
        if self.levels > 0 {
            let height = self.levels as f32 * groups::BAND - SPACING;
            ui.allocate_exact_size(vec2(1.0, height), Sense::hover());
            ui.end_row();
        }
    }

    /// Keep the place of the next header.
    pub(super) fn add_column(&mut self, header: Rect) {
        self.columns.push(header);
    }

    /// Keep the place under a dragged track, if the header of `column` gave one.
    pub(super) fn set_target(&mut self, column: usize, target: Option<groups::Target>) {
        self.target = target.map(|target| (column, target)).or(self.target);
    }

    /// Make the space for the frame lines before the column `column`.
    pub(super) fn space(&self, ui: &mut Ui, column: usize) {
        let lines = self.runs.lines_before(column);
        if lines > 0 {
            // The grid has its spacing on both sides of the space.
            let needed = 2.0 * groups::LINE_GAP + lines as f32 * groups::LINE_STEP;
            let width = (needed - 2.0 * SPACING).max(1.0);
            ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
        }
    }

    /// Give the frame of `run` with its band around the grid cells in `area`.
    fn rect(&self, run: &Run, area: Rect) -> Rect {
        let out = |lines: usize| groups::LINE_GAP + lines as f32 * groups::LINE_STEP;
        let (first, last) = (run.places.start, run.places.end - 1);
        let left = self.columns[first].left() - out(self.runs.start_line(run));
        let right = self.columns[last].right() + out(self.runs.end_line(run));
        Rect::from_min_max(
            Pos2::new(left, area.top() + run.depth as f32 * groups::BAND),
            Pos2::new(right, area.bottom() + out(self.levels - 1 - run.depth)),
        )
    }

    /// Give the frames of all groups with their group tracks, for the window tests.
    #[cfg(test)]
    pub(super) fn rects(&self, area: Rect) -> Vec<(sounder_engine::TrackId, Rect)> {
        let runs = self.runs.all.iter();
        runs.map(|r| (r.group, self.rect(r, area))).collect()
    }

    /// Show the frames and the bands around the grid cells in `area`.
    pub(super) fn show(
        &self,
        ui: &mut Ui,
        controller: &Controller,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        if self.runs.all.is_empty() {
            return;
        }
        let project = controller.project();
        let palette = Palette::of_ui(ui);
        for (run, shape) in self.runs.all.iter().zip(&self.shapes) {
            let rect = self.rect(run, area);
            let Some((track, color)) = groups::group_track(project, run.group) else {
                continue;
            };
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let fill = palette.group_fill(color, GROUP_BACK);
            let back = egui::Shape::rect_filled(rect, 4.0, fill);
            let frame = groups::frame(&palette, rect, color);
            ui.painter()
                .set(*shape, egui::Shape::Vec(vec![back, frame]));
            let band = rect.with_max_y(rect.top() + groups::BAND - 1.0);
            let salt = ("session", run.places.start);
            groups::band(
                ui,
                controller,
                (track, color),
                band,
                salt,
                View::Session,
                actions,
            );
        }
        if let Some((column, target)) = self.target
            && let Some(run) = self
                .runs
                .around(column)
                .find(|r| Some(r.group) == target.group)
        {
            groups::light(ui.painter(), self.rect(run, area));
        }
        // The lines at the bottom are in the view at the end of the scroll.
        ui.add_space(self.levels as f32 * groups::LINE_STEP + groups::LINE_GAP);
    }
}
