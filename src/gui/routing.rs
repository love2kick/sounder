//! The MIDI controls of a MIDI track: arm, monitor, input route and output route.

use eframe::egui::{Button, ComboBox, RichText, Ui};
use sounder_model::{MidiInputRoute, MidiOutputRoute, Monitor, TrackId, TrackModel};

use super::actions::Action;
use crate::controller::{Controller, KEYBOARD_PORT_NAME};
use crate::gui::info::Hint;

/// The names of the open MIDI ports and of the MIDI tracks, for the route menus.
#[derive(Debug, Clone, Default)]
pub struct PortNames {
    /// The open input ports.
    pub inputs: Vec<String>,
    /// The open output ports.
    pub outputs: Vec<String>,
    /// The MIDI tracks (ID and name): a track can play the MIDI of another track.
    pub tracks: Vec<(TrackId, String)>,
}

impl PortNames {
    /// Read the open ports of the controller.
    pub fn of(controller: &Controller) -> Self {
        Self {
            inputs: controller
                .midi_input_ports()
                .into_iter()
                .map(|p| p.name)
                .collect(),
            outputs: controller
                .midi_output_ports()
                .into_iter()
                .map(|p| p.name)
                .collect(),
            tracks: controller
                .project()
                .tracks()
                .iter()
                .filter(|t| t.is_midi())
                .map(|t| (t.id, t.name.clone()))
                .collect(),
        }
    }
}

/// Give the action of a click on the arm button of a track.
///
/// A click on a MIDI track that is not armed arms only this MIDI track.
/// Ctrl+click, a click on an armed track and a click on an audio track
/// change only this track.
pub fn arm_action(ui: &Ui, track: &TrackModel) -> Action {
    let more = ui.input(|i| i.modifiers.command);
    if track.armed || more || !track.is_midi() {
        Action::Arm(track.id, !track.armed)
    } else {
        Action::ArmOnly(track.id)
    }
}

/// Give the text of a channel from 0 to 15, or of all channels.
fn channel_text(channel: Option<u8>) -> String {
    channel.map_or_else(|| "All ch.".to_owned(), |c| format!("Ch. {}", c + 1))
}

/// Give the short text of the MIDI routes of a track, for example
/// `In: All · Ch. 1 · Out: None`.
pub fn summary(track: &TrackModel) -> String {
    let route = &track.midi_input;
    let port = route.port.as_deref().unwrap_or("All");
    let channel = if route.mpe {
        "MPE".to_owned()
    } else {
        channel_text(route.channel)
    };
    let output = match &track.midi_output {
        None => "None".to_owned(),
        Some(out) => format!(
            "{} {}",
            out.port.as_deref().unwrap_or("All"),
            channel_text(Some(out.channel))
        ),
    };
    format!("In: {port} · {channel} · Out: {output}")
}

/// Show the arm button and one button with the [`summary`] of the routes.
/// The button opens the full controls of [`show`] in a popover.
pub fn compact(ui: &mut Ui, track: &TrackModel, ports: &PortNames, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        if ui
            .add(Button::new("●").selected(track.armed))
            .hint("Arm: the track records its MIDI input. Ctrl+click arms more than one track.")
            .clicked()
        {
            actions.push(arm_action(ui, track));
        }
        let monitor = match track.monitor {
            Monitor::In => "Monitor In",
            Monitor::Auto => "Monitor Auto",
            Monitor::Off => "Monitor Off",
        };
        ui.menu_button(
            RichText::new(format!("{} · {monitor}", summary(track))).small(),
            |ui| show(ui, track, ports, 110.0, actions),
        )
        .response
        .hint(
            "The MIDI input, the monitor and the MIDI output of the track. Click to change them.",
        );
    });
}

/// Show the arm, the monitor buttons and the MIDI routes of a MIDI track.
/// `width` is the width of the menus in points.
pub fn show(
    ui: &mut Ui,
    track: &TrackModel,
    ports: &PortNames,
    width: f32,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        if ui
            .add(Button::new("●").selected(track.armed))
            .hint(
                "Arm: the track records its MIDI input. A click arms only this MIDI \
                 track, Ctrl+click arms more than one track.",
            )
            .clicked()
        {
            actions.push(arm_action(ui, track));
        }
        for (monitor, text, hover) in [
            (Monitor::In, "In", "Always play the MIDI input"),
            (
                Monitor::Auto,
                "Auto",
                "Play the MIDI input when the track is armed or has the keys (the selected track)",
            ),
            (Monitor::Off, "Off", "Never play the MIDI input"),
        ] {
            if ui
                .add(Button::new(text).small().selected(track.monitor == monitor))
                .hint(hover)
                .clicked()
            {
                actions.push(Action::Monitor(track.id, monitor));
            }
        }
    });
    input_route(ui, track, ports, width, actions);
    output_route(ui, track, ports, width, actions);
}

