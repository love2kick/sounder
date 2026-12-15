//! The instrument section of the device panel: the parameters of the
//! instrument of a MIDI track, and the sample of a sampler.
//!
//! The title bar shows the MIDI activity of the track, the number of voices
//! that play, the output peak and the CPU load of the instrument.

use eframe::egui::{self, Pos2, Rect, RichText, Sense, Ui, vec2};
use sounder_engine::{InstrumentKind, TrackId, instrument_model_params};
use sounder_model::TrackModel;
use sounder_plugin::Owner;

use super::actions::Action;
use super::devices::{plugin_status, preset_bar};
use super::params::{self, ParamTarget};
use super::{layouts, menus};
use crate::controller::{Controller, LearnTarget, Place};

/// The size of the sample drop zone of the sampler in points.
const DROP_SIZE: [f32; 2] = [260.0, 36.0];

/// The drop zone of the sampler in the last frame, with the pass number of that frame.
#[derive(Clone, Copy)]
struct SamplerZone {
    pass: u64,
    rect: Rect,
    track: TrackId,
}

fn zone_id() -> egui::Id {
    egui::Id::unique("sampler drop zone")
}

/// Give the track of the sampler whose drop zone is at `position` in the last frame.
pub fn sampler_at(ctx: &egui::Context, position: Pos2) -> Option<TrackId> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<SamplerZone>(zone_id()))
        .filter(|zone| zone.pass + 1 >= pass && zone.rect.contains(position))
        .map(|zone| zone.track)
}

/// Show the instrument of a MIDI track. Add the actions of the user to `actions`.
///
/// `keys` tells if the computer keyboard plays notes: an armed track then shows how to play.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    keys: bool,
    actions: &mut Vec<Action>,
) {
    let Some(instrument) = &track.instrument else {
        ui.label(RichText::new("No instrument").strong());
        ui.weak("The notes go only to the MIDI output.");
        ui.menu_button("+ Instrument", |ui| {
            menus::instrument_menu(ui, controller, track, actions);
        });
        return;
    };
    let owner = Owner::Instrument(track.id);
    let mut collapsed = false;
    let status = controller.instrument_status(track.id);
    ui.horizontal(|ui| {
        collapsed =
            super::devices::collapse_toggle(ui, egui::Id::unique(("instrument", track.id.0)));
        sounder_ui::widgets::activity_dot(ui, controller.midi_activity(track.id))
            .on_hover_text("MIDI activity: lights up when a note starts");
        let mut title = instrument.name().to_owned();
        if let Some(preset) = controller.preset_name(owner) {
            title = format!("{title} · {preset}");
        }
        ui.label(RichText::new(title).strong())
            .on_hover_text("Click the box to select the instrument: Delete removes it.");
        if !collapsed {
            if instrument.plugin.is_some() {
                plugin_status(ui, controller, owner, actions);
            } else {
                preset_bar(ui, controller, owner, actions);
            }
        }
        super::browser::hot_swap_button(ui, Place::Replace(owner), instrument.name(), actions);
        // A plugin does not tell its voices.
        if instrument.plugin.is_none() {
            let voices = status.map_or(0, |s| s.voices);
            ui.label(
                RichText::new(crate::views::voices_text(voices))
                    .small()
                    .weak(),
            )
            .on_hover_text("The number of voices that make sound");
        }
        super::devices::output_meter(
            ui,
            status.map_or(0.0, |s| s.peak),
            status.map_or(0.0, |s| s.load),
        );
        if track.armed && keys {
            ui.weak("Press A to K to play (Z and X: octave).");
        }
    });
    if collapsed {
        return;
    }
    if instrument.kind == InstrumentKind::Drums {
        super::drums::show(ui, controller, track.id, instrument, actions);
        return;
    }
    if instrument.kind == InstrumentKind::Sampler {
        sample_zone(
            ui,
            track,
            instrument.sample(0).and_then(|s| s.file.as_ref()),
            actions,
        );
    }

    let id = track.id;
    let favorites = instrument
        .plugin
        .as_ref()
        .map(sounder_model::PluginRef::favorite_indices)
        .unwrap_or_default();
    params::show_device(
        ui,
        controller,
        ("instrument", id.0),
        instrument_model_params(instrument),
        &instrument.params,
        layouts::instrument_layout(instrument.kind),
        &ParamTarget {
            learn: |index| LearnTarget::Instrument(id, index),
            action: |index, value| Action::InstrumentParam(id, index, value),
            favorites_of: instrument.plugin.as_ref().map(|_| owner),
            favorites,
        },
        actions,
    );
}

/// Show the sample of the sampler in a zone that takes a dropped file and opens the file dialog on a click.
fn sample_zone(
    ui: &mut Ui,
    track: &TrackModel,
    file: Option<&std::path::PathBuf>,
    actions: &mut Vec<Action>,
) {
    let (rect, response) = ui.allocate_exact_size(vec2(DROP_SIZE[0], DROP_SIZE[1]), Sense::click());
    let hovered_files = ui.input(|i| !i.raw.hovered_files.is_empty());
    let visuals = ui.visuals();
    let stroke_color = if hovered_files || response.hovered() {
        visuals.selection.stroke.color
    } else {
        visuals.widgets.noninteractive.bg_stroke.color
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, visuals.extreme_bg_color);
    painter.rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(1.0, stroke_color),
        egui::StrokeKind::Inside,
    );
    let text = match file.and_then(|f| f.file_name()) {
        Some(name) => format!("Sample: {}", name.to_string_lossy()),
        None => "Drop a sample here, or click to load".to_owned(),
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(13.0),
        visuals.text_color(),
    );
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| {
        d.insert_temp(
            zone_id(),
            SamplerZone {
                pass,
                rect,
                track: track.id,
            },
        );
    });
    if response
        .on_hover_text("Click to load a sample, or drop an audio file here")
        .clicked()
    {
        actions.push(Action::OpenSampleDialog(track.id, 0));
    }
}
