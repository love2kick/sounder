//! The Session view: a grid of clip slots. Tracks are columns, scenes are rows.
//! The first column has the scene buttons, so they are visible without a scroll.
//!
//! A project with tracks always shows at least [`MIN_ROWS`] rows. The rows
//! under the last scene are free rows: a free row becomes a scene (with the
//! free rows above it) when it gets a clip or a click on its scene button.
//! Thus the project file gets no empty scenes that the user did not ask for.
//!
//! All cells (full slots, empty slots, scene buttons, stop buttons) are one
//! rectangle of [`CELL_WIDTH`] × [`CELL_HEIGHT`] that [`paint_cell`] paints:
//! the launch area on the left, the body on the right.
//!
//! A full slot:
//!
//! - The launch area: the state mark, and under it the kind of the clip ("MIDI" or
//!   "Audio"). A press sends a press to the engine, the release sends a release. Thus the
//!   gate and repeat launch modes work with the mouse. In the mode of new clips
//!   (toggle), a press on a clip that plays stops it.
//! - The body: the clip name, the length with the repeats in the line, the notes, and a thin
//!   line that shows the play position. A click selects the slot, a double-click opens
//!   the clip editor, a drag moves the clip to another slot (with Ctrl: copies
//!   it), a right-click opens the slot menu.
//! - While the clip gets the notes of the keys, "●" shows at the right of the body: a
//!   click ends the overdub.
//!
//! An empty slot:
//!
//! - The launch area (■) stops the track.
//! - The body says "Empty": a click there selects the slot and does nothing else.
//! - Under the pointer and in the selected slot, the right part of the body is a button:
//!   "+ 4 bars" on a MIDI track (an empty clip with the length of the line, the editor
//!   opens), "+ file…" on an audio track.
//! - The cell takes clips, files and browser items.
//!
//! No cell has a record button: a person selects a cell and uses "●" of the transport
//! bar, R or the slot menu (see [`record`]). A slot that records shows the count-in beats
//! and the bars, and a click on it ends the recording at the next bar.
//!
//! The length of a line shows small under its name. A click on it opens the lengths.
//!
//! A launch gives all tracks to the grid: the arrangement is silent until "Back
//! to the Arrangement" or a play in the Arrangement view. A waiting cell fills up
//! until its clip starts.
//!
//! A scene has the same two parts: the launch area launches the scene, the
//! name selects it (click), renames it (double-click), moves it (drag) and
//! opens the scene menu (right-click).
//!
//! The keys move the selected slot: Left and Right over the visible tracks
//! (left of the first track: the scene column), Up and Down over the rows
//! (the selected scene follows). Shift and an arrow key make a rectangle of
//! slots. Enter launches the selected slot, or the selected scene in the scene
//! column. N makes a clip in the selected slot, R records into it. Delete, Ctrl+C, Ctrl+X, Ctrl+V and Ctrl+D act on the rectangle as
//! one undo step.
//!
//! A click on a track header selects the track. A right-click on it opens the
//! track menu. A right-click on the empty area adds a track. The header has
//! the arm, mute and solo buttons of [`super::track_controls`]. The "Mixer
//! row" check box shows a volume and a pan slider under each column.

mod cells;
mod record;

use std::ops::Range;

use eframe::egui::{
    self, Button, Color32, ComboBox, DragAndDrop, DragValue, Id, Key, Label, Pos2, Rect, Response,
    RichText, ScrollArea, Sense, Slider, Stroke, Ui, Vec2b, vec2,
};
use sounder_core::time::TimeSignature;
use sounder_engine::{ChannelTarget, LaneStatus, LaunchMode, Quantization, Queued, TrackId};
use sounder_model::{
    ChainRef, FollowAction, FollowKind, Project, SceneModel, SlotState, TrackModel,
};

use cells::{
    RecordText, bars_text, duplicate, launch_hover, line_length_items, new_clip, record_text,
    slot_length_text, slot_menu,
};

pub use record::{RecordPress, record_press};

use super::actions::Action;
use super::edge_scroll;
use super::groups::{self, Order, Run, Runs};
use super::mixer::TrackDrag;
use super::theme::{GROUP_BACK, Palette};
use super::{View, menus, track_controls, track_name};
use crate::controller::{ClipRef, Controller, GridPart, LearnTarget, Place};
use crate::gui::info::Hint;

/// The width of a slot cell in points. Eight track columns and the scene
/// column fit a window of 1400 points with the browser open, and the track
/// header keeps room for the start of the name.
const CELL_WIDTH: f32 = 120.0;

/// The height of a slot cell in points: the clip name, then the length and the
/// note or step picture side by side, then the progress line. Eight lines and the
/// stop buttons fit a window of 1400 × 860 points with the detail area open.
const CELL_HEIGHT: f32 = 30.0;

/// The least height of the buttons over the lines.
const CORNER_BUTTON_HEIGHT: f32 = 16.0;

/// The width of the length of a line. The state of the order starts after it.
const LINE_LENGTH_WIDTH: f32 = 60.0;

/// The height of the first text line of a cell (the name).
const NAME_HEIGHT: f32 = 15.0;

/// The height of the small second text line of a cell (the length).
const INFO_HEIGHT: f32 = 11.0;

/// The width of the length text of a full cell. The picture starts after it, at a
/// place that does not depend on the text.
const LENGTH_WIDTH: f32 = 52.0;

/// The height of the progress line at the bottom of a cell.
const PROGRESS_HEIGHT: f32 = 2.0;

/// The width of the launch area of a cell in points: the word "Audio" fits under the mark.
const LAUNCH_WIDTH: f32 = 28.0;

/// The width of the button "+ 4 bars" or "+ file…" at the right of an empty slot.
const ADD_WIDTH: f32 = 61.0;

/// The free space around the plate of this button, in points.
const ADD_GAP: f32 = 3.0;

/// The strength of the stop marks of the empty slots outside the selected line.
const FAINT: f32 = 0.55;

/// The width of the overdub mark (●) of a MIDI clip that gets notes.
const OVERDUB_WIDTH: f32 = 18.0;

/// The corner radius of a cell in points.
const CORNER: f32 = 3.0;

/// The inner margin of the texts and the picture of a cell in points.
const MARGIN: f32 = 4.0;

/// The least number of rows of the grid of a project with tracks:
/// the rows under the last scene are free rows.
pub(super) const MIN_ROWS: usize = 8;

/// The space between two cells in points.
const SPACING: f32 = 4.0;

/// The width of the border of a selected slot in points.
const SELECTED_WIDTH: f32 = 2.0;

/// The denominators of the time signature menu.
const DENOMINATORS: [u8; 4] = [2, 4, 8, 16];

/// The number of recent projects that an empty project shows as buttons.
pub const RECENT_BUTTONS: usize = 3;

/// A slot (track, scene index).
type Cell = (TrackId, usize);

/// A block of slots: the tracks in the grid order and the rows.
type Block = (Vec<TrackId>, Range<usize>);

/// The size of the arm, mute and solo buttons in a track header, in points.
const KIT_BUTTON: egui::Vec2 = vec2(22.0, 16.0);

/// The drag payload of a scene (scene index).
pub(super) struct SceneDrag(pub(super) usize);

/// A press that can select a rectangle of slots.
#[derive(Debug, Clone, Copy)]
struct Band {
    /// The slot of the press: one corner of the rectangle.
    from: Cell,
    /// Tells if Shift was down at the press: a click without a drag then
    /// extends the selection to the slot.
    shift: bool,
    /// Tells if the pointer moved: the press is a drag.
    drag: bool,
}

/// The state of the Session view between frames.
#[derive(Default)]
pub struct SessionUi {
    /// The slot that the user holds down with the primary mouse button.
    held: Option<Cell>,
    /// The slot cells of the last frame, for a file drop on a slot.
    slot_rects: Vec<(Rect, TrackId, usize)>,
    /// The frames of the groups in the last frame.
    #[cfg(test)]
    group_rects: Vec<(TrackId, Rect)>,
    /// The selected slot: the target of the slot keys. It can be empty.
    selected_slot: Option<Cell>,
    /// The other corner of the rectangle selection, or `None` for one slot.
    anchor: Option<Cell>,
    /// The selected block of this frame: the rectangle of `selected_slot` and `anchor`.
    block: Option<Block>,
    /// The press that selects a rectangle with the mouse, or `None`.
    band: Option<Band>,
    /// The slot that the grid scrolls into view.
    scroll_to_slot: Option<Cell>,
    /// The slot that Enter pressed: the release of Enter releases it.
    enter_held: Option<Cell>,
    /// Tells if the mixer row with a volume and a pan slider shows under the grid.
    pub mixer_row: bool,
    /// The scene of the open scene settings window.
    scene_window: Option<usize>,
    /// The slot of the open clip launch window.
    launch_window: Option<Cell>,
    /// The track whose header the grid scrolls into view in the next frame.
    scroll_to: Option<TrackId>,
    /// The empty slot that the last press hit, for the double-click.
    empty_press: Option<Cell>,
    /// The empty slot and the time of the last release on it. A press on the
    /// same slot soon after is the second click of a double-click.
    empty_release: Option<(Cell, f64)>,
    /// Tells if the computer keyboard piano plays notes: W is then a note, not the warp key.
    pub keyboard_piano: bool,
    /// Tells if R is a note ("Keys in scale"), not the record key.
    pub r_plays: bool,
    /// The newest recent projects, for the buttons of an empty project (at most [`RECENT_BUTTONS`]).
    pub recent_projects: Vec<std::path::PathBuf>,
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

