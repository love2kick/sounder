//! The instrument section of the device panel: the parameters of the
//! instrument of a MIDI track, and the sample of a sampler.

use eframe::egui::{Grid, RichText, Ui};
use sounder_engine::{InstrumentKind, instrument_model_params};
use sounder_model::TrackModel;
use sounder_plugin::Owner;

use super::actions::Action;
use super::devices::{param_control, plugin_status};
use super::menus;
use crate::controller::{Controller, LearnTarget};

/// The number of parameter columns.
const COLUMNS: usize = 3;

/// Show the instrument of a MIDI track. Add the actions of the user to `actions`.
pub fn show(ui: &mut Ui, controller: &Controller, track: &TrackModel, actions: &mut Vec<Action>) {
    let Some(instrument) = &track.instrument else {
        ui.label(RichText::new("No instrument").strong());
        ui.weak("The notes go only to the MIDI output.");
        ui.menu_button("+ Instrument", |ui| {
            menus::instrument_menu(ui, controller, track, actions);
        });
        return;
    };
    if instrument.kind == InstrumentKind::Drums {
        super::drums::show(ui, controller, track.id, instrument, actions);
        return;
    }

    ui.horizontal(|ui| {
        ui.label(RichText::new(instrument.name()).strong());
        if instrument.plugin.is_some() {
            plugin_status(ui, controller, Owner::Instrument(track.id), actions);
        }
        if instrument.kind == InstrumentKind::Sampler {
            ui.separator();
            let sample = instrument
                .sample(0)
                .and_then(|s| s.file.as_ref())
                .and_then(|f| f.file_name())
                .map_or_else(
                    || "no sample".to_owned(),
                    |n| n.to_string_lossy().into_owned(),
                );
            ui.label(format!("Sample: {sample}"));
            if ui.button("Load sample…").clicked() {
                actions.push(Action::OpenSampleDialog(track.id, 0));
            }
        }
    });

    let id = track.id;
    Grid::new(("instrument", id.0))
        .num_columns(COLUMNS * 3)
        .spacing([8.0, 4.0])
        .show(ui, |ui| {
            for (index, info) in instrument_model_params(instrument).iter().enumerate() {
                let value = instrument
                    .params
                    .get(index)
                    .copied()
                    .unwrap_or(info.default);
                param_control(
                    ui,
                    controller,
                    ("param", id.0, index),
                    info,
                    value,
                    LearnTarget::Instrument(id, index),
                    |value| Action::InstrumentParam(id, index, value),
                    actions,
                );
                if (index + 1) % COLUMNS == 0 {
                    ui.end_row();
                }
            }
        });
}

/// Show a small MIDI learn button for a target: it shows the controller number when connected.
pub fn learn_button(
    ui: &mut Ui,
    controller: &Controller,
    target: LearnTarget,
    actions: &mut Vec<Action>,
) {
    let waiting = controller.learn_waiting() == Some(target);
    let learned = controller
        .learned()
        .iter()
        .find(|(_, t)| *t == target)
        .map(|((_, cc), _)| *cc);
    let text = match (waiting, learned) {
        (true, _) => "…".to_owned(),
        (false, Some(cc)) => format!("CC{cc}"),
        (false, None) => "L".to_owned(),
    };
    let response = ui
        .selectable_label(waiting, text)
        .on_hover_text("MIDI learn: click, then move a controller. Right-click to remove.");
    if response.clicked() {
        actions.push(if waiting {
            Action::CancelLearn
        } else {
            Action::Learn(target)
        });
    }
    response.context_menu(|ui| {
        if ui.button("Remove MIDI connection").clicked() {
            actions.push(Action::ForgetLearn(target));
            ui.close();
        }
    });
}
