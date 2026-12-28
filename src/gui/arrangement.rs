//! The Arrangement view: the timeline with a ruler, the tracks and their clips.
//!
//! - The ruler shows the bars and the loop range. A click on the ruler goes to
//!   the position. A drag on the ruler sets the loop range in full bars.
//! - A drag on a clip moves it, also to another track of the same kind. A drag
//!   at the left or the right edge of a clip trims it. All positions snap to
//!   the grid, if the snap is on.
//! - The mouse wheel scrolls the tracks. Shift and the wheel scroll the time.
//!   Ctrl and the wheel zoom. A drag at an edge scrolls too (see
//!   [`edge_scroll`](crate::gui::edge_scroll)).
//! - A double-click on a MIDI clip opens it in the clip editor. A
//!   double-click on an empty place of a MIDI track makes a new clip of one
//!   bar (two bars with a snap of one bar or more). In Draw mode a drag there
//!   draws a clip of the drag length.
//! - The automation lanes of a track are under its clips. The "A" button of
//!   the track header adds a lane. See [`envelope`](crate::gui::envelope) for the edits.
//! - Ctrl+click adds a clip to the selection. A drag, Delete and Ctrl+D act
//!   on all selected clips.
//! - While the Session grid plays, the clips are dim, the play head is hollow and
//!   a line over the lower end of the timeline has "Back to the Arrangement".
//! - The ruler shows the locators and the time signature changes. Its
//!   context menu adds them. The tempo lane (toolbar "Tempo") shows the tempo
//!   map: a double-click adds a tempo point, a drag moves it.
//! - "Mixer lanes" shows the automation rows of the return tracks and the master.
//! - The tracks of a folded group do not show. The lanes of a channel fold into a
//!   thin strip (see [`lane_headers`]).
//! - The overview strip above the ruler shows the full song. A drag of its
//!   frame moves the view, a drag of a frame edge zooms.
//! - Shift and a drag on the ruler scrub: the audio under the pointer plays.
//! - Alt+Left and Alt+Right move the selected clips by one grid step (Shift:
//!   one bar). Ctrl+Delete deletes the time selection on all tracks and
//!   closes the gap. With "Ripple" on, a clip delete or move on a track also
//!   moves the later clips of the track.
//! - Ctrl+click on S solos one track only.
//! - A drag on the bottom edge of a track header changes the height of the
//!   track. Alt and the wheel change all heights, "↕ Fit" fits all tracks
//!   into the view. The automation lanes scale with the track.
//! - Ctrl+Shift+L and "Loop this" set the loop to the time selection or the
//!   selected clips on the grid.
//! - The section bar above the ruler shows the sections of the song: see
//!   [`section_bar`].
//! - Alt and a drag of the right edge of a clip stretch it.
//! - A clip drag gives a [`ClipPayload`]: after a rest on the Session tab, a
//!   slot takes a copy. A slot of the Session view dropped on a row puts its
//!   clip there.
//!
//! The view gives actions. The edits apply when the mouse button is released.

mod automation_lanes;
mod background;
mod clip;
mod clip_content;
mod clip_controls;
mod clip_drag;
mod clip_menu;
mod drags;
mod groove_menu;
mod group_frames;
mod headers;
mod keyboard;
mod lane_headers;
mod locators;
mod overview;
mod requests;
mod row_drops;
mod row_input;
mod row_layout;
mod rows;
mod ruler;
mod ruler_menu;
mod section_bar;
mod selection;
mod snap;
mod start_marker;
mod take_lanes;
mod tempo_lane;
#[cfg(test)]
mod test_access;
mod time_view;
mod toolbar;
mod track_header;

use eframe::egui::{self, Pos2, Rect, Sense, Ui};
use sounder_model::{ClipId, GrooveAmounts};

use crate::controller::{Controller, Place};
use crate::gui::actions::Action;
use crate::gui::envelope::LaneState;
use crate::gui::mixer::MeterDisplay;
use crate::gui::{browser, groups, line_light, menus};