    /// Give the rectangle of a slot cell in the last frame, or `None` if the
    /// grid did not show it.
    #[cfg(test)]
    pub fn slot_rect(&self, cell: Cell) -> Option<Rect> {
        self.slot_rects
            .iter()
            .find(|&&(_, track, scene)| (track, scene) == cell)
            .map(|&(rect, ..)| rect)
    }

    /// The height of a track header in the last frame, in points.
    #[cfg(test)]
    pub fn header_height(&self) -> f32 {
        self.header_height
    }

    /// The frames of the groups in the last frame with their group tracks, for
    /// the window tests.
    #[cfg(test)]
    pub fn group_rects(&self) -> &[(TrackId, Rect)] {
        &self.group_rects
    }

    /// Scroll the grid so that the header of `track` is visible in the next frame.
    pub fn scroll_to(&mut self, track: TrackId) {
        self.scroll_to = Some(track);
    }

    /// Tell if a slot is selected: then the Delete key clears it, not the track.
    pub fn has_selected_slot(&self) -> bool {
        self.selected_slot.is_some()
    }

    /// The selected slot (track, scene index), or `None`.
    pub fn selected_slot(&self) -> Option<Cell> {
        self.selected_slot
    }

    /// The selected slot and the other corner of the rectangle selection.
    #[cfg(test)]
    pub fn selection(&self) -> (Option<Cell>, Option<Cell>) {
        (self.selected_slot, self.anchor)
    }

    /// Select one slot: the rectangle selection ends.
    fn select(&mut self, cell: Cell) {
        self.selected_slot = Some(cell);
        self.anchor = None;
    }

    /// Move the selection to the slot of the same scene of `track`, if a slot is selected.
    pub fn follow_track(&mut self, track: TrackId) {
        if let Some((_, scene)) = self.selected_slot {
            self.select((track, scene));
        }
    }

    /// Select no slot: the keys act on the selected scene.
    fn select_none(&mut self) {
        self.selected_slot = None;
        self.anchor = None;
    }

    /// Select the slots of `tracks` in the rows `rows`: the new place of a moved block.
    pub fn select_block(&mut self, tracks: &[TrackId], rows: Range<usize>) {
        if let (Some(&first), Some(&last)) = (tracks.first(), tracks.last())
            && !rows.is_empty()
        {
            self.select((first, rows.start));
            self.set_corner((last, rows.end - 1));
        }
    }

    /// Make a rectangle from the selected slot to `corner`.
    fn set_corner(&mut self, corner: Cell) {
        self.anchor = Some(corner).filter(|&c| Some(c) != self.selected_slot);
    }

    /// The selected block, if it has more than one slot and `cell` is in it:
    /// a drag and the slot menu then act on the block.
    fn block_with(&self, cell: Cell) -> Option<Block> {
        self.block
            .clone()
            .filter(|(tracks, rows)| tracks.len() * rows.len() > 1 && self.is_selected(cell))
    }

    /// The full slots that a drag of `cell` moves: those of the selected block, or the cell.
    pub fn dragged_cells(&self, controller: &Controller, cell: Cell) -> Vec<Cell> {
        let (tracks, rows) = (self.block_with(cell)).unwrap_or((vec![cell.0], cell.1..cell.1 + 1));
        block_cells(controller, &tracks, &rows)
    }

    /// Select the line `scene` and scroll the grid to it.
    pub fn show_scene(&mut self, controller: &Controller, scene: usize) {
        self.select_none();
        self.scroll_to_slot = shown_tracks(controller.project())
            .first()
            .map(|&track| (track, scene));
    }

    /// Follow the pointer of a press that selects a rectangle, and end it at
    /// the release. The slot under the pointer (or the nearest one) is the
    /// selected slot, the slot of the press is the other corner.
    fn follow_band(&mut self, ui: &Ui, controller: &Controller, actions: &mut Vec<Action>) {
        let Some(mut band) = self.band else {
            return;
        };
        let (down, moved, pointer) = ui.input(|input| {
            let pointer = &input.pointer;
            (
                pointer.primary_down(),
                pointer.is_decidedly_dragging(),
                pointer.latest_pos(),
            )
        });
        band.drag |= down && moved;
        if band.drag
            && let Some(cell) = pointer.and_then(|p| self.nearest_slot(p))
        {
            self.select(cell);
            self.set_corner(band.from);
        }
        self.band = down.then_some(band);
        if down || !(band.drag || band.shift) {
            return;
        }
        if !band.drag {
            let corner = self.anchor.or(self.selected_slot);
            self.select(band.from);
            if let Some(corner) = corner {
                self.set_corner(corner);
            }
        }
        // The selected scene follows the row, as with the arrow keys.
        if let Some((_, row)) = self.selected_slot
            && row < controller.project().scenes().len()
            && row != controller.selected_scene()
        {
            actions.push(Action::SelectScene(row));
        }
    }

    /// Give the slot at `position`, or the nearest slot that the grid shows.
    fn nearest_slot(&self, position: Pos2) -> Option<Cell> {
        self.slot_rects
            .iter()
            .min_by(|(a, ..), (b, ..)| {
                let distance = |rect: &Rect| rect.distance_sq_to_pos(position);
                distance(a).total_cmp(&distance(b))
            })
            .map(|&(_, track, scene)| (track, scene))
    }

    /// Tell if a slot is in the selected block.
    fn is_selected(&self, (track, row): Cell) -> bool {
        self.block
            .as_ref()
            .is_some_and(|(tracks, rows)| rows.contains(&row) && tracks.contains(&track))
    }

    /// Give the rectangle of `selected_slot` and `anchor` over the tracks in
    /// `shown` (the grid order), or `None` without a selected slot.
    fn make_block(&self, shown: &[TrackId]) -> Option<Block> {
        let (track, row) = self.selected_slot?;
        let (other, other_row) = self.anchor.unwrap_or((track, row));
        let a = shown.iter().position(|&t| t == track)?;
        let b = shown.iter().position(|&t| t == other)?;
        Some((
            shown[a.min(b)..=a.max(b)].to_vec(),
            row.min(other_row)..row.max(other_row) + 1,
        ))
    }
}

/// Give the tracks that the grid shows: the tracks of folded groups do not show.
fn shown_tracks(project: &Project) -> Vec<TrackId> {
    project
        .tracks()
        .iter()
        .filter(|t| !project.is_hidden(t.id))
        .map(|t| t.id)
        .collect()
}

/// Show the toolbar, the grid and the settings windows. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut SessionUi,
    selected: Option<TrackId>,
    actions: &mut Vec<Action>,
) {
    // A slot of a track that is gone or hidden, or under the last row, is not selected.
    let shown = shown_tracks(controller.project());
    let rows = row_count(controller.project());
    let valid = |cell: &Cell| shown.contains(&cell.0) && cell.1 < rows;
    state.selected_slot = state.selected_slot.filter(valid);
    state.anchor = state
        .anchor
        .filter(valid)
        .filter(|_| state.selected_slot.is_some());
    state.block = state.make_block(&shown);
    toolbar(ui, controller, state, actions);
    super::line_light::separator(ui);

    state.slot_rects.clear();
    let mut down_now = None;

    // A solid scroll bar: a person sees that more tracks are to the right.
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    let area = ScrollArea::both().auto_shrink([false, false]);
    // Only the headers take a track, and only the lines take a line.
    let axes = Vec2b::new(
        !DragAndDrop::has_payload_of_type::<SceneDrag>(ui.ctx()),
        !DragAndDrop::has_payload_of_type::<TrackDrag>(ui.ctx()),
    );
    edge_scroll::show_area(ui, Id::unique("session grid"), area, axes, |ui| {
        // The background takes the right-clicks on the empty area. The
        // grid cells are on top of it.
        let view = ui.clip_rect();
        let background = menus::clickable(ui, "session background", |ui| {
            ui.set_min_size(ui.available_size());
            grid(ui, controller, state, selected, &mut down_now, actions);
            if let Some(hint) = no_scenes_hint(controller.project()) {
                ui.add_space(4.0);
                ui.weak(hint);
            }
        });
        if let Some(hint) = empty_hint(controller.project()) {
            let bottom = centered_hint(ui, view, hint);
            recent_buttons(ui, view, bottom, &state.recent_projects, actions);
        }
        super::browser::accept_drop(ui, &background, controller, Place::NewTrack, actions);
        // A dragged track goes to the end on the area right of the last track.
        let slots = state.slot_rects.iter().map(|(rect, ..)| rect.right());
        let after = view.with_min_x(slots.fold(view.left(), f32::max) + SPACING);
        groups::accept_drop_at_end(ui, &background, controller, after, actions);
        background.context_menu(|ui| menus::add_menu(ui, actions));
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
            area.context_menu(|ui| menus::add_menu(ui, actions));
        }
    });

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

    state.follow_band(ui, controller, actions);
    keys(ui, controller, state, &shown, actions);
    scene_window(ui.ctx(), controller, state, actions);
    launch_window(ui.ctx(), controller, state, actions);
}

/// Paint the hint of a project without tracks in the middle of `view`.
/// Gives the bottom of the hint text.
fn centered_hint(ui: &Ui, view: Rect, hint: &str) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().weak_text_color();
    let mut job = egui::text::LayoutJob::simple(
        hint.to_owned(),
        font,
        color,
        (view.width() - 32.0).clamp(100.0, 520.0),
    );
    job.halign = egui::Align::Center;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let at = view.center() - galley.rect.center().to_vec2();
    let bottom = at.y + galley.rect.bottom();
    ui.painter().galley(at, galley, color);
    bottom
}

