//! The Arrangement view: the timeline with a ruler, the tracks and their clips.
//!
//! - The ruler shows the bars and the loop range. A click on the ruler goes to
//!   the position. A drag on the ruler sets the loop range in full bars.
//! - A drag on a clip moves it, also to another track of the same kind. A drag
//!   at the left or the right edge of a clip trims it. All positions snap to
//!   the grid, if the snap is on.
//! - The mouse wheel scrolls the tracks. Shift and the wheel scroll the time.
//!   Ctrl and the wheel zoom.
//! - A double-click on a MIDI clip opens it in the clip editor. A
//!   double-click on an empty place of a MIDI track makes a new clip of one
//!   bar (two bars with a snap of one bar or more). In Draw mode a drag there
//!   draws a clip of the drag length.
//! - The automation lanes of a track are under its clips. The "A" button of
//!   the track header adds a lane. See [`super::envelope`] for the edits.
//! - Ctrl+click adds a clip to the selection. A drag, Delete and Ctrl+D act
//!   on all selected clips.
//! - The ruler shows the locators and the time signature changes. Its
//!   context menu adds them. The tempo lane (toolbar "Tempo") shows the tempo
//!   map: a double-click adds a tempo point, a drag moves it.
//! - "Mixer lanes" shows the automation rows of the return tracks and the master.
//! - The tracks of a folded group do not show.
//! - The overview strip above the ruler shows the full song. A drag of its
//!   frame moves the view, a drag of a frame edge zooms.
//! - Shift and a drag on the ruler scrub: the audio under the pointer plays.
//! - Alt+Left and Alt+Right move the selected clips by one grid step (Shift:
//!   one bar). Ctrl+Delete deletes the time selection on all tracks and
//!   closes the gap. With "Ripple" on, a clip delete or move on a track also
//!   moves the later clips of the track.
//! - Ctrl+click on S solos one track only.
//!
//! The view gives actions. The edits apply when the mouse button is released.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Button, Color32, CursorIcon, DragValue, FontId, Id, Key, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::{
    MAX_TEMPO, MIN_TEMPO, MusicalPosition, TICKS_PER_QUARTER, TempoTimeline, TimeSignature,
};
use sounder_engine::{ChannelParam, ChannelTarget, ClipSource, EngineSettings, TrackId};
use sounder_model::{
    AutomationLane, AutomationOwner, ClipId, ClipParams, GrooveAmounts, Quantization, TimelineClip,
    TimelineContent, TrackModel,
};

use super::actions::{Action, EditAction, RangeEdit};
use super::envelope::{self, LaneEdit, LaneState, TimeAxis};
use super::menus;
use crate::audio_edit::SliceMode;
use crate::controller::{ClipRef, Controller, LearnTarget, Place};
use crate::gui::info::Hint;

/// The width of the track header column in points.
const HEADER_WIDTH: f32 = 150.0;

/// The height of the ruler in points.
const RULER_HEIGHT: f32 = 26.0;

/// The height of the overview strip above the ruler in points.
const OVERVIEW_HEIGHT: f32 = 22.0;

/// The distance in points from a frame edge of the overview that a drag
/// takes as an edge drag (a zoom).
const OVERVIEW_EDGE: f32 = 5.0;

/// The height of the clip row of a track in points.
const ROW_HEIGHT: f32 = 56.0;

/// The height of an automation lane in points.
const LANE_HEIGHT: f32 = 46.0;

/// The width of the trim zone at each clip edge in points.
const EDGE_WIDTH: f32 = 6.0;

/// The default and the limits of the zoom, in points for one quarter note.
const DEFAULT_ZOOM: f32 = 24.0;
const MIN_ZOOM: f32 = 2.0;
const MAX_ZOOM: f32 = 400.0;

/// The number of frames for one value of a waveform overview.
const PEAK_BLOCK: usize = 256;

/// The smallest distance in points between two drawn beat lines.
const MIN_LINE_SPACING: f32 = 6.0;

/// What a drag on a clip changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragKind {
    Move,
    TrimStart,
    TrimEnd,
}

/// A drag on a clip that is in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ClipDrag {
    clip: ClipId,
    kind: DragKind,
    /// The pointer position in ticks at the drag start.
    origin: f64,
    /// The clip start and end in ticks at the drag start.
    start: f64,
    end: f64,
    /// The track under the pointer (for a move).
    track: TrackId,
    /// The new position in ticks: the start for a move and a start trim, the end for an end trim.
    value: f64,
}

/// A finished overview of a worker thread: the buffer address, the overview
/// and the buffer. The buffer stays alive until the view takes the overview,
/// so no new buffer gets its address before.
type PeaksDone = (usize, Arc<Peaks>, Arc<AudioBuffer>);

/// The channel of the overviews that worker threads make.
type PeaksChannel = (
    std::sync::mpsc::Sender<PeaksDone>,
    std::sync::mpsc::Receiver<PeaksDone>,
);

/// A waveform overview: the highest absolute sample of each block of frames.
///
/// Level 0 has one value for each [`PEAK_BLOCK`] frames, each next level one
/// value for two values of the level before. A column of a zoomed-out view
/// reads a few values of a high level, not thousands of level 0.
struct Peaks {
    levels: Vec<Vec<f32>>,
}

impl Peaks {
    fn new(buffer: &AudioBuffer) -> Self {
        let channels: Vec<&[f32]> = (0..buffer.channel_count())
            .filter_map(|c| buffer.channel(c))
            .collect();
        let values = (0..buffer.frames().div_ceil(PEAK_BLOCK))
            .map(|block| {
                let range = block * PEAK_BLOCK..((block + 1) * PEAK_BLOCK).min(buffer.frames());
                channels
                    .iter()
                    .flat_map(|c| c[range.clone()].iter())
                    .fold(0.0_f32, |m, s| m.max(s.abs()))
            })
            .collect();
        let mut levels: Vec<Vec<f32>> = vec![values];
        while let Some(last) = levels.last().filter(|level| level.len() > 1) {
            let next = last
                .chunks(2)
                .map(|pair| pair[0].max(pair[pair.len() - 1]))
                .collect();
            levels.push(next);
        }
        Self { levels }
    }

    /// The highest value from frame `first` for `count` frames.
    ///
    /// The value comes from the highest level with blocks of at most half of
    /// `count` frames: it can include up to one block of that level before and
    /// after the range.
    fn max(&self, first: u64, count: u64) -> f32 {
        let count = count.max(1);
        let mut level = 0;
        while level + 1 < self.levels.len() && ((PEAK_BLOCK << (level + 1)) as u64) * 2 <= count {
            level += 1;
        }
        let block = PEAK_BLOCK << level;
        let values = &self.levels[level];
        let start = (first as usize / block).min(values.len());
        let end = ((first + count) as usize)
            .div_ceil(block)
            .clamp(start, values.len());
        values[start..end].iter().fold(0.0, |m, v| m.max(*v))
    }
}

/// The values that a waveform shape depends on. A change of one of them
/// makes the shape again. The place of the clip on the screen is not part of
/// the key: a scroll moves the shape (see [`ClipMesh`]).
#[derive(Debug, Clone, Copy, PartialEq)]
struct WaveKey {
    buffer: usize,
    params: ClipParams,
    frames_per_tick: f64,
    points_per_tick: f64,
    /// The size of the clip body in points.
    size: Vec2,
}

/// What the note mesh of a MIDI clip depends on: the project revision (each
/// note edit changes it), the tempo, the zoom and the size of the clip body.
#[derive(Debug, Clone, Copy, PartialEq)]
struct NotesKey {
    revision: u64,
    tempo: f64,
    points_per_tick: f64,
    size: Vec2,
}

/// The shape of the content of a clip (the waveform or the notes) as one
/// mesh: one line for each pixel column or each note costs much to draw in
/// each frame while the transport plays.
///
/// The mesh is in clip coordinates (the body starts at 0, 0) and covers the
/// visible part of the body and a quarter of the view width on each side. A
/// scroll only moves it, so the shape is made again only for a zoom, an edit
/// or a scroll past the covered part.
struct ClipMesh<K> {
    key: K,
    /// The part of the body that the mesh covers, in clip coordinates.
    covered: egui::Rangef,
    mesh: Arc<egui::Mesh>,
    /// The mesh at the place of the last frame on the screen.
    shown: (Vec2, Arc<egui::Mesh>),
}

impl<K: PartialEq> ClipMesh<K> {
    /// Give the mesh for the clip `body` on the screen if the cache has the
    /// shape `key` for the `visible` part, or `None`.
    fn place(&mut self, key: &K, body: Rect, visible: Rect) -> Option<Arc<egui::Mesh>> {
        let need = egui::Rangef::new(visible.left() - body.left(), visible.right() - body.left());
        if self.key != *key || need.min < self.covered.min || need.max > self.covered.max {
            return None;
        }
        // Whole points keep the columns of the waveform on the pixels.
        let offset = body.min.to_vec2().round();
        if self.shown.0 != offset {
            let mut moved = (*self.mesh).clone();
            moved.translate(offset);
            self.shown = (offset, Arc::new(moved));
        }
        Some(Arc::clone(&self.shown.1))
    }

    /// Make a cache entry for the shape `key` made by `make` for the clip
    /// `body` on the screen. `make` gets the body and the part to cover in
    /// clip coordinates. Give the mesh at its place.
    fn make(
        key: K,
        body: Rect,
        visible: Rect,
        view_width: f32,
        make: impl FnOnce(Rect, Rect) -> egui::Mesh,
    ) -> (Self, Arc<egui::Mesh>) {
        let local = Rect::from_min_size(Pos2::ZERO, body.size());
        // A margin of a quarter of the view: each vertex costs in each frame,
        // so a wide margin costs more than the shapes that it saves.
        let margin = view_width * 0.25;
        let covered = egui::Rangef::new(
            (visible.left() - body.left() - margin).max(0.0),
            (visible.right() - body.left() + margin).min(body.width()),
        );
        let part = Rect::from_x_y_ranges(covered, local.y_range());
        let mesh = Arc::new(make(local, part));
        let offset = body.min.to_vec2().round();
        let mut moved = (*mesh).clone();
        moved.translate(offset);
        let shown = Arc::new(moved);
        let entry = Self {
            key,
            covered,
            mesh,
            shown: (offset, Arc::clone(&shown)),
        };
        (entry, shown)
    }
}

/// What a drag on the overview strip changes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum OverviewDrag {
    /// Move the view: the pointer tick minus this offset is the left edge.
    Move(f64),
    /// Move the left edge of the view: the right edge (ticks) stays.
    Start(f64),
    /// Move the right edge of the view: the left edge (ticks) stays.
    End(f64),
}

/// The values that the clip shapes of the overview depend on.
#[derive(Debug, Clone, Copy, PartialEq)]
struct OverviewKey {
    revision: u64,
    tempo: f64,
    rect: Rect,
    length: f64,
}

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
    lanes: LaneState,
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
    /// The tick of the last scrub of the ruler while Shift+drag runs.
    scrub: Option<f64>,
}

/// A time selection on one or more tracks.
#[derive(Debug, Clone, PartialEq)]
struct TimeRange {
    /// The tracks of the selection, in the track order.
    tracks: Vec<TrackId>,
    /// The start in ticks.
    start: f64,
    /// The end in ticks, after the start.
    end: f64,
}

/// A drag on an empty place of a row.
#[derive(Debug, Clone, Copy)]
struct RowDrag {
    /// The row of the press in the track order.
    row: usize,
    /// The snapped tick of the press.
    tick: f64,
    /// The press position.
    origin: Pos2,
    /// Tells if the drag selects the clips in a box (Ctrl) instead of a time range.
    band: bool,
}

/// Give `tick` on the grid `snap` (the nearest step), or `tick` without
/// snap. With a tempo map, the grid follows its time signature changes.
fn snap_tick(
    map: Option<&TempoTimeline>,
    snap: Quantization,
    signature: TimeSignature,
    tick: f64,
) -> f64 {
    match (map, snap.ticks(signature)) {
        (_, None) => tick.round(),
        (Some(map), Some(_)) => snap.snap(map, tick),
        (None, Some(step)) => (tick / step).round() * step,
    }
    .max(0.0)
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
            last_position: 0.0,
            selected: None,
            insert: None,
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
            scrub: None,
        }
    }
}

impl ArrangementUi {
    /// The points for one tick.
    fn points_per_tick(&self) -> f64 {
        f64::from(self.zoom) / f64::from(TICKS_PER_QUARTER)
    }

    fn x_of(&self, tick: f64) -> f32 {
        self.timeline.left() + ((tick - self.scroll) * self.points_per_tick()) as f32
    }

    fn tick_of(&self, x: f32) -> f64 {
        self.scroll + f64::from(x - self.timeline.left()) / self.points_per_tick()
    }

    /// The time axis of the timeline, for the automation lanes.
    fn axis(&self) -> TimeAxis {
        TimeAxis {
            left: self.timeline.left(),
            scroll: self.scroll,
            points_per_tick: self.points_per_tick(),
        }
    }

    /// Give `tick` on the snap grid (the nearest step), or `tick` without snap.
    fn snapped(&self, tick: f64, signature: TimeSignature) -> f64 {
        snap_tick(self.tempo_map.as_deref(), self.snap, signature, tick)
    }

    /// The length of a new MIDI clip of a double-click: one bar, or two bars
    /// when the snap is one bar or more.
    fn new_clip_length(&self, signature: TimeSignature) -> f64 {
        let bar = f64::from(signature.ticks_per_bar());
        match self.snap.ticks(signature) {
            Some(step) if step >= bar => 2.0 * bar,
            _ => bar,
        }
    }

    /// Give the start and the length of the clip that a Draw mode drag from
    /// `from` to `to` (snapped ticks) makes: at least one snap step.
    fn drawn_clip(&self, from: f64, to: f64, signature: TimeSignature) -> (f64, f64) {
        let step = self
            .snap
            .ticks(signature)
            .unwrap_or(f64::from(TICKS_PER_QUARTER));
        let (start, end) = (from.min(to), from.max(to));
        (start, (end - start).max(step))
    }

    /// Select pasted clips (track, clip, start and end), put the insert
    /// position at their end (the next paste goes after them), and scroll to
    /// them if they are out of view.
    pub fn select_pasted(&mut self, clips: &[(TrackId, ClipId, f64, f64)]) {
        let Some(&(track, first, _, _)) = clips.first() else {
            return;
        };
        let start = clips.iter().map(|c| c.2).fold(f64::INFINITY, f64::min);
        let end = clips.iter().map(|c| c.3).fold(0.0, f64::max);
        self.selected = Some(first);
        self.extra = clips.iter().skip(1).map(|c| c.1).collect();
        self.range = None;
        self.selected_track = Some(track);
        self.insert = Some(end);
        let visible = f64::from(self.timeline.width()) / self.points_per_tick();
        if visible > 0.0 && (start < self.scroll || end > self.scroll + visible) {
            self.scroll = (start - visible / 8.0).max(0.0);
        }
    }

