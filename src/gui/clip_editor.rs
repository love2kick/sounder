//! The clip editor: the piano roll of a MIDI clip and the clip envelopes of a slot.
//!
//! The editor is the "Clip" tab of the detail area at the bottom of the
//! window. A click on a clip shows it here.
//!
//! Header strip: the track and the place of the clip, the clip name (type to
//! rename), the color, the length, the loop, the launch settings of a slot
//! clip, and "Follow". A line shows the play position while the clip plays.
//! "Follow" scrolls the notes by pages.
//!
//! Ruler: the bar numbers and the loop brace. A drag of the brace end changes
//! the clip length. A shorter clip keeps its later notes hidden.
//!
//! Piano roll:
//!
//! - A double-click on an empty place adds a note of one grid step. A
//!   double-click on a note removes it.
//! - A click selects a note. Shift and a click add a note to the selection
//!   or remove it. A drag on an empty place selects the notes in a box.
//! - A drag on a note moves the selected notes in time and in pitch. A drag
//!   at the right end of a note changes the length of the selected notes.
//! - The keys on the left and a click on a note play the note.
//! - The lane below the notes shows the velocities or the values of one
//!   controller (see [`super::control_lane`]). In the velocity lane, a drag
//!   on a bar sets the velocity of the note (and of the other selected notes).
//! - Draw mode: a click on an empty place adds a note, a drag paints notes
//!   on the grid, a click on a note removes it.
//! - Scale: the rows of the scale notes are lighter. Fold shows only the
//!   rows with notes, or only the rows of the scale.
//! - "Other clips" shows the notes of the other clips of the track in grey.
//! - Keys: Delete removes, Ctrl+A selects all, Ctrl+C copies, Ctrl+V pastes
//!   at the insert position (the last click), Ctrl+D puts a copy after the
//!   selection, Up and Down move the selection by a semitone (Shift: an octave),
//!   Left and Right move it by one grid step, Alt+Left and Alt+Right change
//!   the length by one grid step, Ctrl+U quantizes.
//! - Alt and a drag on a note change the velocity of the selected notes. A
//!   click on a key of the key column selects the notes of that pitch.
//! - A new note gets the last velocity and the last length that the user set.
//! - A note with a chance under 100 % has a dashed border.
//!
//! The edits apply when the mouse button is released. Each edit is one undo step.

use std::collections::VecDeque;

use eframe::egui::{
    self, Align2, Button, Color32, ComboBox, CursorIcon, DragValue, FontId, Id, Key, Modifiers,
    Pos2, Rect, Response, RichText, Sense, Shape, Slider, Stroke, StrokeKind, TextEdit, Ui, Vec2,
};
use sounder_core::level::gain_to_db;
use sounder_core::midi::{ControlKind, NOTE_NAMES, Scale};
use sounder_core::time::{MusicalPosition, TICKS_PER_QUARTER, TimeSignature};
use sounder_dsp::param::note_name;
use sounder_engine::{LaunchMode, TrackId};
use sounder_model::automation::lane;
use sounder_model::{
    AutomationOwner, AutomationTarget, ClipLaunch, FULL_CHANCE, MIN_CLIP_TICKS,
    MidiArrangementClip, MidiClip, Note, Quantization, SlotClip, TimelineContent, frames_per_tick,
    quantize_notes,
};

use super::actions::{Action, EditAction};
use super::control_lane::{self, ControlDrag};
use super::envelope::{self, LaneEdit, LaneState, TimeAxis};
use crate::controller::{ClipRef, Controller};
use crate::gui::info::Hint;

/// The width of the keyboard column in points.
const KEY_WIDTH: f32 = 46.0;

/// The height of one pitch row in points.
const ROW: f32 = 10.0;

/// The height of the velocity lane in points.
const VELOCITY_HEIGHT: f32 = 64.0;

/// The height of the ruler with the bar numbers and the loop brace in points.
const RULER: f32 = 16.0;

/// The largest number of clips whose zoom and scroll the editor keeps.
const MAX_VIEWS: usize = 64;

/// The color of the play position line.
const PLAY_COLOR: Color32 = Color32::from_rgb(120, 230, 120);

/// The color of the loop brace.
const BRACE_COLOR: Color32 = Color32::from_rgb(230, 170, 70);

/// The height of the clip envelope editor in points.
const ENVELOPE_HEIGHT: f32 = 110.0;

/// The width of the length zone at the right end of a note in points.
const EDGE: f32 = 5.0;

/// The default and the limits of the zoom, in points for one quarter note.
const DEFAULT_ZOOM: f32 = 80.0;
const MIN_ZOOM: f32 = 8.0;
const MAX_ZOOM: f32 = 800.0;

/// The velocity of a new note before the user sets one.
const NEW_VELOCITY: u8 = 100;

/// The pitch at the center of the view for a clip without notes (C4).
const DEFAULT_PITCH: u8 = 60;

/// The color of the notes.
const NOTE_COLOR: Color32 = Color32::from_rgb(120, 180, 240);

/// The color of the notes of the other clips of the track.
const GHOST_COLOR: Color32 = Color32::from_gray(110);

/// The lane kinds that the lane menu always offers.
const LANE_KINDS: [ControlKind; 4] = [
    ControlKind::PitchBend,
    ControlKind::Cc(1),
    ControlKind::Cc(64),
    ControlKind::ChannelPressure,
];

/// The grid of the clip editor. The launch grid of the Session view is separate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditGrid {
    Off,
    Bar,
    Half,
    Quarter,
    Eighth,
    Sixteenth,
    ThirtySecond,
    EighthTriplet,
    SixteenthTriplet,
}

impl EditGrid {
    /// All grids, in the order of the menu.
    const ALL: [Self; 9] = [
        Self::Off,
        Self::Bar,
        Self::Half,
        Self::Quarter,
        Self::Eighth,
        Self::Sixteenth,
        Self::ThirtySecond,
        Self::EighthTriplet,
        Self::SixteenthTriplet,
    ];

    /// The grid step in ticks, or `None` without a grid.
    fn ticks(self, signature: TimeSignature) -> Option<f64> {
        let quarter = f64::from(TICKS_PER_QUARTER);
        match self {
            Self::Off => None,
            Self::Bar => Some(f64::from(signature.ticks_per_bar())),
            Self::Half => Some(quarter * 2.0),
            Self::Quarter => Some(quarter),
            Self::Eighth => Some(quarter / 2.0),
            Self::Sixteenth => Some(quarter / 4.0),
            Self::ThirtySecond => Some(quarter / 8.0),
            Self::EighthTriplet => Some(quarter / 3.0),
            Self::SixteenthTriplet => Some(quarter / 6.0),
        }
    }

    /// The name in the menu.
    fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Bar => "1 bar",
            Self::Half => "1/2",
            Self::Quarter => "1/4",
            Self::Eighth => "1/8",
            Self::Sixteenth => "1/16",
            Self::ThirtySecond => "1/32",
            Self::EighthTriplet => "1/8T",
            Self::SixteenthTriplet => "1/16T",
        }
    }
}

/// The zoom and the scroll of the piano roll for one clip.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ViewPlace {
    zoom: f32,
    scroll: f64,
    pitch_scroll: f32,
}

/// Which rows the piano roll shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fold {
    /// All 128 pitches.
    All,
    /// The pitches that have notes in the clip.
    Notes,
    /// The pitches of the scale.
    Scale,
}

/// The lane below the notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lane {
    /// The note velocities.
    Velocity,
    /// The values of one controller.
    Control(ControlKind),
}

/// What a drag on a note changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteDragKind {
    Move,
    Length,
    /// Alt and a drag: the velocity.
    Velocity,
}

/// A drag on notes that is in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
struct NoteDrag {
    kind: NoteDragKind,
    /// The pointer position at the drag start.
    origin: Pos2,
    /// The change in ticks (snapped), in semitones and in velocity.
    ticks: f64,
    pitch: i32,
    velocity: i32,
}

/// The state of the clip editor.
pub struct ClipEditorUi {
    /// The clip in the editor.
    clip: Option<ClipRef>,
    /// The clip of the last frame, to center the view on a new clip.
    shown: Option<ClipRef>,
    /// The zoom in points for one quarter note.
    zoom: f32,
    /// The tick at the left edge of the notes.
    scroll: f64,
    /// The vertical scroll in points: 0 shows pitch 127 at the top.
    pitch_scroll: f32,
    /// The zoom and the scroll of the last clips, the newest last.
    views: VecDeque<(ClipRef, ViewPlace)>,
    grid: EditGrid,
    snap: bool,
    /// The quantization strength from 0 to 1.
    strength: f32,
    /// Tells if the quantization also moves the note ends.
    ends: bool,
    selection: Vec<Note>,
    drag: Option<NoteDrag>,
    /// The start of a box selection.
    area_select: Option<Pos2>,
    /// The velocity of a velocity drag.
    velocity_drag: Option<(Note, u8)>,
    /// The insert position for a paste, in ticks from the clip start.
    insert: f64,
    clipboard: Vec<Note>,
    /// The note that plays for the user now (track, pitch).
    preview: Option<(TrackId, u8)>,
    /// The parameter of the clip envelope editor.
    envelope_target: AutomationTarget,
    /// The clip of the envelope editor, to select an envelope with points for a new clip.
    envelope_clip: Option<ClipRef>,
    lanes: LaneState,
    /// Tells if the scale rows are lighter, and the root note and the scale.
    scale_on: bool,
    root: u8,
    scale: Scale,
    fold: Fold,
    /// The quantization swing from 0 to 1.
    swing: f32,
    /// Tells if a click adds a note and a drag paints notes.
    draw: bool,
    /// The notes of a paint drag in draw mode.
    painted: Vec<Note>,
    /// Tells if the notes of the other clips of the track show.
    ghosts: bool,
    lane: Lane,
    /// The controller number of the "CC" lane choice.
    cc: u8,
    control_drag: Option<ControlDrag>,
    /// The largest change of a humanize: ticks and velocity.
    humanize: (f64, u8),
    /// Tells if a clip on a drum track shows the piano roll instead of the step view.
    drum_piano_roll: bool,
    /// The view of an audio clip: the warp markers.
    warp: super::warp_view::WarpView,
    /// The play position in the clip content in ticks in this frame, or `None`.
    play: Option<f64>,
    /// The clip length during a drag of the loop brace end.
    length_drag: Option<f64>,
    /// The velocity of a new note: the last velocity that the user set.
    new_velocity: u8,
    /// The length of a new note: the last length that the user set, or
    /// `None` for one grid step.
    new_note_length: Option<f64>,
    /// Tells if the clip envelope editor of a MIDI slot clip shows.
    show_envelope: bool,
    /// The clip name while the user types it.
    name_edit: Option<String>,
    /// Tells if the last click of the user was in the editor: the editor gets the keys.
    focused: bool,
}