/// Show a button for each recent project under the hint of an empty project
/// (`top` is the bottom of the hint).
fn recent_buttons(
    ui: &mut Ui,
    view: Rect,
    top: f32,
    recent: &[std::path::PathBuf],
    actions: &mut Vec<Action>,
) {
    if recent.is_empty() {
        return;
    }
    let area = Rect::from_min_max(egui::pos2(view.left(), top + 12.0), view.max);
    let layout = egui::Layout::top_down(egui::Align::Center);
    ui.scope_builder(egui::UiBuilder::new().max_rect(area).layout(layout), |ui| {
        ui.weak("Recent projects");
        for path in recent.iter().take(RECENT_BUTTONS) {
            let name = path.file_stem().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            if ui
                .button(name)
                .hint(format!("Open {}", path.display()))
                .clicked()
            {
                actions.push(Action::OpenRecentProject(path.clone()));
            }
        }
    });
}

/// Give the number of rows of the grid: the scenes, and free rows under them
/// up to [`MIN_ROWS`] when the project has tracks.
fn row_count(project: &Project) -> usize {
    if project.tracks().is_empty() {
        project.scenes().len()
    } else {
        project.scenes().len().max(MIN_ROWS)
    }
}

/// The frames around the columns of the groups.
struct GroupFrames {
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
    fn new(ui: &Ui, project: &Project) -> Self {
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

    /// Make the space for the frame lines before the column `column`.
    fn space(&self, ui: &mut Ui, column: usize) {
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

    /// Show the frames and the bands around the grid cells in `area`.
    fn show(&self, ui: &mut Ui, controller: &Controller, area: Rect, actions: &mut Vec<Action>) {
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
                        actions.push(Action::StopClips(Some(track.id)));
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

/// Show the mixer row under the grid: a volume and a pan slider for each column.
fn mixer_row(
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

/// Show the toolbar in groups: the launch grid, launch and stop, record,
/// scenes and tracks.
fn toolbar(ui: &mut Ui, controller: &Controller, state: &mut SessionUi, actions: &mut Vec<Action>) {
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
            .hint("Stop the clips of all tracks at the next grid step. All tracks are silent then.")
            .clicked()
        {
            actions.push(Action::StopClips(None));
        }
        let off = controller.is_off_arrangement();
        let back = Button::new("Back to the Arrangement").selected(off);
        if ui
            .add_enabled(off, back)
            .why("Back to the Arrangement: the arrangement plays already")
            .hint("Stop all clips of the grid and give all tracks back to the arrangement. If the transport plays, the song goes on from its position.")
            .clicked()
        {
            actions.push(Action::BackToArrangement);
        }
        super::line_light::separator(ui);
        let recording = controller.is_arrangement_recording();
        if ui
            .add(Button::new("● Record to the arrangement").selected(recording))
            .hint(
                "Record a played session: the clips that you launch and the armed tracks go into \
                 the arrangement. Click again to stop the recording. \"●\" of the transport \
                 bar records into the selected cell.",
            )
            .clicked()
        {
            actions.push(Action::ArrangementRecord(!recording));
        }
        super::line_light::separator(ui);
        if ui
            .button("+ Scene")
            .hint("Add a scene at the bottom (Ctrl+Shift+I)")
            .clicked()
        {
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
        super::line_light::separator(ui);
        ui.menu_button("+ Track", |ui| menus::add_menu(ui, actions))
            .response
            .hint("Add a track with an instrument, an audio track or a return track at the end. Right-click the empty area for the same menu.");
        super::line_light::separator(ui);
        ui.checkbox(&mut state.mixer_row, "Mixer row")
            .hint("Show a volume and a pan slider under each track column");
    });
}

/// Show the scene keys and the MIDI learn items for the scene buttons.
fn scene_keys_menu(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    ui.label("Up and Down: select the scene above or below (also with a selected slot).");
    ui.label("Left and Right: select a slot. Left of the first track: the scene.");
    ui.label("Enter: launch the selected slot, or the selected scene.");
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

/// The keys of the Session view: the slot and scene selection, the launch,
/// the edits of the selected block, W for warp. `shown` is the tracks of the
/// grid in their order.
fn keys(
    ui: &Ui,
    controller: &Controller,
    state: &mut SessionUi,
    shown: &[TrackId],
    actions: &mut Vec<Action>,
) {
    // The release of Enter ends a gate or repeat launch, also after a focus change.
    if ui.input(|i| i.key_released(Key::Enter))
        && let Some((track, scene)) = state.enter_held.take()
    {
        actions.push(Action::ReleaseSlot(track, scene));
    }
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
    let keys = ui.input(|input| {
        let modifiers = input.modifiers;
        // Shift is allowed: Shift and an arrow make a rectangle.
        let arrows = !modifiers.command && !modifiers.alt;
        let step =
            |key: Key, step: (isize, isize)| (arrows && input.key_pressed(key)).then_some(step);
        let command = |key: Key| modifiers.command && input.key_pressed(key);
        SlotKeys {
            step: step(Key::ArrowUp, (0, -1))
                .or_else(|| step(Key::ArrowDown, (0, 1)))
                .or_else(|| step(Key::ArrowLeft, (-1, 0)))
                .or_else(|| step(Key::ArrowRight, (1, 0))),
            extend: modifiers.shift,
            enter: !modifiers.any() && input.key_pressed(Key::Enter),
            copy: command(Key::C),
            cut: command(Key::X),
            paste: command(Key::V),
            duplicate: command(Key::D),
            delete: input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace),
            new: !modifiers.any() && input.key_pressed(Key::N),
            record: !modifiers.any() && !state.r_plays && input.key_pressed(Key::R),
        }
    });
    if let Some(step) = keys.step {
        move_selection(controller, state, shown, step, keys.extend, actions);
    }
    if keys.enter {
        match state.selected_slot {
            Some((track, scene)) if scene < controller.project().scenes().len() => {
                if let Some(model) = controller.project().track(track) {
                    actions.push(press_action(controller, model, scene));
                    state.enter_held = Some((track, scene));
                }
            }
            Some(_) => {}
            None => actions.push(Action::LaunchSelectedScene),
        }
    }
    if (keys.new || keys.record)
        && let Some(cell) = state.selected_slot
        && let Some(track) = controller.project().track(cell.0)
    {
        if keys.new {
            new_key(controller, track, cell.1, state, actions);
        } else {
            actions.extend(record_key(controller, track, cell.1));
        }
    }
    let Some((tracks, rows)) = state.block.clone() else {
        return;
    };
    if keys.copy {
        actions.push(Action::CopySlots(tracks.clone(), rows.clone()));
    }
    if keys.cut {
        actions.push(Action::CutSlots(tracks.clone(), rows.clone()));
    }
    if keys.paste {
        actions.push(Action::PasteSlot(tracks[0], rows.start));
    }
    if keys.duplicate {
        duplicate(controller, state, &tracks, &rows, actions);
    }
    if keys.delete {
        // Delete also cancels the recordings of the selected slots.
        for &track in &tracks {
            let records = |row: usize| {
                let slot_state = controller.slot_state(track, row);
                controller.project().slot(track, row).is_none() && slot_state != SlotState::Empty
            };
            if rows.clone().any(records) {
                actions.push(Action::CancelSlotRecord(track));
            }
        }
        actions.push(Action::ClearSlots(tracks, rows));
    }
}

/// N on a slot: make a MIDI clip in an empty slot, or select a file on an audio track.
fn new_key(
    controller: &Controller,
    track: &TrackModel,
    scene: usize,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    if controller.slot_state(track.id, scene) != SlotState::Empty {
        return;
    }
    if track.is_midi() {
        new_clip((track.id, scene), state, actions);
    } else if !track.routing.group {
        actions.push(Action::OpenSlotDialog(track.id, scene));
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
        SlotState::Empty => Action::RecordSlot(id, scene),
        _ if controller.project().slot(id, scene).is_some() => Action::OverdubClip(id, scene),
        _ => Action::PressSlot(id, scene),
    })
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

/// Move the selected slot by `step` (column, row) over the tracks in
/// `shown` and the rows of the grid. Left of the first track is the scene
/// column: then no slot is selected and Up and Down move the selected scene.
/// With `extend`, the slot before the move stays the other corner of a
/// rectangle. The selected scene follows the row, and the grid scrolls to the slot.
fn move_selection(
    controller: &Controller,
    state: &mut SessionUi,
    shown: &[TrackId],
    (columns, rows): (isize, isize),
    extend: bool,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let row_total = row_count(project);
    let scenes = project.scenes().len();
    if row_total == 0 {
        return;
    }
    // The column -1 is the scene column.
    let column = state
        .selected_slot
        .and_then(|(track, _)| shown.iter().position(|&t| t == track))
        .map_or(-1, |index| index as isize);
    let row = state
        .selected_slot
        .map_or(controller.selected_scene(), |(_, row)| row);
    // A rectangle has no scene cells.
    let first = if extend && column >= 0 { 0 } else { -1 };
    let new_column = (column + columns).clamp(first, shown.len() as isize - 1);
    if new_column < 0 {
        state.select_none();
        if rows != 0 {
            actions.push(Action::MoveSceneSelection(rows));
        } else if row < scenes {
            actions.push(Action::SelectScene(row));
        }
        return;
    }
    let new_row = row.saturating_add_signed(rows).min(row_total - 1);
    let cell = (shown[new_column as usize], new_row);
    // The first Shift move keeps the slot before it as the other corner.
    let corner = state.anchor.or(state.selected_slot);
    state.select(cell);
    if extend {
        state.anchor = corner.filter(|&c| c != cell);
    }
    state.scroll_to_slot = Some(cell);
    if new_row < scenes && new_row != controller.selected_scene() {
        actions.push(Action::SelectScene(new_row));
    }
}

/// Give the full slots of a block.
fn block_cells(controller: &Controller, tracks: &[TrackId], rows: &Range<usize>) -> Vec<Cell> {
    let cells = rows
        .clone()
        .flat_map(|row| tracks.iter().map(move |&t| (t, row)));
    cells
        .filter(|&(track, row)| controller.project().slot(track, row).is_some())
        .collect()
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
                Action::LeaveLineOrder
            } else {
                Action::PlayLines(None)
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
            actions.push(Action::OpenMakeSong);
        }
    });
}

/// Give the action of Enter on a slot: a record on an empty slot of an armed
/// MIDI track, else a slot press.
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
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let status = controller.scene_status();
    let selected = controller.selected_scene() == scene;
    let palette = Palette::of_ui(ui);
    let (mark, fill) = if status.queued == Some(scene) {
        ("◌", slot_fill(&palette, SlotState::Queued))
    } else if status.playing == Some(scene) {
        ("▶", slot_fill(&palette, SlotState::Playing))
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
    let rect = cell_rect(ui);
    let (launch_rect, body) = cell_parts(rect);
    let id = egui::Id::unique(("session scene", scene));
    let launch = ui
        .interact(launch_rect, id.with("launch"), Sense::click())
        .hint("Launch the line: only its clips play, in a loop. A track with an empty cell is silent.");
    let name = ui
        .interact(body, id.with("name"), Sense::click_and_drag())
        .hint_with(|| scene_hover(controller, model));
    launch.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, mark));
    name.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &label));
    let hovered = launch.hovered() || name.hovered();
    let visuals = ui.visuals();
    let plate = match fill {
        Some(fill) => Plate::full(&palette, fill, hovered),
        None if selected => Plate {
            fill: visuals.selection.bg_fill,
            stroke: visuals.selection.stroke,
        },
        None => Plate::empty(ui, hovered),
    };
    let color = model.color.map(menus::palette_color);
    let mark_color = if fill.is_some() {
        palette.cell_text
    } else {
        palette.strong
    };
    paint_plate(ui.painter(), rect, plate);
    if status.queued == Some(scene) {
        // The tracks of a line start together: each that waits has the ticks.
        let waits = |lane: &LaneStatus| lane.queued == Some(Queued::Launch(scene));
        let tracks = controller.project().tracks().iter();
        let lane = tracks
            .filter_map(|track| controller.lane_status(track.id))
            .find(waits);
        paint_wait(ui, controller, rect, lane);
    }
    paint_mark(ui, rect, mark, mark_color);
    if let Some(color) = color {
        let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
        ui.painter().rect_filled(bar, CORNER, color);
    }
    let text = ui.visuals().strong_text_color();
    paint_text(ui, text_area(body), plain_job(ui, &label, text));
    let length = line_length(ui, controller, body, scene, model, actions);
    if let Some(state) = order_text(controller, scene, model) {
        let area = info_area(body);
        let area = area.with_min_x(area.left() + LINE_LENGTH_WIDTH);
        paint_text(ui, area, small_job(ui, &state, mark_color));
    }
    if launch.clicked() {
        actions.push(Action::LaunchScene(scene));
    }
    if name.double_clicked() {
        actions.push(Action::OpenSceneRename(scene));
    } else if name.clicked() {
        actions.push(Action::SelectScene(scene));
        state.select_none();
    }
    name.dnd_set_drag_payload(SceneDrag(scene));
    let whole = launch.union(name).union(length);
    if let Some(from) = super::dnd::take::<SceneDrag>(&whole) {
        actions.push(Action::MoveScene(from.0, scene));
    }
    if whole.dnd_hover_payload::<SceneDrag>().is_some() {
        drop_frame(ui, rect);
    }
    whole.context_menu(|ui| scene_menu(ui, controller, scene, model, state, actions));
}