    /// Clear the clip selection and the time selection.
    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.extra.clear();
        self.range = None;
    }

    /// Move the time selection by `ticks`, after a duplicate of it.
    pub fn move_range(&mut self, ticks: f64) {
        if let Some(range) = &mut self.range {
            range.start += ticks;
            range.end += ticks;
            self.insert = Some(range.end);
        }
    }

    /// The position of the next paste: the insert position, else `play`.
    fn paste_position(&self, play: f64) -> f64 {
        self.insert.unwrap_or(play)
    }

    /// Tell if a clip is selected.
    pub fn has_selected_clip(&self) -> bool {
        self.selected.is_some()
    }

    /// The selected clip on the timeline, or `None`.
    pub fn selected_clip(&self) -> Option<ClipId> {
        self.selected
    }

    /// Select the clip `id` alone, as a click on it does.
    pub fn select_clip(&mut self, id: ClipId) {
        self.selected = Some(id);
        self.extra.clear();
        self.range = None;
    }

    /// Tell if the views scroll with the play position ("Follow").
    pub fn follow(&self) -> bool {
        self.follow
    }

    /// Turn "Follow" on or off. The clip editor uses the same setting.
    pub fn set_follow(&mut self, follow: bool) {
        self.follow = follow;
    }

    /// Zoom in on the timeline by one step.
    pub fn zoom_in(&mut self) {
        self.zoom = (self.zoom * 1.5).min(MAX_ZOOM);
    }

    /// Zoom out on the timeline by one step.
    pub fn zoom_out(&mut self) {
        self.zoom = (self.zoom / 1.5).max(MIN_ZOOM);
    }

    /// Zoom and scroll so that the range from `start` to `end` (ticks) fills the view.
    fn zoom_to(&mut self, start: f64, end: f64) {
        let width = f64::from(self.timeline.width().max(100.0)) * 0.95;
        let span = (end - start).max(f64::from(TICKS_PER_QUARTER));
        let zoom = (width / span * f64::from(TICKS_PER_QUARTER)) as f32;
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.scroll = start.max(0.0);
        self.follow = false;
    }

    /// Zoom and scroll so that the range from `start` to `end` (ticks) fills
    /// the full width of the view. The zoom limits apply.
    fn zoom_to_exact(&mut self, start: f64, end: f64) {
        let width = f64::from(self.timeline.width().max(1.0));
        let span = (end - start).max(1.0);
        let zoom = (width / span * f64::from(TICKS_PER_QUARTER)) as f32;
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.scroll = start.max(0.0);
    }

    /// Zoom so that the full arrangement fills the view.
    pub fn zoom_to_fit(&mut self, controller: &Controller) {
        let end = controller
            .project()
            .arrangement_end(controller.settings().tempo);
        self.zoom_to(0.0, end.max(f64::from(TICKS_PER_QUARTER) * 16.0));
    }

    /// Zoom so that the selected clips fill the view. Without a selection, zoom to fit.
    pub fn zoom_to_selection(&mut self, controller: &Controller) {
        let tempo = controller.settings().tempo;
        let clips: Vec<&TimelineClip> = self
            .selection()
            .into_iter()
            .filter_map(|id| controller.project().clip(id).map(|(_, c)| c))
            .collect();
        let start = clips.iter().map(|c| c.start()).reduce(f64::min);
        let end = clips.iter().map(|c| c.end(tempo)).reduce(f64::max);
        match (start, end) {
            (Some(start), Some(end)) => self.zoom_to(start, end),
            _ => self.zoom_to_fit(controller),
        }
    }

    /// The selected clips: the main selection and the clips that Ctrl+click added.
    fn selection(&self) -> Vec<ClipId> {
        self.selected
            .into_iter()
            .chain(self.extra.iter().copied())
            .collect()
    }

    fn is_selected(&self, id: ClipId) -> bool {
        self.selected == Some(id) || self.extra.contains(&id)
    }

    /// Give the screen rectangle of the clip row part from `start` to `end`
    /// (ticks) of a track in the last frame, or `None` if the track has no row.
    #[cfg(test)]
    pub(super) fn timeline_rect(&self, track: TrackId, start: f64, end: f64) -> Option<Rect> {
        // The first row of a track is its clip row, the lanes follow.
        let (_, row) = self.rows.iter().find(|(id, _)| *id == track)?;
        let rect = Rect::from_x_y_ranges(
            self.x_of(start)..=self.x_of(end),
            row.top() + 2.0..=row.bottom() - 2.0,
        );
        Some(rect.intersect(self.timeline))
    }

    /// The rectangle of automation lane `lane` of a track, for the window tests.
    #[cfg(test)]
    pub(super) fn lane_rect(&self, track: TrackId, lane: usize) -> Option<Rect> {
        let (_, row) = self.rows.iter().find(|(id, _)| *id == track)?;
        let (left, right) = (self.timeline.left(), self.timeline.right());
        Some(lane_rect_at(row.top() + ROW_HEIGHT, lane, left, right))
    }

    /// The screen place of a point of an automation lane, for the window tests.
    #[cfg(test)]
    pub(super) fn lane_point(
        &self,
        track: TrackId,
        lane: usize,
        point: (f64, f32),
        scale: crate::controller::ValueScale,
    ) -> Option<Pos2> {
        let rect = self.lane_rect(track, lane)?;
        Some(Pos2::new(
            self.x_of(point.0),
            envelope::y_of(rect, scale, point.1),
        ))
    }

    /// The selected clips, for the window tests.
    #[cfg(test)]
    pub(super) fn selected_clips(&self) -> Vec<ClipId> {
        self.selection()
    }

    /// The overview strip of the last frame and the left edge of the view in
    /// ticks, for the window tests.
    #[cfg(test)]
    pub(super) fn overview_state(&self) -> (Rect, f64) {
        (self.overview_rect, self.scroll)
    }

    /// The visible length of the timeline in ticks.
    fn visible_ticks(&self) -> f64 {
        f64::from(self.timeline.width()) / self.points_per_tick()
    }

    /// Give the track and the snapped position for a file drop at `position`, or `None`.
    pub fn drop_target(&self, position: Pos2, signature: TimeSignature) -> Option<(TrackId, f64)> {
        if !self.timeline.contains(position) {
            return None;
        }
        let (track, _) = self.rows.iter().find(|(_, rect)| rect.contains(position))?;
        Some((*track, self.snapped(self.tick_of(position.x), signature)))
    }

    /// Give the waveform overview of an audio buffer. The first call makes it.
    #[cfg(test)]
    fn peaks_of(&mut self, buffer: &Arc<AudioBuffer>) -> Arc<Peaks> {
        let key = Arc::as_ptr(buffer) as usize;
        Arc::clone(
            self.peaks
                .entry(key)
                .or_insert_with(|| Arc::new(Peaks::new(buffer))),
        )
    }

    /// Give the overview of `buffer` if it is ready. Else start it on a
    /// worker thread that asks `ctx` for a frame when it ends, and give `None`:
    /// the view draws a grey body until then.
    fn peaks_or_start(
        &mut self,
        buffer: &Arc<AudioBuffer>,
        ctx: &egui::Context,
    ) -> Option<Arc<Peaks>> {
        while let Ok((key, peaks, _buffer)) = self.peaks_done.1.try_recv() {
            self.peaks_pending.remove(&key);
            self.peaks.insert(key, peaks);
        }
        let key = Arc::as_ptr(buffer) as usize;
        if let Some(peaks) = self.peaks.get(&key) {
            return Some(Arc::clone(peaks));
        }
        if self.peaks_pending.insert(key) {
            let buffer = Arc::clone(buffer);
            let done = self.peaks_done.0.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let peaks = Arc::new(Peaks::new(&buffer));
                let _ = done.send((key, peaks, buffer));
                ctx.request_repaint();
            });
        }
        None
    }

    /// Remove the overviews of audio that no clip plays now, and the
    /// waveform shapes of removed clips.
    fn forget_unused_peaks(&mut self, tracks: &[TrackModel]) {
        // The render of a warped clip is the audio that plays and that the
        // view draws: keep its overview, not only the one of the source.
        let mut used = std::collections::HashSet::new();
        let mut clips = std::collections::HashSet::new();
        for clip in tracks.iter().flat_map(|t| &t.clips) {
            clips.insert(clip.id);
            if let TimelineContent::Audio(audio) = &clip.content
                && let ClipSource::Memory(buffer) = &audio.playback().source
            {
                used.insert(Arc::as_ptr(buffer) as usize);
            }
        }
        self.peaks.retain(|key, _| used.contains(key));
        self.waves.retain(|id, _| clips.contains(id));
        self.notes.retain(|id, _| clips.contains(id));
    }
}