impl Default for ClipEditorUi {
    fn default() -> Self {
        Self {
            clip: None,
            shown: None,
            zoom: DEFAULT_ZOOM,
            scroll: 0.0,
            pitch_scroll: 0.0,
            views: VecDeque::new(),
            grid: EditGrid::Sixteenth,
            snap: true,
            strength: 1.0,
            ends: false,
            selection: Vec::new(),
            drag: None,
            area_select: None,
            velocity_drag: None,
            insert: 0.0,
            clipboard: Vec::new(),
            preview: None,
            envelope_target: AutomationTarget::Volume,
            envelope_clip: None,
            lanes: LaneState::default(),
            scale_on: false,
            root: 0,
            scale: Scale::Major,
            fold: Fold::All,
            swing: 0.0,
            draw: false,
            painted: Vec::new(),
            ghosts: true,
            lane: Lane::Velocity,
            cc: 74,
            control_drag: None,
            humanize: (20.0, 10),
            drum_piano_roll: false,
            warp: super::warp_view::WarpView::default(),
            play: None,
            length_drag: None,
            new_velocity: NEW_VELOCITY,
            new_note_length: None,
            show_envelope: false,
            name_edit: None,
            focused: false,
        }
    }
}

impl ClipEditorUi {
    /// Open a clip in the editor.
    pub fn open(&mut self, clip: ClipRef) {
        if self.clip != Some(clip) {
            self.clip = Some(clip);
            self.selection.clear();
            self.insert = 0.0;
        }
    }

    /// Give the keys to the editor (`true`) or to the other views.
    pub fn set_focus(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Keep the zoom and the scroll of `clip` for a later visit.
    fn remember_view(&mut self, clip: ClipRef) {
        self.views.retain(|(c, _)| *c != clip);
        if self.views.len() >= MAX_VIEWS {
            self.views.pop_front();
        }
        let place = ViewPlace {
            zoom: self.zoom,
            scroll: self.scroll,
            pitch_scroll: self.pitch_scroll,
        };
        self.views.push_back((clip, place));
    }

    /// Use the kept zoom and scroll of `clip`. Give `false` if the editor did not keep them.
    fn restore_view(&mut self, clip: ClipRef) -> bool {
        let Some((_, place)) = self.views.iter().find(|(c, _)| *c == clip) else {
            return false;
        };
        self.zoom = place.zoom;
        self.scroll = place.scroll;
        self.pitch_scroll = place.pitch_scroll;
        true
    }

    /// The grid step in ticks, or `None` without a grid.
    fn step(&self, signature: TimeSignature) -> Option<f64> {
        self.grid.ticks(signature)
    }

    /// Give `tick` on the grid (the nearest step) if the snap is on.
    fn snapped(&self, tick: f64, signature: TimeSignature) -> f64 {
        snap_tick(tick, self.step(signature).filter(|_| self.snap))
    }

    /// The length of a new note: the last length that the user set, else one
    /// grid step, or a sixteenth note without a grid.
    fn new_length(&self, signature: TimeSignature) -> f64 {
        self.new_note_length
            .unwrap_or_else(|| self.move_step(signature))
    }

    /// The step of the arrow keys: one grid step, or a sixteenth note without a grid.
    fn move_step(&self, signature: TimeSignature) -> f64 {
        self.step(signature)
            .unwrap_or(f64::from(TICKS_PER_QUARTER) / 4.0)
    }

    /// The rows of the fold setting.
    fn rows(&self, midi: &MidiClip) -> Rows {
        match self.fold {
            Fold::All => Rows::new(|_| true),
            Fold::Notes => Rows::new(|p| midi.notes().iter().any(|n| n.pitch == p)),
            Fold::Scale => Rows::new(|p| self.scale.contains(self.root, p)),
        }
    }

    /// Tell if a pitch is in the scale, or `None` without the scale highlight.
    fn in_scale(&self, pitch: u8) -> Option<bool> {
        self.scale_on.then(|| self.scale.contains(self.root, pitch))
    }
}

/// Give `tick` at the nearest step of `step` ticks, or at the nearest tick without a step.
fn snap_tick(tick: f64, step: Option<f64>) -> f64 {
    match step {
        Some(step) => (tick / step).round() * step,
        None => tick.round(),
    }
}

/// The pitches that the piano roll shows, one row each, from the top.
struct Rows {
    pitches: Vec<u8>,
    /// The row of each pitch, or `None` for a pitch that the fold hides.
    index: [Option<usize>; 128],
}

impl Rows {
    /// Make the rows of the pitches that `visible` accepts, high pitches at the top.
    /// Without a visible pitch, all pitches get a row.
    fn new(visible: impl Fn(u8) -> bool) -> Self {
        let mut pitches: Vec<u8> = (0..=127).rev().filter(|p| visible(*p)).collect();
        if pitches.is_empty() {
            pitches = (0..=127).rev().collect();
        }
        let mut index = [None; 128];
        for (row, pitch) in pitches.iter().enumerate() {
            index[usize::from(*pitch)] = Some(row);
        }
        Self { pitches, index }
    }

    /// The height of all rows in points.
    fn height(&self) -> f32 {
        self.pitches.len() as f32 * ROW
    }

    /// The row of the visible pitch nearest to `pitch`.
    fn nearest(&self, pitch: u8) -> usize {
        (0..=127u8)
            .flat_map(|distance| {
                [
                    pitch.saturating_add(distance),
                    pitch.saturating_sub(distance),
                ]
            })
            .find_map(|p| self.index[usize::from(p.min(127))])
            .unwrap_or(0)
    }
}

/// The screen positions of the note area.
struct Grid {
    rect: Rect,
    axis: TimeAxis,
    pitch_scroll: f32,
    rows: Rows,
}

impl Grid {
    /// The top of the row of a row index.
    fn row_y(&self, row: usize) -> f32 {
        self.rect.top() + row as f32 * ROW - self.pitch_scroll
    }

    /// The top of the row of a pitch, or `None` if the fold hides the pitch.
    fn y_of(&self, pitch: u8) -> Option<f32> {
        self.rows.index[usize::from(pitch.min(127))].map(|row| self.row_y(row))
    }

    fn pitch_at(&self, y: f32) -> u8 {
        let row = ((y - self.rect.top() + self.pitch_scroll) / ROW).floor();
        let last = self.rows.pitches.len() - 1;
        self.rows.pitches[(row.max(0.0) as usize).min(last)]
    }

    /// The rectangle of a note, or `None` if the fold hides its pitch.
    fn note_rect(&self, note: &Note) -> Option<Rect> {
        let left = self.axis.x_of(note.start);
        let right = self.axis.x_of(note.start + note.length).max(left + 3.0);
        let top = self.y_of(note.pitch)?;
        Some(Rect::from_min_max(
            Pos2::new(left, top + 1.0),
            Pos2::new(right, top + ROW - 1.0),
        ))
    }
}

/// The text of the editor without a clip.
const EMPTY_TEXT: &str = "Select a clip: click its name in a slot or on the timeline. To make a \
     MIDI clip, right-click an empty slot or an empty place of a MIDI track row: \
     \"Insert MIDI clip\". In the piano roll, a double-click adds a note.";

/// Show the clip editor. Add the actions of the user to `actions`.
///
/// `follow` is the "Follow" setting of the Arrangement view. With
/// `play_steps`, a click on a step of the step view plays the pad.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    follow: &mut bool,
    play_steps: bool,
    actions: &mut Vec<Action>,
) {
    let Some((clip, track)) = state
        .clip
        .and_then(|c| Some((c, clip_track(controller, c)?)))
    else {
        state.clip = None;
        ui.weak(EMPTY_TEXT);
        return;
    };
    state.play = controller.clip_play_position(clip);
    header(ui, controller, state, clip, track, follow, actions);
    ui.separator();
    let signature = controller.settings().time_signature;
    let midi = controller.midi_clip(clip);
    let slot = match clip {
        ClipRef::Slot(track, scene) => controller.project().slot(track, scene),
        ClipRef::Timeline(_) => None,
    };
    if midi.is_none() && slot.is_none() {
        if let ClipRef::Timeline(id) = clip {
            super::warp_view::show(ui, controller, &mut state.warp, id, actions);
        }
        return;
    }

    if let Some((_, midi)) = &midi {
        toolbar(ui, controller, state, clip, midi, actions);
        ui.separator();
    }

    if let Some((_, midi)) = &midi
        && controller.pad_notes(track).is_some()
    {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut state.drum_piano_roll, false, "Steps");
            ui.selectable_value(&mut state.drum_piano_roll, true, "Piano roll");
        });
        if !state.drum_piano_roll {
            let view = super::drums::StepView {
                clip,
                track,
                play: state.play,
                play_steps,
            };
            super::drums::step_view(ui, controller, &view, midi, actions);
            return;
        }
    }

    let area = ui.available_rect_before_wrap();
    let envelope_height = if slot.is_some() && (midi.is_none() || state.show_envelope) {
        ENVELOPE_HEIGHT
    } else {
        0.0
    };
    let notes_bottom = area.bottom() - envelope_height;
    match &midi {
        Some((_, midi)) => {
            let ruler_rect = Rect::from_min_max(
                Pos2::new(area.left() + KEY_WIDTH, area.top()),
                Pos2::new(area.right(), area.top() + RULER),
            );
            let grid_rect = Rect::from_min_max(
                Pos2::new(area.left() + KEY_WIDTH, ruler_rect.bottom()),
                Pos2::new(area.right(), notes_bottom - VELOCITY_HEIGHT - 4.0),
            );
            let lane_rect = Rect::from_min_max(
                Pos2::new(grid_rect.left(), grid_rect.bottom() + 4.0),
                Pos2::new(area.right(), notes_bottom),
            );
            let rows = state.rows(midi);
            if state.shown != Some(clip) {
                if let Some(old) = state.shown {
                    state.remember_view(old);
                }
                if !state.restore_view(clip) {
                    center_view(state, midi, &rows, grid_rect);
                }
                state.shown = Some(clip);
                state.length_drag = None;
            }
            state.selection.retain(|n| midi.notes().contains(n));
            let response = ui.allocate_rect(
                Rect::from_min_max(area.min, Pos2::new(area.right(), notes_bottom)),
                Sense::hover(),
            );
            handle_wheel(ui, &response, state, grid_rect, rows.height());
            if *follow && let Some(play) = state.play {
                follow_play(state, play, grid_rect.width());
            }
            let grid = Grid {
                rect: grid_rect,
                axis: TimeAxis {
                    left: grid_rect.left(),
                    scroll: state.scroll,
                    points_per_tick: f64::from(state.zoom) / f64::from(TICKS_PER_QUARTER),
                },
                pitch_scroll: state.pitch_scroll,
                rows,
            };
            ruler(
                ui, ruler_rect, &grid.axis, midi, signature, state, clip, actions,
            );
            let ghosts = if state.ghosts {
                ghost_notes(controller, clip, midi)
            } else {
                Vec::new()
            };
            let mut pressed = None;
            note_area(
                ui,
                &grid,
                midi,
                &ghosts,
                signature,
                state,
                clip,
                &mut pressed,
                actions,
            );
            if let Some(pitch) = keys(ui, &grid, &mut pressed) {
                select_pitch(state, midi, pitch, ui.input(|i| i.modifiers.shift));
            }
            match state.lane {
                Lane::Velocity => velocity_lane(ui, lane_rect, &grid, midi, state, clip, actions),
                Lane::Control(kind) => {
                    let step = state.step(signature).filter(|_| state.snap);
                    let snap = move |tick: f64| snap_tick(tick, step);
                    control_lane::show(
                        ui,
                        lane_rect,
                        &grid.axis,
                        midi,
                        kind,
                        &snap,
                        step,
                        &mut state.control_drag,
                        clip,
                        actions,
                    );
                    play_line(ui, lane_rect, &grid.axis, state.play);
                }
            }
            update_preview(state, track, pressed, actions);
            shortcuts(ui, state, clip, midi, signature, actions);
        }
        None => {
            ui.allocate_rect(
                Rect::from_min_max(area.min, Pos2::new(area.right(), notes_bottom)),
                Sense::hover(),
            );
            ui.painter().text(
                area.left_top() + Vec2::new(8.0, 8.0),
                Align2::LEFT_TOP,
                "An audio clip has no notes. Edit its clip envelopes below.",
                FontId::proportional(13.0),
                ui.visuals().weak_text_color(),
            );
        }
    }

    if envelope_height > 0.0
        && let (Some(slot), ClipRef::Slot(track, scene)) = (slot, clip)
    {
        let rect = Rect::from_min_max(Pos2::new(area.left(), notes_bottom), area.max);
        let length = match &slot.clip {
            SlotClip::Midi(clip) => clip.length(),
            SlotClip::Audio(audio) => {
                audio.params.content_frames() as f64
                    / frames_per_tick(audio.sample_rate, controller.settings().tempo)
            }
        };
        clip_envelopes(
            ui,
            controller,
            state,
            AutomationOwner::Slot(track, scene),
            length,
            rect,
            actions,
        );
    }
}

