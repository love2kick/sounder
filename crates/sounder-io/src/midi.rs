//! MIDI devices (`midir`): the lists of ports, an input connection and an output connection.
//!
//! On Linux, `midir` uses the ALSA sequencer. The port IDs are stable while
//! the device stays connected.

use midir::{MidiIO, MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};

/// The client name that other MIDI programs see.
const CLIENT_NAME: &str = "Sounder";

/// A MIDI port for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiPort {
    /// The stable ID of the port. Use it to open the port.
    pub id: String,
    /// The name for people.
    pub name: String,
}

/// An error of a MIDI device.
#[derive(Debug, thiserror::Error)]
pub enum MidiError {
    /// The system has no MIDI support, or the MIDI service does not run.
    #[error("MIDI is not available: {0}")]
    Unavailable(String),
    /// No port has the ID.
    #[error("MIDI port \"{0}\" not found")]
    NotFound(String),
    /// The port does not accept the connection.
    #[error("cannot connect to the MIDI port: {0}")]
    Connect(String),
    /// The port does not accept a message.
    #[error("cannot send a MIDI message: {0}")]
    Send(String),
}

/// Give the MIDI input ports. The ports of Sounder itself are not in the list.
///
/// # Errors
///
/// Gives an error if the system has no MIDI support.
pub fn input_ports() -> Result<Vec<MidiPort>, MidiError> {
    let midi = MidiInput::new(CLIENT_NAME).map_err(|e| MidiError::Unavailable(e.to_string()))?;
    Ok(ports(&midi, |port| port.id()))
}

/// Give the MIDI output ports. The ports of Sounder itself are not in the list.
///
/// # Errors
///
/// Gives an error if the system has no MIDI support.
pub fn output_ports() -> Result<Vec<MidiPort>, MidiError> {
    let midi = MidiOutput::new(CLIENT_NAME).map_err(|e| MidiError::Unavailable(e.to_string()))?;
    Ok(ports(&midi, |port| port.id()))
}

fn ports<M: MidiIO>(midi: &M, id: impl Fn(&M::Port) -> String) -> Vec<MidiPort> {
    midi.ports()
        .iter()
        .filter_map(|port| {
            let name = midi.port_name(port).ok()?;
            (!name.starts_with(CLIENT_NAME)).then(|| MidiPort { id: id(port), name })
        })
        .collect()
}

/// An open MIDI input port. Drop it to close the port.
pub struct MidiInputDevice {
    _connection: MidiInputConnection<()>,
    port: MidiPort,
}

impl MidiInputDevice {
    /// Open the input port with the ID `id`.
    ///
    /// The MIDI thread of the driver calls `callback` with the raw bytes of
    /// each message. The callback must be fast and must not block for long.
    ///
    /// # Errors
    ///
    /// Gives an error if the port does not exist or does not accept the connection.
    pub fn open(
        id: &str,
        mut callback: impl FnMut(&[u8]) + Send + 'static,
    ) -> Result<Self, MidiError> {
        let midi =
            MidiInput::new(CLIENT_NAME).map_err(|e| MidiError::Unavailable(e.to_string()))?;
        let port = midi
            .find_port_by_id(id)
            .ok_or_else(|| MidiError::NotFound(id.to_owned()))?;
        let name = midi.port_name(&port).unwrap_or_else(|_| id.to_owned());
        let connection = midi
            .connect(
                &port,
                "Sounder input",
                move |_, bytes, _| callback(bytes),
                (),
            )
            .map_err(|e| MidiError::Connect(e.to_string()))?;
        Ok(Self {
            _connection: connection,
            port: MidiPort {
                id: id.to_owned(),
                name,
            },
        })
    }

    /// The open port.
    pub fn port(&self) -> &MidiPort {
        &self.port
    }
}

/// An open MIDI output port. Drop it to close the port.
pub struct MidiOutputDevice {
    connection: MidiOutputConnection,
    port: MidiPort,
}

impl MidiOutputDevice {
    /// Open the output port with the ID `id`.
    ///
    /// # Errors
    ///
    /// Gives an error if the port does not exist or does not accept the connection.
    pub fn open(id: &str) -> Result<Self, MidiError> {
        let midi =
            MidiOutput::new(CLIENT_NAME).map_err(|e| MidiError::Unavailable(e.to_string()))?;
        let port = midi
            .find_port_by_id(id)
            .ok_or_else(|| MidiError::NotFound(id.to_owned()))?;
        let name = midi.port_name(&port).unwrap_or_else(|_| id.to_owned());
        let connection = midi
            .connect(&port, "Sounder output")
            .map_err(|e| MidiError::Connect(e.to_string()))?;
        Ok(Self {
            connection,
            port: MidiPort {
                id: id.to_owned(),
                name,
            },
        })
    }

    /// The open port.
    pub fn port(&self) -> &MidiPort {
        &self.port
    }

    /// Send one MIDI message.
    ///
    /// # Errors
    ///
    /// Gives an error if the port does not accept the message.
    pub fn send(&mut self, bytes: &[u8]) -> Result<(), MidiError> {
        self.connection
            .send(bytes)
            .map_err(|e| MidiError::Send(e.to_string()))
    }
}