/// Show the Arrangement view. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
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
    toolbar(ui, controller, state, (show_tempo, show_channels), actions);
    ui.separator();

    let area = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(area, Sense::click_and_drag());
    let tempo_height = if show_tempo { TEMPO_HEIGHT } else { 0.0 };
    let overview_height = if state.overview { OVERVIEW_HEIGHT } else { 0.0 };
    state.overview_rect = Rect::from_min_max(
        Pos2::new(area.left() + HEADER_WIDTH, area.top()),
        Pos2::new(area.right(), area.top() + overview_height),
    );
    state.ruler_top = area.top() + overview_height;
    state.timeline = Rect::from_min_max(
        Pos2::new(
            area.left() + HEADER_WIDTH,
            state.ruler_top + RULER_HEIGHT + tempo_height,
        ),
        area.max,
    );
    handle_wheel(ui, &response, state);
    // The area is below all rows: a right-click on the empty part adds a track.
    response.context_menu(|ui| menus::add_menu(ui, controller, actions));
    // With Follow on, the play head stays in view while it plays, and after a
    // stop or a jump of the stopped transport: a person who stops and presses
    // Play sees the play head.
    let jumped = settings.position != state.last_position;
    if state.follow && (settings.playing || jumped) {
        follow_play_head(state, settings.position);
    }
    state.last_position = settings.position;

    let project = controller.project();
    let tracks = project.tracks();
    let heights: Vec<f32> = tracks
        .iter()
        .map(|t| {
            if project.is_hidden(t.id) {
                0.0
            } else {
                track_height(t)
            }
        })
        .collect();
    let channels = channel_owners(controller, show_channels);
    let channels_height: f32 = channels
        .iter()
        .map(|owner| channel_height(controller, *owner))
        .sum();
    let rows_height: f32 = heights.iter().sum::<f32>() + channels_height;
    let max_scroll = (rows_height - state.timeline.height()).max(0.0);
    state.track_scroll = state.track_scroll.clamp(0.0, max_scroll);
    let mut top = state.timeline.top() - state.track_scroll;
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
    if state.selected.is_some_and(|id| project.clip(id).is_none()) {
        state.selected = None;
    }
    state.extra.retain(|id| project.clip(*id).is_some());
    state.forget_unused_peaks(tracks);

    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
    let timeline = controller.tempo_timeline_48k();
    draw_grid(&painter, state, settings, &timeline);

    // Empty row areas: a click selects the track, a right-click offers a paste.
    for (index, track) in tracks.iter().enumerate() {
        if project.is_hidden(track.id) {
            continue;
        }
        let rect = row_timeline_rect(state, index);
        if !rect.intersects(state.timeline) {
            continue;
        }
        // In Draw mode a drag on the row of a MIDI track draws a new clip.
        let draws = state.lanes.draw && track.is_midi();
        let row = ui.interact(
            rect.intersect(state.timeline),
            Id::unique(("arrangement row", track.id)),
            Sense::click_and_drag(),
        );
        let signature = settings.time_signature;
        let pointer_tick = row
            .interact_pointer_pos()
            .map(|position| state.snapped(state.tick_of(position.x), signature));
        if row.clicked() {
            state.selected_track = Some(track.id);
            state.clear_selection();
            state.insert = pointer_tick;
            actions.push(Action::SelectTrack(track.id));
        }
        // A double-click on a MIDI track makes a clip, on an audio track it moves the play position.
        if row.double_clicked()
            && let Some(tick) = pointer_tick
        {
            if track.is_midi() {
                let length = state.new_clip_length(signature);
                actions.push(Action::InsertTimelineMidiClip(track.id, tick, length));
            } else {
                actions.push(Action::Locate(tick));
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
        super::browser::accept_drop(ui, &row, controller, place, actions);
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
        row.context_menu(|ui| {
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
                actions.push(Action::PasteClip(track.id, menu_at));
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
                actions.push(Action::Range(
                    RangeEdit::InsertTime,
                    vec![track.id],
                    menu_at,
                    menu_at + bar,
                ));
                ui.close();
            }
            if track.is_midi()
                && ui
                    .button("Insert MIDI clip here")
                    .hint("An empty MIDI clip of one bar. The clip editor opens it.")
                    .clicked()
            {
                actions.push(Action::InsertTimelineMidiClip(
                    track.id,
                    menu_at,
                    f64::from(settings.time_signature.ticks_per_bar()),
                ));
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
        let top = state.rows[index].1.top() + ROW_HEIGHT;
        let owner = AutomationOwner::Track(track.id);
        automation_lanes(
            ui,
            controller,
            state,
            owner,
            &track.automation,
            top,
            color,
            actions,
        );
        take_lanes(ui, controller, state, track, index, color, actions);
    }
    channel_lanes(ui, controller, state, actions);
    draw_range(ui, controller, state);
    draw_drag_preview(ui, state, controller);

    if state.overview {
        overview(ui, controller, state);
    }
    ruler(ui, controller, state, actions);
    if show_tempo {
        tempo_lane(ui, controller, state, actions);
    }
    track_headers(ui, controller, state, actions);

    // The play head over all rows.
    let x = state.x_of(settings.position);
    if (state.timeline.left()..=state.timeline.right()).contains(&x) {
        let color = if controller.is_arrangement_recording() {
            Color32::from_rgb(255, 70, 70)
        } else {
            Color32::from_rgb(255, 210, 90)
        };
        painter.vline(x, state.ruler_top..=area.bottom(), Stroke::new(1.5, color));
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
    super::browser::accept_drop(ui, &response, controller, Place::NewTrack, actions);
}

/// The buttons above the timeline.
/// `shown` tells if the tempo lane and the mixer lanes show now.
fn toolbar(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    shown: (bool, bool),
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    ui.horizontal_wrapped(|ui| {
        let recording = controller.is_arrangement_recording();
        let record = Button::new(RichText::new("● Rec").color(if recording {
            Color32::WHITE
        } else {
            Color32::from_rgb(230, 80, 80)
        }))
        .fill(if recording {
            Color32::from_rgb(190, 40, 40)
        } else {
            ui.visuals().widgets.inactive.weak_bg_fill
        });
        if ui
            .add(record)
            .hint(
                "Arrangement recording: the audio input goes to the armed audio tracks, \
                 and the session clips that play go to the timeline",
            )
            .clicked()
        {
            actions.push(Action::ArrangementRecord(!recording));
        }
        ui.separator();
        let snap_label = ui.label("Snap");
        egui::ComboBox::from_id_salt("arrangement snap")
            .selected_text(if state.snap == Quantization::None {
                "Off".to_owned()
            } else {
                state.snap.to_string()
            })
            .width(70.0)
            .show_ui(ui, |ui| {
                for value in Quantization::ALL {
                    let text = if value == Quantization::None {
                        "Off".to_owned()
                    } else {
                        value.to_string()
                    };
                    ui.selectable_value(&mut state.snap, value, text);
                }
            })
            .response
            .labelled_by(snap_label.id);
        if ui.button("−").hint("Zoom out (Ctrl + wheel)").clicked() {
            state.zoom_out();
        }
        if ui.button("+").hint("Zoom in (Ctrl + wheel)").clicked() {
            state.zoom_in();
        }
        ui.toggle_value(&mut state.follow, "Follow")
            .hint("Scroll with the play head");
        if ui
            .button("Fit")
            .hint("Zoom to the full arrangement (Ctrl+0). Ctrl+Shift+0 zooms to the selected clips.")
            .clicked()
        {
            state.zoom_to_fit(controller);
        }
        ui.separator();
        let (mut tempo, mut channels) = shown;
        if ui
            .toggle_value(&mut tempo, "Tempo")
            .hint("Show the tempo map under the ruler")
            .changed()
        {
            state.tempo_lane = Some(tempo);
        }
        if ui
            .toggle_value(&mut channels, "Mixer lanes")
            .hint("Show the automation of the return tracks and the master")
            .changed()
        {
            state.channel_lanes = Some(channels);
        }
        ui.toggle_value(&mut state.lanes.draw, "✏ Draw")
            .hint("Draw mode: a drag on an automation lane draws points on the grid. A drag on an empty place of a MIDI track draws a new clip.");
        ui.toggle_value(&mut state.ripple, "Ripple").hint(
            "Ripple: a deleted clip closes its gap, and a moved clip moves the later clips \
             of its track. Ctrl+Delete deletes the time selection on all tracks.",
        );
        groove_menu(ui, controller, state, actions);
        ui.separator();
        let undo = controller.undo_label();
        if ui
            .add_enabled(undo.is_some(), Button::new("↶"))
            .why("Undo: nothing to undo")
            .hint(undo.map_or("Nothing to undo".to_owned(), |l| {
                format!("Undo: {l} (Ctrl+Z)")
            }))
            .clicked()
        {
            actions.push(Action::Undo);
        }
        let redo = controller.redo_label();
        if ui
            .add_enabled(redo.is_some(), Button::new("↷"))
            .why("Redo: nothing to redo")
            .hint(redo.map_or("Nothing to redo".to_owned(), |l| {
                format!("Redo: {l} (Ctrl+Shift+Z)")
            }))
            .clicked()
        {
            actions.push(Action::Redo);
        }
        ui.separator();
        selected_clip_controls(ui, controller, state, settings, actions);
    });
}

/// The longest clip name in the toolbar, in characters.
const TOOLBAR_NAME_CHARS: usize = 22;

/// Give at most `max` characters of `text`. A longer text ends with "…".
fn short_name(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(max.saturating_sub(1)).collect();
    short.push('…');
    short
}

/// The controls for the selected clip: a menu with the name of the clip
/// (split, duplicate, delete, loop, zoom) and the warp line. They fit the
/// first row of the toolbar at 1400 points.
fn selected_clip_controls(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    settings: &EngineSettings,
    actions: &mut Vec<Action>,
) {
    let Some((_, clip)) = state.selected.and_then(|id| controller.project().clip(id)) else {
        ui.weak("Click a clip to select it.");
        return;
    };
    let signature = settings.time_signature;
    let tempo = settings.tempo;
    let start = MusicalPosition::from_ticks(clip.start(), signature);
    // Duplicate and Delete act on all selected clips, as their keys do (D16 in the plan).
    let selection = state.selection();
    let more = selection.len() - 1;
    let title = format!("{} {}", clip.id, clip.name);
    let mut name = short_name(&title, TOOLBAR_NAME_CHARS);
    if more > 0 {
        name.push_str(&format!(" + {more} more"));
    }
    let ticks_per_bar = f64::from(signature.ticks_per_bar());
    let name = RichText::new(format!("{name} ▾")).strong();
    ui.menu_button(name, |ui| {
        if ui
            .button("Split")
            .hint("Split the clip at the play position (S or Ctrl+E)")
            .clicked()
        {
            actions.push(Action::SplitClip(clip.id, settings.position));
            ui.close();
        }
        if ui
            .button("Duplicate")
            .hint("Duplicate the selected clips (Ctrl+D)")
            .clicked()
        {
            actions.push(if more == 0 {
                Action::DuplicateClip(clip.id)
            } else {
                Action::DuplicateClips(selection.clone())
            });
            ui.close();
        }
        if ui
            .button("Delete")
            .hint("Delete the selected clips (Delete key)")
            .clicked()
        {
            actions.push(if state.ripple {
                Action::RippleDeleteClips(selection.clone())
            } else if more == 0 {
                Action::DeleteClip(clip.id)
            } else {
                Action::DeleteClips(selection.clone())
            });
            ui.close();
        }
        let mut looped = clip.is_looped();
        if ui
            .checkbox(&mut looped, "Loop")
            .hint("Repeat the clip content in the clip length")
            .changed()
        {
            let length = (clip.length(tempo) / ticks_per_bar).ceil().max(1.0) * ticks_per_bar;
            actions.push(Action::ClipLoop(clip.id, looped.then_some(length)));
        }
        ui.separator();
        if ui
            .button("Fit selection")
            .hint("Zoom to the selected clips (Ctrl+Shift+0)")
            .clicked()
        {
            state.zoom_to_selection(controller);
            ui.close();
        }
    })
    .response
    .hint_with(|| {
        format!(
            "{title}, start {start}. Click for Split, Duplicate, Delete, Loop and Fit selection."
        )
    });
    if let TimelineContent::Audio(audio) = &clip.content {
        // All settings of the audio clip are in the panel of the Clip tab.
        let render =
            super::audio_panel::render_state(controller, ClipRef::Timeline(clip.id), audio);
        let rendering = render == super::audio_panel::RenderState::Rendering;
        let line = super::audio_panel::warp_line(audio, render);
        let short = match audio.warp {
            Some(bpm) => format!("W {bpm:.1} {}", audio.warp_mode.name()),
            None => "No warp".to_owned(),
        };
        if ui
            .link(short)
            .hint_with(|| {
                format!(
                    "{line}. Click to open the clip settings in the Clip tab (Ctrl+Shift+W). \
                 W turns warp on or off."
                )
            })
            .clicked()
        {
            actions.push(Action::OpenEditor(ClipRef::Timeline(clip.id)));
        }
        if rendering {
            ui.spinner()
                .hint("The render for the tempo and the settings is in progress");
        }
    }
}

/// Give the actions that turn warp of the audio clips in `ids` on or off:
/// on if the first audio clip has no warp, else off.
pub(super) fn warp_toggle(controller: &Controller, ids: &[ClipId]) -> Vec<Action> {
    let audio: Vec<(ClipId, bool)> = ids
        .iter()
        .filter_map(|id| match &controller.project().clip(*id)?.1.content {
            TimelineContent::Audio(audio) => Some((*id, audio.warp.is_some())),
            TimelineContent::Midi(_) => None,
        })
        .collect();
    let Some(&(_, warped)) = audio.first() else {
        return Vec::new();
    };
    if let [(id, _)] = audio[..] {
        return vec![super::audio_panel::warp_action(
            ClipRef::Timeline(id),
            !warped,
        )];
    }
    // Several clips: one undo step and one notice.
    vec![Action::WarpClips(
        audio.into_iter().map(|(id, _)| id).collect(),
        !warped,
    )]
}

/// Give the factor of the ÷2 and ×2 buttons of the original tempo, or `None`.
pub(super) fn warp_factor(half: bool, double: bool) -> Option<f64> {
    if half {
        Some(0.5)
    } else if double {
        Some(2.0)
    } else {
        None
    }
}

/// Scroll and zoom with the mouse wheel.
fn handle_wheel(ui: &Ui, response: &egui::Response, state: &mut ArrangementUi) {
    if !response.contains_pointer() {
        return;
    }
    let (scroll, zoom, shift, pointer) = ui.input(|input| {
        (
            input.smooth_scroll_delta,
            input.zoom_delta(),
            input.modifiers.shift,
            input.pointer.hover_pos(),
        )
    });
    if (zoom - 1.0).abs() > f32::EPSILON {
        // Zoom around the pointer: the tick under the pointer stays in place.
        let anchor_x = pointer.map_or(state.timeline.left(), |p| p.x.max(state.timeline.left()));
        let anchor = state.tick_of(anchor_x);
        state.zoom = (state.zoom * zoom).clamp(MIN_ZOOM, MAX_ZOOM);
        state.scroll = (anchor
            - f64::from(anchor_x - state.timeline.left()) / state.points_per_tick())
        .max(0.0);
        return;
    }
    let horizontal = if shift { scroll.y + scroll.x } else { scroll.x };
    if horizontal != 0.0 {
        state.scroll = (state.scroll - f64::from(horizontal) / state.points_per_tick()).max(0.0);
    }
    if !shift && scroll.y != 0.0 {
        state.track_scroll -= scroll.y;
    }
}

/// Scroll the view one page when the play head leaves the visible range.
fn follow_play_head(state: &mut ArrangementUi, position: f64) {
    let visible = f64::from(state.timeline.width()) / state.points_per_tick();
    if position < state.scroll || position > state.scroll + visible * 0.95 {
        state.scroll = (position - visible * 0.05).max(0.0);
    }
}

/// Give the timeline part of the row of track `index`.
/// The clip row of track `index` in the timeline area.
fn row_timeline_rect(state: &ArrangementUi, index: usize) -> Rect {
    let top = state.rows.get(index).map_or(0.0, |(_, row)| row.top());
    Rect::from_min_max(
        Pos2::new(state.timeline.left(), top),
        Pos2::new(state.timeline.right(), top + ROW_HEIGHT),
    )
}

/// The height of a track: the clip row, the automation lanes and the take lanes.
fn track_height(track: &TrackModel) -> f32 {
    ROW_HEIGHT
        + track.automation.len() as f32 * LANE_HEIGHT
        + track.takes.len() as f32 * TAKE_HEIGHT
}

/// The height of a take lane.
const TAKE_HEIGHT: f32 = 22.0;

/// The height of the tempo lane.
const TEMPO_HEIGHT: f32 = 54.0;

/// The height of the name row of a return track or the master.
const CHANNEL_ROW: f32 = 26.0;

/// Show the take lanes of a track under its automation lanes.
///
/// A click on a take clip copies it to the timeline. A drag over a lane
/// copies that range (comping). The menu of a lane copies the full lane or
/// removes it.
fn take_lanes(
    ui: &mut Ui,
    controller: &Controller,
    state: &ArrangementUi,
    track: &TrackModel,
    index: usize,
    color: Color32,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let (tempo, signature) = (settings.tempo, settings.time_signature);
    let row_top = state.rows.get(index).map_or(0.0, |(_, row)| row.top());
    let first = row_top + ROW_HEIGHT + track.automation.len() as f32 * LANE_HEIGHT;
    for (number, lane) in track.takes.iter().enumerate() {
        let top = first + number as f32 * TAKE_HEIGHT;
        let rect = Rect::from_min_max(
            Pos2::new(state.timeline.left(), top + 1.0),
            Pos2::new(state.timeline.right(), top + TAKE_HEIGHT - 1.0),
        );
        if !rect.intersects(state.timeline) {
            continue;
        }
        let painter = ui.painter_at(rect.intersect(state.timeline));
        painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
        for clip in &lane.clips {
            let block = Rect::from_min_max(
                Pos2::new(state.x_of(clip.start()), rect.top() + 2.0),
                Pos2::new(state.x_of(clip.end(tempo)), rect.bottom() - 2.0),
            );
            painter.rect_filled(block, 2.0, color.gamma_multiply(0.45));
        }
        painter.text(
            rect.left_center() + Vec2::new(4.0, 0.0),
            Align2::LEFT_CENTER,
            &lane.name,
            FontId::proportional(11.0),
            ui.visuals().strong_text_color(),
        );
        let response = ui
            .interact(
                rect.intersect(state.timeline),
                Id::unique(("take lane", track.id, number)),
                Sense::click_and_drag(),
            )
            .hint(
                "Drag over a range to use it on the timeline. Click a take clip to use all of it.",
            );
        let snap = |x: f32| state.snapped(state.tick_of(x), signature);
        let pointer = ui.input(|i| (i.pointer.press_origin(), i.pointer.hover_pos()));
        if let (Some(from), Some(to)) = pointer
            && (response.dragged() || response.drag_stopped())
        {
            let (a, b) = (snap(from.x.min(to.x)), snap(from.x.max(to.x)));
            let marked = Rect::from_min_max(
                Pos2::new(state.x_of(a), rect.top()),
                Pos2::new(state.x_of(b), rect.bottom()),
            );
            painter.rect_filled(marked, 0.0, Color32::from_white_alpha(40));
            if response.drag_stopped() && b > a {
                actions.push(Action::Edit(EditAction::Comp(track.id, number, a, b)));
            }
        } else if response.clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            let tick = state.tick_of(at.x);
            if let Some(clip) = lane
                .clips
                .iter()
                .find(|c| c.start() <= tick && c.end(tempo) > tick)
            {
                actions.push(Action::Edit(EditAction::Comp(
                    track.id,
                    number,
                    clip.start(),
                    clip.end(tempo),
                )));
            }
        }
        response.context_menu(|ui| {
            if ui.button("Use the full take").clicked() {
                let start = lane.clips.first().map_or(0.0, TimelineClip::start);
                let end = lane
                    .clips
                    .iter()
                    .map(|c| c.end(tempo))
                    .fold(start, f64::max);
                actions.push(Action::Edit(EditAction::Comp(track.id, number, start, end)));
                ui.close();
            }
            if ui.button("Remove take").clicked() {
                actions.push(Action::Edit(EditAction::RemoveTake(track.id, number)));
                ui.close();
            }
        });
    }
}

/// Give the rectangle of automation lane `lane` of lanes that start at `top`.
fn lane_rect_at(top: f32, lane: usize, left: f32, right: f32) -> Rect {
    let top = top + lane as f32 * LANE_HEIGHT;
    Rect::from_min_max(
        Pos2::new(left, top + 1.0),
        Pos2::new(right, top + LANE_HEIGHT - 1.0),
    )
}

/// The owners of the automation rows of the return tracks and the master, if they show.
fn channel_owners(controller: &Controller, show: bool) -> Vec<AutomationOwner> {
    if !show {
        return Vec::new();
    }
    controller
        .project()
        .returns()
        .iter()
        .map(|r| AutomationOwner::Return(r.id))
        .chain(std::iter::once(AutomationOwner::Master))
        .collect()
}

/// The height of the automation row of a return track or the master.
fn channel_height(controller: &Controller, owner: AutomationOwner) -> f32 {
    let lanes = controller.project().lanes(owner).map_or(0, <[_]>::len);
    CHANNEL_ROW + lanes as f32 * LANE_HEIGHT
}

/// Show the automation lanes of the return tracks and the master.
fn channel_lanes(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let rows = state.channel_rows.clone();
    for (owner, rect) in rows {
        let band = Rect::from_x_y_ranges(
            state.timeline.x_range(),
            rect.top()..=rect.top() + CHANNEL_ROW,
        )
        .intersect(state.timeline);
        if band.is_positive() {
            ui.painter()
                .rect_filled(band, 0.0, Color32::from_rgba_unmultiplied(90, 140, 255, 12));
        }
        let lanes = controller.project().lanes(owner).unwrap_or_default();
        automation_lanes(
            ui,
            controller,
            state,
            owner,
            lanes,
            rect.top() + CHANNEL_ROW,
            Color32::from_rgb(120, 160, 230),
            actions,
        );
    }
}

/// Show the header of the automation row of a return track or the master.
fn channel_header(
    ui: &mut Ui,
    controller: &Controller,
    state: &ArrangementUi,
    (owner, rect): (AutomationOwner, Rect),
    column: Rect,
    actions: &mut Vec<Action>,
) {
    let lanes = controller.project().lanes(owner).unwrap_or_default();
    lane_headers(
        ui,
        controller,
        state,
        owner,
        lanes,
        rect.top() + CHANNEL_ROW,
        column,
        actions,
    );
    let row = Rect::from_min_size(
        Pos2::new(column.left(), rect.top()),
        Vec2::new(HEADER_WIDTH, CHANNEL_ROW),
    );
    if row.top() < column.top() || row.bottom() > column.bottom() {
        return;
    }
    ui.painter().rect_filled(row, 0.0, ui.visuals().panel_fill);
    let name = match owner {
        AutomationOwner::Return(id) => controller
            .project()
            .return_track(id)
            .map_or_else(|| id.to_string(), |r| format!("{} (return)", r.name)),
        _ => "Master".to_owned(),
    };
    ui.painter().text(
        row.left_center() + Vec2::new(10.0, 0.0),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.0),
        ui.visuals().strong_text_color(),
    );
    let button = Rect::from_min_size(
        Pos2::new(row.right() - 34.0, row.top() + 3.0),
        Vec2::new(28.0, 20.0),
    );
    ui.put(button, |ui: &mut Ui| {
        ui.menu_button("A", |ui| {
            ui.label(RichText::new("Add an automation lane").strong());
            // The list of all targets is long: make it only while the menu is open.
            let existing: Vec<_> = lanes.iter().map(|l| l.target).collect();
            let targets = controller.automation_targets(owner.channel());
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for info in targets.iter().filter(|t| !existing.contains(&t.target)) {
                        if ui.button(&info.name).clicked() {
                            actions.push(Action::AddAutomationLane(owner, info.target));
                            ui.close();
                        }
                    }
                });
        })
        .response
        .hint("Add an automation lane")
    });
}