/// Give the track of a clip, or `None` if the clip does not exist.
fn clip_track(controller: &Controller, clip: ClipRef) -> Option<TrackId> {
    match clip {
        ClipRef::Slot(track, scene) => controller.project().slot(track, scene).map(|_| track),
        ClipRef::Timeline(id) => controller.project().clip(id).map(|(track, _)| track),
    }
}

/// Give the title of a clip: the track name and the scene, or the track name
/// and the bar of the clip start, for example "Chords · scene 2".
fn clip_title(controller: &Controller, clip: ClipRef, track: TrackId) -> String {
    let project = controller.project();
    let name = project.track(track).map_or("", |t| t.name.as_str());
    match clip {
        ClipRef::Slot(_, scene) => format!("{name} · scene {}", scene + 1),
        ClipRef::Timeline(id) => {
            let start = project.clip(id).map_or(0.0, |(_, c)| c.start());
            let bar = MusicalPosition::from_ticks(start, controller.settings().time_signature).bar;
            format!("{name} · bar {bar}")
        }
    }
}

/// Scroll the time by one page when the play position leaves the visible notes.
fn follow_play(state: &mut ClipEditorUi, play: f64, width: f32) {
    let visible = f64::from(width) * f64::from(TICKS_PER_QUARTER) / f64::from(state.zoom);
    if play < state.scroll || play > state.scroll + visible * 0.95 {
        state.scroll = (play - visible * 0.05).max(0.0);
    }
}

/// Draw the play position line over `rect` if the clip plays.
fn play_line(ui: &Ui, rect: Rect, axis: &TimeAxis, play: Option<f64>) {
    let Some(play) = play else {
        return;
    };
    let x = axis.x_of(play);
    if rect.x_range().contains(x) {
        ui.painter_at(rect)
            .vline(x, rect.y_range(), Stroke::new(1.5, PLAY_COLOR));
    }
}

/// Select the notes of a pitch (a click on a key). With `add`, add them to the selection.
fn select_pitch(state: &mut ClipEditorUi, midi: &MidiClip, pitch: u8, add: bool) {
    if !add {
        state.selection.clear();
    }
    for note in midi.notes().iter().filter(|n| n.pitch == pitch) {
        if !state.selection.contains(note) {
            state.selection.push(*note);
        }
    }
}

/// Show a drag value that gives its new value only at the end of the drag or
/// of the typing, so that one change is one undo step.
fn drag_field(
    ui: &mut Ui,
    id: Id,
    value: f64,
    field: impl FnOnce(&mut f64) -> DragValue<'_>,
) -> (Response, Option<f64>) {
    let mut edit = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(value);
    let response = ui.add(field(&mut edit));
    let active = response.dragged() || response.has_focus();
    let finished =
        response.drag_stopped() || response.lost_focus() || (response.changed() && !active);
    if active {
        ui.data_mut(|d| d.insert_temp(id, edit));
    } else {
        ui.data_mut(|d| d.remove::<f64>(id));
    }
    let new = (finished && (edit - value).abs() > 1e-9).then_some(edit);
    (response, new)
}

/// The header strip: title, name, color, length, loop, launch settings and follow.
fn header(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    track: TrackId,
    follow: &mut bool,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.set_height(24.0);
        ui.label(RichText::new(clip_title(controller, clip, track)).strong());
        let current = controller.clip_name(clip).unwrap_or_default().to_owned();
        let mut name = state.name_edit.clone().unwrap_or_else(|| current.clone());
        let field = ui
            .add(TextEdit::singleline(&mut name).desired_width(120.0))
            .hint("The clip name. Type a new name and press Enter.");
        if field.has_focus() {
            state.name_edit = Some(name.clone());
        }
        if field.lost_focus() {
            state.name_edit = None;
            if name.trim() != current && !name.trim().is_empty() {
                actions.push(Action::RenameClip(clip, name));
            }
        }
        let color = controller.clip_color(clip);
        let swatch = color.map_or(Color32::from_gray(90), super::menus::palette_color);
        ui.menu_button(RichText::new("■").color(swatch), |ui| {
            super::menus::color_items(
                ui,
                color,
                "Color of the track",
                |c| Action::ClipColor(clip, c),
                actions,
            );
        })
        .response
        .hint("The clip color");
        let signature = controller.settings().time_signature;
        if let Some((_, midi)) = controller.midi_clip(clip) {
            ui.separator();
            length_field(ui, state, clip, &midi, signature, actions);
            let mut looped = midi.looped;
            if ui
                .toggle_value(&mut looped, "Loop")
                .hint("Repeat the clip content")
                .changed()
            {
                actions.push(loop_action(controller, clip, looped));
            }
        } else if let ClipRef::Slot(track, scene) = clip
            && let Some(slot) = controller.project().slot(track, scene)
        {
            ui.separator();
            let mut looped = slot.clip.looped();
            if ui.toggle_value(&mut looped, "Loop").changed() {
                actions.push(Action::SlotLoop(track, scene, looped));
            }
        }
        match clip {
            ClipRef::Slot(track, scene) => {
                if let Some(slot) = controller.project().slot(track, scene) {
                    launch_fields(ui, track, scene, slot.mode, slot.launch, actions);
                    let points = slot.envelopes.iter().any(|l| !l.envelope.is_empty());
                    if slot.clip.midi().is_some() {
                        let text = if points { "Envelope ●" } else { "Envelope" };
                        ui.toggle_value(&mut state.show_envelope, text)
                            .hint("Show the clip envelopes of the slot under the notes");
                    }
                }
            }
            ClipRef::Timeline(id) => audio_fields(ui, controller, id, actions),
        }
        ui.separator();
        ui.toggle_value(follow, "Follow")
            .hint("Scroll the notes with the play position");
    });
}

/// The loop action of a MIDI clip: a slot clip, or a timeline clip that
/// repeats its content in its timeline length.
fn loop_action(controller: &Controller, clip: ClipRef, looped: bool) -> Action {
    match clip {
        ClipRef::Slot(track, scene) => Action::SlotLoop(track, scene, looped),
        ClipRef::Timeline(id) => {
            let length = controller
                .project()
                .clip(id)
                .and_then(|(_, c)| match &c.content {
                    TimelineContent::Midi(midi) => Some(midi.length),
                    TimelineContent::Audio(_) => None,
                });
            Action::ClipLoop(id, length.filter(|_| looped))
        }
    }
}

/// The length of a MIDI clip in bars and beats. The change applies at the end of the drag.
fn length_field(
    ui: &mut Ui,
    state: &ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let beat = f64::from(signature.ticks_per_beat());
    let beats_per_bar = f64::from(signature.numerator());
    let length = state.length_drag.unwrap_or(midi.length());
    let max_beats = crate::controller::MAX_CLIP_BARS * beats_per_bar;
    let (response, new) = drag_field(ui, Id::unique("clip length"), length / beat, |beats| {
        DragValue::new(beats)
            .range(1.0..=max_beats)
            .speed(0.1)
            .fixed_decimals(0)
            .custom_formatter(move |v, _| {
                let beats = v.round();
                format!(
                    "{}.{}",
                    (beats / beats_per_bar).floor(),
                    beats % beats_per_bar
                )
            })
            .custom_parser(move |text| parse_bars_beats(text, beats_per_bar))
            .prefix("Length ")
    });
    response.hint("The clip length in bars and beats, for example 2.0 or 1.3. Drag or type.");
    if let Some(beats) = new {
        actions.push(Action::ClipLength(clip, beats.round().max(1.0) * beat));
    }
}

