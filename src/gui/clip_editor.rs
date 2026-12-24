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
//! - Grid: 1/32 to 1 bar, each also as triplets, or "Auto" (the step follows
//!   the zoom). Ctrl+wheel zooms the time, Ctrl+Shift+wheel (or Ctrl+Alt and
//!   a drag on the keys) changes the row height.
//! - A drag on an empty place, or a long press, draws a note (see [`pen`]): the
//!   drag sets its length. A double-click adds a note with the last velocity
//!   and length. Ctrl+Alt draws or adds a note without snap. A double-click on
//!   a note removes it.
//! - A click selects a note. Shift and a click add a note to the selection
//!   or remove it. Ctrl and a drag on an empty place select the notes in a
//!   box, Shift and a drag add them to the selection.
//! - The wheel, the bar at the right and a drag on the keys scroll the pitches
//!   (see [`pitch_view`]). On a drum track the keys show the pad names.
//! - A drag on a note moves the selected notes in time and in pitch (Shift
//!   keeps one axis, Ctrl copies). A drag at the right end of a note changes
//!   the length, at the left end the start. Alt and a drag change the velocity.
//! - The keys on the left and a click on a note play the note. A click on a
//!   key selects the notes of that pitch.
//! - The lane below the notes shows the velocities, the chances or the values
//!   of one controller (see [`super::control_lane`]). A drag on a bar sets the
//!   value of the note (and of the other selected notes). A drag on an empty
//!   place draws a line. The top edge of the lane changes its height.
//! - Draw mode: a click on an empty place adds a note, a drag paints notes
//!   on the grid, Shift and a drag draw one long note, a click on a note
//!   removes it.
//! - Scale: the rows of the scale notes are lighter, and notes outside the
//!   scale get an orange edge. Fold shows only the rows with notes, or only
//!   the rows of the scale.
//! - "Other clips" shows the notes of the other clips of the track in grey.
//!   A click on a grey note opens its clip.
//! - A right-click on a note opens the menu of the selected notes.
//! - Keys (see [`shortcuts`]): Delete, Ctrl+A, Ctrl+C, Ctrl+V, Ctrl+D, the
//!   arrows, Tab, Ctrl+U, Ctrl+Shift+U, Ctrl+E, Ctrl+Shift+E, 0 to 9, B and Esc.
//! - Step input ("Step"): the insert marker is a yellow band of one step.
//! - A note with a chance under 100 % has a dashed border.
//!
//! The edits apply when the mouse button is released. Each edit is one undo step.

mod edits;
mod midi_tools;
mod pen;
mod pitch_view;
mod tools;

use std::collections::VecDeque;

use eframe::egui::{
    self, Align2, Button, Color32, ComboBox, CursorIcon, DragValue, FontId, Id, Key, Modifiers,
    Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, Vec2, Vec2b,
};
use sounder_core::midi::{ControlKind, Scale};
use sounder_core::time::{MusicalPosition, TICKS_PER_QUARTER, TempoTimeline, TimeSignature};
use sounder_dsp::param::note_name;
use sounder_engine::{ChannelTarget, LaunchMode, TrackId};
use sounder_model::automation::lane;
use sounder_model::{
    AutomationOwner, AutomationTarget, ClipLaunch, FULL_CHANCE, MIN_CLIP_TICKS,
    MidiArrangementClip, MidiClip, Note, Project, Quantization, SlotClip, TimelineContent,
    quantize_notes,
};

use super::actions::Action;
use super::control_lane::{self, ControlDrag};
use super::edge_scroll::{self, in_view, shown_part};
use super::envelope::{self, LaneEdit, LaneState, TimeAxis};
use super::theme::{KEY_BLACK, KEY_WHITE, Palette, on_color};
use crate::controller::{ClipRef, Controller, TargetInfo};
use crate::gui::info::Hint;
use edits::NoteEdit;
use midi_tools::StepKeys;

/// The width of the keyboard column in points.
const KEY_WIDTH: f32 = 46.0;

/// The width of the keyboard column of a drum track: the names of the pads fit.
const PAD_KEY_WIDTH: f32 = 96.0;

/// The default height of one pitch row in points, and the limits of the vertical zoom.
const DEFAULT_ROW: f32 = 12.0;
const MIN_ROW: f32 = 6.0;
const MAX_ROW: f32 = 24.0;

/// From this row height, the key column names each white key and the notes show their pitch.
const LABEL_ROW: f32 = 14.0;

/// The smallest note width in points with the pitch name inside.
const LABEL_NOTE_WIDTH: f32 = 30.0;

/// The limits of the height of the lane under the notes in points.
const MIN_LANE_HEIGHT: f32 = 56.0;
const MAX_LANE_HEIGHT: f32 = 240.0;

/// The gap between the notes and the lane in points: the handle of the lane height.
const LANE_GAP: f32 = 5.0;

/// The smallest width of an "Auto" grid step in points.
const MIN_STEP_POINTS: f64 = 12.0;

/// The edge color of a note outside the scale.
const OUT_OF_SCALE: Color32 = Color32::from_rgb(255, 150, 40);

/// The height of the ruler with the bar numbers and the loop brace in points.
const RULER: f32 = 16.0;

/// The largest number of clips whose zoom and scroll the editor keeps.
const MAX_VIEWS: usize = 64;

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

/// The color of the notes of the other clips of the track.
const GHOST_COLOR: Color32 = Color32::from_gray(110);

/// The color of the notes of the clips of the other tracks.
const OTHER_TRACK_COLOR: Color32 = Color32::from_rgb(170, 120, 200);

/// The grid of the clip editor. The launch grid of the Session view is separate.
///
/// Each step also has a triplet form (the triplet switch of the editor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditGrid {
    Off,
    /// The step follows the zoom: the smallest step of at least
    /// [`MIN_STEP_POINTS`] points.
    Auto,
    Bar,
    Half,
    Quarter,
    Eighth,
    Sixteenth,
    ThirtySecond,
}

impl EditGrid {
    /// All grids, in the order of the menu.
    const ALL: [Self; 8] = [
        Self::Off,
        Self::Auto,
        Self::Bar,
        Self::Half,
        Self::Quarter,
        Self::Eighth,
        Self::Sixteenth,
        Self::ThirtySecond,
    ];

    /// The fixed steps from the smallest to the largest.
    const STEPS: [Self; 6] = [
        Self::ThirtySecond,
        Self::Sixteenth,
        Self::Eighth,
        Self::Quarter,
        Self::Half,
        Self::Bar,
    ];

    /// The step of a fixed grid in ticks (without triplets), or `None` for `Off` and `Auto`.
    fn fixed_ticks(self, signature: TimeSignature) -> Option<f64> {
        let quarter = f64::from(TICKS_PER_QUARTER);
        match self {
            Self::Off | Self::Auto => None,
            Self::Bar => Some(f64::from(signature.ticks_per_bar())),
            Self::Half => Some(quarter * 2.0),
            Self::Quarter => Some(quarter),
            Self::Eighth => Some(quarter / 2.0),
            Self::Sixteenth => Some(quarter / 4.0),
            Self::ThirtySecond => Some(quarter / 8.0),
        }
    }

    /// The fixed step that "Auto" uses at a zoom of `points_per_tick`.
    fn auto(points_per_tick: f64, triplet: bool) -> Self {
        let factor = if triplet { 2.0 / 3.0 } else { 1.0 };
        // The bar is the last choice: its length in 4/4 is enough to choose.
        let signature = TimeSignature::default();
        Self::STEPS
            .into_iter()
            .find(|step| {
                step.fixed_ticks(signature)
                    .is_some_and(|ticks| ticks * factor * points_per_tick >= MIN_STEP_POINTS)
            })
            .unwrap_or(Self::Bar)
    }

    /// The grid step in ticks, or `None` without a grid. "Auto" uses the
    /// zoom in `points_per_tick`.
    fn ticks(self, signature: TimeSignature, triplet: bool, points_per_tick: f64) -> Option<f64> {
        let fixed = match self {
            Self::Off => return None,
            Self::Auto => Self::auto(points_per_tick, triplet),
            fixed => fixed,
        };
        let ticks = fixed.fixed_ticks(signature)?;
        Some(if triplet { ticks * 2.0 / 3.0 } else { ticks })
    }

    /// The name in the menu. `auto` is the step that "Auto" uses now.
    fn label(self, auto: Self, triplet: bool) -> String {
        let name = |grid: Self| match grid {
            Self::Off => "Off",
            Self::Auto => "Auto",
            Self::Bar => "1 bar",
            Self::Half => "1/2",
            Self::Quarter => "1/4",
            Self::Eighth => "1/8",
            Self::Sixteenth => "1/16",
            Self::ThirtySecond => "1/32",
        };
        let t = if triplet { "T" } else { "" };
        match self {
            Self::Off => "Off".to_owned(),
            Self::Auto => format!("Auto ({}{t})", name(auto)),
            grid => format!("{}{t}", name(grid)),
        }
    }
}

/// The zoom and the scroll of the piano roll for one clip.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ViewPlace {
    zoom: f32,
    scroll: f64,
    pitch_scroll: f32,
    row: f32,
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
    /// The note chances.
    Chance,
    /// The values of one controller.
    Control(ControlKind),
}

/// What a drag on a note changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteDragKind {
    Move,
    Length,
    /// A drag of the left end: the start changes, the end stays.
    Start,
    /// Alt and a drag: the velocity.
    Velocity,
}

/// A place in the notes that stays there when the view scrolls: a tick, and a height in
/// points from the top of the first row.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Place {
    tick: f64,
    y: f32,
}

/// A drag on notes that is in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
struct NoteDrag {
    kind: NoteDragKind,
    /// The place of the press.
    origin: Place,
    /// The change in ticks (snapped), in semitones and in velocity.
    ticks: f64,
    pitch: i32,
    velocity: i32,
    /// Tells if the drag copies the notes (Ctrl and a drag).
    copy: bool,
}

/// A press on the key column. The key under the pointer sounds until the
/// release, also while the drag scrolls the rows.
#[derive(Debug, Clone, Copy, PartialEq)]
struct KeyPress {
    pitch: u8,
    /// The height of the pointer and the vertical scroll at the press.
    from: f32,
    scroll: f32,
}

/// A drag in the note value lane (velocity or chance).
#[derive(Debug, Clone, Copy, PartialEq)]
enum ValueDrag {
    /// The bar of one note: the note and the new value.
    Bar(Note, u8),
    /// A line from the tick and the height of the drag start to the pointer. With
    /// `selected`, only the selected notes change.
    Line {
        from: (f64, f32),
        to: Pos2,
        selected: bool,
    },
}

/// The state of the clip editor.
pub struct ClipEditorUi {
    /// The clip in the editor.
    clip: Option<ClipRef>,
    /// The bar lines of the clip: the time signatures of the tempo map over a
    /// timeline clip, or one time signature for a slot clip.
    meter: Meter,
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
    /// Tells if the grid uses triplet steps.
    triplet: bool,
    /// The height of one pitch row in points.
    row: f32,
    snap: bool,
    /// The quantization strength from 0 to 1.
    strength: f32,
    /// Tells if the quantization also moves the note ends.
    ends: bool,
    selection: Vec<Note>,
    drag: Option<NoteDrag>,
    /// The start of a box selection.
    area_select: Option<Place>,
    /// The note that a press on a free place draws.
    pen: Option<pen::Pen>,
    /// Tells if Escape ended the work of this press: the rest of it does nothing.
    press_done: bool,
    /// A press on the keys.
    key_press: Option<KeyPress>,
    /// The place of the pointer in the handle of the scroll bar during a drag.
    bar_grab: Option<f32>,
    /// The width of the key column at the left of the notes in points, and of
    /// the scroll bar at the right.
    margins: [f32; 2],
    /// A drag in the velocity or the chance lane.
    value_drag: Option<ValueDrag>,
    /// The lane height during a drag of its top edge.
    lane_drag: Option<f32>,
    /// Tells if the quantize settings window is open.
    quantize_window: bool,
    /// The insert position for a paste, in ticks from the clip start.
    insert: f64,
    clipboard: Vec<Note>,
    /// The note that plays for the user now (track, pitch).
    preview: Option<(TrackId, u8)>,
    /// The parameter of the clip envelope editor.
    envelope_target: AutomationTarget,
    /// The description of this parameter for a channel, and the project revision
    /// that it is from.
    envelope_info: Option<(u64, ChannelTarget, TargetInfo)>,
    /// The clip of the envelope editor, to select an envelope with points for a new clip.
    envelope_clip: Option<ClipRef>,
    lanes: LaneState,
    /// Tells if the scale rows are lighter, and the root note and the scale.
    scale_on: bool,
    root: u8,
    scale: Scale,
    fold: Fold,
    /// The fold of the last frame: a new fold shows the notes again.
    shown_fold: Fold,
    /// The quantization swing from 0 to 1.
    swing: f32,
    /// Tells if a click adds a note and a drag paints notes.
    draw: bool,
    /// The notes of a paint drag in draw mode.
    painted: Vec<Note>,
    /// Tells if the paint drag draws one long note (Shift and a drag).
    stretch: bool,
    /// Tells if the notes of the other clips of the track show.
    ghosts: bool,
    lane: Lane,
    /// The controller number of the "CC" lane choice.
    cc: u8,
    /// The key of the "Key pressure" lane choice (polyphonic aftertouch).
    pressure_key: u8,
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
    /// Tells if the computer keyboard piano is on: then the editor leaves the letter keys.
    piano: bool,
    /// The middle of the first octave of the computer keyboard piano.
    keys_pitch: u8,
    /// The values of the transform tools.
    tools: midi_tools::ToolSettings,
    /// The "Generate…" window.
    generate: midi_tools::GenerateUi,
    /// Tells if the step input is on.
    step_input: bool,
    /// The number of the last step event that the editor read.
    step_seen: u64,
    /// The keys that are down during the step input.
    step_held: Vec<u8>,
    /// The notes of the next step (pitch and velocity).
    step_chord: Vec<(u8, u8)>,
    /// The loop start during a drag of the loop brace.
    loop_start_drag: Option<f64>,
    /// The snapped tick of the press of a drag of the full loop brace.
    brace_origin: f64,
    /// Tells if "Follow" waits after a drag until the play position is in the view again.
    follow_waits: bool,
    /// Tells if the notes of the clips of the other tracks show in grey.
    other_tracks: bool,
    /// The ghost notes of the last frame and what they depend on: the clip,
    /// the project revision and the two ghost switches.
    ghost_cache: Option<(GhostKey, std::sync::Arc<Vec<Ghost>>)>,
    /// Tells if new notes snap to the scale.
    scale_snap: bool,
    /// A quantize that the command palette asks for: it runs in the next frame.
    quantize_request: bool,
    /// A short result of the last edit for a toast, for example "Quantize: 12 notes moved".
    message: Option<String>,
    /// The rectangle of the notes in the last frame, for the window tests.
    #[cfg(test)]
    pub(super) notes_rect: Option<Rect>,
}

/// A command of the clip editor that the command palette can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorCommand {
    /// Quantize the selected notes, or all notes.
    Quantize,
    /// Open the quantize settings.
    QuantizeSettings,
    /// Turn the step input on or off.
    StepInput,
    /// Turn the draw mode on or off.
    Draw,
    /// Open the "Generate…" window.
    Generate,
}

