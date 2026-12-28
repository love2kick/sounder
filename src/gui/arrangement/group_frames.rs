//! The frames around the groups in the Arrangement view.
//!
//! A frame starts at the header of its group track, or at a band with the name
//! if the member stands alone. A rail at the left of the headers of the members
//! has the color of the group, so the members are indented. The headers get wider
//! by the rails ([`Frames::header_width`]): no control loses room. The lines at the
//! top and the bottom of a frame go on over the timeline, under the clips and
//! between the rows ([`Frames::extra`]). While the title of a group is out of the
//! view, a chip over the headers has its name.

use eframe::egui::{
    self, Align2, CornerRadius, Id, Painter, Pos2, Rect, Role, Sense, Stroke, Ui, UiBuilder, Vec2,
    WidgetInfo,
};
use sounder_model::{Project, TrackModel};

use super::{ArrangementUi, HEADER_WIDTH, RULER_HEIGHT};
use crate::controller::Controller;
use crate::gui::actions::{Action, RoutingAction, SelectAction};
use crate::gui::groups::{self, BAND, LINE_GAP, LINE_STEP, Run, Runs, Target};
use crate::gui::info::Hint;
use crate::gui::mixer::cut_text;
use crate::gui::theme::Palette;
use crate::gui::{View, label_font};

/// The width of the rail of a group at the left of its members in points.
const RAIL: f32 = 6.0;

/// The width of all rails: with more levels the rails are thinner.
const MAX_RAILS: f32 = 24.0;

/// The width of the line of a frame at the headers in points.
const LINE: f32 = 2.0;

/// The width of the line at the left of the members in points: the width of the
/// color of a track. Many levels have thinner rails.
const EDGE: f32 = 4.0;

/// The height of the line "5 tracks" under a folded group in points.
const NOTE: f32 = 16.0;

/// The height of the part of a header with the name in points.
const TITLE: f32 = 18.0;

/// The width of the chip with the name of a group in points.
const CHIP_WIDTH: f32 = 70.0;

/// The frames of the visible tracks.
#[derive(Debug, Clone, Default)]
pub(super) struct Frames {
    /// The groups of the visible tracks.
    runs: Runs,
    /// The place of each visible track in the project.
    visible: Vec<usize>,
    /// The largest number of frames around a track, with the hidden tracks.
    levels: usize,
    /// The height of the band or bands with names over each visible track.
    before: Vec<f32>,
    /// The height of the note and the lines under each visible track.
    after: Vec<f32>,
}

impl Frames {
    /// Find the frames of `project`.
    pub(super) fn new(project: &Project) -> Self {
        let runs = Runs::of_project(project);
        let tracks = project.tracks();
        let visible: Vec<usize> = (0..tracks.len())
            .filter(|index| !project.is_hidden(tracks[*index].id))
            .collect();
        let before = (0..runs.count())
            .map(|place| runs.starts(place).filter(|r| !r.headed).count() as f32 * BAND)
            .collect();
        let after = visible
            .iter()
            .enumerate()
            .map(|(place, index)| {
                let note = note_height(&tracks[*index]);
                match runs.ends(place).count() {
                    0 => note,
                    ends => note + LINE_GAP + ends as f32 * LINE_STEP,
                }
            })
            .collect();
        Self {
            levels: groups::levels(project),
            runs,
            visible,
            before,
            after,
        }
    }

    /// Give the width of one rail in points.
    fn rail(&self) -> f32 {
        RAIL.min(MAX_RAILS / self.levels.max(1) as f32)
    }

    /// Give the width of the header column: the controls keep their room.
    pub(super) fn header_width(&self) -> f32 {
        HEADER_WIDTH + self.levels as f32 * self.rail()
    }

    /// Give the height over the first row.
    pub(super) fn top(&self) -> f32 {
        self.before.first().copied().unwrap_or(0.0)
    }

    /// Give the height of the lines, the note and the next band under the track
    /// at `index` in the project. The row of the track holds it, so there is no
    /// free place between two rows.
    pub(super) fn extra(&self, index: usize) -> f32 {
        self.visible.binary_search(&index).map_or(0.0, |place| {
            self.after[place] + self.before.get(place + 1).copied().unwrap_or(0.0)
        })
    }

    /// Give the indent of the header of the track at `index` in the project.
    pub(super) fn indent(&self, index: usize) -> f32 {
        let Ok(place) = self.visible.binary_search(&index) else {
            return 0.0;
        };
        // The header of a group track is the title of its frame.
        let inside = |r: &&Run| !(r.headed && r.places.start == place);
        self.runs.around(place).filter(inside).count() as f32 * self.rail()
    }