/// Read a length in bars and beats ("2", "2.0", "1.3") as a number of beats.
fn parse_bars_beats(text: &str, beats_per_bar: f64) -> Option<f64> {
    let text = text.trim();
    let (bars, beats) = text.split_once('.').unwrap_or((text, "0"));
    let bars: f64 = bars.trim().parse().ok()?;
    let beats: f64 = if beats.trim().is_empty() {
        0.0
    } else {
        beats.trim().parse().ok()?
    };
    let total = bars * beats_per_bar + beats;
    (total.is_finite() && total >= 1.0).then_some(total)
}

/// The launch mode and the launch grid of a slot clip.
fn launch_fields(
    ui: &mut Ui,
    track: TrackId,
    scene: usize,
    mode: LaunchMode,
    launch: ClipLaunch,
    actions: &mut Vec<Action>,
) {
    ui.separator();
    ComboBox::from_id_salt("clip launch mode")
        .selected_text(mode.label())
        .show_ui(ui, |ui| {
            for choice in LaunchMode::ALL {
                if ui
                    .selectable_label(mode == choice, choice.label())
                    .clicked()
                {
                    actions.push(Action::SlotMode(track, scene, choice));
                }
            }
        })
        .response
        .hint("The launch mode: what a press and a release of the slot do");
    let text = launch
        .quantization
        .map_or_else(|| "Grid: global".to_owned(), |q| format!("Grid: {q}"));
    ComboBox::from_id_salt("clip launch grid")
        .selected_text(text)
        .show_ui(ui, |ui| {
            let choices = std::iter::once(None).chain(Quantization::ALL.into_iter().map(Some));
            for choice in choices {
                let label = choice.map_or_else(|| "Global".to_owned(), |q| q.to_string());
                if ui
                    .selectable_label(launch.quantization == choice, label)
                    .clicked()
                {
                    let launch = ClipLaunch {
                        quantization: choice,
                        ..launch
                    };
                    actions.push(Action::SlotLaunch(track, scene, launch));
                }
            }
        })
        .response
        .hint("The launch grid of this clip. \"Global\" uses the launch grid of the Session view.");
}

/// "Transpose" and "Gain" of an audio clip on the timeline.
fn audio_fields(
    ui: &mut Ui,
    controller: &Controller,
    id: sounder_model::ClipId,
    actions: &mut Vec<Action>,
) {
    let Some((_, timeline)) = controller.project().clip(id) else {
        return;
    };
    let TimelineContent::Audio(audio) = &timeline.content else {
        return;
    };
    ui.separator();
    let (_, transpose) = drag_field(
        ui,
        Id::unique(("clip transpose", id)),
        f64::from(audio.transpose),
        |v| {
            DragValue::new(v)
                .range(-48.0..=48.0)
                .speed(0.1)
                .fixed_decimals(0)
                .prefix("Transpose ")
                .suffix(" st")
        },
    );
    if let Some(semitones) = transpose {
        actions.push(Action::Edit(EditAction::Transpose(
            id,
            semitones.round() as f32,
        )));
    }
    let gain = f64::from(gain_to_db(audio.clip.params.gain).max(-70.0));
    let (_, gain) = drag_field(ui, Id::unique(("clip gain", id)), gain, |v| {
        DragValue::new(v)
            .range(-70.0..=24.0)
            .speed(0.1)
            .fixed_decimals(1)
            .prefix("Gain ")
            .suffix(" dB")
    });
    if let Some(db) = gain {
        actions.push(Action::Edit(EditAction::Gain(id, db as f32)));
    }
}

/// The buttons above the notes.
fn toolbar(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let signature = controller.settings().time_signature;
    ui.horizontal(|ui| {
        let grid = state.grid;
        ComboBox::from_id_salt("editor grid")
            .selected_text(format!("Grid {}", state.grid.label()))
            .show_ui(ui, |ui| {
                for grid in EditGrid::ALL {
                    ui.selectable_value(&mut state.grid, grid, grid.label());
                }
            });
        if state.grid != grid {
            // A new grid gives new notes one grid step again.
            state.new_note_length = None;
        }
        ui.checkbox(&mut state.snap, "Snap")
            .hint("Positions and lengths snap to the grid");
        ui.separator();
        let quantize = ui
            .add_enabled(
                state.step(signature).is_some() && !midi.notes().is_empty(),
                Button::new("Quantize"),
            )
            .hint("Move the selected notes (or all notes) toward the grid (Ctrl+U)");
        ui.add(
            Slider::new(&mut state.strength, 0.0..=1.0)
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
                .text("strength"),
        );
        ui.add(
            Slider::new(&mut state.swing, 0.0..=1.0)
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
                .text("swing"),
        )
        .hint("Move each second grid step later, up to half a step");
        ui.checkbox(&mut state.ends, "ends")
            .hint("Also move the note ends to the grid");
        if quantize.clicked() {
            quantize_selection(state, clip, midi, signature, actions);
        }
        ui.separator();
        ui.label(format!(
            "{} notes, {} selected",
            midi.notes().len(),
            state.selection.len(),
        ));
    });
    second_toolbar(ui, state, clip, midi, actions);
}

/// Quantize the selected notes, or all notes without a selection, with the
/// settings of the toolbar.
fn quantize_selection(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let Some(step) = state.step(signature) else {
        return;
    };
    let targets: Vec<Note> = if state.selection.is_empty() {
        midi.notes().to_vec()
    } else {
        state.selection.clone()
    };
    if targets.is_empty() {
        return;
    }
    let moved = quantize_notes(
        &targets,
        step,
        state.strength,
        state.swing,
        state.ends,
        midi.length(),
    );
    let notes = replace_notes(midi.notes(), &targets, &moved);
    if !state.selection.is_empty() {
        state.selection = moved;
    }
    actions.push(Action::SetNotes(clip, notes, "Quantize".into()));
}

/// The ruler above the notes: the bar numbers and the loop brace from the
/// clip start to the clip end. A drag of the brace end changes the clip length.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
fn ruler(
    ui: &mut Ui,
    rect: Rect,
    axis: &TimeAxis,
    midi: &MidiClip,
    signature: TimeSignature,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    actions: &mut Vec<Action>,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let bar = f64::from(signature.ticks_per_bar());
    let first = (axis.tick_of(rect.left()) / bar).floor().max(0.0) as u64;
    let last = (axis.tick_of(rect.right()) / bar).ceil() as u64;
    if bar * axis.points_per_tick >= 16.0 {
        for index in first..=last {
            let x = axis.x_of(index as f64 * bar);
            painter.vline(
                x,
                rect.y_range(),
                Stroke::new(1.0, Color32::from_white_alpha(40)),
            );
            painter.text(
                Pos2::new(x + 3.0, rect.top() + 1.0),
                Align2::LEFT_TOP,
                format!("{}", index + 1),
                FontId::proportional(10.0),
                Color32::from_white_alpha(150),
            );
        }
    }
    let length = state.length_drag.unwrap_or(midi.length());
    let start = axis.x_of(0.0);
    let end = axis.x_of(length);
    let brace = Rect::from_min_max(
        Pos2::new(start, rect.bottom() - 5.0),
        Pos2::new(end, rect.bottom() - 1.0),
    );
    let color = if midi.looped {
        BRACE_COLOR
    } else {
        BRACE_COLOR.gamma_multiply(0.4)
    };
    painter.rect_filled(brace, 1.0, color);
    let handle = Rect::from_center_size(Pos2::new(end, rect.center().y), Vec2::new(10.0, RULER));
    painter.rect_filled(
        Rect::from_center_size(handle.center(), Vec2::new(4.0, RULER - 2.0)),
        1.0,
        color,
    );
    let response = ui
        .interact(handle, Id::unique("clip end handle"), Sense::drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .hint("Drag to change the clip length. The notes after the end stay hidden in the clip.");
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let step = state
            .step(signature)
            .filter(|_| state.snap)
            .unwrap_or(f64::from(signature.ticks_per_beat()));
        let tick = (axis.tick_of(pointer.x) / step).round() * step;
        state.length_drag = Some(tick.max(step).max(MIN_CLIP_TICKS));
    }
    if response.drag_stopped()
        && let Some(length) = state.length_drag.take()
        && (length - midi.length()).abs() > 1e-6
    {
        actions.push(Action::ClipLength(clip, length));
    }
    let x = state.play.map(|play| axis.x_of(play));
    if let Some(x) = x.filter(|x| rect.x_range().contains(*x)) {
        painter.vline(x, rect.y_range(), Stroke::new(1.5, PLAY_COLOR));
    }
}

/// The second row of buttons: draw mode, scale, fold, other clips, lane, legato, humanize, export.
fn second_toolbar(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.toggle_value(&mut state.draw, "✏ Draw")
            .hint("A click adds a note, a drag paints notes, a click on a note removes it");
        ui.separator();
        ui.checkbox(&mut state.scale_on, "Scale")
            .hint("Show the notes of the scale lighter");
        ComboBox::from_id_salt("editor root")
            .width(44.0)
            .selected_text(NOTE_NAMES[usize::from(state.root % 12)])
            .show_ui(ui, |ui| {
                for (root, name) in NOTE_NAMES.iter().enumerate() {
                    ui.selectable_value(&mut state.root, root as u8, *name);
                }
            });
        ComboBox::from_id_salt("editor scale")
            .selected_text(state.scale.name())
            .show_ui(ui, |ui| {
                for scale in Scale::ALL {
                    ui.selectable_value(&mut state.scale, scale, scale.name());
                }
            });
        ComboBox::from_id_salt("editor fold")
            .selected_text(match state.fold {
                Fold::All => "All rows",
                Fold::Notes => "Fold: notes",
                Fold::Scale => "Fold: scale",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.fold, Fold::All, "All rows");
                ui.selectable_value(&mut state.fold, Fold::Notes, "Fold: rows with notes");
                ui.selectable_value(&mut state.fold, Fold::Scale, "Fold: rows of the scale");
            });
        ui.checkbox(&mut state.ghosts, "Other clips")
            .hint("Show the notes of the other clips of the track in grey");
        ui.separator();
        lane_menu(ui, state, midi);
        ui.separator();
        if ui
            .button("Legato")
            .hint("Make each note end at the start of the next note")
            .clicked()
        {
            let notes = sounder_model::legato_notes(midi.notes(), midi.length());
            actions.push(Action::SetNotes(clip, notes, "Legato".into()));
        }
        if ui
            .button("Humanize")
            .hint("Move the notes and change their velocities by chance")
            .clicked()
        {
            let seed = ui.input(|i| i.time.to_bits());
            let (timing, velocity) = state.humanize;
            let notes =
                sounder_model::humanize_notes(midi.notes(), timing, velocity, seed, midi.length());
            actions.push(Action::SetNotes(clip, notes, "Humanize".into()));
        }
        ui.add(
            egui::DragValue::new(&mut state.humanize.0)
                .range(0.0..=240.0)
                .suffix(" ticks"),
        )
        .hint("The largest time change of a humanize (960 ticks are a quarter note)");
        ui.add(
            egui::DragValue::new(&mut state.humanize.1)
                .range(0..=64)
                .prefix("vel ±"),
        )
        .hint("The largest velocity change of a humanize");
        ui.separator();
        if ui
            .button("Export MIDI…")
            .hint("Save the clip as a standard MIDI file (.mid)")
            .clicked()
        {
            actions.push(Action::OpenMidiExportDialog(clip));
        }
    });
}