use automation_lanes::{channel_lanes, mark_lane};
use background::{dim_silent_rows, draw_grid, empty_notice, grid_notice, play_head, silent};
use clip::track_clips;
use clip_content::Shapes;
use clip_drag::draw_drag_preview;
use drags::{Drags, drag_axes, end_lost_drags};
use group_frames::Frames;
use headers::track_headers;
use keyboard::keyboard;
use overview::{OVERVIEW_HEIGHT, Overview, overview};
use row_input::row_areas;
use row_layout::{RowPlan, lay_out_rows};
use rows::{Reveal, Rows};
use ruler::ruler;
use selection::{Selection, draw_range};
use snap::SnapGrid;
use start_marker::StartMarker;
use tempo_lane::{TEMPO_HEIGHT, tempo_lane};
use time_view::TimeView;
use toolbar::toolbar;
pub(super) use toolbar::warp_factor;

/// The width of the track header column in points.
const HEADER_WIDTH: f32 = 150.0;

/// The height of the ruler in points.
const RULER_HEIGHT: f32 = 26.0;

/// The default height of the clip row of a track in points.
pub(super) const ROW_HEIGHT: f32 = 56.0;

/// The payload of a clip drag: the Session view takes it into a slot as a
/// copy, after the drag rests on the Session tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipPayload(pub ClipId);

/// The state of the Arrangement view.
#[derive(Default)]
pub struct ArrangementUi {
    /// The time and the tracks that show.
    pub(super) view: TimeView,
    /// The grid for edits.
    grid: SnapGrid,
    /// The selected clips, time range, section and track.
    selection: Selection,
    /// The place where Space and Play start.
    marker: StartMarker,
    /// The drags that run now.
    drags: Drags,
    /// The places of the rows in the last frame.
    rows: Rows,
    /// The lane and the track that the view goes to.
    pub(super) reveal: Reveal,
    /// The waveforms and the notes of the clips as shapes.
    shapes: Shapes,
    /// The strip of the full song above the ruler.
    overview: Overview,
    /// The edits of the automation lanes.
    pub(super) lanes: LaneState,
    /// The values that the menus keep while they are open.
    menus: MenuValues,
    /// Tells if a clip delete or move closes the gap or moves the later
    /// clips of its track ("Ripple").
    ripple: bool,
    /// Tells if the tempo lane shows under the ruler. `None` shows it when the
    /// project has tempo or time signature changes.
    tempo_lane: Option<bool>,
    /// Tells if the automation rows of the return tracks and the master show.
    /// `None` shows them when a return track or the master has lanes.
    channel_lanes: Option<bool>,
    /// The number of Session slots that the user drags: a drop copies all of them.
    pub dragged_cells: usize,
}

/// The values that the menus of the view keep between the frames.
#[derive(Default)]
struct MenuValues {
    /// The name field of the locator menu.
    locator_name: String,
    /// The amounts of a groove commit.
    groove: GrooveAmounts,
    /// The snapped tick of the last right-click on an empty row: the place of the menu items.
    row_tick: f64,
}

/// The optional lanes that show in this frame.
#[derive(Debug, Clone, Copy)]
struct ShownLanes {
    /// The tempo lane under the ruler.
    tempo: bool,
    /// The automation rows of the return tracks and the master.
    channels: bool,
}

impl ShownLanes {
    /// Give the choice of the user, or what the project needs.
    fn of(controller: &Controller, state: &ArrangementUi) -> Self {
        let project = controller.project();
        let song = project.song();
        let channels = !song.master_automation.is_empty()
            || project.returns().iter().any(|r| !r.automation.is_empty());
        Self {
            tempo: state.tempo_lane.unwrap_or(song.has_tempo_changes()),
            channels: state.channel_lanes.unwrap_or(channels),
        }
    }
}