    /// Give the frame of `run` with the headers and the timeline.
    fn rect(&self, state: &ArrangementUi, run: &Run) -> Rect {
        let row = |place: usize| state.rows.tracks[self.visible[place]].1;
        let (first, last) = (run.places.start, run.places.end - 1);
        let bands = self.runs.starts(first);
        let bands = bands.filter(|r| !r.headed && r.depth >= run.depth).count();
        let lines = self.runs.end_line(run) as f32 * LINE_STEP;
        let ends = self.runs.ends(last).count() as f32 * LINE_STEP;
        // The band of the next track is under the lines.
        let bottom = row(last).bottom() - self.before.get(last + 1).copied().unwrap_or(0.0);
        let left = state.view.timeline.left() - state.rows.header_width;
        Rect::from_min_max(
            Pos2::new(
                left + run.depth as f32 * self.rail(),
                row(first).top() - bands as f32 * BAND,
            ),
            Pos2::new(
                state.view.timeline.right() - run.depth as f32 * LINE_STEP,
                bottom - ends + lines + LINE,
            ),
        )
    }

    /// Give the frames with their groups, for the window tests.
    #[cfg(test)]
    pub(super) fn rects(&self, state: &ArrangementUi) -> Vec<(sounder_engine::TrackId, Rect)> {
        let runs = self.runs.all.iter();
        runs.map(|r| (r.group, self.rect(state, r))).collect()
    }