impl Default for ClipEditorUi {
    fn default() -> Self {
        Self {
            clip: None,
            meter: Meter::default(),
            shown: None,
            zoom: DEFAULT_ZOOM,
            scroll: 0.0,
            pitch_scroll: 0.0,
            views: VecDeque::new(),
            grid: EditGrid::Auto,
            triplet: false,
            row: DEFAULT_ROW,
            snap: true,
            strength: 1.0,
            ends: false,
            selection: Vec::new(),
            drag: None,
            area_select: None,
            pen: None,
            press_done: false,
            key_press: None,
            bar_grab: None,
            margins: [KEY_WIDTH, 0.0],
            value_drag: None,
            lane_drag: None,
            quantize_window: false,
            insert: 0.0,
            clipboard: Vec::new(),
            preview: None,
            envelope_target: AutomationTarget::Volume,
            envelope_info: None,
            envelope_clip: None,
            lanes: LaneState::default(),
            scale_on: false,
            root: 0,
            scale: Scale::Major,
            fold: Fold::All,
            shown_fold: Fold::All,
            swing: 0.0,
            draw: false,
            painted: Vec::new(),
            stretch: false,
            ghosts: true,
            lane: Lane::Velocity,
            cc: 74,
            pressure_key: 60,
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
            piano: false,
            keys_pitch: DEFAULT_PITCH,
            tools: midi_tools::ToolSettings::default(),
            generate: midi_tools::GenerateUi::default(),
            step_input: false,
            step_seen: 0,
            step_held: Vec::new(),
            step_chord: Vec::new(),
            loop_start_drag: None,
            brace_origin: 0.0,
            follow_waits: false,
            other_tracks: false,
            ghost_cache: None,
            scale_snap: false,
            quantize_request: false,
            message: None,
            #[cfg(test)]
            notes_rect: None,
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

    /// Show the envelope of `target` if the editor shows the clip `owner`.
    pub fn show_envelope_of(&mut self, owner: AutomationOwner, target: AutomationTarget) {
        let shown = match (owner, self.clip) {
            (AutomationOwner::Slot(track, scene), Some(clip)) => {
                clip == ClipRef::Slot(track, scene)
            }
            (AutomationOwner::Clip(_, id), Some(clip)) => clip == ClipRef::Timeline(id),
            _ => false,
        };
        if shown {
            self.envelope_target = target;
        }
    }

    /// Give the description of the parameter of the clip envelope editor. A
    /// parameter that `channel` does not have becomes the volume.
    ///
    /// The description of a plugin parameter reads the full parameter list: it is
    /// made again only after a change of the project or of the parameter.
    fn envelope_info(
        &mut self,
        controller: &Controller,
        channel: ChannelTarget,
    ) -> Option<TargetInfo> {
        let revision = controller.project().revision();
        let known = self.envelope_info.as_ref().filter(|(of, at, info)| {
            (*of, *at, info.target) == (revision, channel, self.envelope_target)
        });
        if known.is_none() {
            let info = controller
                .target_info(channel, self.envelope_target)
                .or_else(|| controller.target_info(channel, AutomationTarget::Volume))?;
            self.envelope_target = info.target;
            self.envelope_info = Some((revision, channel, info));
        }
        self.envelope_info.as_ref().map(|(_, _, info)| info.clone())
    }

    /// Tell the editor if the computer keyboard piano is on, and the note of
    /// its A key: a new clip shows the notes of the keys.
    pub fn set_piano(&mut self, on: bool, lowest: u8) {
        self.piano = on;
        self.keys_pitch = (lowest + 6).min(127);
    }

    /// Tell if the editor shows a clip and has the keys. Then the global
    /// shortcuts leave [`OWN_KEYS`] to the editor.
    pub fn takes_keys(&self) -> bool {
        self.focused && self.clip.is_some()
    }

    /// The clip in the editor, or `None`.
    pub fn clip(&self) -> Option<ClipRef> {
        self.clip
    }

    /// The name of the tool that changes what a click does, for the status
    /// bar: "Step input" or "Draw". `None` for the normal tool.
    pub fn tool(&self) -> Option<&'static str> {
        if self.clip.is_none() {
            None
        } else if self.step_input {
            Some("Step input")
        } else if self.draw {
            Some("Draw")
        } else {
            None
        }
    }

    /// Run a command of the command palette.
    pub fn run(&mut self, command: EditorCommand) {
        match command {
            EditorCommand::Quantize => self.quantize_request = true,
            EditorCommand::QuantizeSettings => self.quantize_window = true,
            EditorCommand::StepInput => self.step_input = !self.step_input,
            EditorCommand::Draw => self.draw = !self.draw,
            EditorCommand::Generate => self.generate.open = true,
        }
    }

    /// Give the result of the last edit once, for a toast.
    pub fn take_message(&mut self) -> Option<String> {
        self.message.take()
    }

    /// The vertical scroll and the row height of the piano roll in points, for the window tests.
    #[cfg(test)]
    pub(super) fn pitch_view(&self) -> (f32, f32) {
        (self.pitch_scroll, self.row)
    }

    /// The place of `tick` in the middle of the row of `pitch`, for the window
    /// tests. All rows must show.
    #[cfg(test)]
    pub(super) fn note_point(&self, tick: f64, pitch: u8) -> Pos2 {
        let rect = self.notes_rect.expect("the piano roll shows");
        let row = f32::from(127 - pitch) + 0.5;
        Pos2::new(
            rect.left() + ((tick - self.scroll) * self.points_per_tick()) as f32,
            rect.top() + row * self.row - self.pitch_scroll,
        )
    }

    /// The selected notes, for the window tests.
    #[cfg(test)]
    pub(super) fn selected(&self) -> &[Note] {
        &self.selection
    }

    /// The time zoom and the first tick of the view, for the window tests.
    #[cfg(test)]
    pub(super) fn time_view(&self) -> (f32, f64) {
        (self.zoom, self.scroll)
    }

    /// Set the time zoom and the first tick of the view, for the window tests.
    #[cfg(test)]
    pub(super) fn set_time_view(&mut self, (zoom, scroll): (f32, f64)) {
        (self.zoom, self.scroll) = (zoom, scroll);
    }

    /// The zoom in points for one tick.
    fn points_per_tick(&self) -> f64 {
        f64::from(self.zoom) / f64::from(TICKS_PER_QUARTER)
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
            row: self.row,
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
        self.row = place.row;
        true
    }

    /// The grid step in ticks, or `None` without a grid.
    fn step(&self, signature: TimeSignature) -> Option<f64> {
        self.grid
            .ticks(signature, self.triplet, self.points_per_tick())
    }

    /// The snapped grid step in ticks: `None` without a grid or without snap.
    fn snap_step(&self, signature: TimeSignature) -> Option<f64> {
        self.step(signature).filter(|_| self.snap)
    }

    /// Change the row height to `row` points. The pitch at `anchor` (a
    /// distance from the top of the notes in points) stays in place.
    fn set_row(&mut self, row: f32, anchor: f32, rows: usize, visible: f32) {
        let row = row.clamp(MIN_ROW, MAX_ROW);
        let place = (anchor + self.pitch_scroll) / self.row;
        self.row = row;
        let max = (rows as f32 * row - visible).max(0.0);
        self.pitch_scroll = (place * row - anchor).clamp(0.0, max);
    }

    /// Give `tick` on the grid (the nearest step) if the snap is on. The grid
    /// counts from the bar line of the time signature at `tick`.
    fn snapped(&self, tick: f64, signature: TimeSignature) -> f64 {
        if !self.snap {
            return tick.round();
        }
        let (origin, signature) = self.meter.at(tick).unwrap_or((0.0, signature));
        let Some(step) = self.step(signature) else {
            return tick.round();
        };
        let line = origin + snap_tick(tick - origin, Some(step));
        match self.meter.next_change(tick) {
            Some(next) if line > next || next - tick < (tick - line).abs() => next,
            _ => line,
        }
    }

    /// The first tick of the grid cell at `tick`, or `tick` without a snap.
    fn cell_start(&self, tick: f64, signature: TimeSignature) -> f64 {
        let (origin, signature) = self.meter.at(tick).unwrap_or((0.0, signature));
        let start = match self.snap_step(signature) {
            Some(step) => origin + ((tick - origin) / step + 1e-6).floor() * step,
            None => tick.round(),
        };
        start.max(0.0)
    }

    /// The length of a new note: the last length that the user set, else one
    /// grid step, or a sixteenth note without a grid.
    fn new_length(&self, signature: TimeSignature) -> f64 {
        self.new_note_length
            .unwrap_or_else(|| self.move_step(signature))
    }

    /// Tell if a move of notes in the view `rect` goes more in time than in pitch: with
    /// Shift it keeps this axis.
    fn moves_in_time(&self, drag: NoteDrag, pointer: Pos2, rect: Rect) -> bool {
        let x = f64::from(pointer.x - rect.left())
            + (self.scroll - drag.origin.tick) * self.points_per_tick();
        let y = pointer.y - rect.top() + self.pitch_scroll - drag.origin.y;
        x.abs() >= f64::from(y.abs())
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

    /// The pitch of a new note: the nearest note of the scale when "Snap to
    /// the scale" is on.
    fn entry_pitch(&self, pitch: u8) -> u8 {
        if self.scale_on && self.scale_snap {
            self.scale.snap(self.root, pitch)
        } else {
            pitch
        }
    }

    /// Tell if a pitch is in the scale, or `None` without the scale highlight.
    fn in_scale(&self, pitch: u8) -> Option<bool> {
        self.scale_on.then(|| self.scale.contains(self.root, pitch))
    }
}

/// The time signatures over a clip, in ticks from the clip start.
#[derive(Debug, Clone, Default, PartialEq)]
struct Meter {
    /// Each part: its first tick, the tick of its bar origin and its time
    /// signature. The first part starts at 0. Empty: the project time
    /// signature from tick 0.
    parts: Vec<(f64, f64, TimeSignature)>,
}

impl Meter {
    /// The time signatures of `timeline` over a clip from `start` for `length` ticks.
    fn of(timeline: &TempoTimeline, start: f64, length: f64) -> Self {
        let first = timeline.state_at(start);
        let parts = std::iter::once((0.0, first.bar_origin - start, first.signature))
            .chain(
                timeline
                    .changes()
                    .iter()
                    .filter(|c| c.tick > start && c.tick < start + length)
                    .filter(|c| c.state.bar_origin == c.tick)
                    .map(|c| (c.tick - start, c.tick - start, c.state.signature)),
            )
            .collect();
        Self { parts }
    }

    /// The bar origin and the time signature at `tick`, or `None` without parts.
    fn at(&self, tick: f64) -> Option<(f64, TimeSignature)> {
        self.parts
            .iter()
            .take_while(|p| p.0 <= tick)
            .last()
            .or(self.parts.first())
            .map(|p| (p.1, p.2))
    }

    /// The tick of the next time signature change after `tick`.
    fn next_change(&self, tick: f64) -> Option<f64> {
        self.parts.iter().map(|p| p.0).find(|&from| from > tick)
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
    /// The height of one row in points.
    row: f32,
}

impl Grid {
    /// The top of the row of a row index.
    fn row_y(&self, row: usize) -> f32 {
        self.rect.top() + row as f32 * self.row - self.pitch_scroll
    }

    /// The top of the row of a pitch, or `None` if the fold hides the pitch.
    fn y_of(&self, pitch: u8) -> Option<f32> {
        self.rows.index[usize::from(pitch.min(127))].map(|row| self.row_y(row))
    }

    /// Give the place at a point of the screen.
    fn place_at(&self, at: Pos2) -> Place {
        Place {
            tick: self.axis.tick_of(at.x),
            y: at.y - self.rect.top() + self.pitch_scroll,
        }
    }

    /// Give the point of a place on the screen, also out of the view.
    fn pos_of(&self, place: Place) -> Pos2 {
        let y = self.rect.top() + place.y - self.pitch_scroll;
        Pos2::new(self.axis.x_of(place.tick), y)
    }

    /// The tick of a drag with the pointer at `pointer`: past an edge, the tick of the edge.
    fn drag_tick(&self, pointer: Pos2) -> f64 {
        self.axis.tick_of(in_view(self.rect, pointer).x)
    }

    fn pitch_at(&self, y: f32) -> u8 {
        let row = ((y - self.rect.top() + self.pitch_scroll) / self.row).floor();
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
            Pos2::new(right, top + self.row - 1.0),
        ))
    }
}

/// The text of the editor without a clip.
const EMPTY_TEXT: &str = "No clip. Click a clip name in a slot or on the timeline to edit it here. \
     To make a MIDI clip, click \"+ 4 bars\" in an empty slot, or double-click an empty place of a MIDI track row. \
     Ctrl+Shift+T adds a MIDI track. Ctrl+Shift+P finds any command.";

/// The hint in the notes of a clip without notes.
const EMPTY_CLIP_TEXT: &str =
    "Press and drag to draw a note. Double-click adds one. Ctrl+drag selects.";

/// Show the clip editor. Add the actions of the user to `actions`.
///
/// `follow` is the "Follow" setting of the Arrangement view. With
/// `play_steps`, a click on a step of the step view plays the pad.
/// `lane_height` is the height of the lane under the notes in points: a drag
/// of the lane edge changes it.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    follow: &mut bool,
    play_steps: bool,
    lane_height: &mut f32,
    actions: &mut Vec<Action>,
) {
    let Some((clip, track)) = state
        .clip
        .and_then(|c| Some((c, clip_track(controller, c)?)))
    else {
        state.clip = None;
        state.quantize_request = false;
        ui.weak(EMPTY_TEXT);
        return;
    };
    state.play = controller.clip_play_position(clip);
    header(ui, controller, state, clip, track, follow, actions);
    super::line_light::separator(ui);
    let midi = controller.midi_clip(clip);
    state.meter = match (clip, &midi) {
        (ClipRef::Timeline(id), Some((_, midi))) => controller
            .project()
            .clip(id)
            .map(|(_, c)| Meter::of(&controller.tempo_timeline_48k(), c.start(), midi.length()))
            .unwrap_or_default(),
        _ => Meter::default(),
    };
    let signature = state
        .meter
        .at(0.0)
        .map_or(controller.settings().time_signature, |m| m.1);
    let slot = match clip {
        ClipRef::Slot(track, scene) => controller.project().slot(track, scene),
        ClipRef::Timeline(_) => None,
    };
    if midi.is_none() && slot.is_none() {
        if let ClipRef::Timeline(id) = clip {
            // The labelled panel of the clip at the left, the warp view at the
            // right, the clip envelopes under the warp view.
            let area = ui.available_rect_before_wrap();
            let (panel, mut view) = split_panel(area);
            ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                super::audio_panel::show(ui, controller, clip, actions);
            });
            let envelopes = state.show_envelope.then(|| {
                let top = (view.bottom() - ENVELOPE_HEIGHT).max(view.top() + view.height() / 2.0);
                let rect = Rect::from_min_max(Pos2::new(view.left(), top), view.max);
                view.max.y = top;
                rect
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(view), |ui| {
                super::warp_view::show(ui, controller, &mut state.warp, id, actions);
            });
            if let Some(rect) = envelopes {
                let length = timeline_clip_length(controller, id);
                clip_envelopes(
                    ui,
                    controller,
                    state,
                    AutomationOwner::Clip(track, id),
                    length,
                    rect,
                    actions,
                );
            }
        }
        return;
    }

    // The editor shows the project scale.
    let project_scale = controller.project().song().scale;
    state.scale_on = project_scale.is_some();
    if let Some(scale) = project_scale {
        state.root = scale.root;
        state.scale = scale.scale;
    }
    if let Some((_, midi)) = &midi {
        if std::mem::take(&mut state.quantize_request) {
            quantize_selection(state, clip, midi, signature, actions);
        }
        tools::toolbar(ui, state, clip, midi, signature, actions);
        tools::quantize_window(ui, controller, state, clip, midi, signature, actions);
        midi_tools::generate_window(ui, controller, state, clip, midi, actions);
        let step = state.new_length(signature);
        midi_tools::step_input(controller, state, clip, track, midi, step, actions);
        super::line_light::separator(ui);
    }

    if let Some((_, midi)) = &midi
        && controller.pad_notes(track).is_some()
    {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut state.drum_piano_roll, false, "Steps");
            ui.selectable_value(&mut state.drum_piano_roll, true, "Piano roll");
            super::line_light::separator(ui);
            super::devices::drum_owner(ui, controller, track);
            playing_clip(ui, controller, clip, track, actions);
        });
        if !state.drum_piano_roll {
            let view = super::drums::StepView {
                clip,
                track,
                play: state.play,
                play_steps,
                bar: f64::from(signature.ticks_per_bar()),
                follow: *follow,
            };
            super::drums::step_view(ui, controller, &view, midi, actions);
            return;
        }
    }

    let mut area = ui.available_rect_before_wrap();
    let pads = pad_names(controller, track);
    state.margins = match (&midi, pads.is_empty()) {
        (Some(_), true) => [KEY_WIDTH, pitch_view::BAR_WIDTH],
        (Some(_), false) => [PAD_KEY_WIDTH, pitch_view::BAR_WIDTH],
        (None, _) => [KEY_WIDTH, 0.0],
    };
    let [keys_width, bar_width] = state.margins;
    if midi.is_none() {
        // The audio clip of a slot: the labelled panel at the left, the clip
        // envelopes at the right.
        let (panel, rest) = split_panel(area);
        ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
            super::audio_panel::show(ui, controller, clip, actions);
        });
        area = rest;
    }
    let timeline = matches!(clip, ClipRef::Timeline(_));
    let envelope_height = if (slot.is_some() && (midi.is_none() || state.show_envelope))
        || (timeline && state.show_envelope)
    {
        ENVELOPE_HEIGHT
    } else {
        0.0
    };
    let notes_bottom = area.bottom() - envelope_height;
    match &midi {
        Some((_, midi)) => {
            let ruler_rect = Rect::from_min_max(
                Pos2::new(area.left() + keys_width, area.top()),
                Pos2::new(area.right() - bar_width, area.top() + RULER),
            );
            // The lane takes at most half of the room under the ruler.
            let room = notes_bottom - ruler_rect.bottom();
            let height = state
                .lane_drag
                .unwrap_or(*lane_height)
                .clamp(MIN_LANE_HEIGHT, MAX_LANE_HEIGHT)
                .min(room / 2.0);
            let grid_rect = Rect::from_min_max(
                Pos2::new(ruler_rect.left(), ruler_rect.bottom()),
                Pos2::new(ruler_rect.right(), notes_bottom - height - LANE_GAP),
            );
            let lane_rect = Rect::from_min_max(
                Pos2::new(grid_rect.left(), grid_rect.bottom() + LANE_GAP),
                Pos2::new(grid_rect.right(), notes_bottom),
            );
            #[cfg(test)]
            {
                state.notes_rect = Some(grid_rect);
            }
            let rows = state.rows(midi);
            if state.shown != Some(clip) {
                if let Some(old) = state.shown {
                    state.remember_view(old);
                }
                if !state.restore_view(clip) {
                    pitch_view::center(state, midi, &pads, &rows, grid_rect.height());
                    fit_time(state, midi, grid_rect.width());
                }
                state.shown_fold = state.fold;
                state.shown = Some(clip);
                state.length_drag = None;
                state.follow_waits = false;
            }
            if std::mem::replace(&mut state.shown_fold, state.fold) != state.fold {
                pitch_view::center(state, midi, &pads, &rows, grid_rect.height());
            }
            state.selection.retain(|n| midi.notes().contains(n));
            let response = ui.allocate_rect(
                Rect::from_min_max(area.min, Pos2::new(area.right(), notes_bottom)),
                Sense::hover(),
            );
            handle_wheel(ui, &response, state, grid_rect, rows.pitches.len());
            pitch_view::clamp(state, rows.pitches.len(), grid_rect.height());
            let axes = drag_axes(ui, state, grid_rect);
            scroll_at_edges(
                ui,
                state,
                axes,
                grid_rect,
                (midi.length(), rows.pitches.len()),
            );
            // The drop stays in the view, as in the Arrangement.
            state.follow_waits = (state.follow_waits || axes.x)
                && (state.play)
                    .is_some_and(|play| !shows_play(state, play, midi.length(), grid_rect.width()));
            let bar_rect = Rect::from_min_max(
                grid_rect.right_top(),
                Pos2::new(area.right(), grid_rect.bottom()),
            );
            pitch_view::bar(ui, bar_rect, state, rows.pitches.len());
            // A page does not turn under a press: a note that the user draws
            // would get longer.
            if *follow
                && !state.follow_waits
                && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released())
                && let Some(play) = state.play
            {
                follow_play(state, play, midi.length(), grid_rect.width());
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
                row: state.row,
            };
            ruler(
                ui, ruler_rect, &grid.axis, midi, signature, state, clip, actions,
            );
            // The notes of all other clips change only with the project.
            let key = (
                clip,
                controller.project().revision(),
                state.ghosts,
                state.other_tracks,
            );
            let ghosts = match &state.ghost_cache {
                Some((cached, ghosts)) if *cached == key => std::sync::Arc::clone(ghosts),
                _ => {
                    let ghosts = std::sync::Arc::new(ghost_notes(
                        controller,
                        clip,
                        midi,
                        state.ghosts,
                        state.other_tracks,
                    ));
                    state.ghost_cache = Some((key, std::sync::Arc::clone(&ghosts)));
                    ghosts
                }
            };
            lane_edge(ui, grid_rect, lane_rect, state, lane_height);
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
            let lit = super::drums::lights(ui, controller, track);
            let column = keys(ui, &grid, (&pads, lit), state, &mut pressed);
            if let Some(pitch) = column.select {
                select_pitch(state, midi, pitch, ui.input(|i| i.modifiers.shift));
            }
            if column.zoom != 0.0 {
                let anchor = column.anchor - grid_rect.top();
                let row = state.row + column.zoom * 0.1;
                state.set_row(row, anchor, grid.rows.pitches.len(), grid_rect.height());
            }
            tools::lane_buttons(ui, lane_rect, state, midi);
            match state.lane {
                Lane::Velocity => value_lane(
                    ui,
                    lane_rect,
                    &grid,
                    midi,
                    state,
                    clip,
                    NoteValue::Velocity,
                    actions,
                ),
                Lane::Chance => value_lane(
                    ui,
                    lane_rect,
                    &grid,
                    midi,
                    state,
                    clip,
                    NoteValue::Chance,
                    actions,
                ),
                Lane::Control(kind) => {
                    let step = state.snap_step(signature);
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
                "The clip envelopes of the slot are below.",
                FontId::proportional(13.0),
                ui.visuals().weak_text_color(),
            );
        }
    }

    if envelope_height > 0.0
        && let ClipRef::Timeline(id) = clip
    {
        let rect = Rect::from_min_max(Pos2::new(area.left(), notes_bottom), area.max);
        let length = timeline_clip_length(controller, id);
        clip_envelopes(
            ui,
            controller,
            state,
            AutomationOwner::Clip(track, id),
            length,
            rect,
            actions,
        );
    }
    if envelope_height > 0.0
        && let (Some(slot), ClipRef::Slot(track, scene)) = (slot, clip)
    {
        let rect = Rect::from_min_max(Pos2::new(area.left(), notes_bottom), area.max);
        let length = match &slot.clip {
            SlotClip::Midi(clip) => clip.length(),
            SlotClip::Audio(audio) => audio.content_ticks(controller.settings().tempo),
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

/// Give the length of a timeline clip in ticks at the project tempo: the
/// time axis of its clip envelopes.
fn timeline_clip_length(controller: &Controller, id: sounder_model::ClipId) -> f64 {
    controller
        .project()
        .clip(id)
        .map_or(0.0, |(_, clip)| clip.length(controller.settings().tempo))
}

/// Give the track of a clip, or `None` if the clip does not exist.
fn clip_track(controller: &Controller, clip: ClipRef) -> Option<TrackId> {
    match clip {
        ClipRef::Slot(track, scene) => controller.project().slot(track, scene).map(|_| track),
        ClipRef::Timeline(id) => controller.project().clip(id).map(|(track, _)| track),
    }
}

/// Give the clip that "Edit notes" opens for `track`: the `open` clip if it is
/// on the track, else the first timeline clip, else the first slot with a
/// clip. `None` if the track has no clip.
pub fn track_clip(project: &Project, track: TrackId, open: Option<ClipRef>) -> Option<ClipRef> {
    let on_track = |clip: ClipRef| match clip {
        ClipRef::Slot(t, scene) => t == track && project.slot(t, scene).is_some(),
        ClipRef::Timeline(id) => project.clip(id).is_some_and(|(t, _)| t == track),
    };
    if let Some(clip) = open.filter(|c| on_track(*c)) {
        return Some(clip);
    }
    let model = project.track(track)?;
    model
        .clips
        .first()
        .map(|c| ClipRef::Timeline(c.id))
        .or_else(|| {
            model
                .slots
                .iter()
                .position(Option::is_some)
                .map(|scene| ClipRef::Slot(track, scene))
        })
}

/// Give the track of the open clip and the clip name for the title row of the
/// detail area, or `None` if the editor shows no clip.
pub fn title(controller: &Controller, state: &ClipEditorUi) -> Option<(TrackId, String)> {
    let clip = state.clip?;
    Some((clip_track(controller, clip)?, clip_label(controller, clip)?))
}

/// Give the name of a clip, or the track and the place of a clip without a
/// name. `None` if the clip does not exist.
pub fn clip_label(controller: &Controller, clip: ClipRef) -> Option<String> {
    let track = clip_track(controller, clip)?;
    Some(
        controller
            .clip_name(clip)
            .filter(|n| !n.is_empty())
            .map_or_else(|| clip_title(controller, clip, track), str::to_owned),
    )
}

/// Give the title of a clip: the track name and the scene, or the track name
/// and the bar of the clip start, for example "Chords · scene 2".
fn clip_title(controller: &Controller, clip: ClipRef, track: TrackId) -> String {
    let track = controller.project().track(track);
    let name = track.map_or("", |t| t.name.as_str());
    format!("{name} · {}", clip_place(controller, clip))
}

/// Give the place of a clip: "scene 2", or "bar 5" for the bar of its start.
fn clip_place(controller: &Controller, clip: ClipRef) -> String {
    match clip {
        ClipRef::Slot(_, scene) => format!("scene {}", scene + 1),
        ClipRef::Timeline(id) => {
            let clip = controller.project().clip(id);
            let start = clip.map_or(0.0, |(_, c)| c.start());
            let bar = MusicalPosition::from_ticks(start, controller.settings().time_signature).bar;
            format!("bar {bar}")
        }
    }
}

/// Give the axes on which the drag of this frame scrolls the notes in `rect` at its edges.
/// A drag of a velocity, a chance or a curve has no axis.
fn drag_axes(ui: &Ui, state: &ClipEditorUi, rect: Rect) -> Vec2b {
    let time = Vec2b::new(true, false);
    if let Some(drag) = state.drag {
        return match drag.kind {
            NoteDragKind::Velocity => Vec2b::FALSE,
            NoteDragKind::Length | NoteDragKind::Start => time,
            // Shift keeps one axis.
            NoteDragKind::Move if ui.input(|i| i.modifiers.shift) => {
                let pointer = ui.ctx().pointer_latest_pos().unwrap_or(rect.center());
                let along = state.moves_in_time(drag, in_view(rect, pointer), rect);
                Vec2b::new(along, !along)
            }
            NoteDragKind::Move => Vec2b::TRUE,
        };
    }
    if state.area_select.is_some() {
        return Vec2b::TRUE;
    }
    let drags = state.pen.is_some_and(|pen| pen.sized)
        || !state.painted.is_empty()
        || matches!(state.value_drag, Some(ValueDrag::Line { .. }))
        || state.control_drag.is_some()
        || state.length_drag.is_some()
        || state.loop_start_drag.is_some()
        || state.lanes.drags_time();
    time.and(drags)
}

/// Scroll the notes in `rect` on `axes` while a drag is at an edge, to the end of a clip of
/// `length` ticks and to the last of the `rows`.
fn scroll_at_edges(
    ui: &Ui,
    state: &mut ClipEditorUi,
    axes: Vec2b,
    rect: Rect,
    (length, rows): (f64, usize),
) {
    let points_per_tick = state.points_per_tick();
    // The loop brace can make the clip longer.
    let last = if state.length_drag.is_some() {
        f64::INFINITY
    } else {
        length - f64::from(rect.width()) / points_per_tick
    };
    let max = pitch_view::max_scroll(state, rows, rect.height());
    edge_scroll::scroll_time(
        ui.ctx(),
        Id::unique("piano roll"),
        axes,
        rect,
        points_per_tick,
        (&mut state.scroll, last),
        (&mut state.pitch_scroll, max),
    );
}

/// Tell if the play position is in the part of the view that "Follow" keeps. A clip of
/// `length` ticks that is in view to its end needs no new page.
fn shows_play(state: &ClipEditorUi, play: f64, length: f64, width: f32) -> bool {
    let visible = f64::from(width) / state.points_per_tick();
    let end_shows = state.scroll + visible >= length - 1.0;
    play >= state.scroll && (play <= state.scroll + visible * 0.95 || end_shows)
}

/// Scroll the time by one page when the play position leaves the visible notes.
fn follow_play(state: &mut ClipEditorUi, play: f64, length: f64, width: f32) {
    if !shows_play(state, play, length, width) {
        let visible = f64::from(width) / state.points_per_tick();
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
            .vline(x, rect.y_range(), Stroke::new(1.5, Palette::of_ui(ui).play));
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

/// Split `area` into the audio clip panel at the left and the rest.
fn split_panel(area: Rect) -> (Rect, Rect) {
    let width = super::audio_panel::WIDTH.min(area.width() / 2.0);
    let panel = Rect::from_min_size(area.min, Vec2::new(width, area.height()));
    let rest = Rect::from_min_max(Pos2::new(panel.right() + 8.0, area.top()), area.max);
    (panel, rest)
}

/// Show a drag value that gives its new value only at the end of the drag or
/// of the typing, so that one change is one undo step.
pub(super) fn drag_field(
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
    // A narrow editor puts the last controls into a second row.
    ui.horizontal_wrapped(|ui| {
        ui.set_min_height(24.0);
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
        let swatch = color.map_or(
            sounder_ui::widgets::dim_color(ui.visuals()),
            super::menus::palette_color,
        );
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
            super::line_light::separator(ui);
            length_field(ui, state, clip, &midi, signature, actions);
            let mut looped = midi.looped;
            if ui
                .toggle_value(&mut looped, "Loop")
                .hint("Repeat the clip content")
                .changed()
            {
                actions.push(loop_action(controller, clip, looped));
            }
            if midi.looped {
                loop_start_field(ui, state, clip, &midi, signature, actions);
            }
            groove_menu(ui, controller, clip, &midi, actions);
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
            ClipRef::Timeline(id) => {
                if let Some((_, model)) = controller.project().clip(id) {
                    let points = model.envelopes.iter().any(|l| !l.envelope.is_empty());
                    let text = if points { "Envelope ●" } else { "Envelope" };
                    ui.toggle_value(&mut state.show_envelope, text).hint(
                        "Show the clip envelopes: while the clip plays, they replace the \
                         automation of the track",
                    );
                }
            }
        }
        super::line_light::separator(ui);
        ui.toggle_value(follow, "Follow")
            .hint("Scroll the notes with the play position");
    });
}

/// Show the live groove of a MIDI clip and a menu with the grooves of the pool.
fn groove_menu(
    ui: &mut Ui,
    controller: &Controller,
    clip: ClipRef,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let text = midi.groove().map_or_else(
        || "Groove: none".to_owned(),
        |g| format!("Groove: {}", g.groove.name),
    );
    ui.menu_button(text, |ui| {
        let amounts = midi.groove().map(|g| g.amounts).unwrap_or_default();
        for (index, groove) in controller.project().song().grooves.iter().enumerate() {
            if ui.button(&groove.name).clicked() {
                actions.push(Action::LiveGroove(clip, Some(index), amounts));
                ui.close();
            }
        }
        if controller.project().song().grooves.is_empty() {
            ui.weak("The groove pool is empty. Add a groove in the groove pool first.");
        }
        if midi.groove().is_some() && ui.button("No groove").clicked() {
            actions.push(Action::LiveGroove(clip, None, amounts));
            ui.close();
        }
    })
    .response
    .hint("Play the clip with a groove of the pool. The notes do not change.");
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

/// The loop start of a MIDI clip in bars and beats from the clip start
/// ("1.1" is the clip start). The change applies at the end of the drag.
fn loop_start_field(
    ui: &mut Ui,
    state: &ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let beat = f64::from(signature.ticks_per_beat());
    let beats_per_bar = f64::from(signature.numerator());
    let start = state.loop_start_drag.unwrap_or(midi.loop_start());
    let last = ((midi.length() / beat).ceil() - 1.0).max(0.0);
    let (response, new) = drag_field(ui, Id::unique("clip loop start"), start / beat, |beats| {
        DragValue::new(beats)
            .range(0.0..=last)
            .speed(0.1)
            .fixed_decimals(0)
            .custom_formatter(move |v, _| {
                let beats = v.round();
                format!(
                    "{}.{}",
                    (beats / beats_per_bar).floor() + 1.0,
                    beats % beats_per_bar + 1.0
                )
            })
            .custom_parser(move |text| {
                // Positions count from 1.1: the clip start.
                parse_bars_beats(text, beats_per_bar).map(|b| b - beats_per_bar - 1.0)
            })
            .prefix("Loop from ")
    });
    response.hint("The loop start in bars and beats. The clip plays from 1.1 one time, then repeats from here.");
    if let Some(beats) = new {
        let start = (beats.round().max(0.0) * beat).min(midi.length() - 1.0);
        actions.push(Action::MidiClipLoop(clip, start, midi.length()));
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
    super::line_light::separator(ui);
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
        state.message = Some("Quantize: the clip has no notes.".to_owned());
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
    let count = targets.iter().zip(&moved).filter(|(a, b)| a != b).count();
    state.message = Some(quantize_text(count));
    if count == 0 {
        return;
    }
    let notes = replace_notes(midi.notes(), &targets, &moved);
    if !state.selection.is_empty() {
        state.selection = moved;
    }
    actions.push(Action::SetNotes(clip, notes, "Quantize".into()));
}

/// Give the toast of a quantize: "Quantize: 12 notes moved" or "Quantize: no note moved".
fn quantize_text(count: usize) -> String {
    match count {
        0 => "Quantize: no note moved".to_owned(),
        1 => "Quantize: 1 note moved".to_owned(),
        n => format!("Quantize: {n} notes moved"),
    }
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
    let palette = Palette::of_ui(ui);
    let bar = f64::from(signature.ticks_per_bar());
    let first = (axis.tick_of(rect.left()) / bar).floor().max(0.0) as u64;
    let last = (axis.tick_of(rect.right()) / bar).ceil() as u64;
    if bar * axis.points_per_tick >= 16.0 {
        for index in first..=last {
            let x = axis.x_of(index as f64 * bar);
            painter.vline(x, rect.y_range(), Stroke::new(1.0, palette.ink(40)));
            painter.text(
                Pos2::new(x + 3.0, rect.top() + 1.0),
                Align2::LEFT_TOP,
                format!("{}", index + 1),
                super::label_font(ui.style()),
                palette.text,
            );
        }
    }
    let length = state.length_drag.unwrap_or(midi.length());
    let loop_start = state.loop_start_drag.unwrap_or(midi.loop_start());
    let start = axis.x_of(loop_start);
    let end = axis.x_of(length);
    let color = if midi.looped {
        BRACE_COLOR
    } else {
        BRACE_COLOR.gamma_multiply(0.4)
    };
    // The part before the loop start plays one time: a thin line.
    if loop_start > 0.0 {
        painter.hline(
            axis.x_of(0.0)..=start,
            rect.bottom() - 3.0,
            Stroke::new(1.0, color.gamma_multiply(0.6)),
        );
    }
    let brace = Rect::from_min_max(
        Pos2::new(start, rect.bottom() - 5.0),
        Pos2::new(end, rect.bottom() - 1.0),
    );
    painter.rect_filled(brace, 1.0, color);
    let handle =
        |x: f32| Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::new(10.0, RULER));
    for x in [start, end] {
        painter.rect_filled(
            Rect::from_center_size(handle(x).center(), Vec2::new(4.0, RULER - 2.0)),
            1.0,
            color,
        );
    }
    let step = state
        .step(signature)
        .filter(|_| state.snap)
        .unwrap_or(f64::from(signature.ticks_per_beat()));
    // A drag past an edge acts on what the edge shows.
    let snap = |x: f32| (axis.tick_of(rect.x_range().clamp(x)) / step).round() * step;
    // The middle of the brace moves the loop, the handles move its ends.
    let middle = Rect::from_min_max(
        Pos2::new(start + 6.0, rect.top()),
        Pos2::new((end - 6.0).max(start + 6.0), rect.bottom()),
    );
    let middle = ui
        .interact(middle, Id::unique("clip loop brace"), Sense::drag())
        .on_hover_cursor(CursorIcon::Grab)
        .hint("Drag to move the loop. The notes outside the loop stay in the clip.");
    if middle.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        state.brace_origin = snap(origin.x);
    }
    if middle.dragged()
        && let Some(pointer) = middle.interact_pointer_pos()
    {
        let span = midi.length() - midi.loop_start();
        let moved = (snap(pointer.x) - state.brace_origin).max(-midi.loop_start());
        state.loop_start_drag = Some(midi.loop_start() + moved);
        state.length_drag = Some(midi.loop_start() + moved + span);
    }
    if middle.drag_stopped()
        && let (Some(start), Some(end)) = (state.loop_start_drag.take(), state.length_drag.take())
        && (start - midi.loop_start()).abs() > 1e-6
    {
        actions.push(Action::MidiClipLoop(clip, start, end));
    }
    if midi.looped {
        let response = ui
            .interact(handle(start), Id::unique("clip loop start handle"), Sense::drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal)
            .hint("Drag to change the loop start. The clip plays from its start one time, then repeats the loop.");
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            state.loop_start_drag =
                Some(snap(pointer.x).clamp(0.0, (midi.length() - step).max(0.0)));
        }
        if response.drag_stopped()
            && let Some(start) = state.loop_start_drag.take()
            && (start - midi.loop_start()).abs() > 1e-6
        {
            actions.push(Action::MidiClipLoop(clip, start, midi.length()));
        }
    }
    let response = ui
        .interact(handle(end), Id::unique("clip end handle"), Sense::drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .hint("Drag to change the clip length. The notes after the end stay hidden in the clip.");
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let tick = snap(pointer.x);
        state.length_drag = Some(tick.max(midi.loop_start() + step).max(MIN_CLIP_TICKS));
    }
    if response.drag_stopped()
        && let Some(length) = state.length_drag.take()
        && (length - midi.length()).abs() > 1e-6
    {
        actions.push(Action::ClipLength(clip, length));
    }
    let x = state.play.map(|play| axis.x_of(play));
    if let Some(x) = x.filter(|x| rect.x_range().contains(*x)) {
        painter.vline(x, rect.y_range(), Stroke::new(1.5, Palette::of_ui(ui).play));
    }
}

/// Draw mode: a click adds a note with the last length, a drag paints notes
/// on the grid along the row of the drag start. Shift and a drag draw one
/// note from the drag start to the pointer. Ctrl+Alt and a click add a note
/// without snap.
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
    let (shift, free) = ui.input(|i| (i.modifiers.shift, i.modifiers.command && i.modifiers.alt));
    let note_at = |state: &ClipEditorUi, pointer: Pos2, pitch: u8| {
        let tick = grid.axis.tick_of(pointer.x);
        let start = if free {
            tick.round()
        } else {
            state.cell_start(tick, signature)
        };
        Note {
            start: start.clamp(0.0, midi.length() - 1.0),
            length,
            pitch,
            velocity: state.new_velocity,
            chance: FULL_CHANCE,
            ..Default::default()
        }
    };
    if (background.clicked() || background.drag_started())
        && let Some(pointer) = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| background.interact_pointer_pos())
    {
        state.painted = vec![note_at(state, pointer, grid.pitch_at(pointer.y))];
        state.stretch = background.drag_started() && shift;
    }
    if background.dragged()
        && let (Some(pointer), Some(first)) = (
            background.interact_pointer_pos(),
            state.painted.first().copied(),
        )
    {
        if state.stretch {
            // One note from the drag start to the pointer, at least one step long.
            let step = state.snap_step(signature).unwrap_or(1.0);
            let end = (grid.drag_tick(pointer) / step).ceil() * step;
            let length = (end - first.start)
                .max(step)
                .min(midi.length() - first.start);
            state.painted = vec![Note { length, ..first }];
        } else {
            let snap = state.snap_step(signature).filter(|_| !free);
            let step = snap.unwrap_or_else(|| state.move_step(signature));
            paint_to(&mut state.painted, midi, step, grid.drag_tick(pointer));
        }
    }
    for note in &state.painted {
        if let Some(rect) = grid.note_rect(note) {
            let note = Palette::of_ui(ui).note;
            painter.rect_stroke(rect, 2.0, Stroke::new(1.5, note), StrokeKind::Inside);
        }
    }
    if (background.clicked() || background.drag_stopped()) && !state.painted.is_empty() {
        let painted = std::mem::take(&mut state.painted);
        if std::mem::take(&mut state.stretch) {
            state.new_note_length = Some(painted[0].length);
        }
        let mut notes = midi.notes().to_vec();
        notes.extend(painted.iter().copied());
        state.selection = painted;
        actions.push(Action::SetNotes(clip, notes, "Draw notes".into()));
    }
}