/// Give the state of a line in the order: "2/4" for the second of four passes of
/// the line that plays, "next" for the line after it, or `None`.
fn order_text(controller: &Controller, scene: usize, model: &SceneModel) -> Option<String> {
    let order = controller.line_order()?;
    let playing = controller.scene_status().playing == Some(scene);
    if playing {
        Some(format!("{}/{}", order.pass + 1, model.repeat_count()))
    } else {
        (order.next == Some(scene)).then(|| "next".to_owned())
    }
}

/// Show the length and the repeats of a line under its name: weak for the length of the longest
/// clip, strong for a length that the user set. A click opens the lengths.
fn line_length(
    ui: &Ui,
    controller: &Controller,
    body: Rect,
    scene: usize,
    model: &SceneModel,
    actions: &mut Vec<Action>,
) -> Response {
    let area = info_area(body);
    let area = area.with_max_x(area.left() + LINE_LENGTH_WIDTH - 4.0);
    let set = model.fixed_bars().is_some();
    let mut text = bars_text(f64::from(controller.line_bars(scene)), 4);
    let repeats = model.repeat_count();
    if repeats > 1 {
        text.push_str(&format!(" ×{repeats}"));
    }
    let length = ui
        .interact(
            area.expand2(vec2(MARGIN - 1.0, 1.0)),
            egui::Id::unique(("session scene length", scene)),
            Sense::click(),
        )
        .hint_with(|| {
            let from = if set {
                "You set it."
            } else {
                "It is the length of the longest clip."
            };
            format!(
                "Length of the line: {text}. {from} New clips and recordings get this length. \
                 A longer clip keeps its own length. In order and in the song the line plays \
                 {repeats} times. Click to change it."
            )
        });
    length.widget_info(|| {
        let label = format!("Line length {text}");
        egui::WidgetInfo::labeled(egui::Role::Button, true, label)
    });
    let color = if set || length.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    if length.hovered() {
        let stroke = ui.visuals().widgets.hovered.bg_stroke;
        ui.painter()
            .rect_stroke(length.rect, CORNER, stroke, egui::StrokeKind::Inside);
    }
    paint_text(ui, area, small_job(ui, &text, color));
    egui::Popup::menu(&length).show(|ui| line_length_items(ui, controller, scene, model, actions));
    length
}

/// Show the scene button of a free row: a click on it makes the row a scene
/// (with the free rows above it), and the launch area launches it. The first
/// free row (`first`) shows the names for a new line.
fn free_scene_cell(
    ui: &mut Ui,
    scene: usize,
    first: bool,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let rect = cell_rect(ui);
    let (launch_rect, body) = cell_parts(rect);
    let id = egui::Id::unique(("session free scene", scene));
    let launch = ui
        .interact(launch_rect, id.with("launch"), Sense::click())
        .hint("Free row. A click makes it a scene and launches it: all tracks stop.");
    let name = ui
        .interact(body, id.with("name"), Sense::click())
        .hint("Free row. A click makes it a scene. A clip in a slot of the row does the same.");
    let label = format!("{}", scene + 1);
    launch.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "▷"));
    name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let hovered = launch.hovered() || name.hovered();
    paint_cell(
        ui,
        rect,
        Plate::empty(ui, hovered),
        "▷",
        mark_color(ui, launch.hovered()),
    );
    let color = ui.visuals().weak_text_color();
    paint_text(ui, text_area(body), plain_job(ui, &label, color));
    if first {
        let names = ui
            .interact(info_area(body), id.with("names"), Sense::click())
            .hint("Make a line with a name: Intro, Verse, Chorus …");
        names.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "+ line…"));
        let color = mark_color(ui, names.hovered());
        paint_text(ui, info_area(body), small_job(ui, "+ line…", color));
        egui::Popup::menu(&names).show(|ui| cells::new_line_items(ui, scene, actions));
    }
    if launch.clicked() {
        actions.push(Action::AddScenes(scene + 1));
        actions.push(Action::LaunchScene(scene));
    } else if name.clicked() {
        actions.push(Action::AddScenes(scene + 1));
        actions.push(Action::SelectScene(scene));
        state.select_none();
    }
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

/// Show the menu of a line: the usual actions first, all others under "More".
fn scene_menu(
    ui: &mut Ui,
    controller: &Controller,
    scene: usize,
    model: &SceneModel,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(format!("{} {}", scene + 1, model.name)).strong());
    let count = controller.project().scenes().len();
    let plays = controller.project().line_plays(scene);
    let mut item = |ui: &mut Ui, enabled: bool, text: &str, action: Action| {
        if ui.add_enabled(enabled, Button::new(text)).clicked() {
            actions.push(action);
            ui.close();
        }
    };
    item(ui, true, "Launch", Action::LaunchScene(scene));
    let from_here = Action::PlayLines(Some(scene));
    item(ui, plays, "Play in order from here", from_here);
    ui.separator();
    ui.menu_button("Rename", |ui| {
        let name = |name: &str| Action::NameScene(scene, name.to_owned());
        cells::line_name_items(ui, name, actions);
        ui.separator();
        if ui.button("Other name…").clicked() {
            actions.push(Action::OpenSceneRename(scene));
            ui.close();
        }
    });
    ui.menu_button("Length and repeats", |ui| {
        line_length_items(ui, controller, scene, model, actions);
    });
    ui.menu_button("Color", |ui| {
        menus::color_items(
            ui,
            model.color,
            "No color",
            |color| Action::SceneColor(scene, color),
            actions,
        );
    });
    ui.separator();
    if ui.button("Duplicate").clicked() {
        actions.push(Action::DuplicateScene(scene));
        ui.close();
    }
    for (text, at) in [("Insert above", scene), ("Insert below", scene + 1)] {
        ui.menu_button(text, |ui| {
            let insert = |name: &str| Action::InsertNamedScene(at, name.to_owned());
            cells::line_name_items(ui, insert, actions);
            ui.separator();
            if ui.button("Without a name").clicked() {
                actions.push(Action::InsertScene(at));
                ui.close();
            }
        });
    }
    let mut item = |ui: &mut Ui, enabled: bool, text: &str, action: Action| {
        if ui.add_enabled(enabled, Button::new(text)).clicked() {
            actions.push(action);
            ui.close();
        }
    };
    let up = Action::MoveScene(scene, scene.saturating_sub(1));
    item(ui, scene > 0, "Move up", up);
    let down = Action::MoveScene(scene, scene + 1);
    item(ui, scene + 1 < count, "Move down", down);
    ui.separator();
    cells::to_arrangement_items(ui, plays, &GridPart::Lines(vec![scene]), actions);
    ui.separator();
    if ui.button("Delete").clicked() {
        actions.push(Action::RemoveScene(scene));
        ui.close();
    }
    ui.menu_button("More", |ui| {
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
    });
}

