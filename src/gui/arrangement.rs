//! The Arrangement view: the timeline with a ruler, the tracks and their clips.
//!
//! - The ruler shows the bars and the loop range. A click on the ruler goes to
//!   the position. A drag on the ruler sets the loop range in full bars.
//! - A drag on a clip moves it, also to another track of the same kind. A drag
//!   at the left or the right edge of a clip trims it. All positions snap to
//!   the grid, if the snap is on.
//! - The mouse wheel scrolls the tracks. Shift and the wheel scroll the time.
//!   Ctrl and the wheel zoom.
//! - A double-click on a MIDI clip opens it in the clip editor.
//! - The automation lanes of a track are under its clips. The "A" button of
//!   the track header adds a lane. See [`super::envelope`] for the edits.
//!
//! The view gives actions. The edits apply when the mouse button is released.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Button, Color32, CursorIcon, DragValue, FontId, Id, Key, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::{MusicalPosition, TICKS_PER_QUARTER, TimeSignature};
use sounder_engine::{ChannelParam, ChannelTarget, ClipSource, EngineSettings, TrackId};
use sounder_model::{
    AudioTimelineClip, AutomationOwner, ClipId, Quantization, TimelineClip, TimelineContent,
    TrackModel, WarpMode,
};

use super::actions::{Action, EditAction};
use super::envelope::{self, LaneEdit, PointDrag, TimeAxis};
use super::menus;
use crate::audio_edit::SliceMode;
use crate::controller::{ClipRef, Controller, Place};

/// The width of the track header column in points.
const HEADER_WIDTH: f32 = 150.0;

/// The height of the ruler in points.
const RULER_HEIGHT: f32 = 26.0;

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

/// A waveform overview: the highest absolute sample of each block of frames.
struct Peaks {
    values: Vec<f32>,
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
        Self { values }
    }

    /// The highest value from frame `first` for `count` frames.
    fn max(&self, first: u64, count: u64) -> f32 {
        let start = (first as usize / PEAK_BLOCK).min(self.values.len());
        let end = ((first + count.max(1)) as usize)
            .div_ceil(PEAK_BLOCK)
            .clamp(start, self.values.len());
        self.values[start..end].iter().fold(0.0, |m, v| m.max(*v))
    }
}

/// The state of the Arrangement view.
pub struct ArrangementUi {
    /// The zoom in points for one quarter note.
    zoom: f32,
    /// The position at the left edge of the timeline, in ticks.
    scroll: f64,
    /// The vertical scroll of the tracks in points.
    track_scroll: f32,
    /// The grid for edits, or `Quantization::None` for no snap.
    snap: Quantization,
    /// Tells if the view scrolls with the play head.
    follow: bool,
    /// The selected clip.
    selected: Option<ClipId>,
    /// The selected track: the target of a paste.
    selected_track: Option<TrackId>,
    drag: Option<ClipDrag>,
    /// The start of a loop drag on the ruler, in ticks.
    loop_drag: Option<f64>,
    /// The waveform overviews, by the address of the audio data.
    peaks: HashMap<usize, Arc<Peaks>>,
    /// The track rows of the last frame (the clip row and the lanes), for file drops.
    rows: Vec<(TrackId, Rect)>,
    /// A drag of an automation point.
    point_drag: Option<PointDrag>,
    /// The timeline area of the last frame.
    timeline: Rect,
}