/// Paint notes at each step of `step` ticks from the painted notes to `tick`:
/// a fast pointer leaves no hole. The steps count from the first painted note.
/// More than one note have at most the length of a step. A step where a note
/// of the clip `midi` sounds gets no note.
fn paint_to(painted: &mut Vec<Note>, midi: &MidiClip, step: f64, tick: f64) {
    let Some(first) = painted.first().copied() else {
        return;
    };
    let index_of = |tick: f64| ((tick - first.start) / step + 1e-6).floor() as i64;
    let to = index_of(tick.clamp(0.0, midi.length() - 1.0));
    if to == 0 && painted.len() == 1 {
        return;
    }
    let first = Note {
        length: first.length.min(step),
        ..first
    };
    painted[0] = first;
    let low = painted.iter().map(|n| index_of(n.start)).min();
    let high = painted.iter().map(|n| index_of(n.start)).max();
    for index in low.unwrap_or(0).min(to)..=high.unwrap_or(0).max(to) {
        let start = first.start + index as f64 * step;
        let taken = midi.notes().iter().chain(painted.iter()).any(|n| {
            n.pitch == first.pitch && n.start < start + 1.0 && n.start + n.length > start + 1.0
        });
        if start >= 0.0 && !taken {
            painted.push(Note { start, ..first });
        }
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

/// A note of another clip in the piano roll: the note at its place in the
/// content of the edited clip, its clip, and `true` if the clip is on another track.
type Ghost = (Note, ClipRef, bool);

/// The key of the cached ghost notes: the clip, the project revision and the two ghost switches.
type GhostKey = (ClipRef, u64, bool, bool);

/// Give the notes of the other MIDI clips, at their places in the content
/// of `clip`. With `same_track`, the clips of the track of `clip`: a
/// timeline clip gets the notes of the other timeline clips that it
/// overlaps, a slot clip the notes of the other slots of its track. With
/// `other_tracks`, the clips of the other MIDI tracks: the timeline clips
/// that overlap `clip`, or the slots of the same scene.
fn ghost_notes(
    controller: &Controller,
    clip: ClipRef,
    midi: &MidiClip,
    same_track: bool,
    other_tracks: bool,
) -> Vec<Ghost> {
    let project = controller.project();
    let mut ghosts = Vec::new();
    let Some(home) = clip_track(controller, clip) else {
        return ghosts;
    };
    let tracks = project.tracks().iter().filter(|t| {
        t.is_midi()
            && if t.id == home {
                same_track
            } else {
                other_tracks
            }
    });
    match clip {
        ClipRef::Timeline(id) => {
            let Some(TimelineContent::Midi(this)) = project.clip(id).map(|(_, c)| &c.content)
            else {
                return ghosts;
            };
            let mut placed = Vec::new();
            for model in tracks {
                for other in model.clips.iter().filter(|c| c.id != id) {
                    if let TimelineContent::Midi(midi_clip) = &other.content {
                        placed.clear();
                        place_ghosts(this, midi_clip, midi.length(), &mut placed);
                        let source = ClipRef::Timeline(other.id);
                        let foreign = model.id != home;
                        ghosts.extend(placed.iter().map(|note| (*note, source, foreign)));
                    }
                }
            }
        }
        ClipRef::Slot(_, scene) => {
            for model in tracks {
                for (index, slot) in model.slots.iter().enumerate() {
                    // The same track shows the other scenes, the other tracks the same scene.
                    let wanted = if model.id == home {
                        index != scene
                    } else {
                        index == scene
                    };
                    if !wanted {
                        continue;
                    }
                    if let Some(other) = slot.as_ref().and_then(|s| s.clip.midi()) {
                        let source = ClipRef::Slot(model.id, index);
                        let foreign = model.id != home;
                        ghosts.extend(
                            other
                                .notes()
                                .iter()
                                .filter(|n| n.start < midi.length())
                                .map(|note| (*note, source, foreign)),
                        );
                    }
                }
            }
        }
    }
    ghosts
}

/// Show the full clip from its start if it fits in `width` points at a usable zoom.
fn fit_time(state: &mut ClipEditorUi, midi: &MidiClip, width: f32) {
    state.scroll = 0.0;
    let quarters = (midi.length() / f64::from(TICKS_PER_QUARTER)).max(1.0) as f32;
    state.zoom = (width / quarters).clamp(MIN_ZOOM, DEFAULT_ZOOM * 2.0);
}

/// The mouse wheel: scroll the pitches, Shift scrolls the time, Ctrl zooms
/// the time, Ctrl+Shift changes the row height. `rows` is the number of rows.
fn handle_wheel(
    ui: &Ui,
    response: &egui::Response,
    state: &mut ClipEditorUi,
    rect: Rect,
    rows: usize,
) {
    // The notes, the keys and the lane are widgets over `response`. egui gives
    // the hover only to them, so `hovered` is false here.
    if !response.contains_pointer() {
        return;
    }
    // egui gives Ctrl and the wheel as a zoom factor, not as a scroll.
    let (delta, zoom, shift, pointer) = ui.input(|i| {
        (
            i.smooth_scroll_delta,
            i.zoom_delta(),
            i.modifiers.shift,
            i.pointer.hover_pos(),
        )
    });
    if (zoom - 1.0).abs() > f32::EPSILON {
        if shift {
            let anchor = pointer.map_or(rect.height() / 2.0, |p| p.y - rect.top());
            state.set_row(state.row * zoom, anchor, rows, rect.height());
            return;
        }
        let anchor_x = pointer.map_or(rect.left(), |p| p.x.max(rect.left()));
        let anchor = state.scroll + f64::from(anchor_x - rect.left()) / state.points_per_tick();
        state.zoom = (state.zoom * zoom).clamp(MIN_ZOOM, MAX_ZOOM);
        state.scroll =
            (anchor - f64::from(anchor_x - rect.left()) / state.points_per_tick()).max(0.0);
        return;
    }
    if delta == Vec2::ZERO {
        return;
    }
    if shift {
        let ticks = f64::from(delta.y + delta.x) / state.points_per_tick();
        state.scroll = (state.scroll - ticks).max(0.0);
    } else {
        let max = (rows as f32 * state.row - rect.height()).max(0.0);
        state.pitch_scroll = (state.pitch_scroll - delta.y).clamp(0.0, max);
        if delta.x != 0.0 {
            let ticks = f64::from(delta.x) / state.points_per_tick();
            state.scroll = (state.scroll - ticks).max(0.0);
        }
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
    ghosts: &[Ghost],
    signature: TimeSignature,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    pressed: &mut Option<u8>,
    actions: &mut Vec<Action>,
) {
    let rect = grid.rect;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    draw_rows(&painter, grid, state);
    draw_beats(&painter, grid, &state.meter, signature, midi.length());
    for (ghost, _, foreign) in ghosts {
        if let Some(ghost_rect) = grid.note_rect(ghost).filter(|r| r.intersects(rect)) {
            let color = if *foreign {
                OTHER_TRACK_COLOR
            } else {
                GHOST_COLOR
            };
            painter.rect_filled(ghost_rect, 2.0, color.gamma_multiply(0.5));
        }
    }

    // The background: clicks, double-clicks, box selection and its menu.
    let background = ui.interact(rect, Id::unique("piano roll"), Sense::click_and_drag());
    let (shift, free) = ui.input(|i| (i.modifiers.shift, i.modifiers.command && i.modifiers.alt));
    let ghost_at = |pointer: Pos2| {
        ghosts
            .iter()
            .find(|(note, ..)| grid.note_rect(note).is_some_and(|r| r.contains(pointer)))
            .map(|(_, source, _)| *source)
    };
    let working = state.pen.is_some()
        || state.area_select.is_some()
        || state.drag.is_some()
        || !state.painted.is_empty();
    if working && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.pen = None;
        state.area_select = None;
        state.drag = None;
        state.painted.clear();
        state.press_done = true;
    }
    // Ctrl and a drag select a box, Shift and a drag add a box to the
    // selection. In the draw mode, Shift and a drag draw a long note.
    if background.drag_started_by(egui::PointerButton::Primary) && !state.press_done {
        let (origin, keys) = ui.input(|i| (i.pointer.press_origin(), i.modifiers));
        let boxed = (keys.command && !keys.alt) || (keys.shift && !state.draw);
        state.area_select = origin.filter(|_| boxed).map(|at| grid.place_at(at));
    }
    if !state.draw && background.hover_pos().and_then(ghost_at).is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if state.press_done || state.area_select.is_some() {
        // The rest of a cancelled press, or a box selection.
    } else if state.draw {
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
    } else if pen::draw(
        ui,
        &background,
        grid,
        midi,
        signature,
        state,
        clip,
        pressed,
        actions,
    ) {
        // The press draws a note: its release is not a click.
    } else if background.double_clicked()
        && !free
        && let Some(pointer) = background.interact_pointer_pos()
    {
        let note = Note {
            start: state
                .snapped(grid.axis.tick_of(pointer.x), signature)
                .clamp(0.0, midi.length() - 1.0),
            length: state.new_length(signature),
            pitch: grid.pitch_at(pointer.y),
            velocity: state.new_velocity,
            chance: FULL_CHANCE,
            ..Default::default()
        };
        add_note(state, clip, midi, note, actions);
    } else if background.clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        if free {
            let note = Note {
                start: grid
                    .axis
                    .tick_of(pointer.x)
                    .round()
                    .clamp(0.0, midi.length() - 1.0),
                length: state.new_length(signature),
                pitch: grid.pitch_at(pointer.y),
                velocity: state.new_velocity,
                chance: FULL_CHANCE,
                ..Default::default()
            };
            add_note(state, clip, midi, note, actions);
        } else if let Some(source) = ghost_at(pointer).filter(|_| !shift) {
            // A click on a note of another clip opens that clip.
            state.open(source);
        } else {
            if !shift {
                state.selection.clear();
            }
            state.insert = state
                .snapped(grid.axis.tick_of(pointer.x), signature)
                .max(0.0);
        }
    }
    if background.secondary_clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        state.insert = state
            .snapped(grid.axis.tick_of(pointer.x), signature)
            .clamp(0.0, midi.length() - 1.0);
    }
    background.context_menu(|ui| tools::empty_menu(ui, state, clip, midi, signature, actions));
    if let (Some(start), Some(pointer)) = (state.area_select, background.interact_pointer_pos()) {
        let area = Rect::from_two_pos(grid.pos_of(start), in_view(rect, pointer));
        let palette = Palette::of_ui(ui);
        painter.rect_stroke(
            area,
            0.0,
            palette.stroke(1.0, palette.selected),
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

    let moved = state
        .drag
        .map(|drag| moved_notes(&state.selection, drag, midi.length()));
    let copying = state.drag.is_some_and(|drag| drag.copy);
    for (index, note) in midi.notes().iter().enumerate() {
        let selected = state.selection.contains(note);
        let shown = match (&moved, selected && !copying) {
            (Some(moved), true) => {
                let position = state.selection.iter().position(|n| n == note).unwrap_or(0);
                moved.get(position).copied().unwrap_or(*note)
            }
            _ => *note,
        };
        let (Some(note_rect), Some(hit)) = (grid.note_rect(&shown), grid.note_rect(note)) else {
            continue;
        };
        // A dragged note keeps its widget: the widget tells the release.
        let dragged = selected && state.drag.is_some();
        if !dragged && !note_rect.intersects(rect) {
            continue;
        }
        draw_note(ui, &painter, note_rect, &shown, selected, state);

        let hit = shown_part(hit, rect);
        let response = note_response(ui, hit, index, note, signature);
        // The length zone at the right end wins on short notes. The start
        // zone at the left end needs room for the move zone between them.
        let at_end = |p: Pos2| hit.right() - p.x < EDGE;
        let at_start = |p: Pos2| hit.width() > EDGE * 3.0 && p.x - hit.left() < EDGE;
        if response.hovered() {
            let edge = response
                .hover_pos()
                .is_some_and(|p| at_end(p) || at_start(p));
            ui.ctx().set_cursor_icon(if edge {
                CursorIcon::ResizeHorizontal
            } else {
                CursorIcon::Grab
            });
        }
        if response.is_pointer_button_down_on() {
            *pressed = Some(note.pitch);
        }
        if response.secondary_clicked() && !selected {
            state.selection = vec![*note];
        }
        response.context_menu(|ui| tools::note_menu(ui, state, clip, midi, signature, actions));
        if state.draw && response.clicked() {
            remove_note(state, clip, midi, note, actions);
        } else if response.clicked() && ui.input(|i| i.modifiers.alt) {
            // Alt+click mutes the note, or the selection if the note is in it.
            let group = if selected {
                state.selection.clone()
            } else {
                vec![*note]
            };
            let changed: Vec<Note> = group
                .iter()
                .map(|n| Note {
                    muted: !note.muted,
                    ..*n
                })
                .collect();
            let notes = replace_notes(midi.notes(), &group, &changed);
            if selected {
                state.selection = changed;
            }
            let label = if note.muted {
                "Unmute notes"
            } else {
                "Mute notes"
            };
            actions.push(Action::SetNotes(clip, notes, label.into()));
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
            remove_note(state, clip, midi, note, actions);
        }
        let press = ui.input(|i| i.pointer.press_origin());
        if response.drag_started()
            && let Some(origin) = press.or_else(|| response.interact_pointer_pos())
        {
            if !selected {
                if shift {
                    state.selection.push(*note);
                } else {
                    state.selection = vec![*note];
                }
            }
            let (alt, command) = ui.input(|i| (i.modifiers.alt, i.modifiers.command));
            let kind = if alt {
                NoteDragKind::Velocity
            } else if at_end(origin) {
                NoteDragKind::Length
            } else if at_start(origin) {
                NoteDragKind::Start
            } else {
                NoteDragKind::Move
            };
            state.drag = Some(NoteDrag {
                kind,
                origin: grid.place_at(origin),
                ticks: 0.0,
                pitch: 0,
                velocity: 0,
                copy: command && kind == NoteDragKind::Move,
            });
        }
        if response.dragged()
            && let (Some(drag), Some(pointer)) = (state.drag, response.interact_pointer_pos())
        {
            let next = drag_change(drag, pointer, grid, state.snap_step(signature), shift);
            state.drag = Some(next);
            if drag.kind == NoteDragKind::Velocity {
                let value = (i32::from(note.velocity) + next.velocity).clamp(1, 127);
                painter.text(
                    hit.right_top() + Vec2::new(4.0, -2.0),
                    Align2::LEFT_BOTTOM,
                    format!("vel {value}"),
                    FontId::proportional(11.0),
                    Palette::of_ui(ui).strong,
                );
            }
            if drag.kind == NoteDragKind::Move {
                *pressed = Some((i32::from(note.pitch) + next.pitch).clamp(0, 127) as u8);
            }
        }
        if response.drag_stopped()
            && let Some(drag) = state.drag.take()
            && (drag.ticks != 0.0 || drag.pitch != 0 || drag.velocity != 0)
        {
            finish_drag(state, clip, midi, drag, actions);
        }
    }
    // A copy drag shows the copies as outlines next to the notes.
    if copying && let Some(moved) = &moved {
        for note in moved {
            if let Some(note_rect) = grid.note_rect(note) {
                let palette = Palette::of_ui(ui);
                painter.rect_stroke(
                    note_rect,
                    2.0,
                    palette.stroke(1.5, palette.selected),
                    StrokeKind::Inside,
                );
            }
        }
    }

    if let Some(pen) = &state.pen
        && let Some(note_rect) = grid.note_rect(&pen.note)
    {
        draw_note(ui, &painter, note_rect, &pen.note, true, state);
    } else if midi.notes().is_empty() && !state.draw {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            EMPTY_CLIP_TEXT,
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
    }
    if !ui.input(|i| i.pointer.any_down()) {
        state.press_done = false;
    }

    // The insert position. During the step input it is a band of one step.
    let marker = Palette::of_ui(ui).playhead;
    let x = grid.axis.x_of(state.insert);
    if state.step_input {
        let end = grid.axis.x_of(state.insert + state.new_length(signature));
        let band = Rect::from_x_y_ranges(x..=end.max(x + 3.0), rect.y_range()).intersect(rect);
        if band.width() > 0.0 {
            painter.rect_filled(band, 0.0, marker.gamma_multiply(0.18));
            painter.vline(x, rect.y_range(), Stroke::new(3.0, marker));
        }
    } else if rect.x_range().contains(x) {
        painter.vline(x, rect.y_range(), Stroke::new(1.0, marker));
    }
    play_line(ui, rect, &grid.axis, state.play);
}

/// Draw the rows: the rows of the black keys are darker. With the scale, the
/// rows of the scale notes are lighter and the rows of the root lighter still.
fn draw_rows(painter: &egui::Painter, grid: &Grid, state: &ClipEditorUi) {
    let rect = grid.rect;
    let palette = Palette::of_ctx(painter.ctx());
    for (row, &pitch) in grid.rows.pitches.iter().enumerate() {
        let y = grid.row_y(row);
        if y + grid.row < rect.top() || y > rect.bottom() {
            continue;
        }
        let row_rect =
            Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(rect.width(), grid.row));
        let fill = match state.in_scale(pitch) {
            Some(true) if pitch % 12 == state.root % 12 => palette.ink(22),
            Some(true) => palette.ink(10),
            Some(false) => Color32::from_black_alpha(60),
            None if is_black(pitch) => Color32::from_black_alpha(40),
            None => Color32::TRANSPARENT,
        };
        painter.rect_filled(row_rect, 0.0, fill);
        if pitch % 12 == 0 {
            painter.hline(
                rect.x_range(),
                y + grid.row,
                Stroke::new(1.0, palette.grid_line),
            );
        }
    }
}

/// Draw one note: the fill shade follows the velocity, the border shows the
/// selection, a chance under 100 % and a pitch outside the scale.
fn draw_note(
    ui: &Ui,
    painter: &egui::Painter,
    rect: Rect,
    note: &Note,
    selected: bool,
    state: &ClipEditorUi,
) {
    let palette = Palette::of_ui(ui);
    let shade = 0.45 + 0.55 * f32::from(note.velocity) / 127.0;
    let fill = if note.muted {
        palette.muted
    } else {
        palette.note.gamma_multiply(shade)
    };
    painter.rect_filled(rect, 2.0, fill);
    if note.muted {
        painter.hline(
            rect.x_range(),
            rect.center().y,
            Stroke::new(1.0, palette.text),
        );
    }
    let stroke = if selected {
        palette.stroke(1.5, palette.selected)
    } else if state.in_scale(note.pitch) == Some(false) {
        Stroke::new(1.5, OUT_OF_SCALE)
    } else {
        Stroke::new(1.0, Color32::from_black_alpha(140))
    };
    if note.chance < FULL_CHANCE {
        dashed_rect(painter, rect, stroke);
    } else {
        painter.rect_stroke(rect, 2.0, stroke, StrokeKind::Inside);
    }
    if state.row >= LABEL_ROW && rect.width() >= LABEL_NOTE_WIDTH {
        painter.text(
            rect.left_center() + Vec2::new(3.0, 0.0),
            Align2::LEFT_CENTER,
            note_name(note.pitch),
            FontId::proportional((state.row * 0.62).min(12.0)),
            ui.visuals().strong_text_color(),
        );
    }
}

/// The response of a note with its hint.
fn note_response(
    ui: &Ui,
    hit: Rect,
    index: usize,
    note: &Note,
    signature: TimeSignature,
) -> Response {
    let chance = if note.chance < FULL_CHANCE {
        format!(", chance {} %", note.chance)
    } else {
        String::new()
    };
    ui.interact(hit, Id::unique(("note", index)), Sense::click_and_drag())
        .hint_with(|| {
            format!(
                "{} ({}), velocity {}{chance}, at {}. Drag: move (Shift: one axis, Ctrl: copy). \
             Ends: start and length. Alt+drag: velocity. Right-click: menu.",
                note_name(note.pitch),
                note.pitch,
                note.velocity,
                MusicalPosition::from_ticks(note.start, signature)
            )
        })
}

/// Give the drag after a pointer move to `pointer`. `step` is the snap step.
/// With `lock`, a move changes only the time or only the pitch: the axis of
/// the larger pointer move.
fn drag_change(
    drag: NoteDrag,
    pointer: Pos2,
    grid: &Grid,
    step: Option<f64>,
    lock: bool,
) -> NoteDrag {
    let pointer = match drag.kind {
        NoteDragKind::Velocity => pointer,
        _ => in_view(grid.rect, pointer),
    };
    let origin = grid.pos_of(drag.origin);
    let delta = pointer - origin;
    let raw = f64::from(delta.x) / grid.axis.points_per_tick;
    let mut ticks = match (drag.kind, step) {
        (NoteDragKind::Velocity, _) => 0.0,
        (_, Some(step)) => (raw / step).round() * step,
        (_, None) => raw.round(),
    };
    let mut pitch = match drag.kind {
        NoteDragKind::Move => {
            i32::from(grid.pitch_at(pointer.y)) - i32::from(grid.pitch_at(origin.y))
        }
        _ => 0,
    };
    if lock && drag.kind == NoteDragKind::Move {
        if delta.x.abs() >= delta.y.abs() {
            pitch = 0;
        } else {
            ticks = 0.0;
        }
    }
    // Two points up give one velocity step more.
    let velocity = match drag.kind {
        NoteDragKind::Velocity => (-delta.y / 2.0).round() as i32,
        _ => 0,
    };
    NoteDrag {
        ticks,
        pitch,
        velocity,
        ..drag
    }
}

/// Apply a finished drag of the selected notes: move, copy, length, start or velocity.
fn finish_drag(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    drag: NoteDrag,
    actions: &mut Vec<Action>,
) {
    let moved = moved_notes(&state.selection, drag, midi.length());
    let notes = if drag.copy {
        let mut notes = midi.notes().to_vec();
        notes.extend_from_slice(&moved);
        notes
    } else {
        replace_notes(midi.notes(), &state.selection, &moved)
    };
    let label = match drag.kind {
        NoteDragKind::Move if drag.copy => "Copy notes",
        NoteDragKind::Move => "Move notes",
        NoteDragKind::Length | NoteDragKind::Start => "Change note length",
        NoteDragKind::Velocity => "Velocity",
    };
    // The next new note gets the length or the velocity that the user set.
    if let Some(first) = moved.first() {
        match drag.kind {
            NoteDragKind::Length | NoteDragKind::Start => {
                state.new_note_length = Some(first.length);
            }
            NoteDragKind::Velocity => state.new_velocity = first.velocity,
            NoteDragKind::Move => {}
        }
    }
    state.selection = moved;
    actions.push(Action::SetNotes(clip, notes, label.into()));
}

/// Add a note to the clip and select it.
fn add_note(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    note: Note,
    actions: &mut Vec<Action>,
) {
    let note = Note {
        pitch: state.entry_pitch(note.pitch),
        ..note
    };
    let mut notes = midi.notes().to_vec();
    notes.push(note);
    state.selection = vec![note];
    actions.push(Action::SetNotes(clip, notes, "Add note".into()));
}

/// Remove one note from the clip.
fn remove_note(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    note: &Note,
    actions: &mut Vec<Action>,
) {
    let notes: Vec<Note> = midi
        .notes()
        .iter()
        .filter(|n| *n != note)
        .copied()
        .collect();
    state.selection.retain(|n| n != note);
    actions.push(Action::SetNotes(clip, notes, "Delete note".into()));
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

/// Draw the bar and beat lines of the clip. Each part of `meter` counts its
/// lines from its own bar origin. An empty meter uses `signature`.
fn draw_beats(
    painter: &egui::Painter,
    grid: &Grid,
    meter: &Meter,
    signature: TimeSignature,
    length: f64,
) {
    let palette = Palette::of_ctx(painter.ctx());
    let single = [(0.0, 0.0, signature)];
    let parts: &[(f64, f64, TimeSignature)] = if meter.parts.is_empty() {
        &single
    } else {
        &meter.parts
    };
    let left = grid.axis.tick_of(grid.rect.left()).max(0.0);
    let right = grid.axis.tick_of(grid.rect.right()).min(length);
    for (index, &(from, origin, signature)) in parts.iter().enumerate() {
        let to = parts.get(index + 1).map_or(right, |p| p.0.min(right));
        let beat = f64::from(signature.ticks_per_beat());
        let bar = f64::from(signature.ticks_per_bar());
        if to < left || beat * grid.axis.points_per_tick < 4.0 {
            continue;
        }
        let first = ((from.max(left) - origin) / beat).ceil() as i64;
        let last = ((to - origin) / beat).floor() as i64;
        for index in first..=last {
            let tick = origin + index as f64 * beat;
            let strong = ((tick - origin) % bar).abs() < 1e-6;
            let alpha = if strong { 60 } else { 25 };
            painter.vline(
                grid.axis.x_of(tick),
                grid.rect.y_range(),
                Stroke::new(1.0, palette.ink(alpha)),
            );
        }
    }
}

/// What the user did on the key column in this frame.
struct KeyColumn {
    /// The pitch of a clicked key: the editor selects its notes.
    select: Option<u8>,
    /// The vertical pointer move of a Ctrl+Alt drag in points: down makes
    /// the rows higher, up makes them lower.
    zoom: f32,
    /// The pointer height of the drag (the anchor of the row zoom).
    anchor: f32,
}

/// Give the pitch and the name of each pad of a drum track, for example
/// "1 Kick". Empty for the other tracks.
fn pad_names(controller: &Controller, track: TrackId) -> Vec<(u8, String)> {
    let instrument = (controller.project().track(track)).and_then(|t| t.instrument.as_ref());
    let (Some(instrument), Some(pitches)) = (instrument, controller.pad_notes(track)) else {
        return Vec::new();
    };
    let name = |pad| format!("{} {}", pad + 1, super::drums::pad_name(instrument, pad));
    (pitches.into_iter().enumerate())
        .map(|(pad, pitch)| (pitch, name(pad)))
        .collect()
}

/// Tell which other clip of the track plays while the pads light for it. A
/// click opens this clip. It is the last part of its row: nothing moves.
fn playing_clip(
    ui: &mut Ui,
    controller: &Controller,
    clip: ClipRef,
    track: TrackId,
    actions: &mut Vec<Action>,
) {
    let playing = (controller.playing_midi_clip(track)).filter(|&playing| playing != clip);
    let Some(playing) = playing else {
        return;
    };
    // Many clips have the same name: the place tells them apart.
    let place = clip_place(controller, playing);
    let text = match controller.clip_name(playing).filter(|n| !n.is_empty()) {
        Some(name) => format!("Playing: {name} · {place}"),
        None => format!("Playing: {place}"),
    };
    super::line_light::separator(ui);
    let button = egui::Button::new(text).frame(false);
    if ui
        .add(button.truncate())
        .hint(
            "Another clip of this track plays: the pads light for it. The steps and the notes \
             here are of the open clip. Click to open the clip that plays.",
        )
        .clicked()
    {
        actions.push(Action::SelectClip(playing));
    }
}

/// Draw the keys on the left. A press on a key plays the note, a drag scrolls
/// the rows. With rows of [`LABEL_ROW`] points or more, each white key shows
/// its name, else only C. The keys of the `pads` of a drum track show the pad
/// names, and the `lit` pads light.
fn keys(
    ui: &mut Ui,
    grid: &Grid,
    (pads, lit): (&[(u8, String)], [bool; sounder_dsp::drums::PADS]),
    state: &mut ClipEditorUi,
    pressed: &mut Option<u8>,
) -> KeyColumn {
    let width = state.margins[0];
    let column = Rect::from_min_max(
        Pos2::new(grid.rect.left() - width, grid.rect.top()),
        Pos2::new(grid.rect.left(), grid.rect.bottom()),
    );
    let painter = ui.painter_at(column);
    let palette = Palette::of_ui(ui);
    let all_names = grid.row >= LABEL_ROW;
    let font = FontId::proportional((grid.row * 0.7).clamp(8.0, 11.0));
    for (row, &pitch) in grid.rows.pitches.iter().enumerate() {
        let y = grid.row_y(row);
        if y + grid.row < column.top() || y > column.bottom() {
            continue;
        }
        let key = Rect::from_min_size(
            Pos2::new(column.left(), y),
            Vec2::new(width - 1.0, grid.row - 1.0),
        );
        if let Some(pad) = pads.iter().position(|(note, _)| *note == pitch) {
            let (fill, ink) = if lit[pad] {
                (super::drums::LIT_COLOR, on_color(super::drums::LIT_COLOR))
            } else {
                (palette.pad, palette.pad_text)
            };
            painter.rect_filled(key, 1.0, fill);
            painter.with_clip_rect(key.intersect(column)).text(
                key.left_center() + Vec2::new(3.0, 0.0),
                Align2::LEFT_CENTER,
                &pads[pad].1,
                FontId::proportional((grid.row * 0.85).clamp(8.0, 12.0)),
                ink,
            );
            continue;
        }
        let black = is_black(pitch);
        let fill = if black { KEY_BLACK } else { KEY_WHITE };
        painter.rect_filled(key, 1.0, fill);
        if pitch % 12 == 0 || (all_names && !black) {
            painter.text(
                key.right_center() - Vec2::new(3.0, 0.0),
                Align2::RIGHT_CENTER,
                note_name(pitch),
                font.clone(),
                on_color(fill),
            );
        }
    }
    let response = ui.interact(
        column,
        Id::unique("piano roll keys"),
        Sense::click_and_drag(),
    );
    let zooming = ui.input(|i| i.modifiers.command && i.modifiers.alt);
    if !zooming
        && response.is_pointer_button_down_on()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let press = *state.key_press.get_or_insert_with(|| KeyPress {
            pitch: grid.pitch_at(pointer.y),
            from: pointer.y,
            scroll: state.pitch_scroll,
        });
        *pressed = Some(press.pitch);
        if response.dragged() {
            // The next frame keeps the scroll in the rows and shows it.
            state.pitch_scroll = press.scroll - (pointer.y - press.from);
            ui.ctx().request_repaint();
        }
    } else {
        state.key_press = None;
    }
    let response = response.hint(
        "Press a key to hear it, drag to scroll. A click selects the notes of the pitch (Shift \
         adds them). Ctrl+Alt and a drag up or down change the row height.",
    );
    let zoom = if zooming && response.dragged() {
        response.drag_delta().y
    } else {
        0.0
    };
    KeyColumn {
        select: response
            .clicked()
            .then(|| response.interact_pointer_pos())
            .flatten()
            .map(|pointer| grid.pitch_at(pointer.y)),
        zoom,
        anchor: response
            .interact_pointer_pos()
            .map_or(grid.rect.center().y, |p| p.y),
    }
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

/// The note value that a lane shows: the velocity or the chance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteValue {
    Velocity,
    Chance,
}

impl NoteValue {
    /// The largest value.
    fn max(self) -> u8 {
        match self {
            Self::Velocity => 127,
            Self::Chance => FULL_CHANCE,
        }
    }

    /// The value of a note.
    fn get(self, note: &Note) -> u8 {
        match self {
            Self::Velocity => note.velocity,
            Self::Chance => note.chance,
        }
    }

    /// Give the note with a new value.
    fn set(self, note: Note, value: u8) -> Note {
        let value = value.clamp(1, self.max());
        match self {
            Self::Velocity => Note {
                velocity: value,
                ..note
            },
            Self::Chance => Note {
                chance: value,
                ..note
            },
        }
    }

    /// The name of the lane and of its undo step.
    fn name(self) -> &'static str {
        match self {
            Self::Velocity => "Velocity",
            Self::Chance => "Chance",
        }
    }

    /// The text of a value.
    fn text(self, value: u8) -> String {
        match self {
            Self::Velocity => value.to_string(),
            Self::Chance => format!("{value} %"),
        }
    }
}