/// Show automation lanes that start at `top` in the timeline area.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state, the lanes and their place"
)]
fn automation_lanes(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    owner: AutomationOwner,
    lanes: &[AutomationLane],
    top: f32,
    color: Color32,
    actions: &mut Vec<Action>,
) {
    let signature = controller.settings().time_signature;
    let axis = state.axis();
    let snap_state = (state.snap, state.timeline);
    let map = state.tempo_map.clone();
    let snap = |tick: f64| snap_tick(map.as_deref(), snap_state.0, signature, tick);
    for (number, lane) in lanes.iter().enumerate() {
        let rect = lane_rect_at(top, number, snap_state.1.left(), snap_state.1.right());
        if !rect.intersects(state.timeline) {
            continue;
        }
        let Some(info) = controller.target_info(owner.channel(), lane.target) else {
            continue;
        };
        let edit = LaneEdit {
            owner,
            target: lane.target,
            points: lane.envelope.points(),
            scale: info.scale,
            overridden: lane.overridden,
            color: color.gamma_multiply(1.4),
            base: controller.target_value(owner.channel(), lane.target),
            signature,
        };
        envelope::show_lane(
            ui,
            rect,
            state.timeline,
            &axis,
            &edit,
            &snap,
            &mut state.lanes,
            actions,
        );
    }
}

/// Draw the row backgrounds and the bar and beat lines.
fn draw_grid(
    painter: &egui::Painter,
    state: &ArrangementUi,
    settings: &EngineSettings,
    tempo: &TempoTimeline,
) {
    let timeline = state.timeline;
    for (index, (_, row)) in state.rows.iter().enumerate() {
        let rect = row.intersect(timeline);
        if row.height() <= 0.0 {
            continue;
        }
        if index % 2 == 1 && rect.is_positive() {
            painter.rect_filled(rect, 0.0, Color32::from_white_alpha(6));
        }
        painter.hline(
            timeline.x_range(),
            row.bottom(),
            Stroke::new(1.0, Color32::from_white_alpha(14)),
        );
    }
    let end = state.tick_of(timeline.right());
    let bars = tempo.bar_lines(state.scroll, end);
    for (number, &(tick, _)) in bars.iter().enumerate() {
        let signature = tempo.state_at(tick).signature;
        let beat = f64::from(signature.ticks_per_beat());
        let next = bars
            .get(number + 1)
            .map_or(tick + f64::from(signature.ticks_per_bar()), |b| b.0);
        let beat_points = (beat * state.points_per_tick()) as f32;
        let mut line = tick;
        while line < next - 1e-6 {
            let x = state.x_of(line);
            let alpha = if line == tick { 40 } else { 14 };
            if x >= timeline.left() {
                painter.vline(
                    x,
                    timeline.top()..=timeline.bottom(),
                    Stroke::new(1.0, Color32::from_white_alpha(alpha)),
                );
            }
            if beat_points < MIN_LINE_SPACING {
                break;
            }
            line += beat;
        }
    }
    if settings.loop_enabled {
        let left = state.x_of(settings.loop_range.start()).max(timeline.left());
        let right = state.x_of(settings.loop_range.end()).min(timeline.right());
        if right > left {
            let rect = Rect::from_x_y_ranges(left..=right, timeline.y_range());
            painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(90, 140, 255, 10));
        }
    }
}

/// The ruler: bar numbers, locators, time signature changes and the loop band.
/// A click locates, a drag sets the loop. The context menu adds a locator or
/// a time signature change.
/// Give the length in ticks that the overview strip shows: the song, the
/// visible range and some room after them.
fn overview_length(song_end: f64, view_end: f64, signature: TimeSignature) -> f64 {
    let bars = f64::from(signature.ticks_per_bar()) * 16.0;
    (song_end * 1.1).max(bars).max(view_end)
}

/// Make the clip shapes of the overview: one thin row for each shown track.
fn overview_mesh(controller: &Controller, rect: Rect, length: f64, tempo: f64) -> egui::Mesh {
    let project = controller.project();
    let tracks: Vec<(usize, &TrackModel)> = project
        .tracks()
        .iter()
        .enumerate()
        .filter(|(_, t)| !project.is_hidden(t.id))
        .collect();
    let mut mesh = egui::Mesh::default();
    if tracks.is_empty() || length <= 0.0 {
        return mesh;
    }
    let inner = rect.shrink2(Vec2::new(0.0, 2.0));
    let row = (inner.height() / tracks.len() as f32).clamp(1.0, 6.0);
    let x_of = |tick: f64| rect.left() + (tick / length) as f32 * rect.width();
    for (row_index, (index, track)) in tracks.iter().enumerate() {
        let top = inner.top() + row_index as f32 * row;
        if top >= inner.bottom() {
            break;
        }
        let color = menus::track_color(track, *index);
        for clip in &track.clips {
            let left = x_of(clip.start());
            let right = x_of(clip.end(tempo)).max(left + 1.0);
            let color = clip.color.map_or(color, menus::palette_color);
            let height = (row - 1.0).max(1.0);
            mesh.add_colored_rect(
                Rect::from_x_y_ranges(left..=right, top..=top + height),
                color.gamma_multiply(0.8),
            );
        }
    }
    mesh
}

/// Draw the overview strip of the full song above the ruler: the clips of
/// all tracks, the visible range as a frame and the play head.
///
/// A drag in the frame moves the view, a drag of a frame edge zooms, and a
/// click or a drag outside the frame centers the view on the pointer.
fn overview(ui: &mut Ui, controller: &Controller, state: &mut ArrangementUi) {
    let rect = state.overview_rect;
    if !rect.is_positive() {
        return;
    }
    let settings = controller.settings();
    let tempo = settings.tempo;
    let song_end = controller.project().arrangement_end(tempo);
    let visible = state.visible_ticks();
    let length = overview_length(song_end, state.scroll + visible, settings.time_signature);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let key = OverviewKey {
        revision: controller.project().revision(),
        tempo,
        rect,
        length,
    };
    let mesh = match &state.overview_mesh {
        Some((old, mesh)) if *old == key => Arc::clone(mesh),
        _ => {
            let mesh = Arc::new(overview_mesh(controller, rect, length, tempo));
            state.overview_mesh = Some((key, Arc::clone(&mesh)));
            mesh
        }
    };
    painter.add(egui::Shape::Mesh(mesh));
    let x_of = |tick: f64| rect.left() + (tick / length) as f32 * rect.width();
    let tick_of = |x: f32| f64::from((x - rect.left()) / rect.width()) * length;
    let frame = Rect::from_x_y_ranges(
        x_of(state.scroll)..=x_of(state.scroll + visible).max(x_of(state.scroll) + 3.0),
        rect.y_range(),
    );
    let accent = ui.visuals().selection.stroke.color;
    painter.rect_filled(frame, 2.0, accent.gamma_multiply(0.12));
    painter.rect_stroke(frame, 2.0, Stroke::new(1.5, accent), StrokeKind::Inside);
    let play = x_of(settings.position);
    painter.vline(
        play,
        rect.y_range(),
        Stroke::new(1.0, Color32::from_rgb(255, 210, 90)),
    );

    let response = ui
        .interact(
            rect,
            Id::unique("arrangement overview"),
            Sense::click_and_drag(),
        )
        .hint(
            "Overview of the song. Drag the frame: move the view. Drag a frame edge: zoom. \
             Click: show this place. Right-click: hide it.",
        );
    let near_edge = |x: f32| {
        (x - frame.left()).abs() <= OVERVIEW_EDGE || (x - frame.right()).abs() <= OVERVIEW_EDGE
    };
    if let Some(pointer) = response.hover_pos() {
        let icon = if near_edge(pointer.x)
            || state
                .overview_drag
                .is_some_and(|d| matches!(d, OverviewDrag::Start(_) | OverviewDrag::End(_)))
        {
            CursorIcon::ResizeHorizontal
        } else {
            CursorIcon::Grab
        };
        ui.ctx().set_cursor_icon(icon);
    }
    let press = ui.input(|input| input.pointer.press_origin());
    if response.drag_started()
        && let Some(position) = press.or_else(|| response.interact_pointer_pos())
    {
        let tick = tick_of(position.x);
        let end = state.scroll + visible;
        state.overview_drag = Some(if (position.x - frame.left()).abs() <= OVERVIEW_EDGE {
            OverviewDrag::Start(end)
        } else if (position.x - frame.right()).abs() <= OVERVIEW_EDGE {
            OverviewDrag::End(state.scroll)
        } else if frame.x_range().contains(position.x) {
            OverviewDrag::Move(tick - state.scroll)
        } else {
            OverviewDrag::Move(visible / 2.0)
        });
    }
    let pointer = response.interact_pointer_pos();
    if let (Some(drag), Some(pointer)) = (state.overview_drag, pointer) {
        let tick = tick_of(pointer.x).max(0.0);
        // The shortest view of a drag of an edge: one beat.
        let shortest = f64::from(TICKS_PER_QUARTER);
        match drag {
            OverviewDrag::Move(offset) => state.scroll = (tick - offset).max(0.0),
            OverviewDrag::Start(end) => {
                state.zoom_to_exact(tick.min(end - shortest).max(0.0), end);
            }
            OverviewDrag::End(start) => {
                state.zoom_to_exact(start, tick.max(start + shortest));
            }
        }
        state.follow = false;
    }
    if response.drag_stopped() {
        state.overview_drag = None;
    }
    if response.clicked()
        && let Some(pointer) = pointer
    {
        state.scroll = (tick_of(pointer.x) - visible / 2.0).max(0.0);
        state.follow = false;
    }
    response.context_menu(|ui| {
        if ui
            .button("Hide the overview")
            .hint("The ruler menu shows it again")
            .clicked()
        {
            state.overview = false;
            ui.close();
        }
    });
}

fn ruler(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let signature = settings.time_signature;
    let tempo = controller.tempo_timeline_48k();
    let rect = Rect::from_min_max(
        Pos2::new(state.timeline.left(), state.ruler_top),
        Pos2::new(state.timeline.right(), state.ruler_top + RULER_HEIGHT),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let bar = f64::from(signature.ticks_per_bar());
    let bar_points = (bar * state.points_per_tick()) as f32;
    // Show every n-th bar number, so the numbers do not touch.
    let every = (40.0 / bar_points).ceil().max(1.0) as u64;
    for (tick, number) in tempo.bar_lines(state.scroll, state.tick_of(rect.right())) {
        let x = state.x_of(tick);
        painter.vline(
            x,
            rect.bottom() - 8.0..=rect.bottom(),
            Stroke::new(1.0, Color32::GRAY),
        );
        if (number - 1) % every == 0 {
            painter.text(
                Pos2::new(x + 3.0, rect.top() + 2.0),
                Align2::LEFT_TOP,
                number.to_string(),
                FontId::proportional(12.0),
                ui.visuals().text_color(),
            );
        }
    }
    // The insert marker: a small triangle at the bottom of the ruler.
    if let Some(insert) = state.insert {
        let x = state.x_of(insert);
        if (rect.left()..=rect.right()).contains(&x) {
            let color = ui.visuals().selection.stroke.color;
            let bottom = rect.bottom();
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(x - 5.0, bottom - 7.0),
                    Pos2::new(x + 5.0, bottom - 7.0),
                    Pos2::new(x, bottom),
                ],
                color,
                Stroke::NONE,
            ));
        }
    }
    for change in &controller.project().song().signatures {
        let x = state.x_of(change.tick);
        if (rect.left()..=rect.right()).contains(&x) {
            painter.text(
                Pos2::new(x + 3.0, rect.top() + 13.0),
                Align2::LEFT_TOP,
                format!("{}/{}", change.numerator, change.denominator),
                FontId::proportional(10.0),
                Color32::from_rgb(240, 200, 90),
            );
        }
    }
    let (loop_start, loop_end) = match state.loop_drag {
        Some(start) => {
            let pointer = ui
                .input(|i| i.pointer.hover_pos())
                .map_or(start, |p| state.tick_of(p.x));
            let a = (start / bar).floor() * bar;
            let b = ((pointer / bar).ceil() * bar).max(a + bar);
            (a.min(b - bar), b)
        }
        None => (settings.loop_range.start(), settings.loop_range.end()),
    };
    let band = Rect::from_x_y_ranges(
        state.x_of(loop_start).max(rect.left())..=state.x_of(loop_end).min(rect.right()),
        rect.bottom() - 6.0..=rect.bottom(),
    );
    if band.is_positive() {
        let color = if settings.loop_enabled || state.loop_drag.is_some() {
            Color32::from_rgb(90, 140, 255)
        } else {
            Color32::from_gray(90)
        };
        painter.rect_filled(band, 1.0, color);
    }

    let response = ui
        .interact(
            rect,
            Id::unique("arrangement ruler"),
            Sense::click_and_drag(),
        )
        .hint(
            "Click: go to the position. Drag: set the loop range. Shift+drag: scrub \
             (hear the audio under the pointer). Right-click: add a locator or a time \
             signature change.",
        );
    if response.clicked()
        && let Some(position) = response.interact_pointer_pos()
    {
        actions.push(Action::Locate(
            state.snapped(state.tick_of(position.x), signature),
        ));
    }
    let (press, shift) = ui.input(|input| (input.pointer.press_origin(), input.modifiers.shift));
    if response.drag_started()
        && let Some(position) = press.or_else(|| response.interact_pointer_pos())
    {
        let tick = state.tick_of(position.x).max(0.0);
        if shift {
            state.scrub = Some(tick);
            actions.push(Action::Scrub(tick));
        } else {
            state.loop_drag = Some(tick);
        }
    }
    // A scrub follows the pointer: a new scrub after each move of one point.
    if let Some(last) = state.scrub
        && response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let tick = state.tick_of(pointer.x).max(0.0);
        if (state.x_of(tick) - state.x_of(last)).abs() >= 1.0 {
            state.scrub = Some(tick);
            actions.push(Action::Scrub(tick));
        }
    }
    if response.drag_stopped() && state.scrub.take().is_some() {
        actions.push(Action::ScrubEnd);
    }
    if response.drag_stopped() && state.loop_drag.take().is_some() {
        let start_bar = (loop_start / bar).round() as u64 + 1;
        let bars = ((loop_end - loop_start) / bar).round().max(1.0) as u64;
        actions.push(Action::LoopRange { start_bar, bars });
        if !settings.loop_enabled {
            actions.push(Action::LoopEnabled(true));
        }
    }
    let at = response
        .interact_pointer_pos()
        .map(|p| state.snapped(state.tick_of(p.x), signature));
    response.context_menu(|ui| {
        let at = at.unwrap_or(settings.position);
        if ui
            .checkbox(&mut state.overview, "Overview of the song")
            .hint("Show the full song above the ruler")
            .clicked()
        {
            ui.close();
        }
        if ui.button("Add locator here").clicked() {
            actions.push(Action::AddLocator(at));
            ui.close();
        }
        if ui.button("Add tempo point here").clicked() {
            actions.push(Action::AddTempoPoint(at, tempo.tempo_at(at), false));
            ui.close();
        }
        let range = state
            .range
            .as_ref()
            .map(|r| (r.tracks.clone(), r.start, r.end));
        if ui
            .add_enabled(
                range.is_some(),
                Button::new("Delete time (close the gap)").shortcut_text("Ctrl+Delete"),
            )
            .why("Delete time: select a time range first (drag on an empty place of a track)")
            .hint(
                "Delete the time selection on all tracks. The later clips, automation, \
                 locators and tempo points move earlier.",
            )
            .clicked()
            && let Some((tracks, start, end)) = range
        {
            actions.push(Action::Range(RangeEdit::DeleteTime, tracks, start, end));
            ui.close();
        }
        if ui
            .add_enabled(
                state.range.is_some(),
                Button::new("Ask the agent about the selection…"),
            )
            .why("Ask the agent: select a time range first (drag on an empty place of a track)")
            .hint(
                "Ask an AI agent for a task on the time selection. It can change only its tracks.",
            )
            .clicked()
            && let Some(range) = &state.range
        {
            actions.push(Action::Agent(super::agents::AgentAction::Ask(
                crate::mcp::companion::AskTarget::Range(
                    range.tracks.clone(),
                    range.start,
                    range.end,
                ),
            )));
            ui.close();
        }
        ui.menu_button("Time signature from this bar", |ui| {
            for (numerator, denominator) in
                [(4, 4), (3, 4), (2, 4), (5, 4), (6, 8), (7, 8), (12, 8)]
            {
                if let Some(signature) = TimeSignature::new(numerator, denominator)
                    && ui.button(signature.to_string()).clicked()
                {
                    actions.push(Action::AddSignatureChange(at, signature));
                    ui.close();
                }
            }
        });
        let changes = &controller.project().song().signatures;
        if !changes.is_empty() {
            ui.menu_button("Remove a time signature change", |ui| {
                for (index, change) in changes.iter().enumerate() {
                    let label = format!(
                        "{}/{} at bar {}",
                        change.numerator,
                        change.denominator,
                        tempo.position(change.tick).bar
                    );
                    if ui.button(label).clicked() {
                        actions.push(Action::RemoveSignatureChange(index));
                        ui.close();
                    }
                }
            });
        }
        ui.separator();
        let learn = [
            (LearnTarget::NextLocator, "MIDI learn: next locator"),
            (LearnTarget::PreviousLocator, "MIDI learn: previous locator"),
        ];
        for (target, text) in learn {
            super::session::learn_items(ui, controller, target, text, actions);
        }
    });
    locators(ui, controller, state, rect, actions);
}