/// The menu of the lane below the notes: velocity or a controller.
fn lane_menu(ui: &mut Ui, state: &mut ClipEditorUi, midi: &MidiClip) {
    let text = match state.lane {
        Lane::Velocity => "Lane: velocity".to_owned(),
        Lane::Control(kind) => format!("Lane: {}", kind.name()),
    };
    ComboBox::from_id_salt("editor lane")
        .selected_text(text)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut state.lane, Lane::Velocity, "Velocity");
            let mut kinds: Vec<ControlKind> = LANE_KINDS.to_vec();
            for kind in midi.control_kinds() {
                if !kinds.contains(&kind) {
                    kinds.push(kind);
                }
            }
            for kind in kinds {
                let mark = if midi.controls().iter().any(|c| c.kind == kind) {
                    "● "
                } else {
                    ""
                };
                ui.selectable_value(
                    &mut state.lane,
                    Lane::Control(kind),
                    format!("{mark}{}", kind.name()),
                );
            }
        });
    ui.add(
        egui::DragValue::new(&mut state.cc)
            .range(0..=127)
            .prefix("CC "),
    );
    if ui
        .small_button("Show")
        .hint("Show the lane of this controller number")
        .clicked()
    {
        state.lane = Lane::Control(ControlKind::Cc(state.cc));
    }
}

/// Draw mode: a click adds a note of one grid step, a drag paints notes on
/// the grid along the row of the drag start.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
fn paint_notes(
    ui: &Ui,
    background: &egui::Response,
    painter: &egui::Painter,
    grid: &Grid,
    midi: &MidiClip,
    signature: TimeSignature,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    actions: &mut Vec<Action>,
) {
    let length = state.new_length(signature);
    let note_at = |state: &ClipEditorUi, pointer: Pos2, pitch: u8| {
        let tick = grid.axis.tick_of(pointer.x);
        let start = match state.step(signature) {
            Some(step) => (tick / step).floor() * step,
            None => tick.round(),
        };
        Note {
            start: start.clamp(0.0, midi.length() - 1.0),
            length,
            pitch,
            velocity: state.new_velocity,
            chance: FULL_CHANCE,
        }
    };
    if (background.clicked() || background.drag_started())
        && let Some(pointer) = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| background.interact_pointer_pos())
    {
        state.painted = vec![note_at(state, pointer, grid.pitch_at(pointer.y))];
    }
    if background.dragged()
        && let (Some(pointer), Some(first)) =
            (background.interact_pointer_pos(), state.painted.first())
    {
        let note = note_at(state, pointer, first.pitch);
        if !state.painted.iter().any(|n| n.start == note.start) {
            state.painted.push(note);
        }
    }
    for note in &state.painted {
        if let Some(rect) = grid.note_rect(note) {
            painter.rect_stroke(rect, 2.0, Stroke::new(1.5, NOTE_COLOR), StrokeKind::Inside);
        }
    }
    if (background.clicked() || background.drag_stopped()) && !state.painted.is_empty() {
        let painted = std::mem::take(&mut state.painted);
        let mut notes = midi.notes().to_vec();
        notes.extend(painted.iter().copied());
        state.selection = painted;
        actions.push(Action::SetNotes(clip, notes, "Draw notes".into()));
    }
}

/// Add the notes of the timeline clip `other` that `this` overlaps to `out`,
/// at their places in the content of `this` (from 0 to `length` ticks).
fn place_ghosts(
    this: &MidiArrangementClip,
    other: &MidiArrangementClip,
    length: f64,
    out: &mut Vec<Note>,
) {
    let content = other.clip.length().max(1.0);
    let repeats = ((other.length + other.offset) / content).ceil().max(1.0) as usize;
    for repeat in 0..repeats {
        for note in other.clip.notes() {
            let in_other = note.start + repeat as f64 * content - other.offset;
            if in_other < 0.0 || in_other >= other.length {
                continue;
            }
            let start = other.start + in_other - this.start + this.offset;
            if (0.0..length).contains(&start) {
                out.push(Note { start, ..*note });
            }
        }
    }
}

/// Give the notes of the other MIDI clips of the track, at their places in
/// the content of `clip`. A timeline clip gets the notes of the other
/// timeline clips that it overlaps. A slot clip gets the notes of the other
/// slots of its track.
fn ghost_notes(controller: &Controller, clip: ClipRef, midi: &MidiClip) -> Vec<Note> {
    let project = controller.project();
    let mut ghosts = Vec::new();
    match clip {
        ClipRef::Timeline(id) => {
            let Some((track, this)) = project.clip(id) else {
                return ghosts;
            };
            let TimelineContent::Midi(this) = &this.content else {
                return ghosts;
            };
            let Some(model) = project.track(track) else {
                return ghosts;
            };
            for other in model.clips.iter().filter(|c| c.id != id) {
                if let TimelineContent::Midi(other) = &other.content {
                    place_ghosts(this, other, midi.length(), &mut ghosts);
                }
            }
        }
        ClipRef::Slot(track, scene) => {
            let Some(model) = project.track(track) else {
                return ghosts;
            };
            for (index, slot) in model.slots.iter().enumerate() {
                if index == scene {
                    continue;
                }
                if let Some(other) = slot.as_ref().and_then(|s| s.clip.midi()) {
                    ghosts.extend(other.notes().iter().filter(|n| n.start < midi.length()));
                }
            }
        }
    }
    ghosts
}

/// Center the view on the notes of a new clip.
fn center_view(state: &mut ClipEditorUi, midi: &MidiClip, rows: &Rows, rect: Rect) {
    let sum: u32 = midi.notes().iter().map(|n| u32::from(n.pitch)).sum();
    let count = midi.notes().len() as u32;
    let center = sum
        .checked_div(count)
        .map_or(DEFAULT_PITCH, |pitch| pitch as u8);
    state.pitch_scroll = (rows.nearest(center) as f32 * ROW - rect.height() / 2.0).max(0.0);
    state.scroll = 0.0;
    // Show the full clip if it fits at a usable zoom.
    let quarters = (midi.length() / f64::from(TICKS_PER_QUARTER)).max(1.0) as f32;
    state.zoom = (rect.width() / quarters).clamp(MIN_ZOOM, DEFAULT_ZOOM * 2.0);
}

/// The mouse wheel: scroll the pitches, Shift scrolls the time, Ctrl zooms.
fn handle_wheel(
    ui: &Ui,
    response: &egui::Response,
    state: &mut ClipEditorUi,
    rect: Rect,
    rows_height: f32,
) {
    if !response.hovered() {
        return;
    }
    let (delta, modifiers, pointer) =
        ui.input(|i| (i.smooth_scroll_delta, i.modifiers, i.pointer.hover_pos()));
    if delta == Vec2::ZERO {
        return;
    }
    if modifiers.command {
        let anchor_x = pointer.map_or(rect.left(), |p| p.x);
        let anchor = state.scroll
            + f64::from(anchor_x - rect.left()) * f64::from(TICKS_PER_QUARTER)
                / f64::from(state.zoom);
        state.zoom = (state.zoom * (1.0 + delta.y * 0.002)).clamp(MIN_ZOOM, MAX_ZOOM);
        state.scroll = (anchor
            - f64::from(anchor_x - rect.left()) * f64::from(TICKS_PER_QUARTER)
                / f64::from(state.zoom))
        .max(0.0);
    } else if modifiers.shift {
        let ticks =
            f64::from(delta.y + delta.x) * f64::from(TICKS_PER_QUARTER) / f64::from(state.zoom);
        state.scroll = (state.scroll - ticks).max(0.0);
    } else {
        let max = (rows_height - rect.height()).max(0.0);
        state.pitch_scroll = (state.pitch_scroll - delta.y).clamp(0.0, max);
    }
}

