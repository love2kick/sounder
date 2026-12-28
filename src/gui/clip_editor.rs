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

mod again;
mod draw_mode;
mod edits;
mod envelopes;
mod generate;
mod ghosts;
mod header;
mod keys;
mod length_fields;
mod meter;
mod midi_tools;
mod note_area;
mod note_commands;
mod note_drag;
mod note_grid;
mod note_lane;
mod note_menu;
mod note_paint;
mod note_view;
mod pen;
mod pitch_view;
mod quantize;
mod requests;
mod ruler;
mod scale_view;
mod shortcuts;
mod snap;
mod step_input;
#[cfg(test)]
mod test_access;
mod titles;
mod tools;
mod value_lane;

use std::collections::VecDeque;

use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Ui, Vec2};
use sounder_core::midi::Scale;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::{AutomationOwner, AutomationTarget, Note, SlotClip};

use crate::controller::{ClipRef, Controller, TargetInfo};
use crate::gui::actions::Action;
use crate::gui::control_lane::{self, ControlDrag};
use crate::gui::envelope::{LaneState, TimeAxis};
use crate::gui::{audio_panel, devices, drums, line_light, warp_view};
pub use again::NoteCommand;
use envelopes::clip_envelopes;
use generate::{GenerateUi, generate_window};
use ghosts::{Ghost, GhostKey, ghost_notes};
use header::header;
use keys::{KeyPress, keys, pad_names, update_preview};
pub(super) use length_fields::drag_field;
use meter::Meter;
use note_area::note_area;
use note_commands::select_pitch;
use note_drag::NoteDrag;
use note_grid::{Grid, Place};
use note_lane::{Lane, MAX_LANE_HEIGHT, MIN_LANE_HEIGHT, lane_buttons, lane_edge};
use note_paint::play_line;
use note_view::{
    DEFAULT_ROW, DEFAULT_ZOOM, ViewPlace, drag_axes, fit_time, follow_play, handle_wheel,
    scroll_at_edges, shows_play,
};
use quantize::{quantize_selection, quantize_window};
pub use requests::EditorCommand;
use ruler::{RULER, ruler};
use scale_view::Fold;
pub use shortcuts::OWN_KEYS;
use shortcuts::shortcuts;
use snap::{EditGrid, snap_tick};
use step_input::step_input;
pub use titles::{clip_label, title, track_clip};
use titles::{clip_track, playing_clip, timeline_clip_length};
use value_lane::{NoteValue, ValueDrag, value_lane};

/// The width of the keyboard column in points.
const KEY_WIDTH: f32 = 46.0;

/// The width of the keyboard column of a drum track: the names of the pads fit.
const PAD_KEY_WIDTH: f32 = 96.0;

/// The gap between the notes and the lane in points: the handle of the lane height.
const LANE_GAP: f32 = 5.0;

/// The height of the clip envelope editor in points.
const ENVELOPE_HEIGHT: f32 = 110.0;

/// The velocity of a new note before the user sets one.
const NEW_VELOCITY: u8 = 100;

/// The pitch at the center of the view for a clip without notes (C4).
const DEFAULT_PITCH: u8 = 60;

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
    warp: warp_view::WarpView,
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
    generate: GenerateUi,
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
    /// The last note command, until the window takes it for "Again".
    done: Option<NoteCommand>,
    /// The rectangle of the notes in the last frame, for the window tests.
    #[cfg(test)]
    pub(super) notes_rect: Option<Rect>,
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
            warp: warp_view::WarpView::default(),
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
            generate: GenerateUi::default(),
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
            done: None,
            #[cfg(test)]
            notes_rect: None,
        }
    }
}

/// The text of the editor without a clip.
const EMPTY_TEXT: &str = "No clip. Click a clip name in a slot or on the timeline to edit it here. \
     To make a MIDI clip, click \"+ 4 bars\" in an empty slot, or double-click an empty place of a MIDI track row. \
     Ctrl+Shift+T adds a MIDI track. Ctrl+Shift+P finds any command.";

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
    line_light::separator(ui);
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
                audio_panel::show(ui, controller, clip, actions);
            });
            let envelopes = state.show_envelope.then(|| {
                let top = (view.bottom() - ENVELOPE_HEIGHT).max(view.top() + view.height() / 2.0);
                let rect = Rect::from_min_max(Pos2::new(view.left(), top), view.max);
                view.max.y = top;
                rect
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(view), |ui| {
                warp_view::show(ui, controller, &mut state.warp, id, actions);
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
        quantize_window(ui, controller, state, clip, midi, signature, actions);
        generate_window(ui, controller, state, clip, midi, actions);
        let step = state.new_length(signature);
        step_input(controller, state, clip, track, midi, step, actions);
        line_light::separator(ui);
    }

    if let Some((_, midi)) = &midi
        && controller.pad_notes(track).is_some()
    {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut state.drum_piano_roll, false, "Steps");
            ui.selectable_value(&mut state.drum_piano_roll, true, "Piano roll");
            line_light::separator(ui);
            devices::drum_owner(ui, controller, track);
            playing_clip(ui, controller, clip, track, actions);
        });
        if !state.drum_piano_roll {
            let view = drums::StepView {
                clip,
                track,
                play: state.play,
                play_steps,
                bar: f64::from(signature.ticks_per_bar()),
                follow: *follow,
            };
            drums::step_view(ui, controller, &view, midi, actions);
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
            audio_panel::show(ui, controller, clip, actions);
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
            let lit = drums::lights(ui, controller, track);
            let column = keys(ui, &grid, (&pads, lit), state, &mut pressed);
            if let Some(pitch) = column.select {
                select_pitch(state, midi, pitch, ui.input(|i| i.modifiers.shift));
            }
            if column.zoom != 0.0 {
                let anchor = column.anchor - grid_rect.top();
                let row = state.row + column.zoom * 0.1;
                state.set_row(row, anchor, grid.rows.pitches.len(), grid_rect.height());
            }
            lane_buttons(ui, lane_rect, state, midi);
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

/// Split `area` into the audio clip panel at the left and the rest.
fn split_panel(area: Rect) -> (Rect, Rect) {
    let width = audio_panel::WIDTH.min(area.width() / 2.0);
    let panel = Rect::from_min_size(area.min, Vec2::new(width, area.height()));
    let rest = Rect::from_min_max(Pos2::new(panel.right() + 8.0, area.top()), area.max);
    (panel, rest)
}
