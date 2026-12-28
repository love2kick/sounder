//! The MIDI controls of a MIDI track: arm, monitor, input route and output route.

use eframe::egui::{Button, ComboBox, Label, RichText, TextStyle, Ui, vec2};
use sounder_model::{MidiInputRoute, MidiOutputRoute, Monitor, TrackId, TrackModel};

use super::actions::{Action, TrackAction};
use crate::controller::{Controller, KEYBOARD_PORT_NAME};
use crate::gui::info::Hint;

/// The names of the open MIDI ports and of the MIDI tracks, for the route menus.
#[derive(Debug, Clone, Default)]
pub struct PortNames {
    /// The open input ports, the devices first: the name, and the text of the menu.
    pub inputs: Vec<(String, String)>,
    /// The open output ports.
    pub outputs: Vec<String>,
    /// The MIDI tracks (ID and name): a track can play the MIDI of another track.
    pub tracks: Vec<(TrackId, String)>,
}

impl PortNames {
    /// Read the open ports of the controller.
    pub fn of(controller: &Controller) -> Self {
        let mut inputs = controller.midi_input_ports();
        inputs.sort_by_key(|port| port.kind);
        Self {
            inputs: inputs
                .into_iter()
                .map(|p| (p.name.clone(), p.label()))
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
        Action::Track(TrackAction::Arm(track.id, !track.armed))
    } else {
        Action::Track(TrackAction::ArmOnly(track.id))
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

/// Give the text of the routes button of [`compact`].
fn compact_text(track: &TrackModel) -> String {
    let monitor = match track.monitor {
        Monitor::In => "Monitor In",
        Monitor::Auto => "Monitor Auto",
        Monitor::Off => "Monitor Off",
    };
    format!("{} · {monitor}", summary(track))
}

/// Give the width of [`compact`] in points.
pub fn compact_width(ui: &Ui, track: &TrackModel) -> f32 {
    super::button_width(ui, "●", TextStyle::Button)
        + ui.spacing().item_spacing.x
        + super::button_width(ui, &compact_text(track), TextStyle::Small)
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
        ui.menu_button(RichText::new(compact_text(track)).small(), |ui| {
            show(ui, track, ports, 180.0, actions)
        })
        .response
        .hint(
            "The MIDI input, the monitor and the MIDI output of the track. Click to change them.",
        );
    });
}

/// Show the arm, the monitor buttons and the MIDI routes of a MIDI track.
/// `width` is the width of a route row in points.
pub fn show(
    ui: &mut Ui,
    track: &TrackModel,
    ports: &PortNames,
    width: f32,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = ROUTE_GAP;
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
        monitor_buttons(ui, track, None, actions);
    });
    routes(ui, track, ports, width, actions);
}

/// Show the monitor buttons of a track: "In", "Auto" and "Off". With a `width`
/// in points they fill it: a mixer strip has room for small texts only.
pub fn monitor_buttons(
    ui: &mut Ui,
    track: &TrackModel,
    width: Option<f32>,
    actions: &mut Vec<Action>,
) {
    let room = width.map(|width| width - 2.0 * ui.spacing().item_spacing.x);
    if room.is_some() {
        ui.spacing_mut().button_padding.x = 0.0;
    }
    // "Auto" is the longest text: it gets the largest part of the width.
    for (monitor, text, part, hover) in [
        (Monitor::In, "In", 0.27, "Always play the input"),
        (
            Monitor::Auto,
            "Auto",
            0.41,
            "Play the input when the track is armed or has the keys (the selected track)",
        ),
        (Monitor::Off, "Off", 0.32, "Never play the input"),
    ] {
        let button = match room {
            Some(room) => {
                Button::new(small(text)).min_size(vec2(room * part, ui.available_height()))
            }
            None => Button::new(text).small(),
        };
        if ui
            .add(button.selected(track.monitor == monitor))
            .hint(hover)
            .clicked()
        {
            actions.push(TrackAction::Monitor(track.id, monitor).into());
        }
    }
}

/// Show the MIDI input route and the MIDI output route of a track, one row for each.
pub fn routes(
    ui: &mut Ui,
    track: &TrackModel,
    ports: &PortNames,
    width: f32,
    actions: &mut Vec<Action>,
) {
    input_route(ui, track, ports, width, actions);
    output_route(ui, track, ports, width, actions);
}

/// The width of the name of a route ("In", "Out") in points.
const ROUTE_LABEL_WIDTH: f32 = 22.0;

