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
mod drags;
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
mod note_widgets;
mod open_clip;
mod pen;
mod piano_roll;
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

use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Ui, Vec2};
use sounder_engine::TrackId;
use sounder_model::{AutomationOwner, MidiClip, Note, SlotClip};

use crate::controller::{ClipRef, Controller};
use crate::gui::actions::Action;
use crate::gui::{audio_panel, devices, drums, line_light, warp_view};
pub use again::NoteCommand;
use drags::Drags;
use envelopes::{ENVELOPE_HEIGHT, EnvelopeView, clip_envelopes};
use generate::{GenerateUi, generate_window};
use ghosts::Ghosts;
use header::header;
use keys::Press;
pub(super) use length_fields::drag_field;
use meter::Meter;
use note_commands::NewNote;
use note_lane::LaneChoice;
use note_view::NoteView;
use open_clip::OpenClip;
use piano_roll::piano_roll;
use quantize::{QuantizeUi, quantize_selection, quantize_window};
pub use requests::EditorCommand;
use requests::{Keyboard, Report};
use scale_view::ScaleView;
pub use shortcuts::OWN_KEYS;
use snap::SnapGrid;
use step_input::{StepInput, step_input};
pub use titles::{clip_label, title, track_clip};
use titles::{clip_track, playing_clip, timeline_clip_length};

/// The width of the keyboard column in points.
const KEY_WIDTH: f32 = 46.0;

/// The width of the keyboard column of a drum track: the names of the pads fit.
const PAD_KEY_WIDTH: f32 = 96.0;

/// The state of the clip editor.
#[derive(Default)]
pub struct ClipEditorUi {
    /// The clip in the editor.
    clip: Option<ClipRef>,
    /// The play position in the clip content in ticks in this frame, or `None`.
    play: Option<f64>,
    selection: Vec<Note>,
    /// The insert position for a paste, in ticks from the clip start.
    insert: f64,
    clipboard: Vec<Note>,
    /// Tells if a click adds a note and a drag paints notes.
    draw: bool,
    /// The press that plays a note for the user now, and its track.
    preview: Option<(TrackId, Press)>,
    /// The clip name while the user types it.
    name_edit: Option<String>,
    /// Tells if a clip on a drum track shows the piano roll instead of the step view.
    drum_piano_roll: bool,
    view: NoteView,
    snap: SnapGrid,
    scale: ScaleView,
    drags: Drags,
    new_note: NewNote,
    steps: StepInput,
    quantize: QuantizeUi,
    /// The values of the transform tools.
    tools: midi_tools::ToolSettings,
    /// The "Generate…" window.
    generate: GenerateUi,
    lane: LaneChoice,
    ghosts: Ghosts,
    envelope: EnvelopeView,
    /// The view of an audio clip: the warp markers.
    warp: warp_view::WarpView,
    keyboard: Keyboard,
    report: Report,
    /// The rectangle of the notes in the last frame, for the window tests.
    #[cfg(test)]
    pub(super) notes_rect: Option<Rect>,
}

/// The settings of the window that the editor uses and changes.
pub struct EditorSettings<'a> {
    /// The "Follow" setting of the Arrangement view.
    pub follow: &'a mut bool,
    /// Tells if a click on a step of the step view plays the pad.
    pub play_steps: bool,
    /// The height of the lane under the notes in points: a drag of the lane edge changes it.
    pub lane_height: &'a mut f32,
}

/// The text of the editor without a clip.
const EMPTY_TEXT: &str = "No clip. Click a clip name in a slot or on the timeline to edit it here. \
     To make a MIDI clip, click \"+ 4 bars\" in an empty slot, or double-click an empty place of a MIDI track row. \
     Ctrl+Shift+T adds a MIDI track. Ctrl+Shift+P finds any command.";

/// Show the clip editor. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    mut settings: EditorSettings<'_>,
    actions: &mut Vec<Action>,
) {
    state.drags.end_lost(ui);
    let Some((clip, track)) = state
        .clip
        .and_then(|c| Some((c, clip_track(controller, c)?)))
    else {
        state.clip = None;
        state.quantize.request = false;
        ui.weak(EMPTY_TEXT);
        return;
    };
    state.play = controller.clip_play_position(clip);
    header(
        ui,
        controller,
        state,
        (clip, track),
        settings.follow,
        actions,
    );
    line_light::separator(ui);
    let midi = controller.midi_clip(clip).map(|(_, midi)| midi);
    state.snap.meter = clip_meter(controller, clip, midi.as_deref());
    if let Some(midi) = &midi {
        let signature = (state.snap.meter.at(0.0))
            .map_or(controller.settings().time_signature, |(_, signature)| {
                signature
            });
        let open = OpenClip {
            id: clip,
            track,
            midi,
            signature,
        };
        midi_editor(ui, controller, state, open, &mut settings, actions);
    } else {
        audio_editor(ui, controller, state, (clip, track), actions);
    }
}

/// Give the time signatures over a timeline clip. A slot clip has none: it uses the time
/// signature of the project.
fn clip_meter(controller: &Controller, clip: ClipRef, midi: Option<&MidiClip>) -> Meter {
    match (clip, midi) {
        (ClipRef::Timeline(id), Some(midi)) => controller
            .project()
            .clip(id)
            .map(|(_, c)| Meter::of(&controller.tempo_timeline_48k(), c.start(), midi.length()))
            .unwrap_or_default(),
        _ => Meter::default(),
    }
}

