//! The groups of the tracks in the Session, the Arrangement and the mixer: which
//! tracks stand together, the band with the name, the frame, and the drag of a
//! track into a group or out of it.
//!
//! A track is in a group if its output goes into the group track, directly or
//! through other tracks ([`path`]). [`Runs`] finds the tracks of a group that stand
//! together in a view. A member that is not next to its group is a run of its
//! own, so its frame shows the name again. The views calculate the places and
//! paint each run with [`band`], [`frame`] and [`light`].
//!
//! The frames are no lines between parts of the window: they do not move with the
//! music (see [`super::line_light`]).

use std::ops::Range;

use eframe::egui::{
    Align2, Color32, CornerRadius, DragAndDrop, Id, Painter, Rect, Response, Role, Sense, Shape,
    Stroke, StrokeKind, Ui, WidgetInfo,
};
use sounder_engine::TrackId;
use sounder_model::{Project, TrackModel};

use super::actions::{Action, RoutingAction, SelectAction, TrackAction};
use super::mixer::{TrackDrag, cut_text};
use super::theme::Palette;
use super::{View, dnd, label_font, menus, track_name};
use crate::controller::{Controller, TrackDrop};
use crate::gui::info::Hint;

/// The height of the band with the name of a group in points.
pub const BAND: f32 = 18.0;

/// The space between two frame lines side by side in points.
pub const LINE_STEP: f32 = 3.0;

/// The space between a frame line and the tracks in it in points.
pub const LINE_GAP: f32 = 2.0;

/// The width of the fold arrow in points.
pub const FOLD_WIDTH: f32 = 16.0;

/// The width of the frame of the group that takes a dragged track in points.
const LIGHT_WIDTH: f32 = 2.5;

/// Give the groups that hold `track`, from the outer one, and the track itself
/// if it is a group track.
pub fn path(project: &Project, track: &TrackModel) -> Vec<TrackId> {
    let mut path = Vec::new();
    let mut current = Some(track);
    while let Some(track) = current {
        if track.routing.group {
            path.push(track.id);
        }
        // The routing has no cycles, but a broken file can: stop after all tracks.
        if path.len() > project.tracks().len() {
            break;
        }
        current = track.routing.output.and_then(|id| project.track(id));
    }
    path.reverse();
    path
}

/// Give the largest number of frames around a track, with the folded groups: a
/// fold does not change it.
pub fn levels(project: &Project) -> usize {
    let tracks = project.tracks().iter();
    tracks.map(|t| path(project, t).len()).max().unwrap_or(0)
}

/// Give the text for the tracks that `group` holds at all levels: "5 tracks".
pub fn count_text(project: &Project, group: TrackId) -> String {
    let inside = |t: &&TrackModel| project.is_inside(t.id, group);
    match project.tracks().iter().filter(inside).count() {
        1 => "1 track".to_owned(),
        count => format!("{count} tracks"),
    }
}

/// Tracks of a group that stand together in a view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// The group track.
    pub group: TrackId,
    /// The number of groups around the group.
    pub depth: usize,
    /// The places of the tracks in the list of the visible tracks.
    pub places: Range<usize>,
    /// Tells if the first track is the group track. Else the run needs a band with the name.
    pub headed: bool,
}

/// The runs of the visible tracks of a view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Runs {
    /// The runs, the outer ones first.
    pub all: Vec<Run>,
    /// The number of the visible tracks.
    count: usize,
}

impl Runs {
    /// Find the runs of the visible tracks, given as the ID and the [`path`] of each.
    pub fn new(tracks: &[(TrackId, Vec<TrackId>)]) -> Self {
        let depths = tracks.iter().map(|(_, p)| p.len()).max().unwrap_or(0);
        let mut all = Vec::new();
        for depth in 0..depths {
            let mut start = 0;
            for run in tracks.chunk_by(|a, b| a.1.get(depth) == b.1.get(depth)) {
                let places = start..start + run.len();
                start = places.end;
                if let Some(&group) = run[0].1.get(depth) {
                    all.push(Run {
                        group,
                        depth,
                        places,
                        headed: run[0].0 == group,
                    });
                }
            }
        }
        Self {
            all,
            count: tracks.len(),
        }
    }

    /// Find the runs of the tracks of `project` that no folded group hides.
    pub fn of_project(project: &Project) -> Self {
        let tracks: Vec<_> = project
            .tracks()
            .iter()
            .filter(|t| !project.is_hidden(t.id))
            .map(|t| (t.id, path(project, t)))
            .collect();
        Self::new(&tracks)
    }