impl Default for ArrangementUi {
    fn default() -> Self {
        Self {
            zoom: DEFAULT_ZOOM,
            scroll: 0.0,
            track_scroll: 0.0,
            snap: Quantization::Quarter,
            follow: true,
            selected: None,
            selected_track: None,
            drag: None,
            loop_drag: None,
            peaks: HashMap::new(),
            rows: Vec::new(),
            point_drag: None,
            timeline: Rect::NOTHING,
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
        match self.snap.ticks(signature) {
            Some(step) => (tick / step).round() * step,
            None => tick.round(),
        }
        .max(0.0)
    }

    /// Give the track and the snapped position for a file drop at `position`, or `None`.
    /// Tell if a clip is selected.
    pub fn has_selected_clip(&self) -> bool {
        self.selected.is_some()
    }

    /// Zoom in on the timeline by one step.
    pub fn zoom_in(&mut self) {
        self.zoom = (self.zoom * 1.5).min(MAX_ZOOM);
    }

    /// Zoom out on the timeline by one step.
    pub fn zoom_out(&mut self) {
        self.zoom = (self.zoom / 1.5).max(MIN_ZOOM);
    }

    pub fn drop_target(&self, position: Pos2, signature: TimeSignature) -> Option<(TrackId, f64)> {
        if !self.timeline.contains(position) {
            return None;
        }
        let (track, _) = self.rows.iter().find(|(_, rect)| rect.contains(position))?;
        Some((*track, self.snapped(self.tick_of(position.x), signature)))
    }

    /// Give the waveform overview of an audio buffer. The first call makes it.
    fn peaks_of(&mut self, buffer: &Arc<AudioBuffer>) -> Arc<Peaks> {
        let key = Arc::as_ptr(buffer) as usize;
        Arc::clone(
            self.peaks
                .entry(key)
                .or_insert_with(|| Arc::new(Peaks::new(buffer))),
        )
    }

    /// Remove the overviews of audio that no clip uses now.
    fn forget_unused_peaks(&mut self, tracks: &[TrackModel]) {
        let used: Vec<usize> = tracks
            .iter()
            .flat_map(|t| &t.clips)
            .filter_map(|clip| match &clip.content {
                TimelineContent::Audio(audio) => match &audio.clip.source {
                    ClipSource::Memory(buffer) => Some(Arc::as_ptr(buffer) as usize),
                    ClipSource::Stream(_) => None,
                },
                TimelineContent::Midi(_) => None,
            })
            .collect();
        self.peaks.retain(|key, _| used.contains(key));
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
    toolbar(ui, controller, state, actions);
    ui.separator();

    let area = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(area, Sense::click_and_drag());
    state.timeline = Rect::from_min_max(
        Pos2::new(area.left() + HEADER_WIDTH, area.top() + RULER_HEIGHT),
        area.max,
    );
    handle_wheel(ui, &response, state);
    // The area is below all rows: a right-click on the empty part adds a track.
    response.context_menu(|ui| menus::add_menu(ui, controller, actions));
    if state.follow && settings.playing {
        follow_play_head(state, settings.position);
    }

    let project = controller.project();
    let tracks = project.tracks();
    let heights: Vec<f32> = tracks.iter().map(track_height).collect();
    let rows_height: f32 = heights.iter().sum();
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
    if state.selected.is_some_and(|id| project.clip(id).is_none()) {
        state.selected = None;
    }
    state.forget_unused_peaks(tracks);

    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
    draw_grid(&painter, state, settings);

    // Empty row areas: a click selects the track, a right-click offers a paste.
    for (index, track) in tracks.iter().enumerate() {
        let rect = row_timeline_rect(state, index);
        if !rect.intersects(state.timeline) {
            continue;
        }
        let row = ui.interact(
            rect.intersect(state.timeline),
            Id::unique(("arrangement row", track.id)),
            Sense::click(),
        );
        if row.clicked() {
            state.selected_track = Some(track.id);
            state.selected = None;
            actions.push(Action::SelectTrack(track.id));
        }
        if row.double_clicked()
            && let Some(position) = row.interact_pointer_pos()
        {
            actions.push(Action::Locate(
                state.snapped(state.tick_of(position.x), settings.time_signature),
            ));
        }
        super::browser::accept_drop(ui, &row, Place::Track(track.id), actions);
        let paste_at = row
            .interact_pointer_pos()
            .map(|p| state.snapped(state.tick_of(p.x), settings.time_signature));
        row.context_menu(|ui| {
            let can_paste = controller.has_clipboard();
            if ui
                .add_enabled(can_paste, Button::new("Paste here"))
                .clicked()
            {
                actions.push(Action::PasteClip(
                    track.id,
                    paste_at.unwrap_or(settings.position),
                ));
                ui.close();
            }
        });
    }

    for (index, track) in tracks.iter().enumerate() {
        let color = menus::track_color(track, index);
        for clip in &track.clips {
            clip_block(ui, controller, state, track, index, clip, color, actions);
        }
        automation_lanes(ui, controller, state, track, index, color, actions);
        take_lanes(ui, controller, state, track, index, color, actions);
    }
    draw_drag_preview(ui, state, controller);

    ruler(ui, controller, state, actions);
    track_headers(ui, controller, state, actions);

    // The play head over all rows.
    let x = state.x_of(settings.position);
    if (state.timeline.left()..=state.timeline.right()).contains(&x) {
        let color = if controller.is_arrangement_recording() {
            Color32::from_rgb(255, 70, 70)
        } else {
            Color32::from_rgb(255, 210, 90)
        };
        painter.vline(x, area.top()..=area.bottom(), Stroke::new(1.5, color));
    }

    keyboard(ui, controller, state, keyboard_piano, actions);
    // Last: a drop on a row or a header took the item before.
    super::browser::accept_drop(ui, &response, Place::NewTrack, actions);
}

/// The buttons above the timeline.
fn toolbar(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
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
            .on_hover_text(
                "Arrangement recording: the audio input goes to the armed audio tracks, \
                 and the session clips that play go to the timeline",
            )
            .clicked()
        {
            actions.push(Action::ArrangementRecord(!recording));
        }
        ui.separator();
        ui.label("Snap");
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
            });
        if ui
            .button("−")
            .on_hover_text("Zoom out (Ctrl + wheel)")
            .clicked()
        {
            state.zoom_out();
        }
        if ui
            .button("+")
            .on_hover_text("Zoom in (Ctrl + wheel)")
            .clicked()
        {
            state.zoom_in();
        }
        ui.toggle_value(&mut state.follow, "Follow")
            .on_hover_text("Scroll with the play head");
        ui.separator();
        let undo = controller.undo_label();
        if ui
            .add_enabled(undo.is_some(), Button::new("↶ Undo"))
            .on_hover_text(undo.map_or("Nothing to undo".to_owned(), |l| {
                format!("Undo: {l} (Ctrl+Z)")
            }))
            .clicked()
        {
            actions.push(Action::Undo);
        }
        let redo = controller.redo_label();
        if ui
            .add_enabled(redo.is_some(), Button::new("↷ Redo"))
            .on_hover_text(redo.map_or("Nothing to redo".to_owned(), |l| {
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

/// The controls for the selected clip: split, duplicate, delete, loop and warp.
fn selected_clip_controls(
    ui: &mut Ui,
    controller: &Controller,
    state: &ArrangementUi,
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
    ui.label(RichText::new(format!("{} {}", clip.id, clip.name)).strong())
        .on_hover_text(format!("Start {start}"));
    if ui
        .button("Split")
        .on_hover_text("Split the clip at the play position (S or Ctrl+E)")
        .clicked()
    {
        actions.push(Action::SplitClip(clip.id, settings.position));
    }
    if ui.button("Duplicate").on_hover_text("Ctrl+D").clicked() {
        actions.push(Action::DuplicateClip(clip.id));
    }
    if ui.button("Delete").on_hover_text("Delete key").clicked() {
        actions.push(Action::DeleteClip(clip.id));
    }
    let ticks_per_bar = f64::from(signature.ticks_per_bar());
    let mut looped = clip.is_looped();
    if ui
        .checkbox(&mut looped, "Loop")
        .on_hover_text("Repeat the clip content in the clip length")
        .changed()
    {
        let length = (clip.length(tempo) / ticks_per_bar).ceil().max(1.0) * ticks_per_bar;
        actions.push(Action::ClipLoop(clip.id, looped.then_some(length)));
    }
    if let TimelineContent::Audio(audio) = &clip.content {
        let mut warp = audio.warp.is_some();
        let mut bpm = audio.warp.unwrap_or(tempo);
        let changed = ui
            .checkbox(&mut warp, "Warp")
            .on_hover_text("Follow the project tempo. Set the original tempo of the file.")
            .changed();
        let bpm_changed = ui
            .add_enabled(
                warp,
                DragValue::new(&mut bpm)
                    .range(20.0..=999.0)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" BPM"),
            )
            .on_hover_text("The original tempo of the file")
            .changed();
        if changed || (warp && bpm_changed) {
            actions.push(Action::Warp(clip.id, warp.then_some(bpm)));
        }
        if audio.needs_render() && !audio.is_rendered(tempo) {
            ui.spinner()
                .on_hover_text("The render for the tempo and the settings is in progress");
        }
        audio_controls(ui, clip.id, audio, actions);
    }
}

/// The controls of an audio clip: warp mode, gain, transpose, reverse and fades.
fn audio_controls(ui: &mut Ui, id: ClipId, audio: &AudioTimelineClip, actions: &mut Vec<Action>) {
    let mut mode = audio.warp_mode;
    egui::ComboBox::from_id_salt("warp mode")
        .selected_text(mode.name())
        .width(80.0)
        .show_ui(ui, |ui| {
            for choice in WarpMode::ALL {
                ui.selectable_value(&mut mode, choice, choice.name());
            }
        })
        .response
        .on_hover_text("Warp mode: Beats for drums, Tones for a melody, Texture for pads, Re-Pitch like a tape, Complex for full mixes");
    if mode != audio.warp_mode {
        actions.push(Action::Edit(EditAction::WarpMode(id, mode)));
    }
    if ui
        .button("Tempo?")
        .on_hover_text("Find the tempo of the audio and turn warp on with it")
        .clicked()
    {
        actions.push(Action::Edit(EditAction::DetectTempo(id)));
    }
    let params = audio.clip.params;
    let rate = audio.clip.sample_rate as f32;
    let mut db = sounder_core::level::gain_to_db(params.gain);
    let gain = ui
        .add(
            DragValue::new(&mut db)
                .range(-70.0..=24.0)
                .speed(0.1)
                .fixed_decimals(1)
                .suffix(" dB"),
        )
        .on_hover_text("Clip gain");
    if gain.drag_stopped() || gain.lost_focus() {
        actions.push(Action::Edit(EditAction::Gain(id, db)));
    }
    let mut semitones = audio.transpose;
    let transpose = ui
        .add(
            DragValue::new(&mut semitones)
                .range(-48.0..=48.0)
                .speed(0.1)
                .fixed_decimals(0)
                .suffix(" st"),
        )
        .on_hover_text("Transpose in semitones. The audio renders again in the background.");
    if (transpose.drag_stopped() || transpose.lost_focus()) && semitones.round() != audio.transpose
    {
        actions.push(Action::Edit(EditAction::Transpose(id, semitones.round())));
    }
    let mut reverse = params.reverse;
    if ui
        .checkbox(&mut reverse, "Rev")
        .on_hover_text("Play the clip backwards")
        .changed()
    {
        actions.push(Action::Edit(EditAction::Reverse(id, reverse)));
    }
    let ms = |frames: u32| frames as f32 / rate * 1_000.0;
    let (mut fade_in, mut fade_out) = (ms(params.fade_in), ms(params.fade_out));
    let a = ui
        .add(
            DragValue::new(&mut fade_in)
                .range(0.0..=10_000.0)
                .speed(1.0)
                .fixed_decimals(0)
                .prefix("in ")
                .suffix(" ms"),
        )
        .on_hover_text("Fade at the clip start");
    let b = ui
        .add(
            DragValue::new(&mut fade_out)
                .range(0.0..=10_000.0)
                .speed(1.0)
                .fixed_decimals(0)
                .prefix("out ")
                .suffix(" ms"),
        )
        .on_hover_text("Fade at the clip end");
    if a.drag_stopped() || a.lost_focus() || b.drag_stopped() || b.lost_focus() {
        actions.push(Action::Edit(EditAction::Fades(id, fade_in, fade_out)));
    }
    if params.looped {
        let mut seam = ms(params.seam_fade);
        let response = ui
            .add(
                DragValue::new(&mut seam)
                    .range(0.0..=1_000.0)
                    .speed(0.5)
                    .fixed_decimals(0)
                    .prefix("seam ")
                    .suffix(" ms"),
            )
            .on_hover_text("Crossfade at the loop seam into the audio before the loop start");
        if response.drag_stopped() || response.lost_focus() {
            actions.push(Action::Edit(EditAction::SeamFade(id, seam)));
        }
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
            .on_hover_text(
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

/// Give the rectangle of automation lane `lane` of track `index`, from `left` to `right`.
fn lane_rect(state: &ArrangementUi, index: usize, lane: usize, left: f32, right: f32) -> Rect {
    let top = state.rows.get(index).map_or(0.0, |(_, row)| row.top())
        + ROW_HEIGHT
        + lane as f32 * LANE_HEIGHT;
    Rect::from_min_max(
        Pos2::new(left, top + 1.0),
        Pos2::new(right, top + LANE_HEIGHT - 1.0),
    )
}

/// Show the automation lanes of a track in the timeline area.
fn automation_lanes(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    track: &TrackModel,
    index: usize,
    color: Color32,
    actions: &mut Vec<Action>,
) {
    let signature = controller.settings().time_signature;
    let axis = state.axis();
    let snap_state = (state.snap, state.timeline);
    let snap = |tick: f64| {
        match snap_state.0.ticks(signature) {
            Some(step) => (tick / step).round() * step,
            None => tick.round(),
        }
        .max(0.0)
    };
    let owner = AutomationOwner::Track(track.id);
    for (number, lane) in track.automation.iter().enumerate() {
        let rect = lane_rect(
            state,
            index,
            number,
            snap_state.1.left(),
            snap_state.1.right(),
        );
        if !rect.intersects(state.timeline) {
            continue;
        }
        let Some(info) = controller.target_info(track.id, lane.target) else {
            continue;
        };
        let edit = LaneEdit {
            owner,
            target: lane.target,
            points: lane.envelope.points(),
            scale: info.scale,
            overridden: lane.overridden,
            color: color.gamma_multiply(1.4),
        };
        envelope::show_lane(
            ui,
            rect,
            state.timeline,
            &axis,
            &edit,
            &snap,
            &mut state.point_drag,
            actions,
        );
    }
}

/// Draw the row backgrounds and the bar and beat lines.
fn draw_grid(painter: &egui::Painter, state: &ArrangementUi, settings: &EngineSettings) {
    let timeline = state.timeline;
    for (index, (_, row)) in state.rows.iter().enumerate() {
        let rect = row.intersect(timeline);
        if index % 2 == 1 && rect.is_positive() {
            painter.rect_filled(rect, 0.0, Color32::from_white_alpha(6));
        }
        painter.hline(
            timeline.x_range(),
            row.bottom(),
            Stroke::new(1.0, Color32::from_white_alpha(14)),
        );
    }
    let signature = settings.time_signature;
    let beat = f64::from(signature.ticks_per_beat());
    let bar = f64::from(signature.ticks_per_bar());
    let beat_points = (beat * state.points_per_tick()) as f32;
    let step = if beat_points >= MIN_LINE_SPACING {
        beat
    } else {
        bar
    };
    let end = state.tick_of(timeline.right());
    let mut tick = (state.scroll / step).floor() * step;
    while tick <= end {
        let x = state.x_of(tick);
        let is_bar = (tick / bar).fract().abs() < 1e-9;
        let alpha = if is_bar { 40 } else { 14 };
        if x >= timeline.left() {
            painter.vline(
                x,
                timeline.top()..=timeline.bottom(),
                Stroke::new(1.0, Color32::from_white_alpha(alpha)),
            );
        }
        tick += step;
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

/// The ruler: bar numbers and the loop band. A click locates, a drag sets the loop.
fn ruler(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let signature = settings.time_signature;
    let rect = Rect::from_min_max(
        Pos2::new(state.timeline.left(), state.timeline.top() - RULER_HEIGHT),
        Pos2::new(state.timeline.right(), state.timeline.top()),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let bar = f64::from(signature.ticks_per_bar());
    let bar_points = (bar * state.points_per_tick()) as f32;
    // Show every n-th bar number, so the numbers do not touch.
    let every = (40.0 / bar_points).ceil().max(1.0) as u64;
    let first = (state.scroll / bar).floor() as u64;
    let last = (state.tick_of(rect.right()) / bar).ceil() as u64;
    for index in first..=last {
        let x = state.x_of(index as f64 * bar);
        painter.vline(
            x,
            rect.bottom() - 8.0..=rect.bottom(),
            Stroke::new(1.0, Color32::GRAY),
        );
        if index % every == 0 {
            painter.text(
                Pos2::new(x + 3.0, rect.top() + 2.0),
                Align2::LEFT_TOP,
                (index + 1).to_string(),
                FontId::proportional(12.0),
                ui.visuals().text_color(),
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
        .on_hover_text("Click: go to the position. Drag: set the loop range.");
    if response.clicked()
        && let Some(position) = response.interact_pointer_pos()
    {
        actions.push(Action::Locate(
            state.snapped(state.tick_of(position.x), signature),
        ));
    }
    let press = ui.input(|input| input.pointer.press_origin());
    if response.drag_started()
        && let Some(position) = press.or_else(|| response.interact_pointer_pos())
    {
        state.loop_drag = Some(state.tick_of(position.x).max(0.0));
    }
    if response.drag_stopped() && state.loop_drag.take().is_some() {
        let start_bar = (loop_start / bar).round() as u64 + 1;
        let bars = ((loop_end - loop_start) / bar).round().max(1.0) as u64;
        actions.push(Action::LoopRange { start_bar, bars });
        if !settings.loop_enabled {
            actions.push(Action::LoopEnabled(true));
        }
    }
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
        Pos2::new(column.left(), column.top() - RULER_HEIGHT),
        Pos2::new(column.right(), column.top()),
    );
    let painter = ui.painter();
    painter.rect_filled(corner, 0.0, ui.visuals().faint_bg_color);
    painter.text(
        corner.left_center() + Vec2::new(6.0, 0.0),
        Align2::LEFT_CENTER,
        MusicalPosition::from_ticks(
            controller.settings().position,
            controller.settings().time_signature,
        )
        .to_string(),
        FontId::monospace(13.0),
        ui.visuals().strong_text_color(),
    );
    for (index, track) in project.tracks().iter().enumerate() {
        lane_headers(ui, controller, state, track, index, column, actions);
        let top = state.rows.get(index).map_or(0.0, |(_, row)| row.top());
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
        super::devices::accept_device_drop(ui, &header, ChannelTarget::Track(track.id), actions);
        super::mixer::accept_track_drop(ui, &header, index, actions);
        ui.painter().rect_filled(
            Rect::from_min_size(row.min, Vec2::new(4.0, ROW_HEIGHT)).intersect(column),
            0.0,
            menus::track_color(track, index),
        );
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
        let name: String = track.name.chars().take(18).collect();
        if row.top() + 18.0 > column.top() {
            ui.painter().text(
                row.left_top() + Vec2::new(10.0, 6.0),
                Align2::LEFT_TOP,
                format!("{} {name}", track.id),
                FontId::proportional(13.0),
                name_color,
            );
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
            .on_hover_text(if track.is_midi() {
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
            .on_hover_text("Mute")
            .clicked()
        {
            actions.push(Action::Channel(
                target,
                ChannelParam::Mute(!track.channel.mute),
            ));
        }
        if ui
            .put(button(74.0), Button::new("S").selected(track.channel.solo))
            .on_hover_text("Solo")
            .clicked()
        {
            actions.push(Action::Channel(
                target,
                ChannelParam::Solo(!track.channel.solo),
            ));
        }
        let existing: Vec<_> = track.automation.iter().map(|l| l.target).collect();
        let targets = controller.automation_targets(track.id);
        ui.put(button(106.0), |ui: &mut Ui| {
            ui.menu_button("A", |ui| {
                ui.label(RichText::new("Add an automation lane").strong());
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
            .on_hover_text("Add an automation lane")
        });
    }
}

/// Show the headers of the automation lanes of a track: the name and a remove button.
fn lane_headers(
    ui: &mut Ui,
    controller: &Controller,
    state: &ArrangementUi,
    track: &TrackModel,
    index: usize,
    column: Rect,
    actions: &mut Vec<Action>,
) {
    let owner = AutomationOwner::Track(track.id);
    for (number, lane) in track.automation.iter().enumerate() {
        let rect = lane_rect(state, index, number, column.left(), column.right());
        if rect.top() < column.top() || rect.bottom() > column.bottom() {
            continue;
        }
        ui.painter()
            .rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
        let name = controller
            .target_info(track.id, lane.target)
            .map_or_else(|| lane.target.to_string(), |info| info.name);
        let short: String = name.chars().take(20).collect();
        let color = if lane.overridden {
            Color32::GRAY
        } else {
            ui.visuals().text_color()
        };
        ui.painter().text(
            rect.left_top() + Vec2::new(10.0, 4.0),
            Align2::LEFT_TOP,
            short,
            FontId::proportional(11.0),
            color,
        );
        let remove = Rect::from_min_size(
            Pos2::new(rect.right() - 26.0, rect.top() + 20.0),
            Vec2::new(22.0, 20.0),
        );
        if ui
            .put(remove, Button::new("✕"))
            .on_hover_text(format!("Remove the lane \"{name}\" and its points"))
            .clicked()
        {
            actions.push(Action::RemoveAutomationLane(owner, lane.target));
        }
        if lane.overridden {
            ui.painter().text(
                Pos2::new(rect.left() + 10.0, rect.top() + 24.0),
                Align2::LEFT_TOP,
                "off",
                FontId::proportional(10.0),
                Color32::GRAY,
            );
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
    let selected = state.selected == Some(clip.id);
    let painter = ui.painter_at(state.timeline);
    let fill = if dragging {
        color.gamma_multiply(0.35)
    } else {
        color.gamma_multiply(0.75)
    };
    painter.rect_filled(rect, 3.0, fill);
    let title = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + 15.0));
    painter.rect_filled(title, 3.0, color);
    draw_content(&painter, state, clip, rect, tempo);
    let stroke = if selected {
        Stroke::new(2.0, Color32::WHITE)
    } else {
        Stroke::new(1.0, Color32::from_black_alpha(120))
    };
    painter.rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
    painter
        .with_clip_rect(title.intersect(state.timeline))
        .text(
            Pos2::new(left.max(state.timeline.left()) + 4.0, rect.top() + 1.0),
            Align2::LEFT_TOP,
            &clip.name,
            FontId::proportional(11.0),
            Color32::BLACK,
        );

    let response = ui
        .interact(
            visible,
            Id::unique(("timeline clip", clip.id)),
            Sense::click_and_drag(),
        )
        .on_hover_text(format!(
            "{} {}: {} to {}",
            clip.id,
            clip.name,
            MusicalPosition::from_ticks(clip.start(), signature),
            MusicalPosition::from_ticks(clip.end(tempo), signature)
        ));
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
    if response.clicked() {
        state.selected = Some(clip.id);
        state.selected_track = Some(track.id);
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
            DragKind::Move => {
                let other = (drag.track != track.id).then_some(drag.track);
                if drag.value != drag.start || other.is_some() {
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
        if ui.button("Duplicate").clicked() {
            actions.push(Action::DuplicateClip(clip.id));
            ui.close();
        }
        if ui.button("Copy").clicked() {
            actions.push(Action::CopyClip(clip.id));
            ui.close();
        }
        if ui.button("Delete").clicked() {
            actions.push(Action::DeleteClip(clip.id));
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
            .on_hover_text("Join the clips in the range of this clip into one clip (Ctrl+J)")
            .clicked()
        {
            let action = EditAction::Consolidate(track.id, clip.start(), clip.end(tempo));
            edit(actions, ui, action);
        }
        if !is_midi {
            if ui.button("Edit warp markers…").clicked() {
                actions.push(Action::OpenEditor(ClipRef::Timeline(clip.id)));
                ui.close();
            }
            if ui
                .button("Crossfade into next clip")
                .on_hover_text("A crossfade of one beat into the next audio clip on this track")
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
                .on_hover_text(
                    "Put the kick, snare and hi-hat hits of this clip as notes on a new drum track",
                )
                .clicked()
            {
                edit(actions, ui, EditAction::DrumsToMidi(clip.id));
            }
        }
    });
}

/// Draw the content of a clip: the waveform overview of audio in memory, or the MIDI notes.
fn draw_content(
    painter: &egui::Painter,
    state: &mut ArrangementUi,
    clip: &TimelineClip,
    rect: Rect,
    tempo: f64,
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
            let peaks = state.peaks_of(buffer);
            let params = played.params;
            let fpt = sounder_model::frames_per_tick(played.sample_rate, tempo);
            let content = params.content_frames().max(1);
            let points_per_tick = state.points_per_tick();
            let center = body.center().y;
            let half = body.height() / 2.0;
            let mut x = visible.left().floor();
            while x < visible.right() {
                let tick = f64::from(x - rect.left()) / points_per_tick;
                let frames = tick * fpt;
                let span = (fpt / points_per_tick).ceil() as u64;
                let offset = frames.max(0.0) as u64;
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
                    painter.vline(x, center - height..=center + height, Stroke::new(1.0, ink));
                }
                x += 1.0;
            }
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
            let notes = midi.clip.notes();
            let Some(low) = notes.iter().map(|n| n.pitch).min() else {
                return;
            };
            let high = notes.iter().map(|n| n.pitch).max().unwrap_or(low);
            let range = f32::from(high - low + 1);
            let note_height = (body.height() / range).clamp(1.5, 6.0);
            let content = midi.clip.length();
            let length = clip.length(tempo);
            let points_per_tick = state.points_per_tick();
            // Each pass of the content, from the offset of the clip.
            let mut pass_start = -midi.offset;
            while pass_start < length {
                for note in notes {
                    let start = pass_start + note.start;
                    let end = (start + note.length).min(length);
                    if end <= 0.0 || start >= length {
                        continue;
                    }
                    let y =
                        body.bottom() - (f32::from(note.pitch - low) + 1.0) / range * body.height();
                    let note_rect = Rect::from_min_max(
                        Pos2::new(rect.left() + (start.max(0.0) * points_per_tick) as f32, y),
                        Pos2::new(
                            rect.left() + (end * points_per_tick) as f32,
                            y + note_height,
                        ),
                    );
                    let shown = note_rect.intersect(visible);
                    if shown.is_positive() {
                        painter.rect_filled(shown, 0.0, ink);
                    }
                }
                if !midi.clip.looped {
                    break;
                }
                pass_start += content;
            }
        }
    }
}

/// Draw the clip at its new place while a drag is in progress.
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

/// The keys of the Arrangement view.
///
/// Delete removes the selected clip. Ctrl+D duplicates it, Ctrl+C copies it,
/// Ctrl+V pastes on the selected track at the play position. S (when the
/// computer keyboard does not play notes) and Ctrl+E split at the play position.
/// Ctrl+J consolidates the clips in the range of the selected clip.
fn keyboard(
    ui: &Ui,
    controller: &Controller,
    state: &ArrangementUi,
    keyboard_piano: bool,
    actions: &mut Vec<Action>,
) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let settings = controller.settings();
    let (delete, duplicate, copy, paste, split, consolidate) = ui.input(|input| {
        let command = input.modifiers.command;
        let plain = !input.modifiers.any();
        (
            input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace),
            command && input.key_pressed(Key::D),
            command && input.key_pressed(Key::C),
            command && input.key_pressed(Key::V),
            (command && input.key_pressed(Key::E))
                || (plain && !keyboard_piano && input.key_pressed(Key::S)),
            command && input.key_pressed(Key::J),
        )
    });
    if let Some(clip) = state.selected {
        if delete {
            actions.push(Action::DeleteClip(clip));
        }
        if duplicate {
            actions.push(Action::DuplicateClip(clip));
        }
        if copy {
            actions.push(Action::CopyClip(clip));
        }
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
        actions.push(Action::PasteClip(track, settings.position));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_give_block_maximum() {
        let mut samples = vec![0.0; PEAK_BLOCK * 3];
        samples[PEAK_BLOCK + 5] = -0.75;
        let peaks = Peaks::new(&AudioBuffer::new(48_000, vec![samples]));
        assert_eq!(peaks.values, [0.0, 0.75, 0.0]);
        assert_eq!(peaks.max(0, PEAK_BLOCK as u64 * 2), 0.75);
        assert_eq!(peaks.max(PEAK_BLOCK as u64 * 2, 10), 0.0);
        assert_eq!(peaks.max(1_000_000, 10), 0.0);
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
