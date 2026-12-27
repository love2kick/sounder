//! The window parts of phase 72: the zone
//! map of the sampler and the latency measure of an external instrument.

use eframe::egui::{self, Button, Color32, Rect, Sense, Ui, pos2, vec2};
use sounder_model::{InstrumentModel, SampleZone, TrackId};

use super::actions::{Action, DialogAction, InstrumentAction, MidiAction, SampleAction};
use crate::controller::Controller;
use crate::gui::info::Hint;

/// The size of the zone map in points.
const MAP: [f32; 2] = [256.0, 64.0];

/// Show the zones of a sampler: keys from left to right, velocities from the
/// bottom to the top. The hover of a zone names its sample. The buttons load
/// a folder of samples or remove the zones.
pub fn zones(ui: &mut Ui, track: TrackId, instrument: &InstrumentModel, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        if ui
            .add(Button::new("Load folder…").small())
            .hint(
                "Load a folder of samples. The file names give the notes (piano_C3.wav or \
                 piano_60.wav) and the velocity (v100). Files with the same note take turns.",
            )
            .clicked()
        {
            actions.push(DialogAction::SampleFolder(track).into());
        }
        if !instrument.zones.is_empty() {
            ui.weak(format!("{} zones", instrument.zones.len()));
            if ui
                .add(Button::new("One sample").small())
                .hint("Remove the zones: sample 1 plays on all keys")
                .clicked()
            {
                actions.push(SampleAction::Zones(track, Vec::new()).into());
            }
        }
    });
    if instrument.zones.is_empty() {
        return;
    }
    let (rect, response) = ui.allocate_exact_size(vec2(MAP[0], MAP[1]), Sense::click());
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 2.0, visuals.extreme_bg_color);
    let zone_rect = |zone: &SampleZone| {
        let x = |key: u8| rect.left() + f32::from(key) / 128.0 * rect.width();
        let y = |velocity: u8| rect.bottom() - f32::from(velocity) / 128.0 * rect.height();
        Rect::from_min_max(
            pos2(
                x(zone.keys.0),
                y(zone.velocities.1.saturating_add(1).min(128)),
            ),
            pos2(
                x(zone.keys.1) + rect.width() / 128.0,
                y(zone.velocities.0.saturating_sub(1)),
            ),
        )
    };
    for (index, zone) in instrument.zones.iter().enumerate() {
        let hue = (zone.root as usize * 7 + index) % 12;
        let color = Color32::from_rgb(
            90 + (hue * 13 % 120) as u8,
            120 + (hue * 29 % 100) as u8,
            200 - (hue * 11 % 90) as u8,
        );
        let area = zone_rect(zone);
        painter.rect_filled(area.shrink(0.5), 1.0, color.gamma_multiply(0.6));
        let root_x = rect.left() + (f32::from(zone.root) + 0.5) / 128.0 * rect.width();
        painter.line_segment(
            [pos2(root_x, area.top()), pos2(root_x, area.bottom())],
            egui::Stroke::new(1.0, Color32::WHITE),
        );
    }
    play_zone(ui, track, instrument, &response, &zone_rect, actions);
    if let Some(pointer) = response.hover_pos()
        && let Some(zone) = instrument
            .zones
            .iter()
            .find(|z| zone_rect(z).contains(pointer))
    {
        let file = instrument
            .sample(zone.sample)
            .and_then(|s| s.file.as_ref())
            .and_then(|f| f.file_name())
            .map_or_else(
                || "no sample".to_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
        let group = if zone.group > 0 {
            " · takes turns"
        } else {
            ""
        };
        response.on_hover_text(format!(
            "{file}\nKeys {} to {}, root {}, velocity {} to {}{group}\nClick to play the root key",
            note_name(zone.keys.0),
            note_name(zone.keys.1),
            note_name(zone.root),
            zone.velocities.0,
            zone.velocities.1,
        ));
    }
}

/// Play the root key of the zone under a press on the zone map, and end it at
/// the release. The note has the lowest velocity of the zone, so the press
/// hears this zone and not a louder layer.
fn play_zone(
    ui: &Ui,
    track: TrackId,
    instrument: &InstrumentModel,
    response: &egui::Response,
    zone_rect: &dyn Fn(&SampleZone) -> Rect,
    actions: &mut Vec<Action>,
) {
    let held_id = egui::Id::unique(("zone-held", track.0));
    let held = ui.data(|d| d.get_temp::<Option<u8>>(held_id)).flatten();
    let down = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
    let next = match held {
        None if down => response
            .interact_pointer_pos()
            .and_then(|p| instrument.zones.iter().find(|z| zone_rect(z).contains(p)))
            .map(|zone| {
                let velocity = zone.velocities.0.max(1);
                actions.push(MidiAction::PreviewNote(track, zone.root, velocity).into());
                zone.root
            }),
        Some(root) if !down => {
            actions.push(MidiAction::PreviewNote(track, root, 0).into());
            None
        }
        other => other,
    };
    ui.data_mut(|d| d.insert_temp(held_id, next));
}

/// Give the name of a note with middle C as C3.
fn note_name(key: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        NAMES[usize::from(key % 12)],
        i32::from(key / 12) - 2
    )
}

/// Show the latency measure of an external instrument: the button and the hint.
pub fn external(ui: &mut Ui, controller: &Controller, track: TrackId, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        let measuring = controller.measures_latency(track);
        if ui
            .add_enabled(!measuring, Button::new("Measure").small())
            .hint(
                "Connect a cable from the audio output to the input channels of the \
                 instrument, then click: a click goes out and Sounder measures the delay",
            )
            .clicked()
        {
            actions.push(InstrumentAction::MeasureLatency(track).into());
        }
        if measuring {
            ui.spinner();
        }
        ui.weak("Notes go out through the MIDI output of the track (Out).");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_names_have_middle_c_as_c3() {
        assert_eq!(note_name(60), "C3");
        assert_eq!(note_name(0), "C-2");
        assert_eq!(note_name(127), "G8");
    }
}
