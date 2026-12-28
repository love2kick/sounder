//! The Arrangement view: the timeline with a ruler, the tracks and their clips.
//!
//! - The ruler shows the bars and the loop range. A click on the ruler goes to
//!   the position. A drag on the ruler sets the loop range in full bars.
//! - A drag on a clip moves it, also to another track of the same kind. A drag
//!   at the left or the right edge of a clip trims it. All positions snap to
//!   the grid, if the snap is on.
//! - The mouse wheel scrolls the tracks. Shift and the wheel scroll the time.
//!   Ctrl and the wheel zoom. A drag at an edge scrolls too (see
//!   [`edge_scroll`]).
//! - A double-click on a MIDI clip opens it in the clip editor. A
//!   double-click on an empty place of a MIDI track makes a new clip of one
//!   bar (two bars with a snap of one bar or more). In Draw mode a drag there
//!   draws a clip of the drag length.
//! - The automation lanes of a track are under its clips. The "A" button of
//!   the track header adds a lane. See [`envelope`] for the edits.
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
mod clip_drag;
mod groove_menu;
mod group_frames;
mod headers;
mod keyboard;
mod lane_headers;
mod overview;
mod row_drops;
mod rows;
mod ruler;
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

use eframe::egui::{self, Align2, Button, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use sounder_core::time::TempoTimeline;
use sounder_engine::TrackId;
use sounder_model::{
    AutomationOwner, AutomationTarget, ClipId, GrooveAmounts, Quantization, Section, TrackModel,
};
use std::collections::HashMap;
use std::sync::Arc;

use crate::controller::{Controller, Place};
use crate::gui::actions::{
    Action, ClipAction, MidiClipAction, RangeEdit, SelectAction, TrackAction, TransportAction,
};
use crate::gui::edge_scroll::shown_part;
use crate::gui::envelope::LaneState;
use crate::gui::groups;
use crate::gui::info::Hint;
use crate::gui::mixer::MeterDisplay;
use crate::gui::theme::Palette;
use crate::gui::{browser, line_light, menus};
use crate::overview::Peaks;

use automation_lanes::{LANE_MARK, automation_lanes, channel_lanes, lane_span, mark_lane};
use background::{GRID_NOTICE_HEIGHT, dim_silent_rows, draw_grid, empty_text, grid_notice, silent};
use clip::clip_block;
use clip_content::{ClipMesh, NotesKey, PeaksChannel, WaveKey};
use clip_drag::{ClipDrag, draw_drag_preview};
use group_frames::Frames;
use headers::{ADD_TRACK_HEIGHT, track_headers};
use keyboard::keyboard;
use overview::{OVERVIEW_HEIGHT, OverviewDrag, OverviewKey, overview};
use row_drops::{draw_new_clip, slot_drop};
use rows::{
    channel_height, channel_owners, fit_height, lane_height, row_timeline_rect, scaled_height,
    track_height,
};
use ruler::ruler;
use selection::{RowDrag, TimeRange, draw_range, row_select_drag};
use start_marker::SongState;
use take_lanes::take_lanes;
use tempo_lane::{TEMPO_HEIGHT, tempo_lane};
use time_view::{DEFAULT_ZOOM, drag_axes, follow_play_head, handle_wheel, scroll_at_edges};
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
pub struct ArrangementUi {
    /// The tempo map of the last frame: the snap follows its time signatures.
    tempo_map: Option<std::sync::Arc<TempoTimeline>>,
    /// The zoom in points for one quarter note.
    pub(super) zoom: f32,
    /// The position at the left edge of the timeline, in ticks.
    pub(super) scroll: f64,
    /// The vertical scroll of the tracks in points.
    pub(super) track_scroll: f32,
    /// The grid for edits, or `Quantization::None` for no snap.
    snap: Quantization,
    /// Tells if the view scrolls with the play head.
    follow: bool,
    /// Tells if "Follow" waits after a drag until the play head is in the view
    /// again: the person sees the place of the drop.
    follow_waits: bool,
    /// The play position of the last frame: a jump of a stopped transport (a
    /// stop, "go to start") scrolls to the play head too.
    pub(super) last_position: f64,
    /// The selected clip.
    selected: Option<ClipId>,
    /// The selected track: the target of a paste.
    selected_track: Option<TrackId>,
    /// The insert position of a paste in ticks: the last click on an empty
    /// place of a row, or the end of the last clicked clip. `None` uses the
    /// play position.
    insert: Option<f64>,
    /// The start marker in ticks: Space and Play start here. It follows the
    /// last click, the time selection, the selected clips, each jump of
    /// the play position and, with the pause, each stop.
    start: f64,
    /// The start marker of the last stop: while `start` is the same, the user
    /// chose no other place.
    stopped_at: Option<f64>,
    /// The song in the last frame.
    song: SongState,
    /// Tells if the ruler shows the start marker (see [`Self::follow_song`]).
    show_start: bool,
    drag: Option<ClipDrag>,
    /// The start of a loop drag on the ruler, in ticks.
    loop_drag: Option<f64>,
    /// The waveform overviews, by the address of the audio data.
    peaks: HashMap<usize, Arc<Peaks>>,
    /// The overviews that worker threads make, by buffer address.
    peaks_pending: std::collections::HashSet<usize>,
    /// The finished overviews of the worker threads.
    peaks_done: PeaksChannel,
    /// The waveform shapes of the last frame, by clip.
    waves: HashMap<ClipId, ClipMesh<WaveKey>>,
    /// The notes of the visible part of each MIDI clip as one mesh.
    notes: HashMap<ClipId, ClipMesh<NotesKey>>,
    /// The track rows of the last frame (the clip row and the lanes), for file drops.
    rows: Vec<(TrackId, Rect)>,
    /// A drag of an automation point.
    pub(super) lanes: LaneState,
    /// The lane that the next frame scrolls into view and marks (see
    /// [`Self::reveal_lane`]).
    reveal: Option<(AutomationOwner, AutomationTarget)>,
    /// The lane with a mark, and the time until which it has the mark.
    pub(super) marked: Option<(AutomationOwner, AutomationTarget, f64)>,
    /// The timeline area of the last frame.
    pub(super) timeline: Rect,
    /// The top of the ruler of the last frame.
    ruler_top: f32,
    /// More selected clips: Ctrl+click adds a clip to the selection.
    extra: Vec<ClipId>,
    /// Tells if the tempo lane shows under the ruler. `None` shows it when the
    /// project has tempo or time signature changes.
    tempo_lane: Option<bool>,
    /// Tells if the automation rows of the return tracks and the master show.
    /// `None` shows them when a return track or the master has lanes.
    channel_lanes: Option<bool>,
    /// A drag of a tempo point: index, tick and tempo.
    tempo_drag: Option<(usize, f64, f64)>,
    /// A drag of a locator: index and tick.
    locator_drag: Option<(usize, f64)>,
    /// The name field of the locator menu.
    locator_name: String,
    /// The amounts of a groove commit.
    groove: GrooveAmounts,
    /// The automation rows of the return tracks and the master of the last frame.
    channel_rows: Vec<(AutomationOwner, Rect)>,
    /// The snapped tick of the last right-click on an empty row: the place of the menu items.
    menu_at: f64,
    /// The new MIDI clip that a drag in Draw mode draws: the track and the snapped start tick.
    clip_draw: Option<(TrackId, f64)>,
    /// The time selection: a drag on an empty place of a row.
    range: Option<TimeRange>,
    /// The track that the view scrolls to in the next frame.
    reveal_track: Option<TrackId>,
    /// A drag on an empty place of a row that selects a time range or clips.
    row_drag: Option<RowDrag>,
    /// Tells if the overview strip of the full song shows above the ruler.
    overview: bool,
    /// The overview strip of the last frame.
    overview_rect: Rect,
    /// A drag on the overview strip.
    overview_drag: Option<OverviewDrag>,
    /// The clip shapes of the overview, made again after an edit.
    overview_mesh: Option<(OverviewKey, Arc<egui::Mesh>)>,
    /// Tells if a clip delete or move closes the gap or moves the later
    /// clips of its track ("Ripple").
    ripple: bool,
    /// The selected section: it is found by its name and its start again, so
    /// an edit or an undo cannot select another section.
    section: Option<Section>,
    /// The index of the section that a drag on the section bar moves.
    section_drag: Option<usize>,
    /// The tick of the press of a drag over a take lane.
    comp_drag: Option<f64>,
    /// The tick of the last scrub of the ruler while Shift+drag runs.
    scrub: Option<f64>,
    /// The clip row height of each track of the last frame, in the track order.
    clip_rows: Vec<f32>,
    /// The width of the track headers with the rails of the groups.
    header_width: f32,
    /// The frames of the groups in the last frame, for the window tests.
    #[cfg(test)]
    frames: Frames,
    /// A drag of the bottom edge of a track header: the track and its new
    /// clip row height (not clamped yet).
    height_drag: Option<(TrackId, f32)>,
    /// Tells if the next frame zooms to the full song: a project that opened
    /// with no saved view.
    fit_song: bool,
    /// The range that the next frame zooms to (see [`Self::show_range_soon`]).
    show_range: Option<(f64, f64)>,
    /// The number of Session slots that the user drags: a drop copies all of them.
    pub dragged_cells: usize,
}

impl Default for ArrangementUi {
    fn default() -> Self {
        Self {
            tempo_map: None,
            zoom: DEFAULT_ZOOM,
            scroll: 0.0,
            track_scroll: 0.0,
            snap: Quantization::Quarter,
            follow: true,
            follow_waits: false,
            last_position: 0.0,
            selected: None,
            insert: None,
            start: 0.0,
            show_start: true,
            stopped_at: None,
            song: SongState::default(),
            fit_song: false,
            show_range: None,
            dragged_cells: 0,
            selected_track: None,
            drag: None,
            loop_drag: None,
            peaks: HashMap::new(),
            peaks_pending: std::collections::HashSet::new(),
            peaks_done: std::sync::mpsc::channel(),
            waves: HashMap::new(),
            notes: HashMap::new(),
            rows: Vec::new(),
            lanes: LaneState::default(),
            reveal: None,
            reveal_track: None,
            marked: None,
            timeline: Rect::NOTHING,
            ruler_top: 0.0,
            extra: Vec::new(),
            tempo_lane: None,
            channel_lanes: None,
            tempo_drag: None,
            locator_drag: None,
            locator_name: String::new(),
            menu_at: 0.0,
            clip_draw: None,
            range: None,
            row_drag: None,
            groove: GrooveAmounts::default(),
            channel_rows: Vec::new(),
            overview: true,
            overview_rect: Rect::NOTHING,
            overview_drag: None,
            overview_mesh: None,
            ripple: false,
            section: None,
            section_drag: None,
            comp_drag: None,
            scrub: None,
            clip_rows: Vec::new(),
            header_width: HEADER_WIDTH,
            #[cfg(test)]
            frames: Frames::default(),
            height_drag: None,
        }
    }
}

/// Show the Arrangement view. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    meters: &MeterDisplay,
    keyboard_piano: bool,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let song = controller.project().song();
    state.tempo_map = song
        .has_tempo_changes()
        .then(|| controller.tempo_timeline_48k());
    let channel_automation = !song.master_automation.is_empty()
        || controller
            .project()
            .returns()
            .iter()
            .any(|r| !r.automation.is_empty());
    let show_tempo = state.tempo_lane.unwrap_or(song.has_tempo_changes());
    let show_channels = state.channel_lanes.unwrap_or(channel_automation);
    let fit_tracks = toolbar(ui, controller, state, (show_tempo, show_channels), actions);
    line_light::separator(ui);
    // A drag that left the view (a drop into the Session view after a tab
    // change) ends without a release here.
    if ui.input(|i| !i.pointer.any_down() && !i.pointer.any_released()) {
        state.drag = None;
        state.row_drag = None;
        state.clip_draw = None;
        state.loop_drag = None;
        state.comp_drag = None;
        state.tempo_drag = None;
        state.locator_drag = None;
        state.section_drag = None;
        state.lanes.end_drag();
    }

    let area = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(area, Sense::click_and_drag());
    let frames = Frames::new(controller.project());
    state.header_width = frames.header_width();
    let tempo_height = if show_tempo { TEMPO_HEIGHT } else { 0.0 };
    let overview_height = if state.overview { OVERVIEW_HEIGHT } else { 0.0 };
    state.overview_rect = Rect::from_min_max(
        Pos2::new(area.left() + state.header_width, area.top()),
        Pos2::new(area.right(), area.top() + overview_height),
    );
    state.ruler_top = area.top() + overview_height + section_bar::HEIGHT;
    state.timeline = Rect::from_min_max(
        Pos2::new(
            area.left() + state.header_width,
            state.ruler_top + RULER_HEIGHT + tempo_height,
        ),
        area.max,
    );
    state.fit_song_now(controller);
    let height_scale = handle_wheel(ui, &response, state);
    // The area is below all rows: a right-click on the empty part adds a track.
    response.context_menu(|ui| menus::add_menu(ui, actions));
    // With Follow on, the play head stays in view while it plays, and after a
    // stop or a jump of the stopped transport: a person who stops and presses
    // Play sees the play head.
    let jumped = settings.position != state.last_position;
    let song_moves = settings.playing && !silent(controller);
    // A drag on the timeline holds the view, and the drop stays in the view.
    let edges = drag_axes(ui, state, area);
    state.follow_waits =
        (state.follow_waits || edges.x) && song_moves && !state.shows_play_head(settings.position);
    if state.follow && !state.follow_waits && !edges.x && (song_moves || jumped) {
        follow_play_head(state, settings.position);
    }
    state.last_position = settings.position;

    let project = controller.project();
    let tracks = project.tracks();
    state.clip_rows = tracks.iter().map(|t| state.row_height(t)).collect();
    let heights: Vec<f32> = tracks
        .iter()
        .zip(&state.clip_rows)
        .enumerate()
        .map(|(index, (t, row))| {
            if project.is_hidden(t.id) {
                0.0
            } else {
                track_height(t, *row) + frames.extra(index)
            }
        })
        .collect();
    let channels = channel_owners(controller, show_channels);
    let channels_height: f32 = channels
        .iter()
        .map(|owner| channel_height(controller, *owner))
        .sum();
    let visible: Vec<&TrackModel> = tracks.iter().filter(|t| !project.is_hidden(t.id)).collect();
    if fit_tracks {
        let extra: f32 = (0..tracks.len()).map(|index| frames.extra(index)).sum();
        let room = state.timeline.height() - channels_height - frames.top() - extra;
        let height = fit_height(room, &visible);
        actions.push(Action::Track(TrackAction::Heights(
            visible.iter().map(|t| (t.id, Some(height))).collect(),
        )));
        state.track_scroll = 0.0;
    }
    if let Some(scale) = height_scale {
        actions.push(Action::Track(TrackAction::Heights(
            visible
                .iter()
                .map(|t| (t.id, Some(scaled_height(state.row_height(t), scale))))
                .collect(),
        )));
    }
    let mut rows_height = frames.top() + heights.iter().sum::<f32>() + channels_height;
    if !tracks.is_empty() {
        // The button "+ Track" under the last header scrolls into the view.
        rows_height += ADD_TRACK_HEIGHT;
    }
    // The notice of a play of the grid covers the last points of the rows.
    let notice = if silent(controller) {
        GRID_NOTICE_HEIGHT
    } else {
        0.0
    };
    let max_scroll = (rows_height + notice - state.timeline.height()).max(0.0);
    if let Some((owner, target)) = state.reveal.take()
        && let Some(lane) = lane_span(controller, state, (&heights, &channels), owner, target)
    {
        let lane = lane.map(|y| y + frames.top());
        state.scroll_to_lane(lane);
        state.marked = Some((owner, target, ui.input(|i| i.time) + LANE_MARK));
    }
    if let Some(track) = state.reveal_track.take()
        && let Some(index) = tracks.iter().position(|t| t.id == track)
    {
        let top = frames.top() + heights[..index].iter().sum::<f32>();
        state.scroll_to_lane([top, top, top + heights[index]]);
    }
    state.track_scroll = state.track_scroll.clamp(0.0, max_scroll);
    scroll_at_edges(ui, state, edges, max_scroll);
    let mut top = state.timeline.top() - state.track_scroll + frames.top();
    state.rows = tracks
        .iter()
        .zip(&heights)
        .map(|(track, height)| {
            let rect = Rect::from_min_size(
                Pos2::new(area.left(), top),
                Vec2::new(area.width(), *height),
            );
            top += height;
            (track.id, rect)
        })
        .collect();
    state.channel_rows = channels
        .into_iter()
        .map(|owner| {
            let height = channel_height(controller, owner);
            let rect =
                Rect::from_min_size(Pos2::new(area.left(), top), Vec2::new(area.width(), height));
            top += height;
            (owner, rect)
        })
        .collect();
    // The keys do not act on the points of lanes that do not show.
    if (state.lanes.owner()).is_some_and(|owner| project.lanes_folded(owner)) {
        state.lanes.clear();
    }
    if state.selected.is_some_and(|id| project.clip(id).is_none()) {
        state.selected = None;
    }
    state.extra.retain(|id| project.clip(*id).is_some());
    state.forget_unused_peaks(tracks);

    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
    let timeline = controller.tempo_timeline_48k();
    draw_grid(&painter, state, settings, &timeline);
    frames.paint_timeline(ui, project, state);

    // Empty row areas: a click selects the track, a right-click offers a paste.
    for (index, track) in tracks.iter().enumerate() {
        if project.is_hidden(track.id) {
            continue;
        }
        let rect = row_timeline_rect(state, index);
        // The row of a drag stays while the drag scrolls it out of the view.
        let dragged = state.row_drag.is_some_and(|drag| drag.row == index)
            || state.clip_draw.is_some_and(|(id, _)| id == track.id);
        if !dragged && !rect.intersects(state.timeline) {
            continue;
        }
        // In Draw mode a drag on the row of a MIDI track draws a new clip.
        let draws = state.lanes.draw && track.is_midi();
        let row = ui.interact(
            shown_part(rect, state.timeline),
            Id::unique(("arrangement row", track.id)),
            Sense::click_and_drag(),
        );
        let signature = settings.time_signature;
        let pointer_tick = row
            .interact_pointer_pos()
            .map(|position| state.in_view(position))
            .map(|position| state.snapped(state.tick_of(position.x), signature));
        if row.clicked() {
            state.selected_track = Some(track.id);
            state.clear_selection();
            state.insert = pointer_tick;
            state.start = pointer_tick.unwrap_or(state.start);
            actions.push(SelectAction::Track(track.id).into());
        }
        // A double-click on a MIDI track makes a clip, on an audio track it moves the play position.
        if row.double_clicked()
            && let Some(tick) = pointer_tick
        {
            if track.is_midi() {
                let length = state.new_clip_length(signature);
                actions.push(MidiClipAction::InsertOnTimeline(track.id, tick, length).into());
            } else {
                actions.push(TransportAction::Locate(tick).into());
            }
        }
        if draws {
            draw_new_clip(ui, state, &row, track.id, pointer_tick, signature, actions);
        } else {
            row_select_drag(ui, controller, state, &row, index);
        }
        // A sample or a MIDI file lands on the timeline at the pointer.
        let place = row
            .contains_pointer()
            .then(|| ui.ctx().pointer_latest_pos())
            .flatten()
            .map_or(Place::Track(track.id), |position| {
                Place::Timeline(
                    track.id,
                    state.snapped(state.tick_of(position.x), signature).max(0.0),
                )
            });
        browser::accept_drop(ui, &row, controller, place, actions);
        slot_drop(ui, controller, state, &row, track, place, actions);
        // The insert position of a paste: a thin line in the selected row.
        if state.selected_track == Some(track.id)
            && let Some(insert) = state.insert
        {
            let x = state.x_of(insert);
            if state.timeline.x_range().contains(x) {
                ui.painter().vline(
                    x,
                    rect.y_range(),
                    Stroke::new(1.0, ui.visuals().selection.stroke.color),
                );
            }
        }
        // The menu keeps the place of the right-click: the pointer moves to the menu.
        if row.secondary_clicked()
            && let Some(position) = row.interact_pointer_pos()
        {
            state.menu_at = state.snapped(state.tick_of(position.x), settings.time_signature);
        }
        let menu_at = state.menu_at;
        let range_loop = state
            .range
            .as_ref()
            .filter(|range| range.tracks.contains(&track.id))
            .map(|range| state.loop_on_grid(range.start, range.end, settings.time_signature));
        row.context_menu(|ui| {
            if let Some((start, end)) = range_loop
                && ui
                    .add(Button::new("Loop this").shortcut_text("Ctrl+Shift+L"))
                    .hint("Set the loop to the time selection and turn the loop on")
                    .clicked()
            {
                actions.push(TransportAction::LoopTicks(start, end).into());
                ui.close();
            }
            if range_loop.is_some()
                && let Some(range) = &state.range
            {
                let range = (range.tracks.as_slice(), range.start, range.end);
                menus::bounce_menu(ui, controller, range, actions);
            }
            let can_paste = controller.has_clipboard();
            let bar = sounder_core::time::MusicalPosition::from_ticks(
                menu_at,
                controller.settings().time_signature,
            )
            .bar;
            if ui
                .add_enabled(
                    can_paste,
                    Button::new(format!("Paste here (bar {bar})")).shortcut_text("Ctrl+V"),
                )
                .why("Paste: nothing is copied. Copy a clip first (Ctrl+C)")
                .clicked()
            {
                actions.push(ClipAction::Paste(track.id, menu_at).into());
                ui.close();
            }
            if ui
                .add(Button::new("Insert silence here (1 bar)").shortcut_text("Shift+Insert"))
                .hint(
                    "Move the clips after this place one bar later. A clip over the place is cut.",
                )
                .clicked()
            {
                let bar = f64::from(controller.settings().time_signature.ticks_per_bar());
                actions.push(Action::Clip(ClipAction::Range(
                    RangeEdit::InsertTime,
                    vec![track.id],
                    menu_at,
                    menu_at + bar,
                )));
                ui.close();
            }
            if track.is_midi()
                && ui
                    .button("Insert MIDI clip here")
                    .hint("An empty MIDI clip of one bar. The clip editor opens it.")
                    .clicked()
            {
                actions.push(Action::MidiClip(MidiClipAction::InsertOnTimeline(
                    track.id,
                    menu_at,
                    f64::from(settings.time_signature.ticks_per_bar()),
                )));
                ui.close();
            }
        });
    }

    for (index, track) in tracks.iter().enumerate() {
        if project.is_hidden(track.id) {
            continue;
        }
        let color = menus::track_color(track, index);
        for clip in &track.clips {
            let color = clip.color.map_or(color, menus::palette_color);
            clip_block(ui, controller, state, track, index, clip, color, actions);
        }
        let row = state.clip_row(index);
        let top = state.rows[index].1.top() + row;
        let owner = AutomationOwner::Track(track.id);
        automation_lanes(
            ui,
            controller,
            state,
            owner,
            &track.automation,
            (top, lane_height(row)),
            color,
            actions,
        );
        take_lanes(ui, controller, state, track, index, color, actions);
    }
    channel_lanes(ui, controller, state, actions);
    mark_lane(ui, controller, state);
    dim_silent_rows(ui, controller, state);
    draw_range(ui, controller, state);
    draw_drag_preview(ui, state, controller);

    if state.overview {
        overview(ui, controller, state);
    }
    // A selection of something else takes the place of the section selection.
    if state.selected.is_some() || state.range.is_some() || state.lanes.has_selection() {
        state.section = None;
    }
    section_bar::show(ui, controller, state, actions);
    ruler(ui, controller, state, actions);
    if show_tempo {
        tempo_lane(ui, controller, state, actions);
    }
    track_headers(ui, controller, state, &frames, meters, actions);

    // The play head over all rows.
    let x = state.x_of(settings.position);
    if (state.timeline.left()..=state.timeline.right()).contains(&x) {
        let palette = Palette::of_ui(ui);
        let color = if controller.is_arrangement_recording() {
            palette.record
        } else {
            palette.playhead
        };
        let range = state.ruler_top..=area.bottom();
        if silent(controller) {
            // A hollow play head: the song waits here.
            for side in [-2.0, 2.0] {
                painter.vline(x + side, range.clone(), Stroke::new(1.0, color));
            }
        } else {
            painter.vline(x, range, Stroke::new(1.5, color));
        }
    }
    if silent(controller) {
        grid_notice(ui, state.timeline, actions);
    }

    if let Some(text) = empty_text(controller) {
        painter.text(
            state.timeline.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(14.0),
            ui.visuals().weak_text_color(),
        );
    }

    keyboard(ui, controller, state, keyboard_piano, actions);
    // Last: a drop on a row or a header took the item before.
    #[cfg(test)]
    {
        state.frames = frames;
    }
    let bottom = state
        .rows
        .last()
        .map_or(area.top(), |(_, row)| row.bottom());
    let free = area.with_min_y(bottom);
    groups::accept_drop_at_end(ui, &response, controller, free, actions);
    browser::accept_drop(ui, &response, controller, Place::NewTrack, actions);
}