/// Show the header of a track: the color, the name, the instrument, and the
/// arm, mute and solo buttons, with the track menu.
/// A selected header has the track color as its background. Give the response of
/// the header, and the place under a dragged track.
fn track_header(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    index: usize,
    selected: bool,
    actions: &mut Vec<Action>,
) -> (Response, Option<groups::Target>) {
    let text = RichText::new(format!("{} {}", track.id, track.name)).strong();
    let color = menus::track_color(track, index);
    let mut name_line = Rect::NOTHING;
    let response = menus::clickable(ui, ("session header", track.id.0), |ui| {
        let frame = if selected {
            egui::Frame::new()
                .fill(color.gamma_multiply(0.45))
                .stroke(egui::Stroke::new(1.5, color))
                .corner_radius(3.0)
        } else {
            // The same border without a color: a selection moves nothing.
            egui::Frame::new().stroke(egui::Stroke::new(1.5, Color32::TRANSPARENT))
        };
        frame.show(ui, |ui| {
            // Three lines: the color, the handle and the name on the full
            // width, then the instrument, its badge and the MIDI activity
            // under the name, then the arm, mute and solo buttons.
            ui.vertical(|ui| {
                ui.set_width(CELL_WIDTH - 2.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                let name_left = ui
                    .horizontal(|ui| {
                        let (bar, _) = ui.allocate_exact_size(vec2(4.0, 16.0), Sense::hover());
                        ui.painter().rect_filled(bar, 0.0, color);
                        super::mixer::drag_handle(ui, controller, track, View::Session, actions);
                        let left = ui.cursor().left();
                        let name = ui
                            .add(Label::new(text).truncate().selectable(false))
                            .hint("Click: select the track. Double-click: rename it. Right-click: the track menu.");
                        name_line = name.rect.with_max_x(ui.max_rect().right());
                        left
                    })
                    .inner;
                ui.horizontal(|ui| {
                    ui.add_space((name_left - ui.cursor().left()).max(0.0));
                    header_contents(ui, controller, track, actions);
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.add_space((name_left - ui.cursor().left()).max(0.0));
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.spacing_mut().button_padding = vec2(1.0, 0.0);
                    track_controls::buttons(ui, controller, track, true, KIT_BUTTON, actions);
                });
            });
        });
    });
    if response.clicked() {
        actions.push(Action::SelectTrack(track.id));
    }
    let font = egui::TextStyle::Body.resolve(ui.style());
    let place = ("session name", name_line);
    track_name::show(ui, &response, place, track, font, actions);
    response.context_menu(|ui| menus::track_menu(ui, controller, track, View::Session, actions));
    super::devices::accept_device_drop(
        ui,
        &response,
        controller,
        ChannelTarget::Track(track.id),
        actions,
    );
    let drop = groups::accept_drop(ui, &response, controller, (index, Order::Right), actions);
    (response, drop)
}

/// Show the instrument of a track with its badge, then the MIDI activity of
/// a MIDI track at the right end.
fn header_contents(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    // The activity dot takes this width at the right end.
    let tail = if track.is_midi() { 12.0 } else { 0.0 };
    let badge = super::synth_skin::badge_size(ui, track).x + 4.0;
    // A selectable label takes the clicks: the header background must get them.
    let label = ui
        .scope(|ui| {
            ui.set_max_width((ui.available_width() - badge - tail).max(0.0));
            ui.add(
                Label::new(RichText::new(menus::instrument_label(track)).small())
                    .truncate()
                    .selectable(false),
            )
        })
        .inner
        .hint_with(|| menus::instrument_hover(controller, track));
    let (badge_rect, _) = ui.allocate_exact_size(vec2(badge, label.rect.height()), Sense::hover());
    super::synth_skin::paint_badge(
        ui,
        badge_rect.left_center() + vec2(2.0, 0.0),
        track,
        super::synth_skin::BADGE_FONT,
    );
    let spot = ("session instrument", label.rect.union(badge_rect));
    menus::instrument_spot(ui, controller, track, spot, actions);
    if track.is_midi() {
        sounder_ui::widgets::activity_dot(ui, controller.midi_activity(track.id))
            .hint("MIDI activity: lights up when a note starts");
    }
}

/// Give the hint of a project without tracks, or `None`. It shows in the
/// middle of the grid area.
fn empty_hint(project: &Project) -> Option<&'static str> {
    if !project.tracks().is_empty() {
        return None;
    }
    Some(if project.scenes().is_empty() {
        "No tracks or scenes. Ctrl+Shift+T adds a MIDI track, Ctrl+T an audio track, \
         Ctrl+I loads files, Ctrl+Shift+I adds a scene."
    } else {
        "No tracks. Ctrl+Shift+T adds a MIDI track, Ctrl+T an audio track, Ctrl+I loads files."
    })
}

/// Give the hint of a project with tracks and no scenes, or `None`. It shows
/// under the grid.
///
/// Files that open at the start make tracks with clips on the timeline, but no
/// scene: then the hint names the Arrangement view and the free rows.
fn no_scenes_hint(project: &Project) -> Option<&'static str> {
    (!project.tracks().is_empty() && project.scenes().is_empty()).then_some(
        "No scenes yet: the clips are on the timeline of the Arrangement view (Tab). \
         A clip in a row makes the row a scene. Ctrl+Shift+I adds a scene.",
    )
}

/// The look of a cell: the fill and the border.
#[derive(Debug, Clone, Copy)]
struct Plate {
    fill: Color32,
    stroke: Stroke,
}

impl Plate {
    /// A dim plate with a thin border: an empty slot, a free row, a stop
    /// button. It is lighter under the pointer.
    fn empty(ui: &Ui, hovered: bool) -> Self {
        let visuals = ui.visuals();
        let fill = if hovered {
            visuals.widgets.hovered.weak_bg_fill
        } else {
            visuals.faint_bg_color
        };
        Self {
            fill,
            stroke: visuals.widgets.noninteractive.bg_stroke,
        }
    }

    /// A plate in the clip or state color. It has a border in the text color
    /// under the pointer.
    fn full(palette: &Palette, fill: Color32, hovered: bool) -> Self {
        let stroke = if hovered {
            palette.stroke(1.0, palette.cell_text.gamma_multiply(0.5))
        } else {
            Stroke::NONE
        };
        Self { fill, stroke }
    }
}

/// Allocate the rectangle of one cell: all cells have the same size.
fn cell_rect(ui: &mut Ui) -> Rect {
    ui.allocate_exact_size(vec2(CELL_WIDTH, CELL_HEIGHT), Sense::hover())
        .0
}

/// Split a cell into the launch area on the left and the body.
fn cell_parts(rect: Rect) -> (Rect, Rect) {
    let split = rect.left() + LAUNCH_WIDTH;
    (
        Rect::from_min_max(rect.min, Pos2::new(split, rect.bottom())),
        Rect::from_min_max(Pos2::new(split, rect.top()), rect.max),
    )
}

/// Give the area of the first text line of a cell body (the name).
fn text_area(body: Rect) -> Rect {
    Rect::from_min_size(
        Pos2::new(body.left() + MARGIN, body.top() + 1.0),
        vec2(body.width() - 2.0 * MARGIN, NAME_HEIGHT),
    )
}

/// Give the area of the small second text line of a cell body (the length).
fn info_area(body: Rect) -> Rect {
    Rect::from_min_size(
        text_area(body).left_bottom(),
        vec2(body.width() - 2.0 * MARGIN, INFO_HEIGHT),
    )
}

/// Give the area of the note or step picture of a cell body, right of the length.
fn picture_area(body: Rect) -> Rect {
    let info = info_area(body).shrink2(vec2(0.0, 1.5));
    info.with_min_x(info.left() + LENGTH_WIDTH)
}

/// Paint the thin progress line at the bottom of a cell body, `part` from 0 to 1.
fn paint_progress(ui: &Ui, body: Rect, part: f32, color: Color32) {
    let line = Rect::from_min_size(
        Pos2::new(body.left() + MARGIN, body.bottom() - PROGRESS_HEIGHT - 1.0),
        vec2((body.width() - 2.0 * MARGIN) * part, PROGRESS_HEIGHT),
    );
    ui.painter().rect_filled(line, 0.0, color);
}

/// Paint the plate of a cell.
fn paint_plate(painter: &egui::Painter, rect: Rect, plate: Plate) {
    painter.rect(
        rect,
        CORNER,
        plate.fill,
        plate.stroke,
        egui::StrokeKind::Inside,
    );
}

/// Paint a cell: the plate, a thin line between the launch area and the
/// body, and `mark` in the middle of the launch area. Full slots, empty
/// slots and scene buttons use it, so they line up.
fn paint_cell(ui: &Ui, rect: Rect, plate: Plate, mark: &str, mark_color: Color32) {
    paint_plate(ui.painter(), rect, plate);
    paint_mark(ui, rect, mark, mark_color);
}

