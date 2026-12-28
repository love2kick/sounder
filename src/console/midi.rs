//! MIDI ports, routes and the computer keyboard input.

use sounder_engine::TrackId;
use sounder_model::{MidiInputRoute, MidiOutputRoute};

use super::args::parse_number;
use crate::controller::{self, Controller};

/// A MIDI port in a route command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortChoice {
    /// All open ports.
    All,
    /// The computer keyboard input.
    Keyboard,
    /// Port N (from 0) of the system port list.
    Port(usize),
}

/// Read a port number from 1. Give the index from 0.
pub(super) fn parse_port(value: &str) -> Result<usize, String> {
    let number: usize = parse_number(value)?;
    number
        .checked_sub(1)
        .ok_or_else(|| "Port numbers start at 1. Type `mididevices` to see them.".into())
}

pub(super) fn parse_port_choice(value: &str) -> Result<PortChoice, String> {
    match value {
        "all" => Ok(PortChoice::All),
        "keyboard" => Ok(PortChoice::Keyboard),
        _ => parse_port(value).map(PortChoice::Port),
    }
}

/// Read a MIDI channel from 1 to 16. Give it from 0.
pub(super) fn parse_channel(value: &str) -> Result<u8, String> {
    value
        .parse::<u8>()
        .ok()
        .filter(|c| (1..=16).contains(c))
        .map(|c| c - 1)
        .ok_or_else(|| format!("`{value}` is not a MIDI channel from 1 to 16."))
}

/// Set the MIDI input route of a track.
pub(crate) fn input_route(
    controller: &mut Controller,
    track: TrackId,
    port: PortChoice,
    channel: Option<u8>,
    mpe: bool,
) -> Result<(), String> {
    let port = match port {
        PortChoice::All => None,
        PortChoice::Keyboard => Some(controller::KEYBOARD_PORT_NAME.to_owned()),
        PortChoice::Port(index) => Some(port_name(index, true)?),
    };
    controller.set_midi_input(
        track,
        MidiInputRoute {
            port,
            channel,
            mpe,
            track: None,
        },
    )
}

/// Set the MIDI output route of a track. `None` stops the MIDI output.
pub(crate) fn output_route(
    controller: &mut Controller,
    track: TrackId,
    port: Option<PortChoice>,
    channel: u8,
    mpe: bool,
) -> Result<(), String> {
    let route = match port {
        None => None,
        Some(PortChoice::Port(index)) => Some(MidiOutputRoute {
            port: Some(port_name(index, false)?),
            channel,
            mpe,
        }),
        Some(_) => Some(MidiOutputRoute {
            port: None,
            channel,
            mpe,
        }),
    };
    controller.set_midi_output(track, route)
}

/// Give the name of port number `index` (from 0) of the system input or output list.
pub(crate) fn port_name(index: usize, input: bool) -> Result<String, String> {
    let ports = if input {
        controller::midi_inputs()?
    } else {
        controller::midi_outputs()?
    };
    ports
        .get(index)
        .map(|p| p.name.clone())
        .ok_or_else(|| format!("No port {}. Type `mididevices`.", index + 1))
}

/// Open or close MIDI port number `port` (from 0) of the input or output
/// list. `None` closes all ports of the list.
pub(crate) fn open_port(
    controller: &mut Controller,
    port: Option<usize>,
    open: bool,
    input: bool,
) -> Result<(), String> {
    let Some(index) = port else {
        let open = if input {
            controller.midi_input_ports()
        } else {
            controller.midi_output_ports()
        };
        for port in open {
            if input {
                controller.close_midi_input(&port.id);
            } else {
                controller.close_midi_output(&port.id);
            }
        }
        return Ok(());
    };
    let ports = if input {
        controller::midi_inputs()?
    } else {
        controller::midi_outputs()?
    };
    let port = ports
        .get(index)
        .ok_or_else(|| format!("No port {}. Type `mididevices`.", index + 1))?;
    match (input, open) {
        (true, true) => controller.open_midi_input(&port.id)?,
        (true, false) => controller.close_midi_input(&port.id),
        (false, true) => controller.open_midi_output(&port.id)?,
        (false, false) => controller.close_midi_output(&port.id),
    }
    say!(
        "MIDI {} {}: {}.",
        if input { "input" } else { "output" },
        if open { "open" } else { "closed" },
        port.name
    );
    Ok(())
}