fn input_route(
    ui: &mut Ui,
    track: &TrackModel,
    ports: &PortNames,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let route = &track.midi_input;
    let source_name = route.track.map(|id| {
        ports
            .tracks
            .iter()
            .find(|(t, _)| *t == id)
            .map_or_else(|| format!("Track {id}"), |(_, name)| name.clone())
    });
    let port_text = match &source_name {
        Some(name) => name.as_str(),
        None => route.port.as_deref().unwrap_or("All ports"),
    };
    ui.horizontal(|ui| {
        ui.label("In");
        ComboBox::from_id_salt(("midi in", track.id.0))
            .width(width * 0.55)
            .selected_text(port_text)
            .show_ui(ui, |ui| {
                let names = std::iter::once(KEYBOARD_PORT_NAME)
                    .chain(ports.inputs.iter().map(String::as_str));
                let choices = std::iter::once(None).chain(names.map(Some));
                for port in choices {
                    let selected = route.track.is_none() && route.port.as_deref() == port;
                    if ui
                        .selectable_label(selected, port.unwrap_or("All ports"))
                        .clicked()
                    {
                        let new = MidiInputRoute {
                            port: port.map(str::to_owned),
                            track: None,
                            ..route.clone()
                        };
                        actions.push(Action::MidiInputRoute(track.id, new));
                    }
                }
                let sources = ports.tracks.iter().filter(|(id, _)| *id != track.id);
                for (id, name) in sources {
                    if ui
                        .selectable_label(route.track == Some(*id), name.as_str())
                        .hint("Play the notes of this track, after its MIDI effects")
                        .clicked()
                    {
                        let new = MidiInputRoute {
                            track: Some(*id),
                            ..route.clone()
                        };
                        actions.push(Action::MidiInputRoute(track.id, new));
                    }
                }
            })
            .response
            .hint("The MIDI input port of the track");
        ComboBox::from_id_salt(("midi in channel", track.id.0))
            .width(width * 0.25)
            .selected_text(if route.mpe {
                "MPE".to_owned()
            } else {
                channel_text(route.channel)
            })
            .show_ui(ui, |ui| {
                for channel in std::iter::once(None).chain((0..16).map(Some)) {
                    if ui
                        .selectable_label(
                            !route.mpe && route.channel == channel,
                            channel_text(channel),
                        )
                        .clicked()
                    {
                        let new = MidiInputRoute {
                            channel,
                            mpe: false,
                            ..route.clone()
                        };
                        actions.push(Action::MidiInputRoute(track.id, new));
                    }
                }
                if ui
                    .selectable_label(route.mpe, "MPE")
                    .hint(
                        "An MPE controller: channel 1 is for all notes, each note has its own channel",
                    )
                    .clicked()
                {
                    let new = MidiInputRoute {
                        channel: None,
                        mpe: true,
                        ..route.clone()
                    };
                    actions.push(Action::MidiInputRoute(track.id, new));
                }
            });
    });
}

fn output_route(
    ui: &mut Ui,
    track: &TrackModel,
    ports: &PortNames,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let route = track.midi_output.as_ref();
    let port_text = match route {
        None => "None",
        Some(MidiOutputRoute { port: None, .. }) => "All ports",
        Some(MidiOutputRoute {
            port: Some(port), ..
        }) => port.as_str(),
    };
    let channel = route.map_or(0, |r| r.channel);
    ui.horizontal(|ui| {
        ui.label("Out");
        ComboBox::from_id_salt(("midi out", track.id.0))
            .width(width * 0.55)
            .selected_text(port_text)
            .show_ui(ui, |ui| {
                if ui.selectable_label(route.is_none(), "None").clicked() {
                    actions.push(Action::MidiOutputRoute(track.id, None));
                }
                let choices = std::iter::once(None).chain(ports.outputs.iter().map(Some));
                for port in choices {
                    let selected = route.is_some_and(|r| r.port.as_ref() == port);
                    if ui
                        .selectable_label(selected, port.map_or("All ports", String::as_str))
                        .clicked()
                    {
                        let new = MidiOutputRoute {
                            port: port.cloned(),
                            channel,
                            mpe: route.is_some_and(|r| r.mpe),
                        };
                        actions.push(Action::MidiOutputRoute(track.id, Some(new)));
                    }
                }
            })
            .response
            .hint("Also send the MIDI events of the track to this port");
        ui.add_enabled_ui(route.is_some(), |ui| {
            ComboBox::from_id_salt(("midi out channel", track.id.0))
                .width(width * 0.25)
                .selected_text(channel_text(Some(channel)))
                .show_ui(ui, |ui| {
                    for value in 0..16 {
                        if ui
                            .selectable_label(channel == value, channel_text(Some(value)))
                            .clicked()
                            && let Some(route) = route
                        {
                            let new = MidiOutputRoute {
                                channel: value,
                                ..route.clone()
                            };
                            actions.push(Action::MidiOutputRoute(track.id, Some(new)));
                        }
                    }
                });
            let mut mpe = route.is_some_and(|r| r.mpe);
            if ui
                .checkbox(&mut mpe, "MPE")
                .hint("Each note goes out on its own channel (2 to 16) with its bend, slide and pressure")
                .changed()
                && let Some(route) = route
            {
                let new = MidiOutputRoute {
                    mpe,
                    ..route.clone()
                };
                actions.push(Action::MidiOutputRoute(track.id, Some(new)));
            }
        });
    });
}