    /// Give the runs that start at `place`, the outer one first.
    pub fn starts(&self, place: usize) -> impl Iterator<Item = &Run> {
        self.all.iter().filter(move |r| r.places.start == place)
    }

    /// Give the runs that end with the track at `place`, the outer one first.
    pub fn ends(&self, place: usize) -> impl Iterator<Item = &Run> {
        self.all.iter().filter(move |r| r.places.end == place + 1)
    }

    /// Give the runs that hold the track at `place`, the outer one first.
    pub fn around(&self, place: usize) -> impl Iterator<Item = &Run> {
        self.all.iter().filter(move |r| r.places.contains(&place))
    }

    /// Give the distance of the line of `run` to its first track in lines:
    /// 0 for the innermost frame that starts there.
    pub fn start_line(&self, run: &Run) -> usize {
        self.starts(run.places.start)
            .filter(|r| r.depth > run.depth)
            .count()
    }

    /// Give the distance of the line of `run` to its last track in lines:
    /// 0 for the innermost frame that ends there.
    pub fn end_line(&self, run: &Run) -> usize {
        self.ends(run.places.end - 1)
            .filter(|r| r.depth > run.depth)
            .count()
    }

    /// Give the lines between the tracks `place - 1` and `place`: the frames
    /// that end there and that start there.
    pub fn lines_before(&self, place: usize) -> usize {
        let ends = place.checked_sub(1).map_or(0, |p| self.ends(p).count());
        ends + self.starts(place).count()
    }

    /// Give the number of the visible tracks.
    pub fn count(&self) -> usize {
        self.count
    }
}

/// Give the group track with its place in the project, and its palette color.
pub fn group_track(project: &Project, group: TrackId) -> Option<(&TrackModel, u8)> {
    let index = project.track_index(group)?;
    let track = &project.tracks()[index];
    Some((track, menus::color_index(track, index)))
}

/// Give the text about a group for the tooltips: its name and the groups around it.
pub fn describe(project: &Project, group: &TrackModel) -> String {
    let names: Vec<&str> = path(project, group)
        .iter()
        .filter_map(|id| project.track(*id))
        .map(|t| t.name.as_str())
        .collect();
    format!("Group {}", names.join(" → "))
}

/// Show the band of a group in `rect`: the fold arrow, the name and, for a
/// folded group, the number of its tracks. The parts stay in the view while the
/// tracks scroll. `salt` tells the bands of one group apart in `view`. Give `true`
/// for a click on the name: it selects the group.
pub fn band(
    ui: &mut Ui,
    controller: &Controller,
    (track, color): (&TrackModel, u8),
    rect: Rect,
    salt: (&str, usize),
    view: View,
    actions: &mut Vec<Action>,
) -> bool {
    let palette = Palette::of_ui(ui);
    let round = CornerRadius {
        nw: 4,
        ne: 4,
        ..CornerRadius::ZERO
    };
    ui.painter()
        .rect_filled(rect, round, palette.clip_fill(color));
    let shown = rect.intersect(ui.clip_rect());
    if !shown.is_positive() {
        return false;
    }
    let (fold, mut name) = shown.split_left_right_at_x(shown.left() + FOLD_WIDTH);
    let id = Id::unique(("group band", track.id, salt));
    let response = ui.interact(name, id, Sense::click()).hint_with(|| {
        format!(
            "{}: its tracks play through it. Click to select it, double-click to rename it, right-click for \
             its menu",
            describe(controller.project(), track)
        )
    });
    if response.clicked() {
        actions.push(SelectAction::Track(track.id).into());
    }
    response.context_menu(|ui| menus::track_menu(ui, controller, track, view, actions));
    let look = (label_font(ui.style()), palette.cell_text);
    if track.routing.folded {
        let count = count_text(controller.project(), track.id);
        name.max.x -= 4.0;
        let place = cut_text(ui, name, &count, look.clone(), Align2::RIGHT_CENTER);
        name.max.x = place.left() - 4.0;
    }
    cut_text(ui, name, &track.name, look.clone(), Align2::LEFT_CENTER);
    let salt = ("group band name", track.id, salt);
    track_name::show(ui, &response, (salt, name), track, look.0, actions);
    fold_arrow(ui, fold, id, track, palette.cell_text, actions);
    response.clicked()
}