/// Give the value of a line drag at `x`: the line from `from` to `to` in a
/// lane from `bottom` (value 0) up to `bottom - height` (value `max`).
fn line_value(from: Pos2, to: Pos2, x: f32, bottom: f32, height: f32, max: u8) -> u8 {
    let part = if (to.x - from.x).abs() < 1.0 {
        0.0
    } else {
        ((x - from.x) / (to.x - from.x)).clamp(0.0, 1.0)
    };
    let y = from.y + (to.y - from.y) * part;
    (((bottom - y) / height) * f32::from(max))
        .round()
        .clamp(1.0, f32::from(max)) as u8
}

/// Give the notes that a line drag from `from` to `to` changes, with their
/// new values. With `selected_only`, only the notes in `selection` change.
fn line_notes(
    notes: &[Note],
    selection: &[Note],
    selected_only: bool,
    axis: &TimeAxis,
    (from, to): (Pos2, Pos2),
    lane: Rect,
    field: NoteValue,
) -> (Vec<Note>, Vec<Note>) {
    let (left, right) = (from.x.min(to.x), from.x.max(to.x));
    let targets: Vec<Note> = notes
        .iter()
        .filter(|n| (left..=right).contains(&axis.x_of(n.start)))
        .filter(|n| !selected_only || selection.contains(n))
        .copied()
        .collect();
    let changed = targets
        .iter()
        .map(|n| {
            let x = axis.x_of(n.start);
            field.set(
                *n,
                line_value(from, to, x, lane.bottom(), lane.height(), field.max()),
            )
        })
        .collect();
    (targets, changed)
}

