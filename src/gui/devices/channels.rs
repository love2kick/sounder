//! The channels of the panel: their list, their names, colors and texts.

use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::Project;
use sounder_plugin::Owner;

use crate::controller::Controller;
use crate::gui::menus;

/// Give the color of a channel: the track color, or the color of the text for others.
pub(super) fn channel_color(project: &Project, target: ChannelTarget) -> eframe::egui::Color32 {
    match target {
        ChannelTarget::Track(id) => project
            .tracks()
            .iter()
            .position(|t| t.id == id)
            .map_or(eframe::egui::Color32::GRAY, |index| {
                menus::track_color(&project.tracks()[index], index)
            }),
        _ => eframe::egui::Color32::GRAY,
    }
}

/// Give the instrument of a MIDI track with its preset, for example "Drum
/// machine (Tight)", or `None` for the other tracks.
pub(super) fn instrument_text(controller: &Controller, track: TrackId) -> Option<String> {
    let model = (controller.project().track(track)).filter(|t| t.is_midi())?;
    Some(model.instrument.as_ref().map_or_else(
        || "no instrument".to_owned(),
        |i| match controller.preset_name(Owner::Instrument(track)) {
            Some(preset) => format!("{} ({preset})", i.name()),
            None => i.name().to_owned(),
        },
    ))
}

/// Give the short description of a channel: the instrument (with the preset) and the effect count.
pub(super) fn channel_summary(controller: &Controller, target: ChannelTarget) -> String {
    let project = controller.project();
    let effects = project.devices(target).map_or(0, |d| d.len());
    let effects = match effects {
        0 => "no effects".to_owned(),
        1 => "1 effect".to_owned(),
        n => format!("{n} effects"),
    };
    let instrument = match target {
        ChannelTarget::Track(id) => instrument_text(controller, id),
        _ => None,
    };
    match instrument {
        Some(instrument) => format!("· {instrument} · {effects}"),
        None => format!("· {effects}"),
    }
}

/// Give the channel to show when the selected channel is gone: the keys
/// track, an armed track, the first track or the master.
pub(super) fn default_channel(controller: &Controller) -> ChannelTarget {
    let project = controller.project();
    controller
        .played_track()
        .or_else(|| project.tracks().first().map(|t| t.id))
        .map_or(ChannelTarget::Master, ChannelTarget::Track)
}

/// All channels, in the order of the mixer.
pub(super) fn channels(project: &Project) -> Vec<ChannelTarget> {
    project
        .tracks()
        .iter()
        .map(|t| ChannelTarget::Track(t.id))
        .chain(
            project
                .returns()
                .iter()
                .map(|r| ChannelTarget::Return(r.id)),
        )
        .chain([ChannelTarget::Master])
        .collect()
}

/// Give the name of a channel for the menu, for example `3 Bass` or `FX (return)`.
pub fn channel_name(project: &Project, target: ChannelTarget) -> String {
    match target {
        ChannelTarget::Track(id) => {
            let name = project.track(id).map_or("", |t| t.name.as_str());
            format!("{id} {name}")
        }
        ChannelTarget::Return(id) => {
            let name = project.return_track(id).map_or("", |r| r.name.as_str());
            format!("{name} (return)")
        }
        ChannelTarget::Master => "Master".to_owned(),
    }
}