    /// Give the frames that show, with the track and the color of the group.
    fn shown<'a>(
        &'a self,
        project: &'a Project,
        state: &'a ArrangementUi,
    ) -> impl Iterator<Item = (&'a Run, Rect, &'a TrackModel, u8)> {
        self.runs.all.iter().filter_map(move |run| {
            let rect = self.rect(state, run);
            let (track, color) = groups::group_track(project, run.group)?;
            let shows = rect.y_range().intersects(state.view.timeline.y_range());
            shows.then_some((run, rect, track, color))
        })
    }

    /// Paint the lines of the frames on the timeline, under the clips.
    pub(super) fn paint_timeline(&self, ui: &Ui, project: &Project, state: &ArrangementUi) {
        let painter = ui.painter_at(state.view.timeline);
        let palette = Palette::of_ui(ui);
        for (run, rect, _, color) in self.shown(project, state) {
            let line = palette.group_line(color);
            if run.headed {
                // The row of the group has no clips: its color goes on quietly.
                let index = self.visible[run.places.start];
                let bottom =
                    self.note_top(state, run.places.start) + note_height(&project.tracks()[index]);
                painter.rect_filled(rect.with_max_y(bottom), 0.0, line.gamma_multiply(0.1));
            }
            let stroke = palette.stroke(1.0, line.gamma_multiply(0.7));
            painter.hline(rect.x_range(), rect.top() + 0.5, stroke);
            painter.hline(rect.x_range(), rect.bottom() - 0.5, stroke);
            painter.vline(rect.right() - 0.5, rect.y_range(), stroke);
        }
    }

    /// Give the top of the note and the lines under the track at `place`.
    fn note_top(&self, state: &ArrangementUi, place: usize) -> f32 {
        let index = self.visible[place];
        state.rows.tracks[index].1.bottom() - self.extra(index)
    }

    /// Show the frames at the headers in `column`: the rails, the lines, the
    /// bands with the names and the notes of the folded groups. `target` is the
    /// place of a dragged track: its frame lights.
    pub(super) fn show_headers(
        &self,
        ui: &mut Ui,
        controller: &Controller,
        state: &ArrangementUi,
        (column, target): (Rect, Option<Target>),
        actions: &mut Vec<Action>,
    ) {
        let project = controller.project();
        let palette = Palette::of_ui(ui);
        let whole = ui.painter_at(state.view.timeline.with_min_x(column.left()));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(column));
        ui.shrink_clip_rect(column);
        for (run, rect, track, color) in self.shown(project, state) {
            let start = run.places.start;
            let index = self.visible[start];
            let rect = rect.with_max_x(column.right() + 8.0);
            let bands = if run.headed { 0.0 } else { BAND };
            if bands > 0.0 {
                let band = rect.with_max_y(rect.top() + bands);
                let band = band.with_max_x(column.right());
                let salt = ("arrangement", index);
                groups::band(
                    &mut ui,
                    controller,
                    (track, color),
                    band,
                    salt,
                    View::Arrangement,
                    actions,
                );
            }
            // The rail starts under the title.
            let title = if run.headed {
                self.note_top(state, start)
            } else {
                rect.top() + bands
            };
            let rail = Rect::from_min_max(
                Pos2::new(rect.left(), title),
                Pos2::new(rect.left() + self.rail(), rect.bottom()),
            );
            let tint = palette.group_title(color);
            if run.headed && track.routing.folded {
                let note = Rect::from_min_max(
                    Pos2::new(rect.left(), title),
                    Pos2::new(column.right(), title + NOTE),
                );
                fold_note(&ui, project, track, (note, palette.strong, tint), actions);
            } else if rail.is_positive() {
                ui.painter().rect_filled(rail, 0.0, tint);
                let id = Id::unique(("group rail", run.group, index));
                let hint = || format!("{}. Click to select it", groups::describe(project, track));
                if ui
                    .interact(rail.intersect(column), id, Sense::click())
                    .hint_with(hint)
                    .clicked()
                {
                    actions.push(SelectAction::Track(track.id).into());
                }
            }
            let stroke = Stroke::new(LINE, palette.group_line(color));
            let round = CornerRadius::same(3);
            let inside = egui::StrokeKind::Inside;
            // The right edge is out of the column: the frame goes on over the timeline.
            ui.painter().rect_stroke(rect, round, stroke, inside);
            // The rail goes on from the color of the group track, as wide as it.
            let edge = Rect::from_min_max(
                rail.min,
                Pos2::new(rail.left() + EDGE.min(self.rail() - 1.0), rail.bottom()),
            );
            if edge.is_positive() && !track.routing.folded {
                ui.painter().rect_filled(edge, 0.0, stroke.color);
            }
        }
        if let Some(target) = target {
            self.light(&whole, state, target);
        }
    }

    /// Light the frame of the group that takes a dragged track.
    fn light(&self, painter: &Painter, state: &ArrangementUi, target: Target) {
        let place = self
            .visible
            .iter()
            .position(|index| state.rows.tracks[*index].0 == target.over);
        let run = place.and_then(|place| {
            let mut around = self.runs.around(place);
            around.find(|run| Some(run.group) == target.group)
        });
        if let Some(run) = run {
            groups::light(painter, self.rect(state, run));
        }
    }

    /// Show the name of the innermost group whose title is over the view, at the
    /// right of the play position in `corner`. A click scrolls to the title.
    pub(super) fn show_chip(
        &self,
        ui: &Ui,
        project: &Project,
        state: &mut ArrangementUi,
        corner: Rect,
    ) {
        let top = state.view.timeline.top();
        let hidden = self
            .shown(project, state)
            .filter(|(_, rect, _, _)| rect.top() + TITLE <= top && rect.bottom() > top + LINE)
            .max_by_key(|(run, ..)| run.depth);
        let Some((_, rect, track, color)) = hidden else {
            return;
        };
        let palette = Palette::of_ui(ui);
        let chip = Rect::from_center_size(
            Pos2::new(corner.right() - 4.0 - CHIP_WIDTH / 2.0, corner.center().y),
            Vec2::new(CHIP_WIDTH, RULER_HEIGHT - 8.0),
        );
        ui.painter()
            .rect_filled(chip, 4.0, palette.clip_fill(color));
        let look = (label_font(ui.style()), palette.cell_text);
        let text = format!("⏶ {}", track.name);
        let room = chip.shrink2(Vec2::new(4.0, 0.0));
        cut_text(ui, room, &text, look, Align2::LEFT_CENTER);
        let id = Id::unique("arrangement group chip");
        let response = ui.interact(chip, id, Sense::click()).hint_with(|| {
            let group = groups::describe(project, track);
            format!("{group}: the first tracks of the view are in it. Click to go to its start")
        });
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &text));
        if response.clicked() {
            state.view.track_scroll += rect.top() - top;
        }
    }
}

/// Give the height of the note under `track`: only a folded group has one.
fn note_height(track: &TrackModel) -> f32 {
    if track.routing.group && track.routing.folded {
        NOTE
    } else {
        0.0
    }
}

/// Show the number of the tracks of the folded group `track`. A click unfolds it.
fn fold_note(
    ui: &Ui,
    project: &Project,
    track: &TrackModel,
    (rect, text, fill): (Rect, egui::Color32, egui::Color32),
    actions: &mut Vec<Action>,
) {
    ui.painter().rect_filled(rect, 0.0, fill);
    let count = groups::count_text(project, track.id);
    let look = (label_font(ui.style()), text);
    let room = rect.with_min_x(rect.left() + 24.0);
    cut_text(ui, room, &count, look, Align2::LEFT_CENTER);
    let visible = rect.intersect(ui.clip_rect());
    let id = Id::unique(("group note", track.id));
    let response = ui
        .interact(visible, id, Sense::click())
        .hint("The group is folded. Click to show its tracks");
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &count));
    if response.clicked() {
        actions.push(Action::Routing(RoutingAction::Fold(track.id, false)));
    }
}