/// Draw the notes and handle the clicks and drags on them.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
fn note_area(
    ui: &mut Ui,
    grid: &Grid,
    midi: &MidiClip,
    ghosts: &[Note],
    signature: TimeSignature,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    pressed: &mut Option<u8>,
    actions: &mut Vec<Action>,
) {
    let rect = grid.rect;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    // The rows of the black keys are darker. With the scale, the rows of
    // the scale notes are lighter and the rows of the root are lighter still.
    for (row, &pitch) in grid.rows.pitches.iter().enumerate() {
        let y = grid.row_y(row);
        if y + ROW < rect.top() || y > rect.bottom() {
            continue;
        }
        let row_rect = Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(rect.width(), ROW));
        match state.in_scale(pitch) {
            Some(true) if pitch % 12 == state.root % 12 => {
                painter.rect_filled(row_rect, 0.0, Color32::from_white_alpha(22));
            }
            Some(true) => {
                painter.rect_filled(row_rect, 0.0, Color32::from_white_alpha(10));
            }
            Some(false) => {
                painter.rect_filled(row_rect, 0.0, Color32::from_black_alpha(60));
            }
            None if is_black(pitch) => {
                painter.rect_filled(row_rect, 0.0, Color32::from_black_alpha(40));
            }
            None => {}
        }
        if pitch % 12 == 0 {
            painter.hline(
                rect.x_range(),
                y + ROW,
                Stroke::new(1.0, Color32::from_white_alpha(20)),
            );
        }
    }
    draw_beats(&painter, grid, signature, midi.length());
    for ghost in ghosts {
        if let Some(ghost_rect) = grid.note_rect(ghost).filter(|r| r.intersects(rect)) {
            painter.rect_filled(ghost_rect, 2.0, GHOST_COLOR.gamma_multiply(0.5));
        }
    }

    // The background: clicks, double-clicks and box selection.
    let background = ui.interact(rect, Id::unique("piano roll"), Sense::click_and_drag());
    let shift = ui.input(|i| i.modifiers.shift);
    if state.draw {
        paint_notes(
            ui,
            &background,
            &painter,
            grid,
            midi,
            signature,
            state,
            clip,
            actions,
        );
    } else if background.clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        if !shift {
            state.selection.clear();
        }
        state.insert = state
            .snapped(grid.axis.tick_of(pointer.x), signature)
            .max(0.0);
    }
    if !state.draw
        && background.double_clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        let start = state
            .snapped(grid.axis.tick_of(pointer.x), signature)
            .clamp(0.0, midi.length() - 1.0);
        let note = Note {
            start,
            length: state.new_length(signature),
            pitch: grid.pitch_at(pointer.y),
            velocity: state.new_velocity,
            chance: FULL_CHANCE,
        };
        let mut notes = midi.notes().to_vec();
        notes.push(note);
        state.selection = vec![note];
        actions.push(Action::SetNotes(clip, notes, "Add note".into()));
    }
    if !state.draw && background.drag_started() {
        state.area_select = ui.input(|i| i.pointer.press_origin());
    }
    if let (Some(start), Some(pointer)) = (state.area_select, background.interact_pointer_pos()) {
        let area = Rect::from_two_pos(start, pointer);
        painter.rect_stroke(
            area,
            0.0,
            Stroke::new(1.0, Color32::WHITE),
            StrokeKind::Inside,
        );
        if background.drag_stopped() {
            if !shift {
                state.selection.clear();
            }
            for note in midi.notes() {
                if grid.note_rect(note).is_some_and(|r| r.intersects(area))
                    && !state.selection.contains(note)
                {
                    state.selection.push(*note);
                }
            }
            state.area_select = None;
        }
    }
    if !background.dragged() && !background.drag_stopped() {
        state.area_select = None;
    }

    // The end of the clip content.
    let end = grid.axis.x_of(state.length_drag.unwrap_or(midi.length()));
    if end < rect.right() {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(end, rect.top()), rect.max),
            0.0,
            Color32::from_black_alpha(90),
        );
    }

    let preview = state
        .drag
        .map(|drag| moved_notes(&state.selection, drag, midi.length()));
    for (index, note) in midi.notes().iter().enumerate() {
        let selected = state.selection.contains(note);
        let shown = match (&preview, selected) {
            (Some(moved), true) => {
                let position = state.selection.iter().position(|n| n == note).unwrap_or(0);
                moved.get(position).copied().unwrap_or(*note)
            }
            _ => *note,
        };
        let (Some(note_rect), Some(hit)) = (grid.note_rect(&shown), grid.note_rect(note)) else {
            continue;
        };
        if !note_rect.intersects(rect) {
            continue;
        }
        let shade = 0.45 + 0.55 * f32::from(shown.velocity) / 127.0;
        painter.rect_filled(note_rect, 2.0, NOTE_COLOR.gamma_multiply(shade));
        let stroke = if selected {
            Stroke::new(1.5, Color32::WHITE)
        } else {
            Stroke::new(1.0, Color32::from_black_alpha(140))
        };
        if note.chance < FULL_CHANCE {
            dashed_rect(&painter, note_rect, stroke);
        } else {
            painter.rect_stroke(note_rect, 2.0, stroke, StrokeKind::Inside);
        }

        let hit = hit.intersect(rect);
        let chance = if note.chance < FULL_CHANCE {
            format!(", chance {} %", note.chance)
        } else {
            String::new()
        };
        let response = ui
            .interact(hit, Id::unique(("note", index)), Sense::click_and_drag())
            .hint(format!(
                "{} ({}), velocity {}{chance}, at {}. Alt+drag: velocity.",
                note_name(note.pitch),
                note.pitch,
                note.velocity,
                MusicalPosition::from_ticks(note.start, signature)
            ));
        let at_edge = |p: Pos2| hit.right() - p.x < EDGE;
        if response.hovered() {
            let edge = response.hover_pos().is_some_and(at_edge);
            ui.ctx().set_cursor_icon(if edge {
                CursorIcon::ResizeHorizontal
            } else {
                CursorIcon::Grab
            });
        }
        if response.is_pointer_button_down_on() {
            *pressed = Some(note.pitch);
        }
        if state.draw && response.clicked() {
            let notes: Vec<Note> = midi
                .notes()
                .iter()
                .filter(|n| *n != note)
                .copied()
                .collect();
            state.selection.retain(|n| n != note);
            actions.push(Action::SetNotes(clip, notes, "Delete note".into()));
        } else if response.clicked() {
            state.insert = note.start;
            if shift {
                if selected {
                    state.selection.retain(|n| n != note);
                } else {
                    state.selection.push(*note);
                }
            } else {
                state.selection = vec![*note];
            }
        }
        if response.double_clicked() {
            let notes: Vec<Note> = midi
                .notes()
                .iter()
                .filter(|n| *n != note)
                .copied()
                .collect();
            state.selection.retain(|n| n != note);
            actions.push(Action::SetNotes(clip, notes, "Delete note".into()));
        }
        let press = ui.input(|i| i.pointer.press_origin());
        if response.drag_started()
            && let Some(origin) = press.or_else(|| response.interact_pointer_pos())
        {
            if !selected {
                state.selection = vec![*note];
            }
            let kind = if ui.input(|i| i.modifiers.alt) {
                NoteDragKind::Velocity
            } else if at_edge(origin) {
                NoteDragKind::Length
            } else {
                NoteDragKind::Move
            };
            state.drag = Some(NoteDrag {
                kind,
                origin,
                ticks: 0.0,
                pitch: 0,
                velocity: 0,
            });
        }
        if response.dragged()
            && let (Some(drag), Some(pointer)) = (state.drag, response.interact_pointer_pos())
        {
            let raw = f64::from(pointer.x - drag.origin.x) / grid.axis.points_per_tick;
            let ticks = match (drag.kind, state.step(signature).filter(|_| state.snap)) {
                (NoteDragKind::Velocity, _) => 0.0,
                (_, Some(step)) => (raw / step).round() * step,
                (_, None) => raw.round(),
            };
            let pitch = match drag.kind {
                NoteDragKind::Move => {
                    i32::from(grid.pitch_at(pointer.y)) - i32::from(grid.pitch_at(drag.origin.y))
                }
                NoteDragKind::Length | NoteDragKind::Velocity => 0,
            };
            // Two points up give one velocity step more.
            let velocity = match drag.kind {
                NoteDragKind::Velocity => ((drag.origin.y - pointer.y) / 2.0).round() as i32,
                _ => 0,
            };
            state.drag = Some(NoteDrag {
                ticks,
                pitch,
                velocity,
                ..drag
            });
            if drag.kind == NoteDragKind::Velocity {
                let value = (i32::from(note.velocity) + velocity).clamp(1, 127);
                painter.text(
                    hit.right_top() + Vec2::new(4.0, -2.0),
                    Align2::LEFT_BOTTOM,
                    format!("vel {value}"),
                    FontId::proportional(11.0),
                    Color32::WHITE,
                );
            }
            if drag.kind == NoteDragKind::Move {
                *pressed = Some((i32::from(note.pitch) + pitch).clamp(0, 127) as u8);
            }
        }
        if response.drag_stopped()
            && let Some(drag) = state.drag.take()
            && (drag.ticks != 0.0 || drag.pitch != 0 || drag.velocity != 0)
        {
            let moved = moved_notes(&state.selection, drag, midi.length());
            let notes = replace_notes(midi.notes(), &state.selection, &moved);
            let label = match drag.kind {
                NoteDragKind::Move => "Move notes",
                NoteDragKind::Length => "Change note length",
                NoteDragKind::Velocity => "Velocity",
            };
            // The next new note gets the length or the velocity that the user set.
            if let Some(first) = moved.first() {
                match drag.kind {
                    NoteDragKind::Length => state.new_note_length = Some(first.length),
                    NoteDragKind::Velocity => state.new_velocity = first.velocity,
                    NoteDragKind::Move => {}
                }
            }
            state.selection = moved;
            actions.push(Action::SetNotes(clip, notes, label.into()));
        }
    }

    // The insert position.
    let x = grid.axis.x_of(state.insert);
    if rect.x_range().contains(x) {
        painter.vline(
            x,
            rect.y_range(),
            Stroke::new(1.0, Color32::from_rgb(255, 210, 90)),
        );
    }
    play_line(ui, rect, &grid.axis, state.play);
}

/// Draw a rectangle with a dashed border: a note with a chance under 100 %.
fn dashed_rect(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    painter.extend(Shape::dashed_line(&corners, stroke, 3.0, 2.0));
}

/// Draw the bar and beat lines of the clip.
fn draw_beats(painter: &egui::Painter, grid: &Grid, signature: TimeSignature, length: f64) {
    let beat = f64::from(signature.ticks_per_beat());
    let bar = f64::from(signature.ticks_per_bar());
    let first = (grid.axis.tick_of(grid.rect.left()) / beat)
        .floor()
        .max(0.0) as u64;
    let last = (grid.axis.tick_of(grid.rect.right()) / beat).ceil() as u64;
    if beat * grid.axis.points_per_tick < 4.0 {
        return;
    }
    for index in first..=last {
        let tick = index as f64 * beat;
        if tick > length {
            break;
        }
        let x = grid.axis.x_of(tick);
        let strong = tick % bar == 0.0;
        let alpha = if strong { 60 } else { 25 };
        painter.vline(
            x,
            grid.rect.y_range(),
            Stroke::new(1.0, Color32::from_white_alpha(alpha)),
        );
    }
}