/// Draw the locators in the ruler. A click on a locator goes to it, a drag
/// moves it, and the context menu renames or removes it.
fn locators(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let signature = controller.settings().time_signature;
    let painter = ui.painter_at(rect);
    for (index, locator) in controller.project().song().locators.iter().enumerate() {
        let tick = match state.locator_drag {
            Some((dragged, tick)) if dragged == index => tick,
            _ => locator.tick,
        };
        let x = state.x_of(tick);
        if x < rect.left() - 100.0 || x > rect.right() {
            continue;
        }
        let flag = Rect::from_min_size(
            Pos2::new(x, rect.top() + 1.0),
            Vec2::new(
                8.0 + 6.0 * locator.name.chars().count().min(14) as f32,
                12.0,
            ),
        );
        let color = Color32::from_rgb(110, 200, 140);
        painter.rect_filled(flag, 2.0, color.gamma_multiply(0.85));
        painter.vline(x, rect.y_range(), Stroke::new(1.5, color));
        let name: String = locator.name.chars().take(14).collect();
        painter.text(
            flag.left_center() + Vec2::new(3.0, 0.0),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(10.0),
            Color32::BLACK,
        );
        let response = ui
            .interact(
                flag.intersect(rect),
                Id::unique(("locator", index)),
                Sense::click_and_drag(),
            )
            .hint_with(|| {
                format!(
                    "{}: click to go there, drag to move, right-click to rename or remove",
                    locator.name
                )
            });
        if response.clicked() {
            actions.push(Action::LocateLocator(index));
        }
        if response.drag_started() {
            state.locator_drag = Some((index, locator.tick));
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            state.locator_drag = Some((index, state.snapped(state.tick_of(pointer.x), signature)));
        }
        if response.drag_stopped()
            && let Some((dragged, tick)) = state.locator_drag.take()
        {
            actions.push(Action::MoveLocator(dragged, tick));
        }
        if response.secondary_clicked() {
            state.locator_name = locator.name.clone();
        }
        response.context_menu(|ui| {
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut state.locator_name);
                if ui.button("Rename").clicked() {
                    actions.push(Action::RenameLocator(index, state.locator_name.clone()));
                    ui.close();
                }
            });
            if ui.button("Remove locator").clicked() {
                actions.push(Action::RemoveLocator(index));
                ui.close();
            }
        });
    }
}

/// The tempo lane: the tempo map as a line, with the tempo points.
///
/// A double-click adds a point. A drag moves a point. A double-click on a
/// point removes it. The context menu of a point sets the ramp.
fn tempo_lane(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let signature = controller.settings().time_signature;
    let tempo = controller.tempo_timeline_48k();
    let points = controller.project().song().tempo.clone();
    let rect = Rect::from_min_max(
        Pos2::new(state.timeline.left(), state.ruler_top + RULER_HEIGHT),
        Pos2::new(state.timeline.right(), state.timeline.top()),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let values = points
        .iter()
        .map(|p| p.tempo)
        .chain(std::iter::once(tempo.start().tempo));
    let low = values.clone().fold(f64::INFINITY, f64::min) - 10.0;
    let high = values.fold(f64::NEG_INFINITY, f64::max) + 10.0;
    let (low, high) = (low.max(MIN_TEMPO), high.min(MAX_TEMPO).max(low + 1.0));
    let y_of = |bpm: f64| {
        rect.bottom() - 4.0 - ((bpm - low) / (high - low)) as f32 * (rect.height() - 8.0)
    };
    let bpm_at = |y: f32| {
        let part = f64::from((rect.bottom() - 4.0 - y) / (rect.height() - 8.0).max(1.0));
        ((low + part * (high - low)) * 10.0).round() / 10.0
    };
    // The line: the constant tempo of each part of the map.
    let end = state.tick_of(rect.right());
    let mut line = Vec::new();
    let start = state.scroll;
    let mut bpm = tempo.tempo_at(start);
    line.push(Pos2::new(rect.left(), y_of(bpm)));
    for change in tempo
        .changes()
        .iter()
        .filter(|c| c.tick > start && c.tick <= end)
    {
        let x = state.x_of(change.tick);
        line.push(Pos2::new(x, y_of(bpm)));
        bpm = change.state.tempo;
        line.push(Pos2::new(x, y_of(bpm)));
    }
    line.push(Pos2::new(rect.right(), y_of(bpm)));
    let color = Color32::from_rgb(240, 200, 90);
    painter.add(egui::Shape::line(line, Stroke::new(1.5, color)));

    let background = ui.interact(rect, Id::unique("tempo lane"), Sense::click());
    if background.double_clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        actions.push(Action::AddTempoPoint(
            state.snapped(state.tick_of(pointer.x), signature),
            bpm_at(pointer.y),
            false,
        ));
    }
    background.hint(
        "Tempo map. Double-click to add a tempo point. Drag a point to move it. \
         Right-click a point for the ramp.",
    );
    for (index, point) in points.iter().enumerate() {
        let (tick, bpm) = match state.tempo_drag {
            Some((dragged, tick, bpm)) if dragged == index => (tick, bpm),
            _ => (point.tick, point.tempo),
        };
        let center = Pos2::new(state.x_of(tick), y_of(bpm));
        if !rect.expand(4.0).contains(center) {
            continue;
        }
        painter.circle_filled(center, 4.0, color);
        if point.ramp {
            painter.circle_stroke(center, 6.0, Stroke::new(1.0, color));
        }
        let response = ui
            .interact(
                Rect::from_center_size(center, Vec2::splat(12.0)),
                Id::unique(("tempo point", index)),
                Sense::click_and_drag(),
            )
            .hint_with(|| format!("{bpm:.1} BPM"));
        if response.drag_started() {
            state.tempo_drag = Some((index, point.tick, point.tempo));
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let tick = state.snapped(state.tick_of(pointer.x), signature);
            state.tempo_drag = Some((index, tick, bpm_at(pointer.y).clamp(MIN_TEMPO, MAX_TEMPO)));
        }
        if response.drag_stopped()
            && let Some((dragged, tick, bpm)) = state.tempo_drag.take()
        {
            actions.push(Action::MoveTempoPoint(dragged, tick, bpm));
        }
        if response.double_clicked() {
            actions.push(Action::RemoveTempoPoint(index));
        }
        response.context_menu(|ui| {
            let mut value = point.tempo;
            let changed = ui
                .add(
                    DragValue::new(&mut value)
                        .range(MIN_TEMPO..=MAX_TEMPO)
                        .speed(0.1)
                        .suffix(" BPM"),
                )
                .changed();
            if changed {
                actions.push(Action::MoveTempoPoint(index, point.tick, value));
            }
            let mut ramp = point.ramp;
            if ui.checkbox(&mut ramp, "Ramp to the next point").changed() {
                actions.push(Action::SetTempoRamp(index, ramp));
            }
            if ui.button("Remove tempo point").clicked() {
                actions.push(Action::RemoveTempoPoint(index));
                ui.close();
            }
        });
    }
}

/// The Groove menu of the toolbar: the groove pool, extract and commit.
fn groove_menu(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let clip = state
        .selected
        .filter(|id| {
            controller
                .project()
                .clip(*id)
                .is_some_and(|(_, c)| matches!(c.content, TimelineContent::Midi(_)))
        })
        .map(ClipRef::Timeline);
    ui.menu_button("Groove", |ui| {
        ui.label(RichText::new("Groove pool").strong());
        let grooves = &controller.project().song().grooves;
        if grooves.is_empty() {
            ui.weak("Empty. Add a factory groove or extract one from a clip.");
        }
        for (index, groove) in grooves.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(&groove.name);
                if ui
                    .add_enabled(clip.is_some(), Button::new("Commit"))
                    .why("Commit: select a MIDI clip first")
                    .hint("Write the groove into the notes of the selected MIDI clip")
                    .clicked()
                    && let Some(clip) = clip
                {
                    actions.push(Action::CommitGroove(index, clip, state.groove));
                }
                if ui.small_button("✕").hint("Remove the groove").clicked() {
                    actions.push(Action::RemoveGroove(index));
                }
            });
        }
        ui.add(egui::Slider::new(&mut state.groove.timing, 0.0..=1.0).text("Timing"));
        ui.add(egui::Slider::new(&mut state.groove.velocity, 0.0..=1.0).text("Velocity"));
        ui.add(egui::Slider::new(&mut state.groove.quantize, 0.0..=1.0).text("Quantize"));
        ui.separator();
        let sixteenth = f64::from(TICKS_PER_QUARTER) / 4.0;
        if ui
            .add_enabled(
                clip.is_some(),
                Button::new("Extract from the selected clip"),
            )
            .why("Extract: select a clip first")
            .hint("Make a groove of 16 sixteenth notes from the notes of the clip")
            .clicked()
            && let Some(clip) = clip
        {
            actions.push(Action::ExtractGroove(clip, sixteenth, 16));
            ui.close();
        }
        ui.menu_button("Add a factory groove", |ui| {
            for (index, groove) in sounder_model::Groove::factory().iter().enumerate() {
                if ui.button(&groove.name).clicked() {
                    actions.push(Action::AddFactoryGroove(index));
                    ui.close();
                }
            }
        });
    })
    .response
    .hint("The groove pool: swing and timing patterns for MIDI clips");
}

/// The track headers: name, arm, mute and solo.
fn track_headers(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let column = Rect::from_min_max(
        Pos2::new(state.timeline.left() - HEADER_WIDTH, state.timeline.top()),
        Pos2::new(state.timeline.left(), state.timeline.bottom()),
    );
    let corner = Rect::from_min_max(
        Pos2::new(column.left(), state.ruler_top),
        Pos2::new(column.right(), state.ruler_top + RULER_HEIGHT),
    );
    let painter = ui.painter();
    painter.rect_filled(corner, 0.0, ui.visuals().faint_bg_color);
    painter.text(
        corner.left_center() + Vec2::new(6.0, 0.0),
        Align2::LEFT_CENTER,
        controller
            .tempo_timeline_48k()
            .position(controller.settings().position)
            .to_string(),
        FontId::monospace(13.0),
        ui.visuals().strong_text_color(),
    );
    if state.timeline.top() > state.ruler_top + RULER_HEIGHT + 1.0 {
        let lane = Rect::from_min_max(
            Pos2::new(column.left(), corner.bottom()),
            Pos2::new(column.right(), column.top()),
        );
        painter.rect_filled(lane, 0.0, ui.visuals().faint_bg_color);
        painter.text(
            lane.left_top() + Vec2::new(10.0, 6.0),
            Align2::LEFT_TOP,
            format!("Tempo {:.1}", controller.tempo_at_position()),
            FontId::proportional(12.0),
            ui.visuals().text_color(),
        );
    }
    for row in state.channel_rows.clone() {
        channel_header(ui, controller, state, row, column, actions);
    }
    for (index, track) in project.tracks().iter().enumerate() {
        if project.is_hidden(track.id) {
            continue;
        }
        let top = state.rows.get(index).map_or(0.0, |(_, row)| row.top());
        let owner = AutomationOwner::Track(track.id);
        lane_headers(
            ui,
            controller,
            state,
            owner,
            &track.automation,
            top + ROW_HEIGHT,
            column,
            actions,
        );
        let row = Rect::from_min_size(
            Pos2::new(column.left(), top),
            Vec2::new(HEADER_WIDTH, ROW_HEIGHT),
        );
        if !row.intersects(column) {
            continue;
        }
        let selected = state.selected_track == Some(track.id);
        let fill = if selected {
            ui.visuals().selection.bg_fill.gamma_multiply(0.5)
        } else {
            ui.visuals().panel_fill
        };
        let visible = row.intersect(column);
        // The header takes a click before the buttons: the buttons are on top of it.
        let header = ui.interact(
            visible,
            Id::unique(("arrangement header", track.id)),
            Sense::click(),
        );
        if header.clicked() {
            state.selected_track = Some(track.id);
            actions.push(Action::SelectTrack(track.id));
        }
        header.context_menu(|ui| menus::track_menu(ui, controller, track, actions));
        ui.painter().rect_filled(visible, 0.0, fill);
        super::devices::accept_device_drop(
            ui,
            &header,
            controller,
            ChannelTarget::Track(track.id),
            actions,
        );
        super::mixer::accept_track_drop(ui, &header, index, actions);
        ui.painter().rect_filled(
            Rect::from_min_size(row.min, Vec2::new(4.0, ROW_HEIGHT)).intersect(column),
            0.0,
            menus::track_color(track, index),
        );
        if controller.agent_changed_track(track.id) {
            super::agents::paint_mark(ui.painter(), row.intersect(column));
        }
        let off_arrangement = controller
            .lane_status(track.id)
            .is_some_and(|lane| !lane.arrangement);
        let name_color = if off_arrangement {
            Color32::from_rgb(255, 170, 60)
        } else {
            ui.visuals().strong_text_color()
        };
        if track.is_midi() && row.top() + 18.0 > column.top() {
            let color = if controller.midi_activity(track.id) {
                Color32::from_rgb(70, 190, 90)
            } else {
                ui.visuals().widgets.noninteractive.bg_fill
            };
            ui.painter()
                .circle_filled(Pos2::new(row.right() - 10.0, row.top() + 12.0), 3.5, color);
        }
        if row.top() + 18.0 > column.top() {
            let handle = Rect::from_min_size(
                Pos2::new(row.right() - 40.0, row.top() + 2.0),
                Vec2::new(14.0, 18.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(handle), |ui| {
                super::mixer::drag_handle(ui, controller, track, actions);
            });
            if track.routing.group {
                let fold = Rect::from_min_size(
                    Pos2::new(row.right() - 26.0, row.top() + 26.0),
                    Vec2::new(22.0, 20.0),
                );
                let text = if track.routing.folded { "▸" } else { "▾" };
                if ui
                    .put(fold, Button::new(text))
                    .hint("Fold or unfold the tracks of the group")
                    .clicked()
                {
                    actions.push(Action::Routing(super::actions::RoutingAction::Fold(
                        track.id,
                        !track.routing.folded,
                    )));
                }
            }
        }
        let name: String = track.name.chars().take(18).collect();
        if row.top() + 18.0 > column.top() {
            ui.painter().text(
                row.left_top() + Vec2::new(10.0, 6.0),
                Align2::LEFT_TOP,
                format!("{} {name}", track.id),
                FontId::proportional(13.0),
                name_color,
            );
            if controller.is_track_rendering(track.id) {
                // The render of this track runs or waits: the header says so.
                ui.painter().text(
                    row.right_top() + Vec2::new(-44.0, 6.0),
                    Align2::RIGHT_TOP,
                    "Rendering…",
                    FontId::proportional(11.0),
                    ui.visuals().warn_fg_color,
                );
            } else if controller.is_frozen(track.id) {
                ui.painter().text(
                    row.right_top() + Vec2::new(-44.0, 6.0),
                    Align2::RIGHT_TOP,
                    "Frozen",
                    FontId::proportional(11.0),
                    ui.visuals().weak_text_color(),
                );
            }
        }
        let buttons_y = row.top() + 28.0;
        if buttons_y < column.top() || buttons_y + 20.0 > column.bottom() {
            continue;
        }
        let button = |x: f32| {
            Rect::from_min_size(Pos2::new(row.left() + x, buttons_y), Vec2::new(28.0, 20.0))
        };
        if ui
            .put(button(10.0), Button::new("●").selected(track.armed))
            .hint(if track.is_midi() {
                "Arm: the track records its MIDI input. Ctrl+click arms more than one track."
            } else {
                "Arm: the arrangement recording records the audio input here"
            })
            .clicked()
        {
            actions.push(super::routing::arm_action(ui, track));
        }
        let target = ChannelTarget::Track(track.id);
        if ui
            .put(button(42.0), Button::new("M").selected(track.channel.mute))
            .hint("Mute")
            .clicked()
        {
            actions.push(Action::Channel(
                target,
                ChannelParam::Mute(!track.channel.mute),
            ));
        }
        if ui
            .put(button(74.0), Button::new("S").selected(track.channel.solo))
            .hint("Solo. Ctrl+click: solo this track only.")
            .clicked()
        {
            actions.push(if ui.input(|i| i.modifiers.command) {
                Action::SoloExclusive(target)
            } else {
                Action::Channel(target, ChannelParam::Solo(!track.channel.solo))
            });
        }
        ui.put(button(106.0), |ui: &mut Ui| {
            ui.menu_button("A", |ui| {
                ui.label(RichText::new("Add an automation lane").strong());
                // The list of all targets is long: make it only while the menu is open.
                let existing: Vec<_> = track.automation.iter().map(|l| l.target).collect();
                let targets = controller.automation_targets(track.id);
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for info in targets.iter().filter(|t| !existing.contains(&t.target)) {
                            if ui.button(&info.name).clicked() {
                                actions.push(Action::AddAutomationLane(
                                    AutomationOwner::Track(track.id),
                                    info.target,
                                ));
                                ui.close();
                            }
                        }
                    });
            })
            .response
            .hint("Add an automation lane")
        });
    }
}

