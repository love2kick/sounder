//! The instrument panel: the parameters of the instrument on the armed MIDI track.
//!
//! Each parameter has a slider on the scale of the parameter (log for times
//! and frequencies) and a MIDI learn button. A double click on a slider sets
//! the default value.

use eframe::egui::{ComboBox, Grid, RichText, Slider, Ui};
use sounder_dsp::ParamInfo;
use sounder_engine::InstrumentKind;
use sounder_model::TrackModel;

use super::actions::Action;
use crate::controller::{Controller, LearnTarget, instrument_params};

/// The width of a parameter slider in points.
const SLIDER_WIDTH: f32 = 120.0;

/// The number of parameter columns.
const COLUMNS: usize = 4;

/// Show the panel for the armed MIDI track. Add the actions of the user to `actions`.
pub fn show(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let project = controller.project();
    let Some(track) = controller
        .armed_track()
        .and_then(|id| project.track(id))
        .filter(|t| t.is_midi())
    else {
        ui.weak("Arm a MIDI track (●) to see its instrument here. \"+ Synth\" adds a MIDI track.");
        return;
    };
    let Some(instrument) = &track.instrument else {
        return;
    };

    ui.horizontal(|ui| {
        let kind = match instrument.kind {
            InstrumentKind::Synth => "Synth",
            InstrumentKind::Sampler => "Sampler",
        };
        ui.label(RichText::new(format!("{} {} — {kind}", track.id, track.name)).strong());
        if instrument.kind == InstrumentKind::Sampler {
            ui.separator();
            let sample = instrument
                .sample
                .as_ref()
                .and_then(|s| s.file.as_ref())
                .and_then(|f| f.file_name())
                .map_or_else(
                    || "no sample".to_owned(),
                    |n| n.to_string_lossy().into_owned(),
                );
            ui.label(format!("Sample: {sample}"));
            if ui.button("Load sample…").clicked() {
                actions.push(Action::OpenSampleDialog(track.id));
            }
        }
    });

    let params = instrument_params(instrument.kind);
    Grid::new(("instrument", track.id.0))
        .num_columns(COLUMNS * 3)
        .spacing([8.0, 4.0])
        .show(ui, |ui| {
            for (index, info) in params.iter().enumerate() {
                let value = instrument
                    .params
                    .get(index)
                    .copied()
                    .unwrap_or(info.default);
                param_control(ui, controller, track, index, info, value, actions);
                if (index + 1) % COLUMNS == 0 {
                    ui.end_row();
                }
            }
        });
}

/// Show the name, the control and the learn button of one parameter.
fn param_control(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    index: usize,
    info: &ParamInfo,
    value: f32,
    actions: &mut Vec<Action>,
) {
    let target = LearnTarget::Instrument(track.id, index);
    ui.label(info.name);
    if info.steps.is_empty() {
        let mut position = info.to_normalized(value);
        let response = ui.add_sized(
            [SLIDER_WIDTH, 18.0],
            Slider::new(&mut position, 0.0..=1.0)
                .show_value(false)
                .text(info.format(value)),
        );
        if response.double_clicked() {
            actions.push(Action::InstrumentParam(track.id, index, info.default));
        } else if response.changed() {
            actions.push(Action::InstrumentParam(
                track.id,
                index,
                info.from_normalized(position),
            ));
        }
    } else {
        let mut step = value as usize;
        ComboBox::from_id_salt(("param", track.id.0, index))
            .width(SLIDER_WIDTH)
            .selected_text(info.format(value))
            .show_ui(ui, |ui| {
                for (n, name) in info.steps.iter().enumerate() {
                    if ui.selectable_value(&mut step, n, *name).changed() {
                        actions.push(Action::InstrumentParam(track.id, index, n as f32));
                    }
                }
            });
    }
    learn_button(ui, controller, target, actions);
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