/// Draw the keys on the left. A press on a key plays the note. Give the
/// pitch of a clicked key: the editor selects its notes.
fn keys(ui: &mut Ui, grid: &Grid, pressed: &mut Option<u8>) -> Option<u8> {
    let column = Rect::from_min_max(
        Pos2::new(grid.rect.left() - KEY_WIDTH, grid.rect.top()),
        Pos2::new(grid.rect.left(), grid.rect.bottom()),
    );
    let painter = ui.painter_at(column);
    for (row, &pitch) in grid.rows.pitches.iter().enumerate() {
        let y = grid.row_y(row);
        if y + ROW < column.top() || y > column.bottom() {
            continue;
        }
        let key = Rect::from_min_size(
            Pos2::new(column.left(), y),
            Vec2::new(KEY_WIDTH - 1.0, ROW - 1.0),
        );
        let fill = if is_black(pitch) {
            Color32::from_gray(40)
        } else {
            Color32::from_gray(210)
        };
        painter.rect_filled(key, 1.0, fill);
        if pitch % 12 == 0 {
            painter.text(
                key.right_center() - Vec2::new(3.0, 0.0),
                Align2::RIGHT_CENTER,
                note_name(pitch),
                FontId::proportional(9.0),
                Color32::BLACK,
            );
        }
    }
    let response = ui.interact(
        column,
        Id::unique("piano roll keys"),
        Sense::click_and_drag(),
    );
    if response.is_pointer_button_down_on()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        *pressed = Some(grid.pitch_at(pointer.y));
    }
    let response = response
        .hint("Press a key to hear it. A click selects the notes of the pitch (Shift adds them).");
    response
        .clicked()
        .then(|| response.interact_pointer_pos())
        .flatten()
        .map(|pointer| grid.pitch_at(pointer.y))
}

/// Start and end the note that the user hears: the pressed key or note.
fn update_preview(
    state: &mut ClipEditorUi,
    track: TrackId,
    pressed: Option<u8>,
    actions: &mut Vec<Action>,
) {
    let wanted = pressed.map(|pitch| (track, pitch));
    if state.preview == wanted {
        return;
    }
    if let Some((track, pitch)) = state.preview.take() {
        actions.push(Action::PreviewNote(track, pitch, 0));
    }
    if let Some((track, pitch)) = wanted {
        actions.push(Action::PreviewNote(track, pitch, state.new_velocity));
        state.preview = wanted;
    }
}

/// Draw the velocity lane. A drag on a bar sets the velocity.
fn velocity_lane(
    ui: &mut Ui,
    rect: Rect,
    grid: &Grid,
    midi: &MidiClip,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    actions: &mut Vec<Action>,
) {
    let painter = ui.painter_at(rect.expand2(Vec2::new(KEY_WIDTH, 0.0)));
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    painter.text(
        Pos2::new(rect.left() - KEY_WIDTH + 4.0, rect.top() + 2.0),
        Align2::LEFT_TOP,
        "Velocity",
        FontId::proportional(10.0),
        ui.visuals().weak_text_color(),
    );
    let velocity_at =
        |y: f32| (((rect.bottom() - y) / rect.height()) * 127.0).clamp(1.0, 127.0) as u8;
    let dragged = state.velocity_drag;
    for note in midi.notes() {
        let selected = state.selection.contains(note);
        let velocity = match dragged {
            Some((anchor, value))
                if anchor == *note || (selected && state.selection.contains(&anchor)) =>
            {
                value
            }
            _ => note.velocity,
        };
        let x = grid.axis.x_of(note.start);
        if !rect.x_range().contains(x) {
            continue;
        }
        let top = rect.bottom() - rect.height() * f32::from(velocity) / 127.0;
        let color = if selected { Color32::WHITE } else { NOTE_COLOR };
        painter.line_segment(
            [Pos2::new(x, rect.bottom()), Pos2::new(x, top)],
            Stroke::new(2.0, color),
        );
        painter.circle_filled(Pos2::new(x, top), 3.0, color);
        if dragged.is_some_and(|(anchor, _)| anchor == *note) {
            painter.text(
                Pos2::new(x + 5.0, top),
                Align2::LEFT_CENTER,
                velocity.to_string(),
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
    }
    play_line(ui, rect, &grid.axis, state.play);

    let response = ui.interact(rect, Id::unique("velocity lane"), Sense::click_and_drag());
    if response.drag_started()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        // The note with the start next to the pointer.
        let nearest = midi
            .notes()
            .iter()
            .map(|n| (n, (grid.axis.x_of(n.start) - pointer.x).abs()))
            .filter(|(_, distance)| *distance < 8.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(n, _)| *n);
        state.velocity_drag = nearest.map(|n| (n, velocity_at(pointer.y)));
    }
    if response.dragged()
        && let (Some((anchor, _)), Some(pointer)) =
            (state.velocity_drag, response.interact_pointer_pos())
    {
        state.velocity_drag = Some((anchor, velocity_at(pointer.y)));
    }
    if response.drag_stopped()
        && let Some((anchor, velocity)) = state.velocity_drag.take()
    {
        let targets: Vec<Note> = if state.selection.contains(&anchor) {
            state.selection.clone()
        } else {
            vec![anchor]
        };
        let changed: Vec<Note> = targets.iter().map(|n| Note { velocity, ..*n }).collect();
        let notes = replace_notes(midi.notes(), &targets, &changed);
        state.new_velocity = velocity;
        if state.selection.contains(&anchor) {
            state.selection = changed;
        }
        actions.push(Action::SetNotes(clip, notes, "Velocity".into()));
    }
    response
        .hint("Drag a bar up or down to set the velocity of the note and of the selected notes.");
}

/// The keys of the piano roll: delete, select all, copy, paste, duplicate,
/// transpose, move, length and quantize.
fn shortcuts(
    ui: &Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    if !state.focused || ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    // The editor takes its keys out of the input: the Session and the
    // Arrangement view do not use them again. The plain keys also match with
    // Shift or Alt. Ctrl+Left and Ctrl+Right stay for the locators.
    let take = |modifiers: Modifiers, key: Key| ui.input_mut(|i| i.consume_key(modifiers, key));
    let (octave, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
    let quantize = take(Modifiers::COMMAND, Key::U);
    let all = take(Modifiers::COMMAND, Key::A);
    let copy = take(Modifiers::COMMAND, Key::C);
    let paste = take(Modifiers::COMMAND, Key::V);
    let duplicate = take(Modifiers::COMMAND, Key::D);
    let delete = take(Modifiers::NONE, Key::Delete) | take(Modifiers::NONE, Key::Backspace);
    let up = take(Modifiers::NONE, Key::ArrowUp);
    let down = take(Modifiers::NONE, Key::ArrowDown);
    let left = take(Modifiers::NONE, Key::ArrowLeft);
    let right = take(Modifiers::NONE, Key::ArrowRight);
    if quantize {
        quantize_selection(state, clip, midi, signature, actions);
        return;
    }
    if all {
        state.selection = midi.notes().to_vec();
    }
    if copy && !state.selection.is_empty() {
        let first = state
            .selection
            .iter()
            .map(|n| n.start)
            .fold(f64::MAX, f64::min);
        state.clipboard = state
            .selection
            .iter()
            .map(|n| Note {
                start: n.start - first,
                ..*n
            })
            .collect();
    }
    if paste && !state.clipboard.is_empty() {
        let pasted: Vec<Note> = state
            .clipboard
            .iter()
            .map(|n| Note {
                start: n.start + state.insert,
                ..*n
            })
            .filter(|n| n.start < midi.length())
            .collect();
        let mut notes = midi.notes().to_vec();
        notes.extend(&pasted);
        state.selection = pasted;
        actions.push(Action::SetNotes(clip, notes, "Paste notes".into()));
    }
    if state.selection.is_empty() {
        return;
    }
    if delete {
        let notes: Vec<Note> = midi
            .notes()
            .iter()
            .filter(|n| !state.selection.contains(n))
            .copied()
            .collect();
        state.selection.clear();
        actions.push(Action::SetNotes(clip, notes, "Delete notes".into()));
    }
    if duplicate {
        let first = state
            .selection
            .iter()
            .map(|n| n.start)
            .fold(f64::MAX, f64::min);
        let end = state
            .selection
            .iter()
            .map(|n| n.start + n.length)
            .fold(0.0, f64::max);
        let span = match state.step(signature) {
            Some(step) => ((end - first) / step).ceil().max(1.0) * step,
            None => end - first,
        };
        let copies: Vec<Note> = state
            .selection
            .iter()
            .map(|n| Note {
                start: n.start + span,
                ..*n
            })
            .filter(|n| n.start < midi.length())
            .collect();
        let mut notes = midi.notes().to_vec();
        notes.extend(&copies);
        state.selection = copies;
        actions.push(Action::SetNotes(clip, notes, "Duplicate notes".into()));
    }
    if up || down {
        let step = if octave { 12 } else { 1 };
        let semitones = if up { step } else { -step };
        let drag = NoteDrag {
            kind: NoteDragKind::Move,
            origin: Pos2::ZERO,
            ticks: 0.0,
            pitch: semitones,
            velocity: 0,
        };
        let moved = moved_notes(&state.selection, drag, midi.length());
        let notes = replace_notes(midi.notes(), &state.selection, &moved);
        state.selection = moved;
        actions.push(Action::SetNotes(clip, notes, "Transpose notes".into()));
    }
    if left || right {
        let step = state.move_step(signature);
        let ticks = if right { step } else { -step };
        let (kind, label) = if alt {
            (NoteDragKind::Length, "Change note length")
        } else {
            (NoteDragKind::Move, "Move notes")
        };
        let drag = NoteDrag {
            kind,
            origin: Pos2::ZERO,
            ticks,
            pitch: 0,
            velocity: 0,
        };
        let moved = moved_notes(&state.selection, drag, midi.length());
        let notes = replace_notes(midi.notes(), &state.selection, &moved);
        state.selection = moved;
        actions.push(Action::SetNotes(clip, notes, label.into()));
    }
}

/// Show the clip envelopes of a slot: a menu for the parameter and the lane editor.
fn clip_envelopes(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    owner: AutomationOwner,
    length: f64,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let track = owner.channel();
    let targets = controller.automation_targets(track);
    let lanes = controller.project().lanes(owner).unwrap_or_default();
    if state.envelope_clip != state.clip {
        // A new clip: show its first envelope with points.
        state.envelope_clip = state.clip;
        if let Some(first) = lanes.iter().find(|l| !l.envelope.is_empty()) {
            state.envelope_target = first.target;
        }
    }
    if !targets.iter().any(|t| t.target == state.envelope_target) {
        state.envelope_target = AutomationTarget::Volume;
    }
    let header = Rect::from_min_size(
        rect.min + Vec2::new(0.0, 2.0),
        Vec2::new(rect.width(), 22.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(header), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Clip envelope").strong())
                .hint("While the clip plays, its envelopes replace the arrangement automation of the track. They repeat with the clip.");
            let current = targets
                .iter()
                .find(|t| t.target == state.envelope_target)
                .map_or_else(String::new, |t| t.name.clone());
            ComboBox::from_id_salt("clip envelope target")
                .selected_text(current)
                .width(220.0)
                .show_ui(ui, |ui| {
                    for info in &targets {
                        let mark = if lane(lanes, info.target).is_some_and(|l| !l.envelope.is_empty()) {
                            "● "
                        } else {
                            ""
                        };
                        ui.selectable_value(
                            &mut state.envelope_target,
                            info.target,
                            format!("{mark}{}", info.name),
                        );
                    }
                });
            let has_points = lane(lanes, state.envelope_target).is_some_and(|l| !l.envelope.is_empty());
            if ui
                .add_enabled(has_points, Button::new("Clear"))
                .hint("Remove the points of this envelope")
                .clicked()
            {
                actions.push(Action::ClearAutomation(owner, Some(state.envelope_target)));
            }
        });
    });

    let lane_rect = Rect::from_min_max(
        Pos2::new(rect.left() + KEY_WIDTH, header.bottom() + 4.0),
        rect.max - Vec2::new(0.0, 2.0),
    );
    let Some(info) = controller.target_info(track, state.envelope_target) else {
        return;
    };
    let axis = TimeAxis {
        left: lane_rect.left(),
        scroll: state.scroll,
        points_per_tick: f64::from(state.zoom) / f64::from(TICKS_PER_QUARTER),
    };
    let points = lane(lanes, info.target).map_or(&[][..], |l| l.envelope.points());
    let edit = LaneEdit {
        owner,
        target: info.target,
        points,
        scale: info.scale,
        overridden: false,
        color: Color32::from_rgb(255, 170, 60),
    };
    let signature = controller.settings().time_signature;
    let snap_state = (state.grid, state.snap);
    let snap = move |tick: f64| {
        let step = snap_state.0.ticks(signature).filter(|_| snap_state.1);
        match step {
            Some(step) => (tick / step).round() * step,
            None => tick.round(),
        }
        .clamp(0.0, length.max(1.0))
    };
    envelope::show_lane(
        ui,
        lane_rect,
        lane_rect,
        &axis,
        &edit,
        &snap,
        &mut state.lanes,
        actions,
    );
    play_line(ui, lane_rect, &axis, state.play);
    // The end of the clip content.
    let end = axis.x_of(length);
    if lane_rect.x_range().contains(end) {
        ui.painter_at(lane_rect).rect_filled(
            Rect::from_min_max(Pos2::new(end, lane_rect.top()), lane_rect.max),
            0.0,
            Color32::from_black_alpha(90),
        );
    }
}