/// The width of the channel menu of a route in points.
const ROUTE_CHANNEL_WIDTH: f32 = 58.0;

/// The space between the parts of a route row in points.
const ROUTE_GAP: f32 = 4.0;

/// Give the width of the port menu of a route row that is `width` points wide.
fn port_width(width: f32) -> f32 {
    width - ROUTE_LABEL_WIDTH - ROUTE_CHANNEL_WIDTH - 2.0 * ROUTE_GAP
}

/// Give the text of a route menu: the row fits into a mixer strip.
fn small(text: impl Into<String>) -> RichText {
    RichText::new(text).small()
}

/// Show the name of a route and set the spaces of its row.
fn route_label(ui: &mut Ui, text: &str) {
    ui.spacing_mut().item_spacing.x = ROUTE_GAP;
    ui.spacing_mut().button_padding.x = ROUTE_GAP;
    let size = [ROUTE_LABEL_WIDTH, ui.spacing().interact_size.y];
    ui.add_sized(size, Label::new(small(text)));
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
        route_label(ui, "In");
        ComboBox::from_id_salt(("midi in", track.id.0))
            .width(port_width(width))
            .truncate()
            .selected_text(small(port_text))
            .show_ui(ui, |ui| {
                let inputs = ports.inputs.iter();
                let choices = [
                    (None, "All ports"),
                    (Some(KEYBOARD_PORT_NAME), KEYBOARD_PORT_NAME),
                ]
                .into_iter()
                .chain(inputs.map(|(name, label)| (Some(name.as_str()), label.as_str())));
                for (port, label) in choices {
                    let selected = route.track.is_none() && route.port.as_deref() == port;
                    if ui.selectable_label(selected, label).clicked() {
                        let new = MidiInputRoute {
                            port: port.map(str::to_owned),
                            track: None,
                            ..route.clone()
                        };
                        actions.push(TrackAction::MidiInput(track.id, new).into());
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
                        actions.push(TrackAction::MidiInput(track.id, new).into());
                    }
                }
            })
            .response
            .hint("The MIDI input port of the track");
        ComboBox::from_id_salt(("midi in channel", track.id.0))
            .width(ROUTE_CHANNEL_WIDTH)
            .selected_text(if route.mpe {
                small("MPE")
            } else {
                small(channel_text(route.channel))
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
                        actions.push(TrackAction::MidiInput(track.id, new).into());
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
                    actions.push(TrackAction::MidiInput(track.id, new).into());
                }
            })
            .response
            .hint("The MIDI input channel of the track");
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
    let mpe = route.is_some_and(|r| r.mpe);
    ui.horizontal(|ui| {
        route_label(ui, "Out");
        ComboBox::from_id_salt(("midi out", track.id.0))
            .width(port_width(width))
            .truncate()
            .selected_text(small(port_text))
            .show_ui(ui, |ui| {
                if ui.selectable_label(route.is_none(), "None").clicked() {
                    actions.push(TrackAction::MidiOutput(track.id, None).into());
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
                        actions.push(TrackAction::MidiOutput(track.id, Some(new)).into());
                    }
                }
            })
            .response
            .hint("Also send the MIDI events of the track to this port");
        ui.add_enabled_ui(route.is_some(), |ui| {
            ComboBox::from_id_salt(("midi out channel", track.id.0))
                .width(ROUTE_CHANNEL_WIDTH)
                .selected_text(if mpe {
                    small("MPE")
                } else {
                    small(channel_text(Some(channel)))
                })
                .show_ui(ui, |ui| {
                    let mut choose = |channel: u8, mpe: bool| {
                        if let Some(route) = route {
                            let new = MidiOutputRoute {
                                channel,
                                mpe,
                                ..route.clone()
                            };
                            actions.push(TrackAction::MidiOutput(track.id, Some(new)).into());
                        }
                    };
                    for value in 0..16 {
                        if ui
                            .selectable_label(!mpe && channel == value, channel_text(Some(value)))
                            .clicked()
                        {
                            choose(value, false);
                        }
                    }
                    if ui
                        .selectable_label(mpe, "MPE")
                        .hint(
                            "Each note goes out on its own channel (2 to 16) with its bend, \
                             slide and pressure",
                        )
                        .clicked()
                    {
                        choose(channel, true);
                    }
                })
                .response
                .hint("The MIDI channel of the notes that go out");
        });
    });
}
