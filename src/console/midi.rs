//! MIDI ports, routes and the computer keyboard input.

use sounder_core::midi::ControlKind;
use sounder_engine::TrackId;
use sounder_model::{MidiInputRoute, MidiOutputRoute, Monitor};

use super::args::{parse_midi_value, parse_number, parse_on_off, parse_track, parse_velocity};
use super::{Access, Line, Subject};
use crate::controller::{self, Controller};
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
MIDI (a MIDI track plays its MIDI input when the keys play it or when it is armed, or always
with `monitor in`):
  keystrack <TRACK>   Let the keys (`note`, the MIDI inputs) play a MIDI track. It is not armed.
";

/// The help lines of the ports and the routes.
pub(super) const HELP_PORTS: &str = "  mididevices         Show the MIDI ports with their numbers and the open ports.
  midiin <N> [off]    Open MIDI input port N, or close it. `midiin off` closes all inputs.
  midiout <N> [off]   Open MIDI output port N, or close it. `midiout off` closes all outputs.
  arm <TRACK> on|off  Arm a track for recording. More than one track can be armed.
  monitor <TRACK> in|auto|off  Play the input (MIDI or input channels) always, when armed
                      (or when the keys play the track), or never.
  midiroute <TRACK> in all|keyboard|<N> [CH|all|mpe]   Set the MIDI input port and channel.
                      `mpe`: an MPE controller (channel 1 for all notes, 2 to 16 one note each).
  midiroute <TRACK> out off|all|<N> [CH|mpe]       Set the MIDI output port and channel (mpe: a channel per note).
  sendout <TRACK> on|off   Send the MIDI events of a track to all output ports on channel 1.
  clock <N> on|off    Send the MIDI clock to output port N.
  follow <N>|off      Follow the MIDI clock of input port N: tempo, start, stop, position.
  note <PITCH> [VEL]  Start a note on the computer keyboard input, for example `note 60 100`.
  noteoff <PITCH>     End a note on the computer keyboard input.
  bend <VALUE>        Send a pitch bend from -8192 to 8191 on the computer keyboard input.
  cc <N> <VALUE>      Send controller N (for example 1: mod wheel, 64: sustain) with a value.
";

/// A command of the MIDI ports and the keys.
#[derive(Debug, Clone, PartialEq)]
pub enum MidiCommand {
    /// Let the keys play a MIDI track without the arm.
    KeysTrack(TrackId),
    /// Show the MIDI ports.
    MidiDevices,
    /// Open (`true`) or close MIDI input port N (from 0). `None` closes all inputs.
    MidiIn(Option<usize>, bool),
    /// Open (`true`) or close MIDI output port N (from 0). `None` closes all outputs.
    MidiOut(Option<usize>, bool),
    /// Arm or disarm a track.
    Arm(TrackId, bool),
    /// Set when a MIDI track plays its MIDI input.
    Monitor(TrackId, Monitor),
    /// Set the MIDI input of a track: the port, the channel (from 0, `None`
    /// for all) and the MPE switch.
    InputRoute(TrackId, PortChoice, Option<u8>, bool),
    /// Set the MIDI output of a track: the port (`None` for off), the channel (from 0) and MPE.
    OutputRoute(TrackId, Option<PortChoice>, u8, bool),
    /// Send the MIDI events of a track to all output ports on channel 1, or stop it.
    SendOut(TrackId, bool),
    /// Send the MIDI clock to output port N (from 0), or stop it.
    Clock(usize, bool),
    /// Follow the MIDI clock of input port N (from 0), or stop the follow.
    Follow(Option<usize>),
    /// Start a note on the keys track and the armed tracks (pitch, velocity).
    Note(u8, u8),
    /// End a note on the keys track and the armed tracks.
    NoteOff(u8),
    /// Send a controller value on the computer keyboard input.
    Control(ControlKind, u16),
}