/// Draw the velocity or the chance lane. A drag on a bar sets the value of
/// the note (and of the other selected notes). A drag on an empty place
/// draws a line: the notes under the line get its value (Shift: only the
/// selected notes).
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
fn value_lane(
    ui: &mut Ui,
    rect: Rect,
    grid: &Grid,
    midi: &MidiClip,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    field: NoteValue,
    actions: &mut Vec<Action>,
) {
    let painter = ui.painter_at(rect);
    let palette = Palette::of_ui(ui);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let max = field.max();
    let value_at = |y: f32| {
        (((rect.bottom() - y) / rect.height()) * f32::from(max))
            .round()
            .clamp(1.0, f32::from(max)) as u8
    };
    let start_of = |(tick, y): (f64, f32)| Pos2::new(grid.axis.x_of(tick), y);
    let drag = state.value_drag;
    let line = match drag {
        Some(ValueDrag::Line { from, to, selected }) => Some(line_notes(
            midi.notes(),
            &state.selection,
            selected,
            &grid.axis,
            (start_of(from), to),
            rect,
            field,
        )),
        _ => None,
    };
    for note in midi.notes() {
        let selected = state.selection.contains(note);
        let x = grid.axis.x_of(note.start);
        if !rect.x_range().contains(x) {
            continue;
        }
        let value = match (drag, &line) {
            (Some(ValueDrag::Bar(anchor, value)), _)
                if anchor == *note || (selected && state.selection.contains(&anchor)) =>
            {
                value
            }
            (_, Some((targets, changed))) => targets
                .iter()
                .position(|n| n == note)
                .map_or(field.get(note), |i| field.get(&changed[i])),
            _ => field.get(note),
        };
        let top = rect.bottom() - rect.height() * f32::from(value) / f32::from(max);
        let color = if selected {
            palette.selected
        } else {
            palette.note
        };
        painter.line_segment(
            [Pos2::new(x, rect.bottom()), Pos2::new(x, top)],
            Stroke::new(2.0, color),
        );
        painter.circle_filled(Pos2::new(x, top), 3.0, color);
        if field == NoteValue::Velocity && note.velocity_range != 0 {
            // The velocity range: a thin bar to the other end of the range.
            let other = (i32::from(value) + i32::from(note.velocity_range)).clamp(1, 127);
            let other = rect.bottom() - rect.height() * other as f32 / f32::from(max);
            painter.line_segment(
                [Pos2::new(x + 3.0, top), Pos2::new(x + 3.0, other)],
                Stroke::new(1.5, color.gamma_multiply(0.6)),
            );
        }
        if matches!(drag, Some(ValueDrag::Bar(anchor, _)) if anchor == *note) {
            painter.text(
                Pos2::new(x + 5.0, top),
                Align2::LEFT_CENTER,
                field.text(value),
                FontId::proportional(11.0),
                palette.strong,
            );
        }
    }
    if let Some(ValueDrag::Line { from, to, .. }) = drag {
        painter.line_segment([start_of(from), to], Stroke::new(1.0, palette.strong));
        painter.text(
            to + Vec2::new(6.0, 0.0),
            Align2::LEFT_CENTER,
            field.text(value_at(to.y)),
            FontId::proportional(11.0),
            palette.strong,
        );
    }
    play_line(ui, rect, &grid.axis, state.play);

    let response = ui.interact(rect, Id::unique("value lane"), Sense::click_and_drag());
    let pointer = response.interact_pointer_pos();
    if response.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin()).or(pointer)
    {
        // The note with the start next to the pointer, else a line.
        let nearest = midi
            .notes()
            .iter()
            .map(|n| (n, (grid.axis.x_of(n.start) - origin.x).abs()))
            .filter(|(_, distance)| *distance < 8.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(n, _)| *n);
        let selected = ui.input(|i| i.modifiers.shift);
        state.value_drag = Some(match nearest {
            Some(note) => ValueDrag::Bar(note, value_at(origin.y)),
            None => ValueDrag::Line {
                from: (grid.axis.tick_of(origin.x), origin.y),
                to: origin,
                selected,
            },
        });
    }
    if response.dragged()
        && let (Some(drag), Some(pointer)) = (state.value_drag, pointer)
    {
        state.value_drag = Some(match drag {
            ValueDrag::Bar(note, _) => ValueDrag::Bar(note, value_at(pointer.y)),
            ValueDrag::Line { from, selected, .. } => ValueDrag::Line {
                from,
                to: pointer.clamp(rect.min, rect.max),
                selected,
            },
        });
    }
    if response.drag_stopped()
        && let Some(drag) = state.value_drag.take()
    {
        let (targets, changed) = match drag {
            ValueDrag::Bar(anchor, value) => {
                let targets = if state.selection.contains(&anchor) {
                    state.selection.clone()
                } else {
                    vec![anchor]
                };
                if field == NoteValue::Velocity {
                    state.new_velocity = value;
                }
                let changed = targets.iter().map(|n| field.set(*n, value)).collect();
                (targets, changed)
            }
            ValueDrag::Line { .. } => line.unwrap_or_default(),
        };
        if targets != changed {
            let notes = replace_notes(midi.notes(), &targets, &changed);
            for (old, new) in targets.iter().zip(&changed) {
                if let Some(place) = state.selection.iter_mut().find(|n| *n == old) {
                    *place = *new;
                }
            }
            actions.push(Action::SetNotes(clip, notes, field.name().into()));
        }
    }
    response.hint_with(|| {
        format!(
            "{}: drag a bar to set the value of the note and of the selected notes. \
         Drag on an empty place to draw a line (Shift: only the selected notes).",
            field.name()
        )
    });
}