/// Paint the parts of [`paint_cell`] that are over the plate.
fn paint_mark(ui: &Ui, rect: Rect, mark: &str, mark_color: Color32) {
    let (launch, _) = cell_parts(rect);
    paint_mark_at(ui, launch, launch.center(), mark, mark_color);
}

/// Paint the state mark of a full slot and under it the kind of its clip, in the
/// two text lines of the body.
fn paint_kind(ui: &Ui, rect: Rect, mark: &str, kind: &str, ink: Color32) {
    let (launch, body) = cell_parts(rect);
    let at = |line: Rect| Pos2::new(launch.center().x, line.center().y);
    paint_mark_at(ui, launch, at(text_area(body)), mark, ink);
    ui.painter().text(
        at(info_area(body)),
        egui::Align2::CENTER_CENTER,
        kind,
        super::small_font(ui.style()),
        ink,
    );
}

/// Paint the line at the right of a launch area, and `mark` with its middle at `at`.
fn paint_mark_at(ui: &Ui, launch: Rect, at: Pos2, mark: &str, mark_color: Color32) {
    let painter = ui.painter();
    painter.vline(
        launch.right(),
        launch.y_range().shrink(MARGIN),
        Stroke::new(1.0, Palette::of_ui(ui).cell_text.gamma_multiply(0.3)),
    );
    painter.text(
        at,
        egui::Align2::CENTER_CENTER,
        mark,
        egui::TextStyle::Button.resolve(ui.style()),
        mark_color,
    );
}

/// Give the part of a wait from `from` to `to` (ticks) that is over at `now`.
/// A wait with no length is full.
fn wait_part(from: f64, to: f64, now: f64) -> f32 {
    if to <= from {
        return 1.0;
    }
    ((now - from) / (to - from)).clamp(0.0, 1.0) as f32
}

/// Paint the rest of the wait of a queued cell in the color of a stopped
/// cell: the queued color grows from the left and is full at the launch tick.
fn paint_wait(ui: &Ui, controller: &Controller, rect: Rect, lane: Option<LaneStatus>) {
    let Some(lane) = lane.filter(|_| controller.settings().playing) else {
        return;
    };
    let part = wait_part(lane.queued_at, lane.fires_at, controller.play_position());
    let rest = rect.with_min_x(rect.left() + rect.width() * part);
    if rest.is_positive() {
        let color = Palette::of_ui(ui).cell_stopped;
        ui.painter().rect_filled(rest, CORNER, color);
    }
}

/// Give the color of the mark of an empty cell: weak, strong under the pointer.
fn mark_color(ui: &Ui, hovered: bool) -> Color32 {
    if hovered {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    }
}

/// Give a layout job of `text` in the button font.
fn plain_job(ui: &Ui, text: &str, color: Color32) -> egui::text::LayoutJob {
    egui::text::LayoutJob::simple_singleline(
        text.to_owned(),
        egui::TextStyle::Button.resolve(ui.style()),
        color,
    )
}

/// Give a layout job of `text` in the small font.
fn small_job(ui: &Ui, text: &str, color: Color32) -> egui::text::LayoutJob {
    egui::text::LayoutJob::simple_singleline(text.to_owned(), super::small_font(ui.style()), color)
}

/// Paint `job` at the left of `area`, in the middle of its height. A text
/// that is too wide ends with "…".
fn paint_text(ui: &Ui, area: Rect, mut job: egui::text::LayoutJob) {
    job.wrap = egui::text::TextWrapping::truncate_at_width(area.width());
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let at = Pos2::new(area.left(), area.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, Color32::PLACEHOLDER);
}

/// Paint the frame of a drop target on a cell.
fn drop_frame(ui: &Ui, rect: Rect) {
    ui.painter().rect_stroke(
        rect,
        CORNER,
        Stroke::new(2.0, Palette::of_ui(ui).drop),
        egui::StrokeKind::Inside,
    );
}

/// Show one slot cell with its menu. Give the action of a press that starts
/// in this frame (the launch area of a full slot, the stop mark of an empty slot, or a
/// slot that records) and the rectangle of the cell.
fn slot_cell(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    scene: usize,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) -> (Option<Action>, Rect) {
    let track = track_model.id;
    let cell = (track, scene);
    let rect = cell_rect(ui);
    let (shift, pressed) = ui.input(|i| (i.modifiers.shift, i.pointer.primary_pressed()));
    // A Shift press selects: it does not launch, record or make a clip.
    let selects = state.held != Some(cell)
        && state
            .band
            .map_or(shift && ui.input(|i| i.pointer.primary_down()), |b| b.shift);
    let selection = (state.selected_slot, state.anchor);
    let mut unused = Vec::new();
    let target = if selects { &mut unused } else { &mut *actions };
    let slot = controller.project().slot(track, scene);
    let (mut press, whole) = match slot {
        Some(slot) => full_slot(ui, controller, rect, cell, slot, state, target),
        None => empty_slot(ui, controller, rect, track_model, scene, state, target),
    };
    if selects {
        press = None;
        (state.selected_slot, state.anchor) = selection;
    }
    // A drag from the body of an empty slot, and a Shift press on any
    // slot, select a rectangle. The other parts act at the press.
    if pressed
        && whole.is_pointer_button_down_on()
        && (selects || (slot.is_none() && press.is_none()))
    {
        state.band = Some(Band {
            from: cell,
            shift: selects,
            drag: false,
        });
    }
    if let Some(from) = super::dnd::take::<Cell>(&whole) {
        let copy = ui.input(|input| input.modifiers.command);
        match (state.block_with(*from), block_step(controller, *from, cell)) {
            (Some((tracks, rows)), Some(step)) => {
                actions.push(Action::MoveSlots(tracks, rows, step, copy));
            }
            _ => {
                actions.push(Action::MoveSlot(*from, cell, copy));
                state.select(cell);
            }
        }
    }
    if whole.dnd_hover_payload::<Cell>().is_some() {
        drop_frame(ui, rect);
    }
    clip_drop(ui, controller, &whole, track_model, scene, actions);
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
    (press, rect)
}

/// Give the step (visible tracks, rows) from one slot to another, or `None`
/// if a track does not show.
fn block_step(controller: &Controller, from: Cell, to: Cell) -> Option<(isize, isize)> {
    let shown = shown_tracks(controller.project());
    let column = |cell: Cell| Some(shown.iter().position(|&t| t == cell.0)? as isize);
    Some((column(to)? - column(from)?, to.1 as isize - from.1 as isize))
}

/// Frame the slots that a drag of the selected block fills.
fn block_drop_frames(ui: &Ui, controller: &Controller, state: &SessionUi) {
    let Some(from) = egui::DragAndDrop::payload::<Cell>(ui.ctx()) else {
        return;
    };
    let target = ui.ctx().pointer_latest_pos().and_then(|p| state.slot_at(p));
    let (Some(target), true) = (target, state.block_with(*from).is_some()) else {
        return;
    };
    let Some((columns, down)) = block_step(controller, *from, target) else {
        return;
    };
    let shown = shown_tracks(controller.project());
    for &(rect, track, row) in &state.slot_rects {
        // The slot of the block that comes here.
        let source = shown
            .iter()
            .position(|&t| t == track)
            .and_then(|column| shown.get(column.checked_add_signed(-columns)?))
            .zip(row.checked_add_signed(-down));
        if source.is_some_and(|(&track, row)| state.is_selected((track, row))) {
            drop_frame(ui, rect);
        }
    }
}

/// Make the slot cell `whole` a target for a clip that the user drags from
/// the Arrangement view: a drop puts a copy of the clip into the slot.
fn clip_drop(
    ui: &Ui,
    controller: &Controller,
    whole: &Response,
    track: &TrackModel,
    scene: usize,
    actions: &mut Vec<Action>,
) {
    use super::arrangement::ClipPayload;
    super::dnd::target::<ClipPayload>(ui, whole, |&ClipPayload(id)| {
        let (_, clip) = controller.project().clip(id).ok_or("The clip is gone.")?;
        let midi = matches!(clip.content, sounder_model::TimelineContent::Midi(_));
        if midi != track.is_midi() {
            return Err(format!(
                "{} {} does not take this clip: MIDI clips go to MIDI tracks, audio clips to \
                 audio tracks.",
                track.id, track.name
            ));
        }
        let what = format!("\"{}\"", clip.name);
        let place = format!("{} {}, scene {}", track.id, track.name, scene + 1);
        Ok(crate::controller::DropPlan {
            doing: format!("Copy {what} into the slot of {place}"),
            done: format!("{what} copied to {place}"),
        })
    });
    if let Some(payload) = super::dnd::take::<ClipPayload>(whole) {
        actions.push(Action::ClipToSlot(payload.0, track.id, scene));
    }
}