/// Show the headers of automation lanes that start at `top`: the name and a remove button.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state, the lanes and their place"
)]
fn lane_headers(
    ui: &mut Ui,
    controller: &Controller,
    state: &ArrangementUi,
    owner: AutomationOwner,
    lanes: &[AutomationLane],
    top: f32,
    column: Rect,
    actions: &mut Vec<Action>,
) {
    let _ = state;
    for (number, lane) in lanes.iter().enumerate() {
        let rect = lane_rect_at(top, number, column.left(), column.right());
        if rect.top() < column.top() || rect.bottom() > column.bottom() {
            continue;
        }
        ui.painter()
            .rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
        let info = controller.target_info(owner.channel(), lane.target);
        let name = info
            .as_ref()
            .map_or_else(|| lane.target.to_string(), |info| info.name.clone());
        let color = if lane.overridden {
            Color32::GRAY
        } else {
            ui.visuals().text_color()
        };
        // D14: the name of the target on one line, and the value at the play position.
        let mut job = egui::text::LayoutJob::simple_singleline(
            name.clone(),
            FontId::proportional(11.0),
            color,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 14.0);
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        ui.painter()
            .galley(rect.left_top() + Vec2::new(10.0, 4.0), galley, color);
        if let Some(info) = &info {
            let position = controller.settings().position;
            let automated = (!lane.overridden)
                .then(|| lane.envelope.value_at(position, info.scale.holds()))
                .flatten();
            let value = automated.or_else(|| controller.target_value(owner.channel(), lane.target));
            let text = match (value, lane.overridden) {
                (Some(value), false) => info.scale.format(value),
                (Some(value), true) => format!("off · {}", info.scale.format(value)),
                (None, _) => String::new(),
            };
            ui.painter().text(
                Pos2::new(rect.left() + 10.0, rect.top() + 24.0),
                Align2::LEFT_TOP,
                text,
                FontId::proportional(10.0),
                if lane.overridden {
                    Color32::GRAY
                } else {
                    ui.visuals().strong_text_color()
                },
            );
        }
        let remove = Rect::from_min_size(
            Pos2::new(rect.right() - 26.0, rect.top() + 20.0),
            Vec2::new(22.0, 20.0),
        );
        if ui
            .put(remove, Button::new("✕"))
            .hint_with(|| format!("Remove the lane \"{name}\" and its points"))
            .clicked()
        {
            actions.push(Action::RemoveAutomationLane(owner, lane.target));
        }
    }
}

/// Draw one clip and handle the clicks and drags on it.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
fn clip_block(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    track: &TrackModel,
    index: usize,
    clip: &TimelineClip,
    color: Color32,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let signature = settings.time_signature;
    let tempo = settings.tempo;
    let row = row_timeline_rect(state, index);
    let left = state.x_of(clip.start());
    let right = state.x_of(clip.end(tempo)).max(left + 3.0);
    let rect = Rect::from_x_y_ranges(left..=right, row.top() + 2.0..=row.bottom() - 2.0);
    let visible = rect.intersect(state.timeline);
    if !visible.is_positive() {
        return;
    }
    let dragging = state.drag.is_some_and(|d| d.clip == clip.id);
    let selected = state.is_selected(clip.id);
    let painter = ui.painter_at(state.timeline);
    let fill = if dragging {
        color.gamma_multiply(0.35)
    } else {
        color.gamma_multiply(0.75)
    };
    painter.rect_filled(rect, 3.0, fill);
    if controller.agent_changed_clip(clip.id) {
        super::agents::paint_mark(&painter, rect);
    }
    let title = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + 15.0));
    painter.rect_filled(title, 3.0, color);
    draw_content(
        &painter,
        state,
        clip,
        rect,
        tempo,
        controller.project().revision(),
        controller.missing_files(),
    );
    let stroke = if selected {
        Stroke::new(2.0, Color32::WHITE)
    } else {
        Stroke::new(1.0, Color32::from_black_alpha(120))
    };
    painter.rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
    let name = painter
        .with_clip_rect(title.intersect(state.timeline))
        .text(
            Pos2::new(left.max(state.timeline.left()) + 4.0, rect.top() + 1.0),
            Align2::LEFT_TOP,
            &clip.name,
            FontId::proportional(11.0),
            Color32::BLACK,
        );
    // The "W" of a warped clip, where the name leaves room for it. It is
    // grey for a clip that streams from disk.
    let corner = Pos2::new(right.min(state.timeline.right()) - 3.0, rect.top() + 1.0);
    let stream_warp =
        matches!(&clip.content, TimelineContent::Audio(a) if super::session::streams_with_warp(a));
    if matches!(&clip.content, TimelineContent::Audio(a) if a.warp.is_some())
        && corner.x - name.right() > 12.0
    {
        let ink = if stream_warp {
            Color32::from_black_alpha(90)
        } else {
            Color32::BLACK
        };
        super::session::warp_mark(&painter.with_clip_rect(visible), corner, ink);
    }

    let response = ui.interact(
        visible,
        Id::unique(("timeline clip", clip.id)),
        Sense::click_and_drag(),
    );
    // The hover text with the warp of an audio clip. The render state needs
    // the tempo map: only the clip under the pointer asks for it.
    let warp = match &clip.content {
        TimelineContent::Audio(audio) if response.hovered() => {
            let render =
                super::audio_panel::render_state(controller, ClipRef::Timeline(clip.id), audio);
            format!(". {}", super::audio_panel::warp_line(audio, render))
        }
        _ => String::new(),
    };
    let response = response.hint_with(|| {
        format!(
            "{} {}: {} to {}{warp}{}",
            clip.id,
            clip.name,
            MusicalPosition::from_ticks(clip.start(), signature),
            MusicalPosition::from_ticks(clip.end(tempo), signature),
            if stream_warp {
                format!(". {}", super::session::STREAM_WARP_HINT)
            } else {
                String::new()
            }
        )
    });
    let edge_at = |p: Pos2| {
        if p.x - rect.left() < EDGE_WIDTH {
            DragKind::TrimStart
        } else if rect.right() - p.x < EDGE_WIDTH {
            DragKind::TrimEnd
        } else {
            DragKind::Move
        }
    };
    let edge = response.hover_pos().map(edge_at);
    if response.hovered() {
        let icon = match edge {
            Some(DragKind::TrimStart | DragKind::TrimEnd) => CursorIcon::ResizeHorizontal,
            _ => CursorIcon::Grab,
        };
        ui.ctx().set_cursor_icon(icon);
    }
    let shift_click = response.clicked() && ui.input(|i| i.modifiers.shift);
    if shift_click
        && let Some(anchor) = state.selected
        && let Some(ids) = clips_between(track, anchor, clip.id)
    {
        // Shift+click selects the clips from the selected clip to this clip on one track.
        state.range = None;
        state.selected = Some(anchor);
        state.extra = ids.into_iter().filter(|id| *id != anchor).collect();
        state.insert = Some(clip.end(settings.tempo));
    } else if response.clicked() {
        state.range = None;
        if ui.input(|i| i.modifiers.command) && state.selected.is_some() {
            // Ctrl+click adds the clip to the selection, or removes it.
            if state.selected == Some(clip.id) {
                state.selected = state.extra.pop();
            } else if let Some(at) = state.extra.iter().position(|id| *id == clip.id) {
                state.extra.remove(at);
            } else {
                state.extra.push(clip.id);
            }
        } else {
            state.selected = Some(clip.id);
            state.extra.clear();
            actions.push(Action::SelectClip(ClipRef::Timeline(clip.id)));
        }
        state.selected_track = Some(track.id);
        // A paste goes after the clicked clip, as a copy of it would.
        state.insert = Some(clip.end(settings.tempo));
    }
    let is_midi = matches!(clip.content, TimelineContent::Midi(_));
    if response.double_clicked() {
        actions.push(Action::OpenEditor(ClipRef::Timeline(clip.id)));
    }
    // A drag starts after the pointer moved a few points: use the press position.
    let press = ui.input(|input| input.pointer.press_origin());
    if response.drag_started()
        && let Some(position) = press.or_else(|| response.interact_pointer_pos())
    {
        let kind = edge_at(position);
        if !state.is_selected(clip.id) {
            state.extra.clear();
        } else if let Some(old) = state.selected.filter(|old| *old != clip.id) {
            // The dragged clip becomes the main selection; the old one stays selected.
            state.extra.retain(|id| *id != clip.id);
            state.extra.push(old);
        }
        state.selected = Some(clip.id);
        state.selected_track = Some(track.id);
        let value = match kind {
            DragKind::Move | DragKind::TrimStart => clip.start(),
            DragKind::TrimEnd => clip.end(tempo),
        };
        state.drag = Some(ClipDrag {
            clip: clip.id,
            kind,
            origin: state.tick_of(position.x),
            start: clip.start(),
            end: clip.end(tempo),
            track: track.id,
            value,
        });
    }
    if dragging
        && response.dragged()
        && let (Some(drag), Some(position)) = (state.drag, response.interact_pointer_pos())
    {
        let delta = state.tick_of(position.x) - drag.origin;
        let base = match drag.kind {
            DragKind::Move | DragKind::TrimStart => drag.start,
            DragKind::TrimEnd => drag.end,
        };
        let value = state.snapped(base + delta, signature);
        let target = if drag.kind == DragKind::Move {
            state
                .rows
                .iter()
                .find(|(_, r)| r.y_range().contains(position.y))
                .map_or(drag.track, |(id, _)| *id)
        } else {
            drag.track
        };
        state.drag = Some(ClipDrag {
            value,
            track: target,
            ..drag
        });
    }
    if dragging
        && response.drag_stopped()
        && let Some(drag) = state.drag.take()
    {
        match drag.kind {
            DragKind::Move if !state.extra.is_empty() => {
                let row = |id: TrackId| {
                    controller
                        .project()
                        .tracks()
                        .iter()
                        .position(|t| t.id == id)
                        .unwrap_or_default() as isize
                };
                let rows = row(drag.track) - row(track.id);
                if state.ripple && rows == 0 && drag.value != drag.start {
                    actions.push(Action::RippleMoveClips(
                        state.selection(),
                        drag.value - drag.start,
                    ));
                } else if drag.value != drag.start || rows != 0 {
                    actions.push(Action::MoveClips(
                        state.selection(),
                        drag.value - drag.start,
                        rows,
                    ));
                }
            }
            DragKind::Move => {
                let other = (drag.track != track.id).then_some(drag.track);
                if state.ripple && other.is_none() && drag.value != drag.start {
                    actions.push(Action::RippleMoveClips(
                        vec![clip.id],
                        drag.value - drag.start,
                    ));
                } else if drag.value != drag.start || other.is_some() {
                    actions.push(Action::MoveClip(clip.id, drag.value, other));
                }
            }
            DragKind::TrimStart if drag.value != drag.start => {
                actions.push(Action::TrimClipStart(clip.id, drag.value));
            }
            DragKind::TrimEnd if drag.value != drag.end => {
                actions.push(Action::TrimClipEnd(clip.id, drag.value));
            }
            _ => {}
        }
    }

    let split_at = response
        .interact_pointer_pos()
        .map(|p| state.snapped(state.tick_of(p.x), signature));
    response.context_menu(|ui| {
        menus::ask_agent_item(
            ui,
            crate::mcp::companion::AskTarget::Clip(ClipRef::Timeline(clip.id)),
            actions,
        );
        if is_midi && ui.button("Edit notes…").clicked() {
            actions.push(Action::OpenEditor(ClipRef::Timeline(clip.id)));
            ui.close();
        }
        if ui.button("Split here").clicked() {
            actions.push(Action::SplitClip(
                clip.id,
                split_at.unwrap_or(settings.position),
            ));
            ui.close();
        }
        // The menu acts on all selected clips when this clip is one of them.
        let ids = if state.is_selected(clip.id) {
            state.selection()
        } else {
            vec![clip.id]
        };
        let item = |ui: &mut Ui, text: &str, key: &str| {
            ui.add(Button::new(text).shortcut_text(key)).clicked()
        };
        if item(ui, "Duplicate", "Ctrl+D") {
            actions.push(Action::DuplicateClips(ids.clone()));
            ui.close();
        }
        if item(ui, "Copy", "Ctrl+C") {
            actions.push(Action::CopyClips(ids.clone()));
            ui.close();
        }
        if item(ui, "Cut", "Ctrl+X") {
            actions.push(Action::CutClips(ids.clone()));
            ui.close();
        }
        if item(ui, "Delete", "Delete") {
            actions.push(if state.ripple {
                Action::RippleDeleteClips(ids.clone())
            } else {
                Action::DeleteClips(ids.clone())
            });
            ui.close();
        }
        ui.separator();
        let edit = |actions: &mut Vec<Action>, ui: &mut Ui, edit: EditAction| {
            actions.push(Action::Edit(edit));
            ui.close();
        };
        let tempo = settings.tempo;
        if ui
            .button("Consolidate")
            .hint("Join the clips in the range of this clip into one clip (Ctrl+J)")
            .clicked()
        {
            let action = EditAction::Consolidate(track.id, clip.start(), clip.end(tempo));
            edit(actions, ui, action);
        }
        if matches!(clip.content, TimelineContent::Midi(_)) {
            super::menus::freeze_clip_item(ui, controller, track.id, actions);
        }
        if let TimelineContent::Audio(audio) = &clip.content {
            let on = audio.warp.is_none();
            let text = if on { "Warp on" } else { "Warp off" };
            if item(ui, text, "W") {
                // The menu acts on the audio clips of the selection.
                for id in &ids {
                    if let Some((_, TimelineClip { content: TimelineContent::Audio(_), .. })) =
                        controller.project().clip(*id)
                    {
                        actions.push(super::audio_panel::warp_action(ClipRef::Timeline(*id), on));
                    }
                }
                ui.close();
            }
            if item(ui, "Open in the Clip tab", "Ctrl+Shift+W") {
                actions.push(Action::OpenEditor(ClipRef::Timeline(clip.id)));
                ui.close();
            }
            ui.menu_button("Quantize audio", |ui| {
                let mut settings = super::audio_panel::quantize_settings(ui.ctx());
                let quarter = f64::from(sounder_core::time::TICKS_PER_QUARTER);
                let mut percent = settings.strength * 100.0;
                ui.add(
                    egui::Slider::new(&mut percent, 0.0..=100.0)
                        .suffix(" %")
                        .text("Strength"),
                );
                settings.strength = percent / 100.0;
                super::audio_panel::set_quantize_settings(ui.ctx(), settings);
                for (name, quarters) in super::audio_panel::GRIDS {
                    if ui
                        .button(format!("To {name}"))
                        .hint("Put the hits of the clip on the grid with warp markers. Turns warp on.")
                        .clicked()
                    {
                        let grid = quarters * quarter;
                        settings.grid = grid;
                        super::audio_panel::set_quantize_settings(ui.ctx(), settings);
                        edit(
                            actions,
                            ui,
                            EditAction::QuantizeAudio(clip.id, grid, settings.strength),
                        );
                    }
                }
            });
            if ui
                .button("Crossfade into next clip")
                .hint("A crossfade of one beat into the next audio clip on this track")
                .clicked()
            {
                let beat = f64::from(signature.ticks_per_beat());
                edit(actions, ui, EditAction::CrossfadeNext(clip.id, beat));
            }
            ui.menu_button("Slice to drum track", |ui| {
                let quarter = f64::from(sounder_core::time::TICKS_PER_QUARTER);
                for (label, mode) in [
                    ("Transients", SliceMode::Transients),
                    ("1/16", SliceMode::Grid(quarter / 4.0)),
                    ("1/8", SliceMode::Grid(quarter / 2.0)),
                    ("1/4", SliceMode::Grid(quarter)),
                    (
                        "1 bar",
                        SliceMode::Grid(f64::from(signature.ticks_per_bar())),
                    ),
                ] {
                    if ui.button(label).clicked() {
                        edit(actions, ui, EditAction::Slice(clip.id, mode));
                    }
                }
            });
            if ui
                .button("Drums to MIDI")
                .hint(
                    "Put the kick, snare and hi-hat hits of this clip as notes on a new drum track",
                )
                .clicked()
            {
                edit(actions, ui, EditAction::DrumsToMidi(clip.id));
            }
        }
    });
}