/// The top edge of the lane under the notes: a drag changes the lane height.
/// The new height goes to `lane_height` at the end of the drag.
fn lane_edge(ui: &mut Ui, grid: Rect, lane: Rect, state: &mut ClipEditorUi, lane_height: &mut f32) {
    let edge = Rect::from_min_max(
        Pos2::new(grid.left() - state.margins[0], grid.bottom()),
        Pos2::new(lane.right(), lane.top()),
    );
    let response = ui
        .interact(edge, Id::unique("lane edge"), Sense::drag())
        .on_hover_cursor(CursorIcon::ResizeVertical)
        .hint("Drag to change the height of the lane");
    let palette = Palette::of_ui(ui);
    let color = if response.hovered() || response.dragged() {
        palette.ink(120)
    } else {
        palette.ink(30)
    };
    ui.painter()
        .hline(edge.x_range(), edge.center().y, Stroke::new(1.0, color));
    if response.dragged() {
        let height = state.lane_drag.unwrap_or(lane.height()) - response.drag_delta().y;
        state.lane_drag = Some(height.clamp(MIN_LANE_HEIGHT, MAX_LANE_HEIGHT));
    }
    if response.drag_stopped()
        && let Some(height) = state.lane_drag.take()
    {
        *lane_height = height;
    }
}