/// Show a MIDI clip: the tools, then the steps of a drum track, or the piano roll with the
/// clip envelopes.
fn midi_editor(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    settings: &mut EditorSettings<'_>,
    actions: &mut Vec<Action>,
) {
    state
        .scale
        .follow_project(controller.project().song().scale);
    if std::mem::take(&mut state.quantize.request) {
        quantize_selection(state, clip, actions);
    }
    let edited = clip.edited(actions);
    let clip = clip.or(edited.as_ref());
    tools::toolbar(ui, state, clip, actions);
    quantize_window(ui, controller, state, clip, actions);
    generate_window(ui, controller, state, clip, actions);
    let edited = clip.edited(actions);
    let clip = clip.or(edited.as_ref());
    step_input(controller, state, clip, actions);
    let edited = clip.edited(actions);
    let clip = clip.or(edited.as_ref());
    line_light::separator(ui);
    if controller.pad_notes(clip.track).is_some() {
        drum_choice(ui, controller, state, clip, actions);
        if !state.drum_piano_roll {
            let view = drums::StepView {
                clip: clip.id,
                track: clip.track,
                play: state.play,
                play_steps: settings.play_steps,
                bar: f64::from(clip.signature.ticks_per_bar()),
                follow: *settings.follow,
            };
            drums::step_view(ui, controller, &view, clip.midi, actions);
            return;
        }
    }
    let area = ui.available_rect_before_wrap();
    let height = if state.envelope.shows {
        ENVELOPE_HEIGHT
    } else {
        0.0
    };
    let bottom = area.bottom() - height;
    let notes = Rect::from_min_max(area.min, Pos2::new(area.right(), bottom));
    piano_roll(ui, controller, state, clip, notes, settings, actions);
    if state.envelope.shows {
        let rect = Rect::from_min_max(Pos2::new(area.left(), bottom), area.max);
        envelopes_of(ui, controller, state, (clip.id, clip.track), rect, actions);
    }
}

/// The row over a clip of a drum track: the choice of the steps or the piano roll, the drum
/// device and the clip that plays.
fn drum_choice(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.drum_piano_roll, false, "Steps");
        ui.selectable_value(&mut state.drum_piano_roll, true, "Piano roll");
        line_light::separator(ui);
        devices::drum_owner(ui, controller, clip.track);
        playing_clip(ui, controller, clip.id, clip.track, actions);
    });
}

/// Show an audio clip: its panel at the left. At the right, a timeline clip has the warp view
/// and a slot clip has its envelopes.
fn audio_editor(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    (clip, track): (ClipRef, TrackId),
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    if let ClipRef::Slot(track, scene) = clip
        && project.slot(track, scene).is_none()
    {
        return;
    }
    let (panel, mut rest) = split_panel(ui.available_rect_before_wrap());
    ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
        audio_panel::show(ui, controller, clip, actions);
    });
    let envelopes = match clip {
        ClipRef::Timeline(id) => {
            let envelopes = state.envelope.shows.then(|| {
                let top = (rest.bottom() - ENVELOPE_HEIGHT).max(rest.top() + rest.height() / 2.0);
                let rect = Rect::from_min_max(Pos2::new(rest.left(), top), rest.max);
                rest.max.y = top;
                rect
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(rest), |ui| {
                warp_view::show(ui, controller, &mut state.warp, id, actions);
            });
            envelopes
        }
        ClipRef::Slot(..) => {
            state.scale.follow_project(project.song().scale);
            state.view.margins = [KEY_WIDTH, 0.0];
            Some(slot_note(ui, rest))
        }
    };
    if let Some(rect) = envelopes {
        envelopes_of(ui, controller, state, (clip, track), rect, actions);
    }
}

/// Show the text over the envelopes of an audio slot clip in `area`. Give the place of the
/// envelopes.
fn slot_note(ui: &mut Ui, area: Rect) -> Rect {
    let bottom = area.bottom() - ENVELOPE_HEIGHT;
    ui.allocate_rect(
        Rect::from_min_max(area.min, Pos2::new(area.right(), bottom)),
        Sense::hover(),
    );
    ui.painter().text(
        area.left_top() + Vec2::new(8.0, 8.0),
        Align2::LEFT_TOP,
        "The clip envelopes of the slot are below.",
        FontId::proportional(13.0),
        ui.visuals().weak_text_color(),
    );
    Rect::from_min_max(Pos2::new(area.left(), bottom), area.max)
}

/// Show the clip envelopes of `clip` in `rect`.
fn envelopes_of(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    (clip, track): (ClipRef, TrackId),
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let (owner, length) = match clip {
        ClipRef::Timeline(id) => (
            AutomationOwner::Clip(track, id),
            timeline_clip_length(controller, id),
        ),
        ClipRef::Slot(track, scene) => {
            let Some(slot) = controller.project().slot(track, scene) else {
                return;
            };
            let length = match &slot.clip {
                SlotClip::Midi(clip) => clip.length(),
                SlotClip::Audio(audio) => audio.content_ticks(controller.settings().tempo),
            };
            (AutomationOwner::Slot(track, scene), length)
        }
    };
    clip_envelopes(ui, controller, state, (owner, length), rect, actions);
}

/// Split `area` into the audio clip panel at the left and the rest.
fn split_panel(area: Rect) -> (Rect, Rect) {
    let width = audio_panel::WIDTH.min(area.width() / 2.0);
    let panel = Rect::from_min_size(area.min, Vec2::new(width, area.height()));
    let rest = Rect::from_min_max(Pos2::new(panel.right() + 8.0, area.top()), area.max);
    (panel, rest)
}