/// Show a full slot in `rect`: the launch area with the state mark, the
/// body with the clip name and the note or step picture. Give the action of
/// a press on the launch area and the response of the whole cell.
#[allow(clippy::too_many_arguments)]
fn full_slot(
    ui: &mut Ui,
    controller: &Controller,
    rect: Rect,
    cell: Cell,
    slot: &sounder_model::SlotModel,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) -> (Option<Action>, Response) {
    let (track, scene) = cell;
    let slot_state = controller.slot_state(track, scene);
    let (launch_rect, body) = cell_parts(rect);
    let id = egui::Id::unique(("session slot", track.0, scene));
    let launch = ui
        .interact(launch_rect, id.with("launch"), Sense::click_and_drag())
        .hint_with(|| launch_hover(slot.mode, slot_state));
    let name = ui.interact(body, id.with("name"), Sense::click_and_drag());
    launch.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, state_mark(slot_state))
    });
    name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, slot_name(slot)));
    // The render state only for the slot under the pointer.
    let render = slot
        .clip
        .audio()
        .filter(|_| name.hovered())
        .map(|audio| {
            super::audio_panel::render_state(controller, ClipRef::Slot(track, scene), audio)
        })
        .unwrap_or_default();
    let name = name.hint_with(|| {
        let length = slot_length_text(controller, cell, slot);
        slot_hover(slot, &length, slot_state, render)
    });
    let palette = Palette::of_ui(ui);
    let fill = match (slot_state, slot.color) {
        (SlotState::Stopped, Some(color)) => palette.clip_fill(color),
        _ => slot_fill(&palette, slot_state).unwrap_or(palette.cell_stopped),
    };
    let mut plate = Plate::full(&palette, fill, launch.hovered() || name.hovered());
    if state.is_selected(cell) {
        plate.stroke = palette.stroke(SELECTED_WIDTH, palette.selected);
    }
    paint_plate(ui.painter(), rect, plate);
    if slot_state == SlotState::Queued {
        paint_wait(ui, controller, rect, controller.lane_status(track));
    }
    let mark = state_mark(slot_state);
    paint_kind(ui, rect, mark, kind_text(&slot.clip), palette.cell_text);
    paint_text(
        ui,
        text_area(body),
        slot_label(slot, ui.style(), palette.cell_text),
    );
    let length = slot_length_text(controller, cell, slot);
    let ink = palette.cell_text.gamma_multiply(0.8);
    let place = info_area(body);
    let place = if slot.clip.midi().is_some() {
        place.with_max_x(place.left() + LENGTH_WIDTH - 2.0)
    } else {
        place
    };
    paint_text(ui, place, small_job(ui, &length, ink));
    if matches!(slot_state, SlotState::Playing | SlotState::Stopping) {
        let clip = ClipRef::Slot(track, scene);
        let ticks =
            controller.slot_bars(track, scene).unwrap_or(0.0) * controller.line_bar_ticks(scene);
        if let Some(at) = controller.clip_play_position(clip).filter(|_| ticks > 0.0) {
            let part = (at / ticks).clamp(0.0, 1.0) as f32;
            paint_progress(ui, body, part, palette.cell_text);
        }
    }
    if let sounder_model::SlotClip::Midi(midi) = &slot.clip {
        let pads = controller.pad_notes(track);
        super::drums::clip_picture(
            ui.painter(),
            picture_area(body),
            midi,
            pads.as_ref(),
            palette.cell_text.gamma_multiply(0.45),
        );
    }
    if name.double_clicked() {
        actions.push(Action::OpenEditor(ClipRef::Slot(track, scene)));
    } else if name.clicked() {
        state.select(cell);
        actions.push(Action::SelectClip(ClipRef::Slot(track, scene)));
    }
    // A Shift drag selects a rectangle, the clip stays.
    if !state.band.is_some_and(|band| band.shift) {
        name.dnd_set_drag_payload(cell);
    }
    let press = launch
        .is_pointer_button_down_on()
        .then_some(Action::PressSlot(track, scene));
    let mut whole = launch.union(name);
    if controller.clip_overdub() == Some(cell) {
        whole = whole.union(overdub_mark(ui, body, cell, actions));
    }
    (press, whole)
}

/// The kind of a clip, as its slot shows it.
fn kind_text(clip: &sounder_model::SlotClip) -> &'static str {
    match clip {
        sounder_model::SlotClip::Midi(_) => "MIDI",
        sounder_model::SlotClip::Audio(_) => "Audio",
    }
}

/// Show the overdub mark at the right end of the body of the MIDI clip that gets the
/// notes of the keys. A click ends the overdub. Give the response of the mark.
fn overdub_mark(ui: &Ui, body: Rect, cell: Cell, actions: &mut Vec<Action>) -> Response {
    let area = Rect::from_min_max(
        Pos2::new(body.right() - OVERDUB_WIDTH, body.top()),
        body.max,
    )
    .shrink(1.0);
    let id = egui::Id::unique(("session slot overdub", cell.0.0, cell.1));
    let mark = ui.interact(area, id, Sense::click()).hint(END_OVERDUB_HINT);
    mark.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, true, "● Overdub clip")
    });
    let palette = Palette::of_ui(ui);
    ui.painter().rect_filled(area, CORNER, palette.record);
    if mark.hovered() {
        let stroke = ui.visuals().widgets.hovered.fg_stroke;
        ui.painter()
            .rect_stroke(area, CORNER, stroke, egui::StrokeKind::Inside);
    }
    ui.painter().text(
        area.center(),
        egui::Align2::CENTER_CENTER,
        "●",
        egui::TextStyle::Button.resolve(ui.style()),
        palette.cell_text,
    );
    if mark.clicked() {
        actions.push(Action::OverdubClip(cell.0, cell.1));
    }
    mark
}

/// The hint of the overdub in the menu of a clip.
const OVERDUB_HINT: &str = "Overdub: the clip plays, and the notes that you play go into this \
     clip only. A second click ends it. No track gets the arm.";

/// The hint of the end of an overdub.
const END_OVERDUB_HINT: &str = "End the overdub. The clip continues to play.";

/// Show an empty slot in `rect`: the stop mark (■) in the launch area, and "Empty" in
/// the body. A click on the body selects the slot. Under the pointer and in the
/// selected slot, the right part of the body is the button that fills the slot
/// ("+ 4 bars" or "+ file…"). Give the action of a press on the stop mark and the
/// response of the whole cell.
#[allow(clippy::too_many_arguments)]
fn empty_slot(
    ui: &mut Ui,
    controller: &Controller,
    rect: Rect,
    track_model: &TrackModel,
    scene: usize,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) -> (Option<Action>, Response) {
    let track = track_model.id;
    let cell = (track, scene);
    let slot_state = controller.slot_state(track, scene);
    if let Some(text) = record_text(controller, track, slot_state) {
        return record_slot(ui, controller, rect, cell, slot_state, &text, state);
    }
    let midi = track_model.is_midi();
    // A group has no clips of its own: its cells have only the stop mark.
    let group = track_model.routing.group;
    let (launch_rect, body) = cell_parts(rect);
    let id = egui::Id::unique(("session slot", track.0, scene));
    let stop = ui
        .interact(launch_rect, id.with("launch"), Sense::click_and_drag())
        .hint("Stop this track at the next grid step. It is silent then.");
    stop.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "■"));

    let split = body.right() - if group { 0.0 } else { ADD_WIDTH };
    let select = ui
        .interact(
            body.with_max_x(split),
            id.with("select"),
            Sense::click_and_drag(),
        )
        .hint(if group {
            "A group has no clips. Its tracks have them."
        } else if midi {
            "Empty. A click selects the cell: then ● of the transport bar (Ctrl+R) or R records \
             into it, and N makes a clip."
        } else {
            "Empty. A click selects the cell: then Ctrl+V pastes a clip and N loads a file."
        });
    let kind = if group { "" } else { "Empty" };
    select.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, kind));
    let add = (!group).then(|| add_button(ui, controller, body.with_min_x(split), id, midi, scene));

    let hovered = [Some(&stop), Some(&select), add.as_ref()]
        .into_iter()
        .flatten()
        .any(Response::hovered);
    let line = state
        .selected_slot
        .map_or(controller.selected_scene(), |(_, row)| row);
    let palette = Palette::of_ui(ui);
    let mut plate = Plate::empty(ui, hovered);
    if state.is_selected(cell) {
        plate.stroke = palette.stroke(SELECTED_WIDTH, palette.strong);
    }
    paint_plate(ui.painter(), rect, plate);
    let mark = mark_color(ui, stop.hovered());
    let mark = if hovered || line == scene {
        mark
    } else {
        mark.gamma_multiply(FAINT)
    };
    paint_mark(ui, rect, "■", mark);
    let ink = empty_ink(ui.visuals());
    let word = middle(select.rect).with_max_x(select.rect.right() + ADD_GAP);
    paint_text(ui, word, small_job(ui, kind, ink));
    if let Some(add) = &add
        && (hovered || state.selected_slot == Some(cell))
    {
        paint_add(ui, add, &add_text(controller, midi, scene));
    }

    if select.clicked() {
        state.select(cell);
        if scene < controller.project().scenes().len() {
            actions.push(Action::SelectScene(scene));
        }
    }
    if add.as_ref().is_some_and(Response::clicked) {
        if midi {
            new_clip(cell, state, actions);
        } else {
            state.select(cell);
            actions.push(Action::OpenSlotDialog(track, scene));
        }
    }
    let press = stop
        .is_pointer_button_down_on()
        .then_some(Action::PressSlot(track, scene));
    let whole = stop.union(select);
    let whole = add.into_iter().fold(whole, |whole, add| whole.union(add));
    (press, whole)
}

/// The color of the word "Empty": the weak text of the theme if it has the contrast of a
/// text (4.5:1), else the text color. The word tells the content of the cell, it is no hint.
pub(super) fn empty_ink(visuals: &egui::Visuals) -> Color32 {
    let plate = visuals.panel_fill.blend(visuals.faint_bg_color);
    let weak = visuals.weak_text_color();
    if super::theme::contrast(plate.blend(weak), plate) >= 4.5 {
        weak
    } else {
        visuals.text_color()
    }
}

