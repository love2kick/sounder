//! The drum machine views: the pad view in the device panel and the step
//! view of a MIDI clip on a drum track.

use eframe::egui::{self, Color32, Id, TextStyle, Ui, Vec2};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::drums::{VOICE, VOICE_NAMES, Voice, pad_of_param, pad_param};
use sounder_model::{InstrumentModel, MidiClip, StepSettings, TrackId, TrackModel};
use sounder_ui::cell;

use super::actions::{Action, DialogAction};
use crate::controller::{ClipRef, Controller};
use crate::gui::info::Hint;
use pads::{SMALL_PAD_SIZE, pads, pads_width};

mod pad_editor;
mod pad_handles;
mod pads;
mod step_cell;
mod step_grid;
mod step_lane;
mod step_paint;
mod step_toolbar;
mod step_view;

#[cfg(test)]
pub(super) use pads::pad_rect;
pub use pads::{lights, pad_at};
pub use step_view::{StepView, clip_picture, step_view};

/// The size of a pad button in the device panel.
const PAD_SIZE: Vec2 = Vec2::new(72.0, 44.0);

/// The width of the device panel around the pads and the pad editor: the
/// margins of the box and the scroll bar, in points.
const PANEL_MARGIN: f32 = 28.0;

/// The height of the title row above the pads in the box of the drum machine,
/// with its margins, in points.
const TITLE_ROW: f32 = 38.0;

/// The height of the row with the routes and the kit buttons in points, when
/// the title row has no room for them.
const TOOLS_ROW: f32 = 24.0;

/// The longest text of a note without a pad in characters: "C#-1: no pad".
const LONE_NOTE_CHARS: usize = 12;

/// The buttons of the kit files.
const KIT_BUTTONS: [&str; 2] = ["Load kit…", "Save kit…"];

/// The color of a selected pad and of a step. A pad with a sound has the
/// `pad` token of the palette.
const SELECTED_COLOR: Color32 = Color32::from_rgb(230, 150, 50);
const STEP_COLOR: Color32 = Color32::from_rgb(230, 150, 50);

/// The color of a pad that plays.
pub(super) const LIT_COLOR: Color32 = Color32::from_rgb(250, 225, 120);

/// The smallest and the largest width of the row names of the step view: the
/// column fits the longest pad name.
const ROW_NAME_WIDTH: [f32; 2] = [60.0, 220.0];

/// The space between the columns of a step row in points. The steps have no space.
const COLUMN_GAP: f32 = 4.0;

fn open_clip_id() -> Id {
    Id::unique("sounder-drum-open-clip")
}

/// Keep the clip of the editor for the marks of the pads.
pub fn set_open_clip(ctx: &egui::Context, clip: Option<ClipRef>) {
    ctx.data_mut(|d| d.insert_temp(open_clip_id(), clip));
}

