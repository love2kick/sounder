//! The sample of a sampler: the zone that takes a file, and the switch "Loop follows the tempo".

use eframe::egui::{self, Pos2, Rect, Sense, Ui, vec2};
use sounder_engine::TrackId;
use sounder_model::{SampleWarp, TrackModel};

use crate::controller::Controller;
use crate::gui::actions::{Action, DialogAction, SampleAction};
use crate::gui::info::Hint;

/// The size of the sample drop zone of the sampler in points.
const DROP_SIZE: [f32; 2] = [260.0, 36.0];

/// The drop zone of the sampler in the last frame, with the pass number of that frame.
#[derive(Clone, Copy)]
pub(super) struct SamplerZone {
    pass: u64,
    rect: Rect,
    track: TrackId,
}

pub(super) fn zone_id() -> egui::Id {
    egui::Id::unique("sampler drop zone")
}

/// Give the track of the sampler whose drop zone is at `position` in the last frame.
pub fn sampler_at(ctx: &egui::Context, position: Pos2) -> Option<TrackId> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<SamplerZone>(zone_id()))
        .filter(|zone| zone.pass + 1 >= pass && zone.rect.contains(position))
        .map(|zone| zone.track)
}

/// Show the sample of the sampler in a zone that takes a dropped file and opens the file dialog on a click.
pub(super) fn sample_zone(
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
        None => "Drop a sample or a folder here, or click to load".to_owned(),
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(13.0),
        visuals.text_color(),
    );
    register_sample_zone(ui, rect, track.id);
    if response
        .hint("Click to load a sample, or drop an audio file here")
        .clicked()
    {
        actions.push(DialogAction::Sample(track.id, 0).into());
    }
}

/// Take files that the user drops on `rect` in this frame as the first
/// sample of the instrument of `track` (see [`sampler_at`]).
fn register_sample_zone(ui: &Ui, rect: Rect, track: TrackId) {
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| d.insert_temp(zone_id(), SamplerZone { pass, rect, track }));
}

/// Show "Loop follows the tempo" for the first sample of a sampler: the
/// switch, the original tempo with ÷2 and ×2, and the warp mode.
pub(super) fn sample_warp(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    sample: &sounder_model::SamplerSample,
    actions: &mut Vec<Action>,
) {
    use sounder_core::warp::WarpMode;

    ui.horizontal(|ui| {
        let mut on = sample.warp.is_some();
        if ui
            .checkbox(&mut on, "Loop follows the tempo")
            .hint(
                "The sample plays at the project tempo with its pitch: a warp render for \
                 each tempo. Each key still changes the pitch, as without warp.",
            )
            .changed()
        {
            actions.push(if on {
                Action::Sample(SampleAction::WarpOn(track))
            } else {
                Action::Sample(SampleAction::Warp(track, None))
            });
        }
        let Some(warp) = sample.warp else {
            return;
        };
        // One action at the end of a drag: each action drops the render and queues a new one.
        let (response, tempo) = crate::gui::clip_editor::drag_field(
            ui,
            egui::Id::unique(("sampler-warp-bpm", track.0)),
            warp.tempo,
            |tempo| {
                egui::DragValue::new(tempo)
                    .range(20.0..=999.0)
                    .speed(0.1)
                    .fixed_decimals(2)
                    .suffix(" BPM")
            },
        );
        response.hint("The original tempo of the sample");
        if let Some(tempo) = tempo {
            actions.push(SampleAction::Warp(track, Some(SampleWarp { tempo, ..warp })).into());
        }
        for (label, factor, hint) in [
            (
                "÷2",
                0.5,
                "Half the original tempo: the loop plays twice as long",
            ),
            (
                "×2",
                2.0,
                "Twice the original tempo: the loop plays half as long",
            ),
        ] {
            let next = warp.tempo * factor;
            if ui
                .add_enabled(
                    (20.0..=999.0).contains(&next),
                    egui::Button::new(label).small(),
                )
                .hint(hint)
                .clicked()
            {
                actions.push(Action::Sample(SampleAction::Warp(
                    track,
                    Some(SampleWarp {
                        tempo: next,
                        ..warp
                    }),
                )));
            }
        }
        egui::ComboBox::from_id_salt(("sample warp mode", track))
            .width(80.0)
            .selected_text(warp.mode.name())
            .show_ui(ui, |ui| {
                for mode in WarpMode::ALL {
                    if ui
                        .selectable_label(warp.mode == mode, mode.name())
                        .clicked()
                    {
                        actions.push(Action::Sample(SampleAction::Warp(
                            track,
                            Some(SampleWarp { mode, ..warp }),
                        )));
                    }
                }
            })
            .response
            .hint("The algorithm of the warp render");
        let rendered = sample
            .render
            .as_ref()
            .is_some_and(|r| r.fits(&warp, controller.settings().tempo));
        if controller.sample_render_failed(track, 0) {
            ui.weak("render failed")
                .hint("The render failed. Turn the loop off and on to try again.");
        } else if !rendered {
            ui.spinner()
                .hint("The render for the project tempo is in progress");
        }
    });
}

/// Put the drop zone of the sampler of `track` on `rect` for a test, until the next panel
/// of a sampler shows.
#[cfg(test)]
pub fn put_sampler_zone(ctx: &egui::Context, rect: Rect, track: TrackId) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(zone_id(), SamplerZone { pass, rect, track }));
}