/// Give the text of the button that fills an empty slot.
fn add_text(controller: &Controller, midi: bool, scene: usize) -> String {
    if midi {
        format!("+ {}", bars_text(f64::from(controller.line_bars(scene)), 4))
    } else {
        "+ file…".to_owned()
    }
}

/// Make the button that fills an empty slot. `id` is the ID of the slot.
fn add_button(
    ui: &Ui,
    controller: &Controller,
    area: Rect,
    id: egui::Id,
    midi: bool,
    scene: usize,
) -> Response {
    let add = ui
        .interact(area, id.with("add"), Sense::click_and_drag())
        .hint_with(|| {
            if midi {
                let length = bars_text(f64::from(controller.line_bars(scene)), 4);
                format!(
                    "Make an empty clip of {length} and open it (N). A click on the length under \
                     the name of the line changes the length."
                )
            } else {
                "Load an audio file or a MIDI file (N). You can also drop a sample from the \
                 browser or the file manager here."
                    .to_owned()
            }
        });
    add.widget_info(|| {
        let text = add_text(controller, midi, scene);
        egui::WidgetInfo::labeled(egui::Role::Button, true, text)
    });
    add
}

/// Paint the button that fills an empty slot. Its plate shows where a click makes a
/// clip and where it only selects.
fn paint_add(ui: &Ui, add: &Response, text: &str) {
    let visuals = &ui.visuals().widgets;
    let look = if add.hovered() {
        &visuals.hovered
    } else {
        &visuals.inactive
    };
    let area = add.rect.shrink(ADD_GAP);
    ui.painter().rect_filled(area, CORNER, look.weak_bg_fill);
    let job = small_job(ui, text, look.text_color());
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let at = area.center() - galley.size() / 2.0;
    ui.painter().galley(at, galley, look.text_color());
}

/// Give the area of one text line in the middle of the height of a cell part.
fn middle(area: Rect) -> Rect {
    area.shrink2(vec2(MARGIN, 0.0))
}

/// Show an empty slot that records or waits for it: the state, what a click does, and
/// the part that is over. The whole cell is one button.
fn record_slot(
    ui: &Ui,
    controller: &Controller,
    rect: Rect,
    cell: Cell,
    slot_state: SlotState,
    text: &RecordText,
    state: &SessionUi,
) -> (Option<Action>, Response) {
    let (_, body) = cell_parts(rect);
    let id = egui::Id::unique(("session slot", cell.0.0, cell.1)).with("record");
    let whole = ui.interact(rect, id, Sense::click_and_drag()).hint(
        "A click ends the recording at the next bar, or cancels it before its start. \
         Delete cancels it at any time. The notes that you play go only into this slot.",
    );
    whole.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text.state));
    let palette = Palette::of_ui(ui);
    let fill = slot_fill(&palette, slot_state).unwrap_or(palette.cell_recording);
    let mut plate = Plate::full(&palette, fill, whole.hovered());
    if state.is_selected(cell) {
        plate.stroke = palette.stroke(SELECTED_WIDTH, palette.selected);
    }
    paint_plate(ui.painter(), rect, plate);
    if slot_state == SlotState::Queued {
        paint_wait(ui, controller, rect, controller.lane_status(cell.0));
    }
    let ink = palette.cell_text;
    paint_mark(ui, rect, "■", ink);
    paint_text(ui, text_area(body), plain_job(ui, &text.state, ink));
    let click = small_job(ui, text.click, ink.gamma_multiply(0.8));
    paint_text(ui, info_area(body), click);
    if let Some(part) = text.part {
        paint_progress(ui, body, part, ink);
    }
    let press = whole
        .is_pointer_button_down_on()
        .then_some(Action::PressSlot(cell.0, cell.1));
    (press, whole)
}

/// Give the label of a slot button: the name with its launch mode mark, and
/// a small "W" first for a warped audio clip (it follows the project tempo).
/// The "W" is grey for a clip that streams from disk. `ink` is the text color.
fn slot_label(
    slot: &sounder_model::SlotModel,
    style: &egui::Style,
    ink: Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = egui::TextStyle::Button.resolve(style);
    if let Some(audio) = slot.clip.audio().filter(|a| a.warp.is_some()) {
        let small = egui::FontId::proportional(font.size * 0.75);
        let alpha = if streams_with_warp(audio) { 0.35 } else { 0.7 };
        job.append(
            "W ",
            0.0,
            egui::TextFormat::simple(small, ink.gamma_multiply(alpha)),
        );
    }
    // An audio slot of an opened project is grey until its audio comes.
    let loading = slot
        .clip
        .audio()
        .is_some_and(|a| a.clip.source.is_placeholder());
    let color = if loading {
        ink.gamma_multiply(0.45)
    } else {
        ink
    };
    job.append(&slot_name(slot), 0.0, egui::TextFormat::simple(font, color));
    job
}

/// Give the loop range of "Loop this" for a slot clip (start and end in
/// ticks): the loop keeps its start and gets the length of the clip,
/// rounded to whole beats.
pub(super) fn slot_loop(controller: &Controller, clip: &sounder_model::SlotClip) -> (f64, f64) {
    let settings = controller.settings();
    let length = match clip {
        sounder_model::SlotClip::Midi(midi) => midi.length(),
        sounder_model::SlotClip::Audio(audio) => audio.content_ticks(controller.play_tempo()),
    };
    let beat = f64::from(settings.time_signature.ticks_per_beat());
    let start = settings.loop_range.start();
    (start, start + (length / beat).round().max(1.0) * beat)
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
        super::small_font(&painter.ctx().global_style()),
        color,
    );
}

/// Give the name of a slot with its launch mode mark.
fn slot_name(slot: &sounder_model::SlotModel) -> String {
    let mode = match slot.mode {
        LaunchMode::Trigger | LaunchMode::Toggle => "",
        LaunchMode::Gate => " [G]",
        LaunchMode::Repeat => " [R]",
    };
    let follow = if slot.launch.follow.is_some() {
        " ↻"
    } else {
        ""
    };
    format!("{}{mode}{follow}", slot.name)
}

/// Give the hover text of the clip name of a full slot.
fn slot_hover(
    slot: &sounder_model::SlotModel,
    length: &str,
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
        "{}: {} clip, {length}, {}. Mode: {}. {}{warp} A click selects the clip, a double-click edits it, a drag moves it (Ctrl+drag copies it).",
        slot.name,
        kind_text(&slot.clip),
        state_text(state),
        slot.mode.label(),
        if slot.clip.looped() {
            "Looped."
        } else {
            "One time."
        }
    )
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
                let slider = Slider::new(&mut percent, 0.0..=100.0)
                    .suffix(" %")
                    .fixed_decimals(0);
                if sounder_ui::cell::slider_box(ui, slider, 5)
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
            let slider = Slider::new(&mut percent, 0.0..=100.0)
                .suffix(" %")
                .fixed_decimals(0);
            if sounder_ui::cell::slider_box(ui, slider, 5).changed() {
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
/// A queued cell fills up with its color to the start (see [`paint_wait`]).
fn slot_fill(palette: &Palette, state: SlotState) -> Option<Color32> {
    match state {
        SlotState::Empty => None,
        SlotState::Stopped => Some(palette.cell_stopped),
        SlotState::Queued => Some(palette.cell_queued),
        SlotState::Playing => Some(palette.cell_playing),
        SlotState::Stopping => Some(palette.cell_stopping),
        SlotState::Recording => Some(palette.cell_recording),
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
    fn hints_name_what_is_missing_and_tracks_get_free_rows() {
        let mut project = Project::default();
        assert!(
            empty_hint(&project)
                .unwrap()
                .starts_with("No tracks or scenes")
        );
        assert_eq!(no_scenes_hint(&project), None);
        assert_eq!(row_count(&project), 0);
        project.add_track("Drums");
        assert_eq!(empty_hint(&project), None);
        assert!(no_scenes_hint(&project).unwrap().starts_with("No scenes"));
        assert_eq!(row_count(&project), MIN_ROWS);
        project.add_scene("1");
        assert_eq!(no_scenes_hint(&project), None);
        assert_eq!(project.scenes().len(), 1, "free rows are no scenes");
    }

    #[test]
    fn the_launch_area_and_the_body_fill_the_cell() {
        let rect = Rect::from_min_size(egui::pos2(10.0, 20.0), vec2(CELL_WIDTH, CELL_HEIGHT));
        let (launch, body) = cell_parts(rect);
        assert_eq!(launch.width(), LAUNCH_WIDTH);
        assert_eq!(launch.union(body), rect);
        assert!(text_area(body).max.y <= info_area(body).min.y);
        assert!(info_area(body).contains_rect(picture_area(body)));
        assert!(info_area(body).max.y <= body.max.y - PROGRESS_HEIGHT - 1.0);
    }

    #[test]
    fn a_queued_cell_fills_up_to_its_start() {
        assert_eq!(wait_part(960.0, 3_840.0, 960.0), 0.0);
        assert_eq!(wait_part(960.0, 3_840.0, 2_400.0), 0.5);
        assert_eq!(wait_part(960.0, 3_840.0, 5_000.0), 1.0);
        assert_eq!(wait_part(0.0, 0.0, 0.0), 1.0, "a start with the play");
    }

    #[test]
    fn each_state_has_its_own_mark_and_color() {
        let marks: std::collections::HashSet<_> = STATES.into_iter().map(state_mark).collect();
        assert_eq!(marks.len(), STATES.len());
        for visuals in [egui::Visuals::dark(), egui::Visuals::light()] {
            let palette = Palette::of(&visuals);
            let colors: std::collections::HashSet<_> =
                STATES.into_iter().map(|s| slot_fill(&palette, s)).collect();
            assert_eq!(colors.len(), STATES.len());
        }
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