/// Give the name of a pad: the sample file name, or the voice name.
pub fn pad_name(instrument: &InstrumentModel, pad: usize) -> String {
    let voice = Voice::from_value(
        instrument
            .params
            .get(pad_param(pad, VOICE))
            .copied()
            .unwrap_or(0.0),
    );
    if voice == Voice::Sample {
        return instrument
            .sample(pad)
            .and_then(|s| s.file.as_ref())
            .and_then(|f| f.file_stem())
            .map_or_else(
                || "(no sample)".to_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
    }
    VOICE_NAMES[voice.value() as usize].to_owned()
}

/// Give the place of the selected pad of a track in the egui memory. The
/// device panel and the step view share it.
fn selected_id(track: TrackId) -> Id {
    Id::unique(("drum-pad", track.0))
}

/// Give the width of the MIDI routes and of [`kit_tools`] in points.
pub fn tools_width(ui: &Ui, track: &TrackModel) -> f32 {
    let kit = KIT_BUTTONS.map(|text| super::button_width(ui, text, TextStyle::Button));
    let font = super::small_mono(ui.style());
    let note = cell::chars_width(ui, &font, LONE_NOTE_CHARS);
    super::routing::compact_width(ui, track)
        + kit.iter().sum::<f32>()
        + note
        + 3.0 * ui.spacing().item_spacing.x
}

/// Tell if `width` more points fit into the title row `ui` of a drum machine
/// without a scroll of the device panel.
pub fn title_has_room(ui: &Ui, width: f32) -> bool {
    let used = ui.min_rect().width() + ui.spacing().item_spacing.x;
    used + width <= ui.clip_rect().width() - PANEL_MARGIN
}

/// Show the buttons that load and save the kit of a drum machine, and the last
/// note that no pad plays.
pub fn kit_tools(ui: &mut Ui, controller: &Controller, track: TrackId, actions: &mut Vec<Action>) {
    if ui
        .button(KIT_BUTTONS[0])
        .hint("Load the samples and the settings of all pads from a kit file")
        .clicked()
    {
        actions.push(DialogAction::Kit(track, false).into());
    }
    if ui
        .button(KIT_BUTTONS[1])
        .hint("Save the samples and the settings of all pads to a kit file")
        .clicked()
    {
        actions.push(DialogAction::Kit(track, true).into());
    }
    let lone = controller.note_without_pad(track);
    if let Some((_, left)) = lone {
        ui.ctx().request_repaint_after(left);
    }
    let text = lone.map_or_else(String::new, |(note, _)| {
        format!("{}: no pad", sounder_dsp::param::note_name(note))
    });
    cell::small_value_text(ui, &text, LONE_NOTE_CHARS)
        .hint("The last note that no pad plays. Set the note of a pad with its Note knob.");
}

/// Show the drum machine of a track: the pads and the editor of the selected
/// pad. Add the actions of the user to `actions`.
///
/// The pads are small in a narrow view: the editor gets the width.
/// `tools_row` tells that the routes and the kit buttons have their own row.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    instrument: &InstrumentModel,
    tools_row: bool,
    actions: &mut Vec<Action>,
) {
    let mut selected = ui
        .data(|d| d.get_temp::<usize>(selected_id(track)))
        .unwrap_or(0);
    if let Some(index) = super::knob_link::wanted_instrument(ui.ctx(), track)
        && let Some(pad) = pad_of_param(index)
    {
        selected = pad;
    }
    // The size of the view, not the place in it: a scroll changes nothing.
    let view = ui.clip_rect().size();
    let spacing = ui.spacing().item_spacing.x;
    let room = |pads: Vec2| view.x - PANEL_MARGIN - pads_width(ui, pads) - 6.0 - 2.0 * spacing;
    let size = if room(PAD_SIZE) >= pad_editor::wide_width() {
        PAD_SIZE
    } else {
        SMALL_PAD_SIZE
    };
    let rows = TITLE_ROW + if tools_row { TOOLS_ROW } else { 0.0 };
    let room = Vec2::new(room(size), view.y - rows);
    sounder_ui::widgets::parts_row(ui, |ui, lines| {
        ui.vertical(|ui| {
            let look = (size, &lights(ui, controller, track));
            pads(
                ui,
                controller,
                track,
                instrument,
                &mut selected,
                look,
                actions,
            );
        });
        lines.next(ui);
        ui.vertical(|ui| {
            pad_editor::show(ui, controller, (track, selected), instrument, room, actions);
        });
    });
    ui.data_mut(|d| d.insert_temp(selected_id(track), selected));
}

/// The settings of the step view: the clip settings or the defaults (1/16 notes).
pub fn settings_of(midi: &MidiClip) -> StepSettings {
    midi.steps()
        .cloned()
        .unwrap_or_else(|| StepSettings::new(f64::from(TICKS_PER_QUARTER) / 4.0))
}

#[cfg(test)]
mod velocity_tests;

#[cfg(test)]
mod tests;