impl Subject for MidiCommand {
    const WORDS: &'static [&'static str] = &[
        "keystrack",
        "mididevices",
        "midiin",
        "midiout",
        "arm",
        "monitor",
        "midiroute",
        "sendout",
        "clock",
        "follow",
        "bend",
        "cc",
        "note",
        "noteoff",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("keystrack", [track]) => Self::KeysTrack(parse_track(track)?),
            ("mididevices", []) => Self::MidiDevices,
            ("midiin", ["off"]) => Self::MidiIn(None, false),
            ("midiin", [port]) => Self::MidiIn(Some(parse_port(port)?), true),
            ("midiin", [port, "off"]) => Self::MidiIn(Some(parse_port(port)?), false),
            ("midiout", ["off"]) => Self::MidiOut(None, false),
            ("midiout", [port]) => Self::MidiOut(Some(parse_port(port)?), true),
            ("midiout", [port, "off"]) => Self::MidiOut(Some(parse_port(port)?), false),
            ("arm", [track, state]) => Self::Arm(parse_track(track)?, parse_on_off(state)?),
            ("monitor", [track, mode]) => Self::Monitor(
                parse_track(track)?,
                Monitor::parse(mode).ok_or("The monitor setting is in, auto or off.")?,
            ),
            ("midiroute", [track, "in", port, rest @ ..]) if rest.len() <= 1 => {
                let (channel, mpe) = match rest {
                    [] | ["all"] => (None, false),
                    ["mpe"] => (None, true),
                    [channel] => (Some(parse_channel(channel)?), false),
                    _ => (None, false),
                };
                Self::InputRoute(parse_track(track)?, parse_port_choice(port)?, channel, mpe)
            }
            ("midiroute", [track, "out", "off"]) => {
                Self::OutputRoute(parse_track(track)?, None, 0, false)
            }
            ("midiroute", [track, "out", port, rest @ ..]) if rest.len() <= 1 => {
                let mpe = rest == ["mpe"];
                let channel = rest
                    .first()
                    .filter(|_| !mpe)
                    .map(|c| parse_channel(c))
                    .transpose()?;
                let port = parse_port_choice(port)?;
                if port == PortChoice::Keyboard {
                    return Err("The computer keyboard is an input.".into());
                }
                Self::OutputRoute(parse_track(track)?, Some(port), channel.unwrap_or(0), mpe)
            }
            ("sendout", [track, state]) => Self::SendOut(parse_track(track)?, parse_on_off(state)?),
            ("clock", [port, state]) => Self::Clock(parse_port(port)?, parse_on_off(state)?),
            ("follow", ["off"]) => Self::Follow(None),
            ("follow", [port]) => Self::Follow(Some(parse_port(port)?)),
            ("bend", [value]) => {
                let value: i32 = value
                    .parse()
                    .ok()
                    .filter(|v| (-8192..=8191).contains(v))
                    .ok_or("The pitch bend is from -8192 to 8191.")?;
                Self::Control(ControlKind::PitchBend, (value + 8192) as u16)
            }
            ("cc", [number, value]) => Self::Control(
                ControlKind::Cc(parse_midi_value(number)?),
                u16::from(parse_midi_value(value)?),
            ),
            ("note", [pitch]) => Self::Note(parse_midi_value(pitch)?, 100),
            ("note", [pitch, velocity]) => {
                Self::Note(parse_midi_value(pitch)?, parse_velocity(velocity)?)
            }
            ("noteoff", [pitch]) => Self::NoteOff(parse_midi_value(pitch)?),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::KeysTrack(track) => controller.set_keys_track(track),
            Self::MidiDevices => views::print_midi_ports(controller),
            Self::MidiIn(port, open) => open_port(controller, port, open, true),
            Self::MidiOut(port, open) => open_port(controller, port, open, false),
            Self::Arm(track, armed) => controller.set_armed(track, armed),
            Self::Monitor(track, monitor) => controller.set_monitor(track, monitor),
            Self::InputRoute(track, port, channel, mpe) => {
                input_route(controller, track, port, channel, mpe)
            }
            Self::OutputRoute(track, port, channel, mpe) => {
                output_route(controller, track, port, channel, mpe)
            }
            Self::SendOut(track, enabled) => {
                controller.set_midi_output(track, enabled.then(MidiOutputRoute::default))
            }
            Self::Clock(index, on) => {
                port_name(index, false).map(|name| controller.set_clock_output(&name, on))
            }
            Self::Follow(index) => index
                .map(|i| port_name(i, true))
                .transpose()
                .map(|name| controller.set_clock_follow(name)),
            Self::Control(kind, value) => {
                controller.send_control(kind, value);
                Ok(())
            }
            Self::Note(pitch, velocity) => {
                controller.play_note(pitch, velocity);
                Ok(())
            }
            Self::NoteOff(pitch) => {
                controller.release_note(pitch);
                Ok(())
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::KeysTrack(_)
            | Self::MidiDevices
            | Self::MidiIn(..)
            | Self::MidiOut(..)
            | Self::Arm(..)
            | Self::Monitor(..)
            | Self::InputRoute(..)
            | Self::OutputRoute(..)
            | Self::SendOut(..)
            | Self::Clock(..)
            | Self::Follow(_)
            | Self::Note(..)
            | Self::NoteOff(_)
            | Self::Control(..) => Access::Free,
        }
    }
}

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
fn parse_port(value: &str) -> Result<usize, String> {
    let number: usize = parse_number(value)?;
    number
        .checked_sub(1)
        .ok_or_else(|| "Port numbers start at 1. Type `mididevices` to see them.".into())
}

fn parse_port_choice(value: &str) -> Result<PortChoice, String> {
    match value {
        "all" => Ok(PortChoice::All),
        "keyboard" => Ok(PortChoice::Keyboard),
        _ => parse_port(value).map(PortChoice::Port),
    }
}

/// Read a MIDI channel from 1 to 16. Give it from 0.
fn parse_channel(value: &str) -> Result<u8, String> {
    value
        .parse::<u8>()
        .ok()
        .filter(|c| (1..=16).contains(c))
        .map(|c| c - 1)
        .ok_or_else(|| format!("`{value}` is not a MIDI channel from 1 to 16."))
}

/// Set the MIDI input route of a track.
fn input_route(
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
fn output_route(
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
fn port_name(index: usize, input: bool) -> Result<String, String> {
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
fn open_port(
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
