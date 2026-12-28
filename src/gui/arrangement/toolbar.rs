//! The buttons above the timeline.

use eframe::egui::{self, Button, RichText, Ui};
use sounder_model::{ClipId, Quantization, TimelineContent};

use super::clip_controls::selected_clip_controls;
use super::groove_menu::groove_menu;
use super::{ArrangementUi, ShownLanes};
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, ClipAction, HistoryAction, TransportAction};
use crate::gui::info::Hint;
use crate::gui::theme::{Palette, on_color};
use crate::gui::{audio_panel, line_light};

/// The buttons above the timeline. `shown` are the lanes that show now. Give `true`
/// if the user clicked "↕ Fit" (fit the tracks).
pub(super) fn toolbar(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    shown: ShownLanes,
    actions: &mut Vec<Action>,
) -> bool {
    let mut fit_tracks = false;
    ui.horizontal_wrapped(|ui| {
        record_button(ui, controller, actions);
        line_light::separator(ui);
        snap_box(ui, &mut state.grid.step);
        fit_tracks = view_buttons(ui, controller, state);
        line_light::separator(ui);
        lane_buttons(ui, state, shown);
        ui.toggle_value(&mut state.ripple, "Ripple").hint(
            "Ripple: a deleted clip closes its gap, and a moved clip moves the later clips \
             of its track. Ctrl+Delete deletes the time selection on all tracks.",
        );
        groove_menu(ui, controller, state, actions);
        line_light::separator(ui);
        history_buttons(ui, controller, actions);
        line_light::separator(ui);
        selected_clip_controls(ui, controller, state, actions);
    });
    fit_tracks
}

/// The button of the arrangement recording.
fn record_button(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let recording = controller.is_arrangement_recording();
    let palette = Palette::of_ui(ui);
    let (ink, fill) = if recording {
        (on_color(palette.cell_recording), palette.cell_recording)
    } else {
        let fill = ui.visuals().widgets.inactive.weak_bg_fill;
        (palette.record, fill)
    };
    let record = Button::new(RichText::new("● Rec").color(ink)).fill(fill);
    if ui
        .add(record)
        .hint(
            "Arrangement recording: the audio input goes to the armed audio tracks, \
             the notes to the armed MIDI tracks (with no armed track: to the keys track), \
             and the session clips that play go to the timeline",
        )
        .clicked()
    {
        actions.push(TransportAction::ArrangementRecord(!recording).into());
    }
}

/// The list of the snap steps.
fn snap_box(ui: &mut Ui, step: &mut Quantization) {
    let name = |step: Quantization| match step {
        Quantization::None => "Off".to_owned(),
        _ => step.to_string(),
    };
    let label = ui.label("Snap");
    egui::ComboBox::from_id_salt("arrangement snap")
        .selected_text(name(*step))
        .width(70.0)
        .show_ui(ui, |ui| {
            for value in Quantization::ALL {
                ui.selectable_value(step, value, name(value));
            }
        })
        .response
        .labelled_by(label.id);
}

/// The buttons of the zoom and "Follow". Give `true` after a click on "↕ Fit".
fn view_buttons(ui: &mut Ui, controller: &Controller, state: &mut ArrangementUi) -> bool {
    if ui.button("−").hint("Zoom out (Ctrl + wheel)").clicked() {
        state.view.zoom_out();
    }
    if ui.button("+").hint("Zoom in (Ctrl + wheel)").clicked() {
        state.view.zoom_in();
    }
    if ui
        .toggle_value(&mut state.view.follow, "Follow")
        .hint("Scroll with the play head")
        .changed()
    {
        state.view.follow_waits = false;
    }
    if ui
        .button("Fit")
        .hint("Zoom to the full arrangement (Ctrl+0). Ctrl+Shift+0 zooms to the selected clips.")
        .clicked()
    {
        state.view.zoom_to_fit(controller);
    }
    ui.button("↕ Fit")
        .hint(
            "Fit tracks: give all tracks one height that fills the view. Drag the bottom \
             edge of a track header for one track. Alt+wheel changes all heights.",
        )
        .clicked()
}

/// The buttons that show the optional lanes, and the Draw mode of the lanes.
fn lane_buttons(ui: &mut Ui, state: &mut ArrangementUi, mut shown: ShownLanes) {
    if ui
        .toggle_value(&mut shown.tempo, "Tempo")
        .hint("Show the tempo map under the ruler")
        .changed()
    {
        state.tempo_lane = Some(shown.tempo);
    }
    if ui
        .toggle_value(&mut shown.channels, "Mixer lanes")
        .hint("Show the automation of the return tracks and the master")
        .changed()
    {
        state.channel_lanes = Some(shown.channels);
    }
    ui.toggle_value(&mut state.lanes.draw, "✏ Draw").hint(
        "Draw mode: a drag on an automation lane draws points on the grid. \
         A drag on an empty place of a MIDI track draws a new clip.",
    );
}

/// The buttons for undo and redo.
fn history_buttons(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let undo = controller.undo_label();
    if ui
        .add_enabled(undo.is_some(), Button::new("↶"))
        .why("Undo: nothing to undo")
        .hint(undo.map_or("Nothing to undo".to_owned(), |l| {
            format!("Undo: {l} (Ctrl+Z)")
        }))
        .clicked()
    {
        actions.push(HistoryAction::Undo.into());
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
        actions.push(HistoryAction::Redo.into());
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
        return vec![audio_panel::warp_action(ClipRef::Timeline(id), !warped)];
    }
    // Several clips: one undo step and one notice.
    vec![Action::Clip(ClipAction::WarpAll(
        audio.into_iter().map(|(id, _)| id).collect(),
        !warped,
    ))]
}

/// Give the factor of the ÷2 and ×2 buttons of the original tempo, or `None`.
pub(in crate::gui) fn warp_factor(half: bool, double: bool) -> Option<f64> {
    if half {
        Some(0.5)
    } else if double {
        Some(2.0)
    } else {
        None
    }
}