/// The keys that the editor takes before the global shortcuts while it has
/// the keys (see [`ClipEditorUi::takes_keys`]): Tab and Shift+Tab select notes.
pub const OWN_KEYS: [(Modifiers, Key); 3] = [
    (Modifiers::NONE, Key::Tab),
    (Modifiers::SHIFT, Key::Tab),
    (Modifiers::COMMAND, Key::L),
];

/// The digit keys and their velocity digits.
const DIGITS: [(Key, u8); 10] = [
    (Key::Num0, 0),
    (Key::Num1, 1),
    (Key::Num2, 2),
    (Key::Num3, 3),
    (Key::Num4, 4),
    (Key::Num5, 5),
    (Key::Num6, 6),
    (Key::Num7, 7),
    (Key::Num8, 8),
    (Key::Num9, 9),
];

/// The keys of the piano roll: delete, select all, copy, paste, duplicate,
/// transpose, move, length, quantize, split, velocity digits, next note,
/// draw mode and Esc.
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
    let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
    // The longer shortcuts first: Ctrl+U also matches Ctrl+Shift+U.
    if take(Modifiers::COMMAND | Modifiers::SHIFT, Key::U) {
        state.quantize_window = true;
    }
    // Ctrl+Shift+I adds a scene, thus the step input uses Ctrl+Shift+E.
    if take(Modifiers::COMMAND | Modifiers::SHIFT, Key::E) {
        state.step_input = !state.step_input;
        if state.step_input && state.insert >= midi.length() {
            state.insert = 0.0;
        }
    }
    let quantize = take(Modifiers::COMMAND, Key::U);
    let all = take(Modifiers::COMMAND, Key::A);
    let copy = take(Modifiers::COMMAND, Key::C);
    let paste_key = take(Modifiers::COMMAND, Key::V);
    let duplicate = take(Modifiers::COMMAND, Key::D);
    let split = take(Modifiers::COMMAND, Key::E);
    let loop_key = take(Modifiers::COMMAND, Key::L);
    // During the step input, Right is a rest, Left moves back and Backspace
    // goes back and removes the notes of the step. The chord that the step
    // input selects does not take these keys.
    if state.step_input {
        let keys = StepKeys {
            rest: take(Modifiers::NONE, Key::ArrowRight),
            left: take(Modifiers::NONE, Key::ArrowLeft),
            back: take(Modifiers::NONE, Key::Backspace),
        };
        if keys.rest || keys.left || keys.back {
            let step = state.new_length(signature);
            midi_tools::step_keys(state, clip, midi, step, keys, actions);
            return;
        }
    }
    let delete = take(Modifiers::NONE, Key::Delete) | take(Modifiers::NONE, Key::Backspace);
    let up = take(Modifiers::NONE, Key::ArrowUp);
    let down = take(Modifiers::NONE, Key::ArrowDown);
    let left = take(Modifiers::NONE, Key::ArrowLeft);
    let right = take(Modifiers::NONE, Key::ArrowRight);
    let tab = take(Modifiers::NONE, Key::Tab);
    let escape = take(Modifiers::NONE, Key::Escape);
    let digit = DIGITS
        .into_iter()
        .find(|(key, _)| take(Modifiers::NONE, *key))
        .map(|(_, digit)| digit);
    // Single-letter keys belong to the computer keyboard piano while it is on.
    if !state.piano && take(Modifiers::NONE, Key::B) {
        state.draw = !state.draw;
    }
    if escape {
        state.selection.clear();
    }
    if tab {
        let current = (state.selection.len() == 1).then(|| state.selection[0]);
        if let Some(index) = edits::next_note(midi.notes(), current.as_ref(), !shift) {
            let note = midi.notes()[index];
            state.selection = vec![note];
            state.insert = note.start;
        }
    }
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
    if paste_key {
        paste(state, clip, midi, actions);
    }
    if split {
        tools::apply_edit(state, clip, midi, NoteEdit::Split(state.insert), actions);
        return;
    }
    if loop_key {
        midi_tools::loop_to_selection(state, clip, signature, actions);
        return;
    }
    if state.selection.is_empty() {
        return;
    }
    if let Some(digit) = digit {
        let velocity = edits::digit_velocity(digit);
        tools::apply_edit(state, clip, midi, NoteEdit::Velocity(velocity), actions);
        return;
    }
    if delete {
        delete_selection(state, clip, midi, actions);
        return;
    }
    if duplicate {
        duplicate_selection(state, clip, midi, signature, actions);
        return;
    }
    if up || down {
        let step = if shift { 12 } else { 1 };
        let semitones = if up { step } else { -step };
        tools::apply_edit(state, clip, midi, NoteEdit::Transpose(semitones), actions);
        return;
    }
    if left || right {
        let step = if shift && !alt {
            f64::from(signature.ticks_per_bar())
        } else {
            state.move_step(signature)
        };
        let ticks = if right { step } else { -step };
        let (kind, label) = if alt {
            (NoteDragKind::Length, "Change note length")
        } else {
            (NoteDragKind::Move, "Move notes")
        };
        let drag = NoteDrag {
            kind,
            origin: Place::default(),
            ticks,
            pitch: 0,
            velocity: 0,
            copy: false,
        };
        let moved = moved_notes(&state.selection, drag, midi.length());
        let notes = replace_notes(midi.notes(), &state.selection, &moved);
        state.selection = moved;
        actions.push(Action::SetNotes(clip, notes, label.into()));
    }
}

/// Paste the notes of the clipboard at the insert position.
fn paste(state: &mut ClipEditorUi, clip: ClipRef, midi: &MidiClip, actions: &mut Vec<Action>) {
    if state.clipboard.is_empty() {
        return;
    }
    let pasted: Vec<Note> = state
        .clipboard
        .iter()
        .map(|n| Note {
            start: n.start + state.insert,
            ..*n
        })
        .collect();
    let pasted = as_stored(midi, pasted);
    if pasted.is_empty() {
        return;
    }
    let span = state
        .clipboard
        .iter()
        .map(|n| n.start + n.length)
        .fold(0.0, f64::max);
    // The next paste goes after this one, not on top of it.
    state.insert += span;
    let mut notes = midi.notes().to_vec();
    notes.extend(&pasted);
    state.selection = pasted;
    actions.push(Action::SetNotes(clip, notes, "Paste notes".into()));
}

/// Give the notes as the clip `midi` stores them: without the notes after
/// the clip end, and with the notes over the end cut at the end. A selection
/// must hold the stored notes, or Delete and the moves do not find them.
fn as_stored(midi: &MidiClip, notes: Vec<Note>) -> Vec<Note> {
    MidiClip::new(notes, midi.length(), midi.looped)
        .notes()
        .to_vec()
}

/// Delete the selected notes.
fn delete_selection(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let notes: Vec<Note> = midi
        .notes()
        .iter()
        .filter(|n| !state.selection.contains(n))
        .copied()
        .collect();
    state.selection.clear();
    actions.push(Action::SetNotes(clip, notes, "Delete notes".into()));
}

/// Put a copy of the selected notes after the selection, on the grid.
fn duplicate_selection(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    if state.selection.is_empty() {
        return;
    }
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
        .collect();
    let copies = as_stored(midi, copies);
    if copies.is_empty() {
        return;
    }
    let mut notes = midi.notes().to_vec();
    notes.extend(&copies);
    state.selection = copies;
    actions.push(Action::SetNotes(clip, notes, "Duplicate notes".into()));
}