/// Show the arrow in `rect` that folds or unfolds the group `track`.
pub fn fold_arrow(
    ui: &Ui,
    rect: Rect,
    id: Id,
    track: &TrackModel,
    color: Color32,
    actions: &mut Vec<Action>,
) {
    let folded = track.routing.folded;
    let arrow = if folded { "▸" } else { "▾" };
    let response = ui
        .interact(rect, id.with("fold"), Sense::click())
        .hint("Fold or unfold the tracks of the group");
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, arrow));
    let font = label_font(ui.style());
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, arrow, font, color);
    if response.clicked() {
        actions.push(Action::Routing(RoutingAction::Fold(track.id, !folded)));
    }
}

/// Give the frame of a group around `rect`: a line in the color of the group.
pub fn frame(palette: &Palette, rect: Rect, color: u8) -> Shape {
    let stroke = Stroke::new(1.5 * palette.line_width, palette.group_line(color));
    Shape::rect_stroke(rect, 4.0, stroke, StrokeKind::Middle)
}

/// Light the frame of the group that takes the dragged track.
pub fn light(painter: &Painter, rect: Rect) {
    let color = Palette::of_ctx(painter.ctx()).selected;
    let stroke = Stroke::new(LIGHT_WIDTH, color);
    painter.rect_stroke(rect, 4.0, stroke, StrokeKind::Inside);
}

/// The direction of the tracks in a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// The tracks are rows: the Arrangement.
    Down,
    /// The tracks are columns: the Session and the mixer.
    Right,
}

/// The place under the pointer that takes the dragged track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    /// The track under the pointer.
    pub over: TrackId,
    /// The group that takes the track, or `None` for a place out of all groups.
    pub group: Option<TrackId>,
}

/// Give the place of a drop on the header of the track at `index`, on its first
/// or its second half (`after`).
///
/// The dragged track goes into the frame that holds the header. A group track is
/// the start of its frame: before it is out of the frame, after it is in the frame.
fn drop_place(project: &Project, index: usize, after: bool) -> Option<TrackDrop> {
    let track = project.tracks().get(index)?;
    let group = if after && track.routing.group {
        Some(track.id)
    } else {
        project.group_of(track.id)
    };
    Some(TrackDrop {
        index: index + usize::from(after),
        group,
    })
}

/// Accept a dragged track on `response`, the header or the strip of the track at
/// `index` in a view with `order`: before it (left or top half) or after it, and in the group that has it
/// there. A line shows the place. Give the target while the pointer is over it, so
/// that the view can light the frame of the group.
pub fn accept_drop(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    (index, order): (usize, Order),
    actions: &mut Vec<Action>,
) -> Option<Target> {
    let drag = response.dnd_hover_payload::<TrackDrag>()?;
    let over = controller.project().tracks().get(index)?.id;
    if over == drag.0 {
        return None;
    }
    let pointer = ui.ctx().pointer_hover_pos()?;
    let rect = response.rect;
    let rows = order == Order::Down;
    let after = if rows {
        pointer.y > rect.center().y
    } else {
        pointer.x > rect.center().x
    };
    let place = drop_place(controller.project(), index, after)?;
    if !plan(ui, response, controller, place, actions) {
        return None;
    }
    let stroke = ui.visuals().selection.stroke;
    if rows {
        let y = if after { rect.bottom() } else { rect.top() };
        ui.painter().hline(rect.x_range(), y, stroke);
    } else {
        let x = if after { rect.right() } else { rect.left() };
        ui.painter().vline(x, rect.y_range(), stroke);
    }
    Some(Target {
        over,
        group: place.group,
    })
}

/// Accept a dragged track on the free area `rect` after the last track: the
/// track goes to the end of the list, out of all groups.
pub fn accept_drop_at_end(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let over = |p| rect.contains(p);
    if DragAndDrop::has_payload_of_type::<TrackDrag>(ui.ctx())
        && ui.ctx().pointer_hover_pos().is_some_and(over)
    {
        let place = TrackDrop {
            index: controller.project().tracks().len(),
            group: None,
        };
        plan(ui, response, controller, place, actions);
    }
}

/// Tell the drop of the dragged track at `place` in the label at the pointer, and
/// do it at the release. Give `false` if the track cannot go there.
fn plan(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    place: TrackDrop,
    actions: &mut Vec<Action>,
) -> bool {
    let Some(drag) = response.dnd_hover_payload::<TrackDrag>() else {
        return false;
    };
    let plan = controller.plan_track_drop(drag.0, place);
    let possible = plan.is_ok();
    dnd::set_label(ui.ctx(), plan);
    // A refused drop goes to the controller too: its message tells the reason.
    if dnd::take::<TrackDrag>(response).is_some() {
        actions.push(TrackAction::Drop(drag.0, place).into());
    }
    possible
}