/// Give the clips of `track` from the clip `from` to the clip `to` (both
/// included) in time order, or `None` if one of them is not on the track.
fn clips_between(track: &TrackModel, from: ClipId, to: ClipId) -> Option<Vec<ClipId>> {
    let start_of = |id: ClipId| track.clips.iter().find(|c| c.id == id).map(|c| c.start());
    let (a, b) = (start_of(from)?, start_of(to)?);
    let (low, high) = (a.min(b), a.max(b));
    let mut clips: Vec<&TimelineClip> = track
        .clips
        .iter()
        .filter(|c| (low..=high).contains(&c.start()))
        .collect();
    clips.sort_by(|x, y| x.start().total_cmp(&y.start()));
    Some(clips.into_iter().map(|c| c.id).collect())
}

/// Make the waveform of the visible part of a clip: one rectangle of one
/// point for each pixel column, as high as the highest sample of the frames
/// under the column.
fn wave_mesh(
    peaks: &Peaks,
    key: &WaveKey,
    body: Rect,
    visible: Rect,
    color: Color32,
) -> egui::Mesh {
    let WaveKey {
        params,
        frames_per_tick: fpt,
        points_per_tick,
        ..
    } = *key;
    let content = params.content_frames().max(1);
    let center = body.center().y;
    let half = body.height() / 2.0;
    let span = (fpt / points_per_tick).ceil() as u64;
    let mut mesh = egui::Mesh::default();
    let mut x = visible.left().floor();
    while x < visible.right() {
        let tick = f64::from(x - body.left()) / points_per_tick;
        let offset = (tick * fpt).max(0.0) as u64;
        let position = if params.looped {
            (offset + params.loop_offset) % content
        } else {
            offset
        };
        if position < content {
            let first = if params.reverse {
                (params.source_end - 1 - position).saturating_sub(span)
            } else {
                params.source_start + position
            };
            let level = peaks.max(first, span) * params.gain;
            let height = (level.min(1.0) * half).max(0.5);
            // The same pixels as a line of one point at `x`: egui puts such
            // a line on the pixel center right of `x`.
            mesh.add_colored_rect(
                Rect::from_x_y_ranges(x..=x + 1.0, center - height..=center + height),
                color,
            );
        }
        x += 1.0;
    }
    mesh
}

/// Draw the content of a clip: the waveform overview of audio in memory, or the MIDI notes.
fn draw_content(
    painter: &egui::Painter,
    state: &mut ArrangementUi,
    clip: &TimelineClip,
    rect: Rect,
    tempo: f64,
    revision: u64,
    missing: &[std::path::PathBuf],
) {
    let body = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + 16.0),
        rect.max - Vec2::new(0.0, 2.0),
    );
    let visible = body.intersect(state.timeline);
    if !visible.is_positive() {
        return;
    }
    let ink = Color32::from_black_alpha(150);
    match &clip.content {
        TimelineContent::Audio(audio) => {
            // The audio that plays: the render if it is ready. It plays at the
            // project tempo, so its frames per tick do not depend on warp.
            let played = audio.playback();
            // The audio of an opened project comes from the import threads:
            // a grey body until then, or the missing file.
            if played.source.is_placeholder() {
                let missing = clip
                    .file
                    .as_deref()
                    .is_some_and(|file| missing.iter().any(|m| m == file));
                painter.rect_filled(visible, 0.0, Color32::from_black_alpha(40));
                painter.text(
                    visible.left_center() + Vec2::new(4.0, 0.0),
                    Align2::LEFT_CENTER,
                    if missing {
                        "file is missing"
                    } else {
                        "loading…"
                    },
                    FontId::proportional(10.0),
                    ink,
                );
                return;
            }
            let ClipSource::Memory(buffer) = &played.source else {
                painter.text(
                    visible.left_center() + Vec2::new(4.0, 0.0),
                    Align2::LEFT_CENTER,
                    "streams from disk",
                    FontId::proportional(10.0),
                    ink,
                );
                return;
            };
            let params = played.params;
            let fpt = sounder_model::frames_per_tick(played.sample_rate, tempo);
            let key = WaveKey {
                buffer: Arc::as_ptr(buffer) as usize,
                params,
                frames_per_tick: fpt,
                points_per_tick: state.points_per_tick(),
                size: body.size(),
            };
            let cached =
                (state.waves.get_mut(&clip.id)).and_then(|wave| wave.place(&key, body, visible));
            let mesh = match cached {
                Some(mesh) => Some(mesh),
                None => state.peaks_or_start(buffer, painter.ctx()).map(|peaks| {
                    let width = state.timeline.width();
                    let (entry, mesh) = ClipMesh::make(key, body, visible, width, |body, part| {
                        wave_mesh(&peaks, &key, body, part, ink)
                    });
                    state.waves.insert(clip.id, entry);
                    mesh
                }),
            };
            match mesh {
                Some(mesh) => {
                    painter.add(egui::Shape::Mesh(mesh));
                }
                // The overview of new audio comes from a worker thread.
                None => {
                    painter.rect_filled(visible, 0.0, Color32::from_black_alpha(40));
                }
            }
            let content = params.content_frames().max(1);
            let points_per_tick = state.points_per_tick();
            if params.looped && content > 0 {
                // Mark the start of each repeat of the content.
                let pass = content as f64 / fpt;
                let first = ((params.loop_offset as f64 / fpt) - pass).abs();
                let mut tick = if params.loop_offset == 0 { pass } else { first };
                while tick < clip.length(tempo) {
                    let x = rect.left() + (tick * points_per_tick) as f32;
                    if x > visible.left() && x < visible.right() {
                        painter.vline(
                            x,
                            body.y_range(),
                            Stroke::new(1.0, Color32::from_white_alpha(60)),
                        );
                    }
                    tick += pass;
                }
            }
        }
        TimelineContent::Midi(midi) => {
            // The notes are one mesh that changes only with the notes, the
            // tempo or the place: a dense pattern is thousands of rectangles.
            let key = NotesKey {
                revision,
                tempo,
                points_per_tick: state.points_per_tick(),
                size: body.size(),
            };
            let cached =
                (state.notes.get_mut(&clip.id)).and_then(|notes| notes.place(&key, body, visible));
            let mesh = cached.unwrap_or_else(|| {
                let length = clip.length(tempo);
                let width = state.timeline.width();
                let (entry, mesh) = ClipMesh::make(key, body, visible, width, |body, part| {
                    notes_mesh(midi, length, &key, body, part, ink)
                });
                state.notes.insert(clip.id, entry);
                mesh
            });
            painter.add(egui::Shape::Mesh(mesh));
        }
    }
}

/// Make the mesh of the notes of a MIDI clip in the part `visible` of its
/// `body`. `length` is the clip length in ticks. The clip starts at the left
/// edge of the body.
fn notes_mesh(
    midi: &sounder_model::MidiArrangementClip,
    length: f64,
    key: &NotesKey,
    body: Rect,
    visible: Rect,
    ink: Color32,
) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let left = body.left();
    let notes = midi.clip.notes();
    let Some(low) = notes.iter().map(|n| n.pitch).min() else {
        return mesh;
    };
    let high = notes.iter().map(|n| n.pitch).max().unwrap_or(low);
    let range = f32::from(high - low + 1);
    let note_height = (body.height() / range).clamp(1.5, 6.0);
    let content = midi.clip.length();
    let points_per_tick = key.points_per_tick;
    // Each pass of the content, from the offset of the clip.
    let mut pass_start = -midi.offset;
    while pass_start < length {
        for note in notes {
            let start = pass_start + note.start;
            let end = (start + note.length).min(length);
            if end <= 0.0 || start >= length {
                continue;
            }
            let y = body.bottom() - (f32::from(note.pitch - low) + 1.0) / range * body.height();
            let note_rect = Rect::from_min_max(
                Pos2::new(left + (start.max(0.0) * points_per_tick) as f32, y),
                Pos2::new(left + (end * points_per_tick) as f32, y + note_height),
            );
            let shown = note_rect.intersect(visible);
            if shown.is_positive() {
                mesh.add_colored_rect(shown, ink);
            }
        }
        if !midi.clip.looped || content <= 0.0 {
            break;
        }
        pass_start += content;
    }
    mesh
}

/// A drag on an empty place of a row: it selects a time range (Shift: over
/// more tracks), or with Ctrl the clips in a box.
fn row_select_drag(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    row: &egui::Response,
    index: usize,
) {
    let signature = controller.settings().time_signature;
    let press = ui.input(|input| input.pointer.press_origin());
    if row.drag_started()
        && let Some(origin) = press.or_else(|| row.interact_pointer_pos())
    {
        state.row_drag = Some(RowDrag {
            row: index,
            tick: state.snapped(state.tick_of(origin.x), signature),
            origin,
            band: ui.input(|input| input.modifiers.command),
        });
    }
    let Some(drag) = state.row_drag.filter(|drag| drag.row == index) else {
        return;
    };
    if row.dragged()
        && let Some(pointer) = row.interact_pointer_pos()
    {
        if drag.band {
            let band = Rect::from_two_pos(drag.origin, pointer);
            let ids = clips_in_box(controller, state, band);
            state.range = None;
            state.selected = ids.first().copied();
            state.extra = ids.iter().skip(1).copied().collect();
            let stroke = ui.visuals().selection.stroke;
            ui.painter().with_clip_rect(state.timeline).rect_stroke(
                band,
                0.0,
                stroke,
                StrokeKind::Inside,
            );
        } else {
            let shift = ui.input(|input| input.modifiers.shift);
            let tick = state.snapped(state.tick_of(pointer.x), signature);
            state.range = drag_range(controller, state, drag, pointer.y, tick, shift);
            state.selected = None;
            state.extra.clear();
        }
    }
    if row.drag_stopped() {
        state.row_drag = None;
        if let Some(range) = &state.range {
            state.insert = Some(range.start);
            state.selected_track = range.tracks.first().copied();
        }
    }
}

/// Give the time range of a row drag from its press to `tick` at the height
/// `y`. Without `shift` the range has only the track of the press. Gives
/// `None` for an empty range.
fn drag_range(
    controller: &Controller,
    state: &ArrangementUi,
    drag: RowDrag,
    y: f32,
    tick: f64,
    shift: bool,
) -> Option<TimeRange> {
    let project = controller.project();
    let last = state.rows.len().checked_sub(1)?;
    let pointer_row = state
        .rows
        .iter()
        .position(|(_, rect)| rect.height() > 0.0 && rect.y_range().contains(y))
        .unwrap_or(if y < state.timeline.top() { 0 } else { last });
    let (first, last) = if shift {
        (drag.row.min(pointer_row), drag.row.max(pointer_row))
    } else {
        (drag.row, drag.row)
    };
    let tracks: Vec<TrackId> = state.rows[first..=last.min(state.rows.len() - 1)]
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| !project.is_hidden(*id))
        .collect();
    let (start, end) = (drag.tick.min(tick), drag.tick.max(tick));
    (end > start && !tracks.is_empty()).then_some(TimeRange { tracks, start, end })
}

/// Give the clips that a box on the timeline touches, in the track order.
fn clips_in_box(controller: &Controller, state: &ArrangementUi, band: Rect) -> Vec<ClipId> {
    let project = controller.project();
    let tempo = controller.settings().tempo;
    let mut ids = Vec::new();
    for (index, track) in project.tracks().iter().enumerate() {
        let row = row_timeline_rect(state, index);
        if project.is_hidden(track.id) || !row.y_range().intersects(band.y_range()) {
            continue;
        }
        for clip in &track.clips {
            let (left, right) = (state.x_of(clip.start()), state.x_of(clip.end(tempo)));
            if left <= band.right() && right >= band.left() {
                ids.push(clip.id);
            }
        }
    }
    ids
}

/// Draw the time selection: a light box on each of its tracks.
fn draw_range(ui: &Ui, controller: &Controller, state: &ArrangementUi) {
    let Some(range) = &state.range else {
        return;
    };
    let painter = ui.painter().with_clip_rect(state.timeline);
    let selection = ui.visuals().selection;
    for (index, track) in controller.project().tracks().iter().enumerate() {
        if !range.tracks.contains(&track.id) {
            continue;
        }
        let row = row_timeline_rect(state, index);
        let rect = Rect::from_x_y_ranges(
            state.x_of(range.start)..=state.x_of(range.end),
            row.y_range(),
        );
        painter.rect_filled(rect, 0.0, selection.bg_fill.gamma_multiply(0.3));
        painter.rect_stroke(rect, 0.0, selection.stroke, StrokeKind::Inside);
    }
}

/// Draw the clip at its new place while a drag is in progress.
/// Draw a new MIDI clip with a drag on an empty row in Draw mode: show the
/// clip while the drag runs and make it at the release.
fn draw_new_clip(
    ui: &Ui,
    state: &mut ArrangementUi,
    row: &egui::Response,
    track: TrackId,
    tick: Option<f64>,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    if row.drag_started()
        && let Some(tick) = tick
    {
        state.clip_draw = Some((track, tick));
    }
    let Some((from_track, from)) = state.clip_draw.filter(|(t, _)| *t == track) else {
        return;
    };
    let to = tick.unwrap_or(from);
    let (start, length) = state.drawn_clip(from, to, signature);
    if row.drag_stopped() {
        state.clip_draw = None;
        actions.push(Action::InsertTimelineMidiClip(from_track, start, length));
        return;
    }
    let rect = Rect::from_x_y_ranges(
        state.x_of(start)..=state.x_of(start + length),
        row.rect.top() + 2.0..=row.rect.top() + ROW_HEIGHT - 2.0,
    );
    ui.painter_at(state.timeline).rect_stroke(
        rect,
        3.0,
        Stroke::new(2.0, Color32::WHITE),
        StrokeKind::Inside,
    );
}

fn draw_drag_preview(ui: &Ui, state: &ArrangementUi, controller: &Controller) {
    let Some(drag) = state.drag else {
        return;
    };
    let tempo = controller.settings().tempo;
    let Some((_, clip)) = controller.project().clip(drag.clip) else {
        return;
    };
    let (start, end) = match drag.kind {
        DragKind::Move => (drag.value, drag.value + clip.length(tempo)),
        DragKind::TrimStart => (drag.value.min(drag.end - 1.0), drag.end),
        DragKind::TrimEnd => (drag.start, drag.value.max(drag.start + 1.0)),
    };
    let Some((_, row)) = state.rows.iter().find(|(id, _)| *id == drag.track) else {
        return;
    };
    let rect = Rect::from_x_y_ranges(
        state.x_of(start)..=state.x_of(end),
        row.top() + 2.0..=row.top() + ROW_HEIGHT - 2.0,
    );
    let painter = ui.painter_at(state.timeline);
    painter.rect_stroke(
        rect,
        3.0,
        Stroke::new(2.0, Color32::WHITE),
        StrokeKind::Inside,
    );
    let position = MusicalPosition::from_ticks(
        if drag.kind == DragKind::TrimEnd {
            end
        } else {
            start
        },
        controller.settings().time_signature,
    );
    painter.text(
        rect.left_bottom() + Vec2::new(4.0, -3.0),
        Align2::LEFT_BOTTOM,
        position.to_string(),
        FontId::monospace(11.0),
        Color32::WHITE,
    );
}