/// Give the notes after a drag: moved in time and pitch, or with a new length.
fn moved_notes(notes: &[Note], drag: NoteDrag, clip_length: f64) -> Vec<Note> {
    notes
        .iter()
        .map(|note| match drag.kind {
            NoteDragKind::Move => Note {
                start: (note.start + drag.ticks).clamp(0.0, clip_length - 1.0),
                pitch: (i32::from(note.pitch) + drag.pitch).clamp(0, 127) as u8,
                ..*note
            },
            NoteDragKind::Length => Note {
                length: (note.length + drag.ticks).max(1.0),
                ..*note
            },
            NoteDragKind::Velocity => Note {
                velocity: (i32::from(note.velocity) + drag.velocity).clamp(1, 127) as u8,
                ..*note
            },
        })
        .collect()
}

/// Give `notes` with each note of `old` replaced by the note at the same index in `new`.
fn replace_notes(notes: &[Note], old: &[Note], new: &[Note]) -> Vec<Note> {
    let mut result: Vec<Note> = notes.iter().filter(|n| !old.contains(n)).copied().collect();
    result.extend_from_slice(new);
    result
}

/// Tell if a pitch is a black key.
fn is_black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(start: f64, length: f64, pitch: u8) -> Note {
        Note {
            start,
            length,
            pitch,
            velocity: 100,
            chance: sounder_model::FULL_CHANCE,
        }
    }

    #[test]
    fn move_drag_changes_time_and_pitch_in_clip_range() {
        let drag = NoteDrag {
            kind: NoteDragKind::Move,
            origin: Pos2::ZERO,
            ticks: 480.0,
            pitch: -2,
            velocity: 0,
        };
        let moved = moved_notes(
            &[note(0.0, 240.0, 60), note(3_700.0, 100.0, 1)],
            drag,
            3_840.0,
        );
        assert_eq!(moved[0], note(480.0, 240.0, 58));
        assert_eq!(moved[1].start, 3_839.0, "a note stays inside the clip");
        assert_eq!(moved[1].pitch, 0);
    }

    #[test]
    fn length_drag_keeps_at_least_one_tick() {
        let drag = NoteDrag {
            kind: NoteDragKind::Length,
            origin: Pos2::ZERO,
            ticks: -500.0,
            pitch: 0,
            velocity: 0,
        };
        assert_eq!(
            moved_notes(&[note(0.0, 240.0, 60)], drag, 3_840.0)[0].length,
            1.0
        );
    }

    #[test]
    fn replace_notes_swaps_selected_notes() {
        let all = [note(0.0, 10.0, 60), note(10.0, 10.0, 62)];
        let result = replace_notes(&all, &all[1..], &[note(20.0, 10.0, 64)]);
        assert_eq!(result, [note(0.0, 10.0, 60), note(20.0, 10.0, 64)]);
    }

    #[test]
    fn grid_maps_pitches_to_rows() {
        let grid = Grid {
            rect: Rect::from_min_size(Pos2::new(0.0, 100.0), Vec2::new(400.0, 300.0)),
            axis: TimeAxis {
                left: 0.0,
                scroll: 0.0,
                points_per_tick: 0.1,
            },
            pitch_scroll: 600.0,
            rows: Rows::new(|_| true),
        };
        let y = grid.y_of(60).unwrap();
        assert_eq!(grid.pitch_at(y + 1.0), 60);
        assert_eq!(grid.pitch_at(y + ROW - 1.0), 60);
        assert_eq!(grid.pitch_at(y - 1.0), 61);
        assert!(is_black(61) && !is_black(60));
    }

    #[test]
    fn folded_rows_hide_other_pitches() {
        let rows = Rows::new(|p| Scale::MajorPentatonic.contains(0, p) && (60..72).contains(&p));
        assert_eq!(rows.pitches, [69, 67, 64, 62, 60]);
        assert_eq!(rows.index[64], Some(2));
        assert_eq!(rows.index[65], None);
        assert_eq!(rows.nearest(65), 2, "the nearest visible row is E (64)");
        let all = Rows::new(|_| false);
        assert_eq!(all.pitches.len(), 128, "an empty fold shows all rows");
    }

    #[test]
    fn ghost_notes_keep_their_timeline_places() {
        let clip = |notes: Vec<Note>, start: f64, length: f64, offset: f64| MidiArrangementClip {
            clip: std::sync::Arc::new(MidiClip::new(notes, 1_920.0, true)),
            start,
            length,
            offset,
        };
        // This clip starts at tick 3840 and shows its content from 0.
        let this = clip(Vec::new(), 3_840.0, 3_840.0, 0.0);
        // The other clip loops 1920 ticks of content from tick 0 for 3 bars.
        let other = clip(vec![note(160.0, 100.0, 60)], 0.0, 11_520.0, 0.0);
        let mut ghosts = Vec::new();
        place_ghosts(&this, &other, 1_920.0, &mut ghosts);
        // Repeats at 3840 + 160 = 4000: content tick 160 of this clip.
        assert_eq!(ghosts, [note(160.0, 100.0, 60)]);
    }

    #[test]
    fn snap_follows_grid_and_switch() {
        let mut state = ClipEditorUi::default();
        let signature = TimeSignature::default();
        assert_eq!(state.snapped(130.0, signature), 240.0);
        state.snap = false;
        assert_eq!(state.snapped(130.4, signature), 130.0);
        state.grid = EditGrid::Off;
        assert_eq!(state.new_length(signature), 240.0);
        state.new_note_length = Some(960.0);
        assert_eq!(state.new_length(signature), 960.0, "the last length wins");
    }

    #[test]
    fn edit_grid_has_triplets_and_thirty_seconds() {
        let signature = TimeSignature::default();
        assert_eq!(EditGrid::ThirtySecond.ticks(signature), Some(120.0));
        assert_eq!(EditGrid::EighthTriplet.ticks(signature), Some(320.0));
        assert_eq!(EditGrid::SixteenthTriplet.ticks(signature), Some(160.0));
        assert_eq!(EditGrid::Bar.ticks(signature), Some(3_840.0));
        assert_eq!(EditGrid::Off.ticks(signature), None);
    }

    #[test]
    fn velocity_drag_changes_velocity_in_range() {
        let drag = NoteDrag {
            kind: NoteDragKind::Velocity,
            origin: Pos2::ZERO,
            ticks: 0.0,
            pitch: 0,
            velocity: 40,
        };
        let moved = moved_notes(&[note(0.0, 240.0, 60)], drag, 3_840.0);
        assert_eq!(moved[0].velocity, 127);
        assert_eq!(moved[0].start, 0.0);
    }

    #[test]
    fn views_are_kept_for_each_clip() {
        let mut state = ClipEditorUi::default();
        let first = ClipRef::Slot(TrackId(1), 0);
        state.zoom = 33.0;
        state.scroll = 960.0;
        state.remember_view(first);
        state.zoom = 80.0;
        assert!(state.restore_view(first));
        assert_eq!((state.zoom, state.scroll), (33.0, 960.0));
        for scene in 1..=MAX_VIEWS {
            state.remember_view(ClipRef::Slot(TrackId(1), scene));
        }
        assert_eq!(state.views.len(), MAX_VIEWS);
        assert!(!state.restore_view(first), "the oldest view goes away");
    }

    #[test]
    fn bars_and_beats_parse() {
        assert_eq!(parse_bars_beats("2", 4.0), Some(8.0));
        assert_eq!(parse_bars_beats("1.3", 4.0), Some(7.0));
        assert_eq!(parse_bars_beats("0.2", 4.0), Some(2.0));
        assert_eq!(parse_bars_beats("0.0", 4.0), None);
        assert_eq!(parse_bars_beats("x", 4.0), None);
    }
}