/// Show the clip envelopes of a slot or of a timeline clip: a button for the
/// parameter and the lane editor.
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
    let lanes = controller.project().lanes(owner).unwrap_or_default();
    if state.envelope_clip != state.clip {
        // A new clip: show its first envelope with points.
        state.envelope_clip = state.clip;
        if let Some(first) = lanes.iter().find(|l| !l.envelope.is_empty()) {
            state.envelope_target = first.target;
        }
    }
    let Some(info) = state.envelope_info(controller, track) else {
        return;
    };
    let envelope = lane(lanes, info.target).map(|l| &l.envelope);
    let base = controller.value_on(track, info.target, info.scale);
    let header = Rect::from_min_size(
        rect.min + Vec2::new(0.0, 2.0),
        Vec2::new(rect.width(), 22.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(header), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Clip envelope").strong())
                .hint("While the clip plays, its envelopes replace the arrangement automation of the track. They repeat with the clip.");
            let size = Vec2::new(220.0, ui.spacing().interact_size.y);
            let choose = ui
                .add_sized(size, Button::new(info.name()).truncate().right_text("⏷"))
                .hint_with(|| {
                    format!("{}: click to find another parameter of the track", info.name())
                });
            if choose.clicked() {
                actions.push(Action::ChooseClipEnvelope(owner, choose.rect));
            }
            let has_points = envelope.is_some_and(|envelope| !envelope.is_empty());
            if ui
                .add_enabled(has_points, Button::new("Clear"))
                .why("Clear: the envelope has no points")
                .hint("Remove the points of this envelope")
                .clicked()
            {
                actions.push(Action::ClearAutomation(owner, Some(info.target)));
            }
            // D14: the value now, at the play position or without automation.
            let played = state
                .play
                .and_then(|tick| envelope?.value_at(tick, info.scale.holds()));
            let (value, hint) = match played {
                Some(value) => (value, "The value of the envelope at the play position"),
                None => (
                    base.unwrap_or_default(),
                    "The value of the track without this envelope",
                ),
            };
            ui.label(RichText::new(info.scale.format(value)).strong())
                .hint(hint);
        });
    });

    let lane_rect = Rect::from_min_max(
        Pos2::new(rect.left() + state.margins[0], header.bottom() + 4.0),
        rect.max - Vec2::new(state.margins[1], 2.0),
    );
    let axis = TimeAxis {
        left: lane_rect.left(),
        scroll: state.scroll,
        points_per_tick: f64::from(state.zoom) / f64::from(TICKS_PER_QUARTER),
    };
    let points = envelope.map_or(&[][..], |envelope| envelope.points());
    let signature = controller.settings().time_signature;
    let edit = LaneEdit {
        owner,
        target: info.target,
        points,
        scale: info.scale,
        overridden: false,
        color: Color32::from_rgb(255, 170, 60),
        base,
        signature,
        cycle: state.snap_step(signature),
        shape_values: &|range| controller.shape_values(owner, info.target, range),
    };
    let step = state.snap_step(signature);
    let snap = move |tick: f64| {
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
            NoteDragKind::Start => {
                let end = note.start + note.length;
                let start = (note.start + drag.ticks).clamp(0.0, end - 1.0);
                Note {
                    start,
                    length: end - start,
                    ..*note
                }
            }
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

    #[test]
    fn edit_notes_opens_the_open_clip_then_the_first_clip() {
        let mut project = Project::new();
        project.add_scene("1");
        project.add_scene("2");
        let track = project.add_midi_track("Keys", None);
        let other = project.add_midi_track("Bass", None);
        assert_eq!(track_clip(&project, track, None), None);
        let midi = MidiClip::new(vec![note(0.0, 10.0, 60)], 1_000.0, true);
        project.set_slot(
            track,
            1,
            Some(sounder_model::SlotModel::new(
                "A",
                None,
                SlotClip::Midi(std::sync::Arc::new(midi.clone())),
            )),
        );
        project.set_slot(
            other,
            0,
            Some(sounder_model::SlotModel::new(
                "B",
                None,
                SlotClip::Midi(std::sync::Arc::new(midi)),
            )),
        );
        assert_eq!(
            track_clip(&project, track, None),
            Some(ClipRef::Slot(track, 1))
        );
        // An open clip of another track does not count.
        let open = Some(ClipRef::Slot(other, 0));
        assert_eq!(
            track_clip(&project, track, open),
            Some(ClipRef::Slot(track, 1))
        );
        assert_eq!(track_clip(&project, other, open), open);
    }

    #[test]
    fn a_painted_row_has_a_note_on_each_step() {
        let taken = note(960.0, 480.0, 60);
        let midi = MidiClip::new(vec![taken, note(0.0, 3840.0, 61)], 3840.0, true);
        let mut painted = vec![note(240.0, 480.0, 60)];
        paint_to(&mut painted, &midi, 240.0, 300.0);
        assert_eq!(
            painted,
            [note(240.0, 480.0, 60)],
            "the pointer is in its step"
        );
        // One jump of the pointer to the right, one to the left over the clip start.
        paint_to(&mut painted, &midi, 240.0, 1500.0);
        paint_to(&mut painted, &midi, 240.0, -50.0);
        let mut starts: Vec<f64> = painted.iter().map(|n| n.start).collect();
        starts.sort_by(f64::total_cmp);
        assert_eq!(starts, [0.0, 240.0, 480.0, 720.0, 1440.0]);
        assert!(painted.iter().all(|n| n.length == 240.0));
        paint_to(&mut painted, &midi, 240.0, 99_999.0);
        assert!(painted.iter().all(|n| n.start < 3840.0));
        assert_eq!(painted.len(), 14);
    }

    #[test]
    fn a_grid_cell_starts_at_or_before_the_tick() {
        let state = ClipEditorUi {
            grid: EditGrid::Sixteenth,
            ..Default::default()
        };
        let signature = TimeSignature::default();
        assert_eq!(state.cell_start(479.0, signature), 240.0);
        assert_eq!(state.cell_start(480.0, signature), 480.0);
    }

    #[test]
    fn quantize_text_counts_moved_notes() {
        assert_eq!(quantize_text(0), "Quantize: no note moved");
        assert_eq!(quantize_text(1), "Quantize: 1 note moved");
        assert_eq!(quantize_text(12), "Quantize: 12 notes moved");
    }

    #[test]
    fn palette_commands_set_the_editor_state() {
        let mut state = ClipEditorUi::default();
        assert_eq!(state.tool(), None);
        state.run(EditorCommand::Draw);
        // Without a clip, no tool shows.
        assert_eq!(state.tool(), None);
        state.open(ClipRef::Slot(TrackId(1), 0));
        assert_eq!(state.tool(), Some("Draw"));
        state.run(EditorCommand::StepInput);
        assert_eq!(state.tool(), Some("Step input"));
        state.run(EditorCommand::Generate);
        assert!(state.generate.open);
        state.run(EditorCommand::QuantizeSettings);
        assert!(state.quantize_window);
        state.run(EditorCommand::Quantize);
        assert!(state.quantize_request);
        assert_eq!(state.clip(), Some(ClipRef::Slot(TrackId(1), 0)));
    }

    fn note(start: f64, length: f64, pitch: u8) -> Note {
        Note {
            start,
            length,
            pitch,
            velocity: 100,
            chance: sounder_model::FULL_CHANCE,
            ..Default::default()
        }
    }

    #[test]
    fn move_drag_changes_time_and_pitch_in_clip_range() {
        let drag = NoteDrag {
            kind: NoteDragKind::Move,
            origin: Place::default(),
            ticks: 480.0,
            pitch: -2,
            velocity: 0,
            copy: false,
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
            origin: Place::default(),
            ticks: -500.0,
            pitch: 0,
            velocity: 0,
            copy: false,
        };
        assert_eq!(
            moved_notes(&[note(0.0, 240.0, 60)], drag, 3_840.0)[0].length,
            1.0
        );
    }

    #[test]
    fn snap_follows_time_signature_changes_over_a_timeline_clip() {
        // 4/4 from tick 0, 3/4 from tick 3840 (bar 2). The clip starts at tick 1920.
        let timeline = TempoTimeline::new(
            48_000.0,
            120.0,
            TimeSignature::default(),
            &[],
            &[(3_840.0, TimeSignature::new(3, 4).unwrap())],
        );
        let state = ClipEditorUi {
            grid: EditGrid::Bar,
            meter: Meter::of(&timeline, 1_920.0, 7_680.0),
            ..ClipEditorUi::default()
        };
        let signature = TimeSignature::default();
        // The 4/4 part counts from -1920 (tick 0): its next bar line is the change.
        assert_eq!(state.snapped(500.0, signature), 1_920.0);
        // The 3/4 bars start at 1920 (clip ticks): 1920, 4800, 7680.
        assert_eq!(state.snapped(4_500.0, signature), 4_800.0);
        assert_eq!(state.snapped(7_000.0, signature), 7_680.0);
        // A slot clip has no meter: bars of the project time signature.
        let slot = ClipEditorUi {
            grid: EditGrid::Bar,
            ..ClipEditorUi::default()
        };
        assert_eq!(slot.snapped(4_500.0, signature), 3_840.0);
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
            row: DEFAULT_ROW,
        };
        let y = grid.y_of(60).unwrap();
        assert_eq!(grid.pitch_at(y + 1.0), 60);
        assert_eq!(grid.pitch_at(y + DEFAULT_ROW - 1.0), 60);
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

    /// Phase 140: "Follow" does not turn the page of a clip that is in view.
    #[test]
    fn follow_keeps_a_clip_that_is_in_view() {
        let mut state = ClipEditorUi {
            zoom: 100.0,
            ..ClipEditorUi::default()
        };
        let length = 15_360.0; // 16 quarter notes: 1600 points.
        follow_play(&mut state, length - 10.0, length, 1600.0);
        assert_eq!(state.scroll, 0.0);
        // In a narrow view the page turns, and the loop start turns it back.
        follow_play(&mut state, 7_600.0, length, 800.0);
        assert!(state.scroll > 0.0);
        follow_play(&mut state, 10.0, length, 800.0);
        assert_eq!(state.scroll, 0.0);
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
        let zoom = 0.1;
        assert_eq!(
            EditGrid::ThirtySecond.ticks(signature, false, zoom),
            Some(120.0)
        );
        assert_eq!(EditGrid::Eighth.ticks(signature, true, zoom), Some(320.0));
        assert_eq!(
            EditGrid::Sixteenth.ticks(signature, true, zoom),
            Some(160.0)
        );
        assert_eq!(EditGrid::Bar.ticks(signature, false, zoom), Some(3_840.0));
        assert_eq!(EditGrid::Off.ticks(signature, true, zoom), None);
        let three_four = TimeSignature::new(3, 4).unwrap();
        assert_eq!(EditGrid::Bar.ticks(three_four, false, zoom), Some(2_880.0));
    }

    #[test]
    fn auto_grid_follows_the_zoom() {
        let signature = TimeSignature::default();
        // 80 points for a quarter note: a sixteenth note is 20 points.
        let zoom = 80.0 / 960.0;
        assert_eq!(EditGrid::auto(zoom, false), EditGrid::Sixteenth);
        assert_eq!(EditGrid::Auto.ticks(signature, false, zoom), Some(240.0));
        // Zoom in 4 times: a 1/32 step is 40 points.
        assert_eq!(EditGrid::auto(zoom * 4.0, false), EditGrid::ThirtySecond);
        // Triplets are smaller: at 80 points a 1/16T step is 13.3 points.
        assert_eq!(EditGrid::auto(zoom, true), EditGrid::Sixteenth);
        assert_eq!(EditGrid::auto(zoom * 0.8, true), EditGrid::Eighth);
        // Far out: a bar.
        assert_eq!(EditGrid::auto(0.0001, false), EditGrid::Bar);
        assert_eq!(
            EditGrid::Auto.label(EditGrid::Sixteenth, true),
            "Auto (1/16T)"
        );
    }

    #[test]
    fn row_zoom_keeps_the_pitch_under_the_pointer() {
        let mut state = ClipEditorUi {
            pitch_scroll: 600.0,
            ..ClipEditorUi::default()
        };
        // The pointer is 100 points under the top: row (600 + 100) / 12.
        let place = (600.0 + 100.0) / state.row;
        state.set_row(24.0, 100.0, 128, 300.0);
        assert_eq!(state.row, 24.0);
        assert!(((state.pitch_scroll + 100.0) / state.row - place).abs() < 1e-3);
        state.set_row(100.0, 0.0, 128, 300.0);
        assert_eq!(state.row, MAX_ROW);
        state.set_row(1.0, 0.0, 128, 300.0);
        assert_eq!(state.row, MIN_ROW);
    }

    #[test]
    fn start_drag_keeps_the_note_end() {
        let drag = NoteDrag {
            kind: NoteDragKind::Start,
            origin: Place::default(),
            ticks: 240.0,
            pitch: 0,
            velocity: 0,
            copy: false,
        };
        let moved = moved_notes(&[note(480.0, 480.0, 60)], drag, 3_840.0);
        assert_eq!(moved[0], note(720.0, 240.0, 60));
        let far = NoteDrag {
            ticks: 2_000.0,
            ..drag
        };
        let moved = moved_notes(&[note(480.0, 480.0, 60)], far, 3_840.0);
        assert_eq!(moved[0], note(959.0, 1.0, 60), "one tick stays");
        let early = NoteDrag {
            ticks: -2_000.0,
            ..drag
        };
        let moved = moved_notes(&[note(480.0, 480.0, 60)], early, 3_840.0);
        assert_eq!(moved[0], note(0.0, 960.0, 60), "the start stops at 0");
    }

    #[test]
    fn shift_drag_keeps_one_axis() {
        let grid = Grid {
            rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 400.0)),
            axis: TimeAxis {
                left: 0.0,
                scroll: 0.0,
                points_per_tick: 0.1,
            },
            pitch_scroll: 600.0,
            rows: Rows::new(|_| true),
            row: DEFAULT_ROW,
        };
        let drag = NoteDrag {
            kind: NoteDragKind::Move,
            origin: Place {
                tick: 1000.0,
                y: 700.0,
            },
            ticks: 0.0,
            pitch: 0,
            velocity: 0,
            copy: false,
        };
        // 48 points right (480 ticks) and 30 points down (about 2 rows).
        let pointer = Pos2::new(148.0, 130.0);
        let free = drag_change(drag, pointer, &grid, Some(240.0), false);
        assert_eq!(free.ticks, 480.0);
        assert!(free.pitch < 0);
        let locked = drag_change(drag, pointer, &grid, Some(240.0), true);
        assert_eq!((locked.ticks, locked.pitch), (480.0, 0));
        let down = drag_change(drag, Pos2::new(110.0, 160.0), &grid, Some(240.0), true);
        assert_eq!(down.ticks, 0.0, "the larger move is vertical");
        assert!(down.pitch < 0);
    }

    #[test]
    fn line_drag_sets_values_along_the_line() {
        let lane = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(400.0, 127.0));
        let axis = TimeAxis {
            left: 0.0,
            scroll: 0.0,
            points_per_tick: 0.1,
        };
        let notes = [
            note(0.0, 10.0, 60),
            note(1_000.0, 10.0, 60),
            note(2_000.0, 10.0, 60),
            note(3_000.0, 10.0, 60),
        ];
        // From x 0 at value 27 up to x 200 at value 127: a crescendo.
        let from = Pos2::new(0.0, 100.0);
        let to = Pos2::new(200.0, 0.0);
        let (targets, changed) = line_notes(
            &notes,
            &[],
            false,
            &axis,
            (from, to),
            lane,
            NoteValue::Velocity,
        );
        assert_eq!(targets.len(), 3, "the note at x 300 is not under the line");
        let velocities: Vec<u8> = changed.iter().map(|n| n.velocity).collect();
        assert_eq!(velocities, [27, 77, 127]);
        // With the selection only, one note changes.
        let (targets, changed) = line_notes(
            &notes,
            &notes[1..2],
            true,
            &axis,
            (from, to),
            lane,
            NoteValue::Chance,
        );
        assert_eq!(targets, [notes[1]]);
        assert_eq!(changed[0].chance, 61, "chance goes up to 100");
    }

    #[test]
    fn velocity_drag_changes_velocity_in_range() {
        let drag = NoteDrag {
            kind: NoteDragKind::Velocity,
            origin: Place::default(),
            ticks: 0.0,
            pitch: 0,
            velocity: 40,
            copy: false,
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
    fn paste_after_the_clip_end_makes_no_edit() {
        // D39: an empty paste made an undo step that changed nothing.
        let midi = MidiClip::new(vec![note(0.0, 10.0, 60)], 1_000.0, true);
        let mut state = ClipEditorUi {
            clipboard: vec![note(0.0, 10.0, 62)],
            insert: 2_000.0,
            ..Default::default()
        };
        let mut actions = Vec::new();
        paste(
            &mut state,
            ClipRef::Slot(TrackId(1), 0),
            &midi,
            &mut actions,
        );
        assert!(actions.is_empty(), "{actions:?}");
        state.selection = vec![note(900.0, 50.0, 60)];
        duplicate_selection(
            &mut state,
            ClipRef::Slot(TrackId(1), 0),
            &midi,
            TimeSignature::default(),
            &mut actions,
        );
        assert!(actions.is_empty(), "{actions:?}");
    }

    #[test]
    fn a_pasted_note_over_the_end_is_selected_as_stored() {
        // D42: the selection kept the long note, the clip stored a short one.
        let midi = MidiClip::new(Vec::new(), 1_000.0, true);
        let mut state = ClipEditorUi {
            clipboard: vec![note(0.0, 200.0, 62)],
            insert: 900.0,
            ..Default::default()
        };
        let mut actions = Vec::new();
        paste(
            &mut state,
            ClipRef::Slot(TrackId(1), 0),
            &midi,
            &mut actions,
        );
        let Some(Action::SetNotes(_, notes, _)) = actions.pop() else {
            panic!("no paste");
        };
        let stored = midi.with_notes(notes);
        assert_eq!(stored.notes(), state.selection);
        // Delete finds the note.
        delete_selection(
            &mut state,
            ClipRef::Slot(TrackId(1), 0),
            &stored,
            &mut actions,
        );
        let Some(Action::SetNotes(_, notes, _)) = actions.pop() else {
            panic!("no delete");
        };
        assert!(notes.is_empty());
    }

    #[test]
    fn paste_moves_the_insert_position() {
        // D42: a second paste put the notes on top of the first ones.
        let midi = MidiClip::new(Vec::new(), 3_840.0, true);
        let mut state = ClipEditorUi {
            clipboard: vec![note(0.0, 240.0, 60), note(480.0, 240.0, 62)],
            insert: 960.0,
            ..Default::default()
        };
        let mut actions = Vec::new();
        paste(
            &mut state,
            ClipRef::Slot(TrackId(1), 0),
            &midi,
            &mut actions,
        );
        assert_eq!(state.insert, 960.0 + 720.0);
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