/// Give the next step for an empty timeline, or `None` if a track has a clip.
fn empty_text(controller: &Controller) -> Option<&'static str> {
    let tracks = controller.project().tracks();
    if tracks.is_empty() {
        Some(
            "No tracks. Ctrl+Shift+T adds a MIDI track, Ctrl+T an audio track, Ctrl+I loads files.",
        )
    } else if tracks.iter().all(|t| t.clips.is_empty()) {
        Some(
            "The timeline is empty. Double-click a MIDI track row to make a clip, \
             drop audio files here, or record with Ctrl+R.",
        )
    } else {
        None
    }
}

/// The keys of the Arrangement view.
///
/// Delete removes the selected clip. Ctrl+D duplicates it, Ctrl+C copies it,
/// Ctrl+V pastes on the selected track at the play position. S (when the
/// computer keyboard does not play notes) and Ctrl+E split at the play position.
/// W (also without the piano) turns warp of the selected audio clips on or off.
/// Ctrl+J consolidates the clips in the range of the selected clip.
fn keyboard(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    keyboard_piano: bool,
    actions: &mut Vec<Action>,
) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let settings = controller.settings();
    let (delete, duplicate, copy, cut, paste, split, consolidate) = ui.input(|input| {
        let command = input.modifiers.command;
        let plain = !input.modifiers.any();
        (
            !command && (input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace)),
            command && input.key_pressed(Key::D),
            command && input.key_pressed(Key::C),
            command && input.key_pressed(Key::X),
            command && input.key_pressed(Key::V),
            (command && input.key_pressed(Key::E))
                || (plain && !keyboard_piano && input.key_pressed(Key::S)),
            command && input.key_pressed(Key::J),
        )
    });
    if delete && state.lanes.has_selection() {
        actions.extend(state.lanes.take_delete());
        return;
    }
    // W turns warp of the selected audio clips on or off, as the main clip
    // shows it. The computer keyboard piano plays W as a note.
    let warp_key = !keyboard_piano && ui.input(|i| !i.modifiers.any() && i.key_pressed(Key::W));
    if warp_key {
        actions.extend(warp_toggle(controller, &state.selection()));
    }
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        state.clear_selection();
    }
    // Ctrl+Delete: delete the time selection on all tracks and close the gap.
    let delete_time = ui.input(|input| {
        input.modifiers.command && !input.modifiers.shift && input.key_pressed(Key::Delete)
    });
    if delete_time && let Some(range) = &state.range {
        actions.push(Action::Range(
            RangeEdit::DeleteTime,
            range.tracks.clone(),
            range.start,
            range.end,
        ));
    }
    nudge_keys(ui, state, settings.time_signature, actions);
    let (insert_clip, insert_time) = ui.input(|input| {
        let insert = input.key_pressed(Key::Insert);
        (
            insert && !input.modifiers.any(),
            insert && input.modifiers.matches_exact(egui::Modifiers::SHIFT),
        )
    });
    let at = state.paste_position(settings.position);
    let signature = settings.time_signature;
    if insert_time {
        // Silence of the time selection, else one bar at the insert marker.
        let (tracks, start, end) = match &state.range {
            Some(range) => (range.tracks.clone(), range.start, range.end),
            None => {
                let bar = f64::from(signature.ticks_per_bar());
                (state.selected_track.into_iter().collect(), at, at + bar)
            }
        };
        actions.push(Action::Range(RangeEdit::InsertTime, tracks, start, end));
    }
    if insert_clip
        && let Some(track) = state.selected_track
        && controller
            .project()
            .track(track)
            .is_some_and(|t| t.is_midi())
    {
        actions.push(Action::InsertTimelineMidiClip(
            track,
            at,
            state.new_clip_length(signature),
        ));
    }
    if let Some(range) = &state.range {
        let edit = if delete {
            Some(RangeEdit::Delete)
        } else if duplicate {
            Some(RangeEdit::Duplicate)
        } else if copy {
            Some(RangeEdit::Copy)
        } else if cut {
            Some(RangeEdit::Cut)
        } else {
            None
        };
        if let Some(edit) = edit {
            actions.push(Action::Range(
                edit,
                range.tracks.clone(),
                range.start,
                range.end,
            ));
        }
    } else if delete && state.ripple && state.selected.is_some() {
        actions.push(Action::RippleDeleteClips(state.selection()));
    } else if !state.extra.is_empty() {
        if delete {
            actions.push(Action::DeleteClips(state.selection()));
        }
        if duplicate {
            actions.push(Action::DuplicateClips(state.selection()));
        }
    } else if let Some(clip) = state.selected {
        if delete {
            actions.push(Action::DeleteClip(clip));
        }
        if duplicate {
            actions.push(Action::DuplicateClip(clip));
        }
    }
    if state.range.is_none() && state.selected.is_some() {
        if copy {
            actions.push(Action::CopyClips(state.selection()));
        }
        if cut {
            actions.push(Action::CutClips(state.selection()));
        }
    }
    if let Some(clip) = state.selected {
        if split {
            actions.push(Action::SplitClip(clip, settings.position));
        }
        if consolidate && let Some((track, model)) = controller.project().clip(clip) {
            let range = (model.start(), model.end(settings.tempo));
            actions.push(Action::Edit(EditAction::Consolidate(
                track, range.0, range.1,
            )));
        }
    }
    if paste && let Some(track) = state.selected_track {
        actions.push(Action::PasteClip(
            track,
            state.paste_position(settings.position),
        ));
    }
}

/// Alt+Left and Alt+Right move the selected clips by one grid step (one
/// sixteenth note with the snap off), with Shift by one bar.
fn nudge_keys(ui: &Ui, state: &ArrangementUi, signature: TimeSignature, actions: &mut Vec<Action>) {
    let (left, right, shift) = ui.input(|input| {
        let alt = input.modifiers.alt && !input.modifiers.command;
        (
            alt && input.key_pressed(Key::ArrowLeft),
            alt && input.key_pressed(Key::ArrowRight),
            input.modifiers.shift,
        )
    });
    if !(left || right) || state.selected.is_none() {
        return;
    }
    let step = if shift {
        f64::from(signature.ticks_per_bar())
    } else {
        state
            .snap
            .ticks(signature)
            .unwrap_or(f64::from(TICKS_PER_QUARTER) / 4.0)
    };
    let ticks = if left { -step } else { step };
    actions.push(Action::NudgeClips(state.selection(), ticks, state.ripple));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_goes_to_the_insert_position_and_moves_it() {
        let mut state = ArrangementUi::default();
        // Without a click the paste uses the play position.
        assert_eq!(state.paste_position(0.0), 0.0);
        // A click on a clip from 0 to 1920 puts the insert position at its end.
        state.insert = Some(1920.0);
        assert_eq!(state.paste_position(0.0), 1920.0);
        // The pasted clips are selected, and the next paste goes after them.
        state.select_pasted(&[
            (TrackId(1), ClipId(7), 1920.0, 3840.0),
            (TrackId(2), ClipId(8), 1920.0, 5760.0),
        ]);
        assert_eq!(state.selected, Some(ClipId(7)));
        assert_eq!(state.extra, [ClipId(8)]);
        assert_eq!(state.paste_position(0.0), 5760.0);
    }

    /// Give a controller with three MIDI tracks and an arrangement state
    /// with rows of 50 points from the top 100, and one clip per bar on
    /// the first track.
    fn three_rows() -> (Controller, ArrangementUi, Vec<TrackId>, Vec<ClipId>) {
        use crate::controller::{NewTrack, offline_controller};
        let mut controller = offline_controller();
        let tracks: Vec<TrackId> = (0..3)
            .map(|_| controller.add_track(NewTrack::Midi(None), None).unwrap())
            .collect();
        let clips: Vec<ClipId> = (0..3)
            .map(|bar| {
                controller
                    .insert_timeline_midi_clip(tracks[0], f64::from(bar) * 1_920.0, 960.0)
                    .unwrap()
            })
            .collect();
        let rows = tracks
            .iter()
            .enumerate()
            .map(|(row, id)| {
                let top = 100.0 + 50.0 * row as f32;
                (*id, Rect::from_x_y_ranges(0.0..=1_000.0, top..=top + 50.0))
            })
            .collect();
        let state = ArrangementUi {
            timeline: Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(1_000.0, 250.0)),
            rows,
            ..ArrangementUi::default()
        };
        (controller, state, tracks, clips)
    }

    #[test]
    fn row_drag_selects_one_track_or_more_with_shift() {
        let (controller, state, tracks, _) = three_rows();
        let drag = RowDrag {
            row: 0,
            tick: 1_920.0,
            origin: Pos2::new(10.0, 120.0),
            band: false,
        };
        // A drag to the third row without Shift keeps the first track.
        let range = drag_range(&controller, &state, drag, 220.0, 960.0, false).unwrap();
        assert_eq!(range.tracks, [tracks[0]]);
        assert_eq!(
            (range.start, range.end),
            (960.0, 1_920.0),
            "the ends are sorted"
        );
        let range = drag_range(&controller, &state, drag, 220.0, 3_840.0, true).unwrap();
        assert_eq!(range.tracks, tracks);
        assert!(drag_range(&controller, &state, drag, 120.0, 1_920.0, false).is_none());
    }

    #[test]
    fn shift_click_selects_the_clips_between_on_one_track() {
        let (controller, _, tracks, clips) = three_rows();
        let track = controller.project().track(tracks[0]).unwrap();
        assert_eq!(clips_between(track, clips[2], clips[0]).unwrap(), clips);
        assert_eq!(
            clips_between(track, clips[1], clips[2]).unwrap(),
            [clips[1], clips[2]]
        );
        let other = controller.project().track(tracks[1]).unwrap();
        assert!(clips_between(other, clips[0], clips[1]).is_none());
    }

    #[test]
    fn new_clips_follow_the_snap() {
        let signature = TimeSignature::default();
        let bar = f64::from(signature.ticks_per_bar());
        let mut state = ArrangementUi::default();
        assert_eq!(state.new_clip_length(signature), bar, "one bar at 1/4");
        state.snap = Quantization::Bar;
        assert_eq!(state.new_clip_length(signature), 2.0 * bar);
        // A drag to the left draws the clip from the end of the drag.
        assert_eq!(
            state.drawn_clip(4.0 * bar, bar, signature),
            (bar, 3.0 * bar)
        );
        // A short drag gives one snap step.
        assert_eq!(state.drawn_clip(bar, bar, signature), (bar, bar));
    }

    #[test]
    fn peaks_give_block_maximum() {
        let mut samples = vec![0.0; PEAK_BLOCK * 3];
        samples[PEAK_BLOCK + 5] = -0.75;
        let peaks = Peaks::new(&AudioBuffer::new(48_000, vec![samples]));
        assert_eq!(peaks.levels[0], [0.0, 0.75, 0.0]);
        // The next levels keep the highest value of two values.
        assert_eq!(peaks.levels[1], [0.75, 0.0]);
        assert_eq!(peaks.levels[2], [0.75]);
        assert_eq!(peaks.max(0, PEAK_BLOCK as u64 * 2), 0.75);
        assert_eq!(peaks.max(PEAK_BLOCK as u64 * 2, 10), 0.0);
        assert_eq!(peaks.max(1_000_000, 10), 0.0);
    }

    #[test]
    fn the_overview_of_a_render_stays_while_its_clip_plays_it() {
        // Before phase 68 the view kept only the overview of the source and
        // made the overview of each render again in each frame.
        let source = Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 48_000]]));
        let render = Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 41_143]]));
        let mut project = sounder_model::Project::new();
        let id = project.add_audio_track(
            "loop",
            None,
            sounder_model::ClipModel {
                source: ClipSource::Memory(source),
                sample_rate: 48_000,
                params: ClipParams::full(48_000, 0.0, 48_000.0),
            },
        );
        let track = project.track_mut(id).unwrap();
        let TimelineContent::Audio(audio) = &mut track.clips[0].content else {
            panic!("an audio clip");
        };
        audio.warp = Some(120.0);
        audio.stretched = Some(sounder_model::Stretched {
            tempo: sounder_model::ClipTempo::constant(140.0),
            key: audio.render_key(),
            source: ClipSource::Memory(Arc::clone(&render)),
        });
        assert_eq!(audio.playback().source.frames(), 41_143);
        let mut state = ArrangementUi::default();
        let peaks = state.peaks_of(&render);
        state.forget_unused_peaks(project.tracks());
        assert!(Arc::ptr_eq(&peaks, &state.peaks_of(&render)));
    }

    #[test]
    fn wave_mesh_has_one_column_of_the_block_peak_for_each_pixel() {
        // Four blocks: silence, a full peak, a half peak, silence.
        let mut samples = vec![0.0; PEAK_BLOCK * 4];
        samples[PEAK_BLOCK + 3] = 1.0;
        samples[PEAK_BLOCK * 2 + 3] = -0.5;
        let frames = samples.len() as u64;
        let peaks = Peaks::new(&AudioBuffer::new(48_000, vec![samples]));
        let body = Rect::from_min_size(Pos2::new(10.0, 0.0), Vec2::new(4.0, 40.0));
        let key = WaveKey {
            buffer: 0,
            params: ClipParams::full(frames, 0.0, 48_000.0),
            // One pixel column is one block of frames.
            frames_per_tick: PEAK_BLOCK as f64,
            points_per_tick: 1.0,
            size: body.size(),
        };
        let mesh = wave_mesh(&peaks, &key, body, body, Color32::BLACK);
        assert_eq!(mesh.vertices.len(), 4 * 4);
        let heights: Vec<f32> = mesh
            .vertices
            .chunks(4)
            .map(|quad| {
                let (top, bottom) = quad.iter().fold((f32::MAX, f32::MIN), |(t, b), v| {
                    (t.min(v.pos.y), b.max(v.pos.y))
                });
                bottom - top
            })
            .collect();
        // Silence keeps a line of one point, a full peak fills the body.
        assert_eq!(heights, [1.0, 40.0, 20.0, 1.0]);
    }

    #[test]
    fn positions_convert_both_ways_and_snap() {
        let mut state = ArrangementUi {
            timeline: Rect::from_min_size(Pos2::new(100.0, 0.0), Vec2::new(800.0, 400.0)),
            ..ArrangementUi::default()
        };
        state.scroll = 960.0;
        // 24 points for a quarter note: tick 1920 is one quarter after the left edge.
        assert_eq!(state.x_of(1_920.0), 124.0);
        assert_eq!(state.tick_of(124.0), 1_920.0);
        let four_four = TimeSignature::default();
        assert_eq!(state.snapped(1_400.0, four_four), 960.0);
        state.snap = Quantization::Bar;
        assert_eq!(state.snapped(2_000.0, four_four), 3_840.0);
        state.snap = Quantization::None;
        assert_eq!(state.snapped(2_000.4, four_four), 2_000.0);
        assert_eq!(state.snapped(-50.0, four_four), 0.0);
    }

    #[test]
    fn follow_moves_view_to_play_head() {
        let mut state = ArrangementUi {
            timeline: Rect::from_min_size(Pos2::ZERO, Vec2::new(240.0, 100.0)),
            ..ArrangementUi::default()
        };
        // 240 points are 10 quarter notes: 9600 ticks.
        follow_play_head(&mut state, 20_000.0);
        assert!(state.scroll <= 20_000.0 && state.scroll + 9_600.0 > 20_000.0);
        let before = state.scroll;
        follow_play_head(&mut state, before + 1_000.0);
        assert_eq!(state.scroll, before);
    }
}