/// Show the Arrangement view. Add the actions of the user to `actions`.
///
/// The order of the steps is the order of the layers: a later step paints over an
/// earlier one and gets the clicks where both have a widget.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    meters: &MeterDisplay,
    keyboard_piano: bool,
    actions: &mut Vec<Action>,
) {
    let changes = controller.project().song().has_tempo_changes();
    state.grid.map = changes.then(|| controller.tempo_timeline_48k());
    let shown = ShownLanes::of(controller, state);
    let fit_tracks = toolbar(ui, controller, state, shown, actions);
    line_light::separator(ui);
    end_lost_drags(ui, state);

    let area = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(area, Sense::click_and_drag());
    let frames = Frames::new(controller.project());
    place_areas(state, area, frames.header_width(), shown);
    state.view.fit_song_now(controller);
    let height_scale = state.view.take_wheel(ui, &response);
    // The area is below all rows: a right-click on the empty part adds a track.
    response.context_menu(|ui| menus::add_menu(ui, actions));
    let edges = drag_axes(ui, state, area);
    let settings = controller.settings();
    let song_moves = settings.playing && !silent(controller);
    (state.view).follow_song(settings.position, song_moves, edges.x);
    let plan = RowPlan {
        area,
        frames: &frames,
        channels: shown.channels,
        fit_tracks,
        height_scale,
        edges,
    };
    lay_out_rows(ui, controller, state, &plan, actions);
    forget_removed(controller, state);

    draw_grid(ui, controller, state, area);
    frames.paint_timeline(ui, controller.project(), state);
    row_areas(ui, controller, state, actions);
    track_clips(ui, controller, state, actions);
    channel_lanes(ui, controller, state, actions);
    mark_lane(ui, controller, state);
    dim_silent_rows(ui, controller, state);
    draw_range(ui, controller, state);
    draw_drag_preview(ui, state, controller);

    overview(ui, controller, state);
    state.drop_section_selection();
    section_bar::show(ui, controller, state, actions);
    ruler(ui, controller, state, actions);
    if shown.tempo {
        tempo_lane(ui, controller, state, actions);
    }
    track_headers(ui, controller, state, (&frames, meters), actions);
    play_head(ui, controller, state, area);
    grid_notice(ui, controller, state.view.timeline, actions);
    empty_notice(ui, controller, state.view.timeline, area);

    keyboard(ui, controller, state, keyboard_piano, actions);
    #[cfg(test)]
    {
        state.rows.frames = frames;
    }
    drops_at_end(ui, controller, state, &response, actions);
}

/// Divide `area` into the header column, the overview, the bars and the timeline.
fn place_areas(state: &mut ArrangementUi, area: Rect, header_width: f32, shown: ShownLanes) {
    let left = area.left() + header_width;
    let tempo_height = if shown.tempo { TEMPO_HEIGHT } else { 0.0 };
    let overview_height = if state.overview.shows {
        OVERVIEW_HEIGHT
    } else {
        0.0
    };
    state.rows.header_width = header_width;
    state.overview.rect = Rect::from_min_max(
        Pos2::new(left, area.top()),
        Pos2::new(area.right(), area.top() + overview_height),
    );
    state.view.ruler_top = area.top() + overview_height + section_bar::HEIGHT;
    state.view.timeline = Rect::from_min_max(
        Pos2::new(left, state.view.ruler_top + RULER_HEIGHT + tempo_height),
        area.max,
    );
}

/// Forget the selected items and the shapes that the project does not have now.
fn forget_removed(controller: &Controller, state: &mut ArrangementUi) {
    let project = controller.project();
    // The keys do not act on the points of lanes that do not show.
    if (state.lanes.owner()).is_some_and(|owner| project.lanes_folded(owner)) {
        state.lanes.clear();
    }
    let removed = |id: &ClipId| project.clip(*id).is_none();
    state.selection.clip = state.selection.clip.filter(|id| !removed(id));
    state.selection.extra.retain(|id| !removed(id));
    state.shapes.forget_unused(project.tracks());
}

/// Take the drops on the free place under the rows. This step is the last one: a drop on
/// a row or a header took the item before.
fn drops_at_end(
    ui: &Ui,
    controller: &Controller,
    state: &ArrangementUi,
    response: &egui::Response,
    actions: &mut Vec<Action>,
) {
    let bottom = state.rows.tracks.last().map(|(_, row)| row.bottom());
    let free = (response.rect).with_min_y(bottom.unwrap_or(response.rect.top()));
    groups::accept_drop_at_end(ui, response, controller, free, actions);
    browser::accept_drop(ui, response, controller, Place::NewTrack, actions);
}
