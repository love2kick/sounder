//! MIDI devices (`midir`): the lists of ports, an input connection and an output connection.
//!
//! On Linux, `midir` uses the ALSA sequencer. The port IDs are stable while
//! the device stays connected.

#[cfg(target_os = "macos")]
mod core_midi;
mod kind;

pub use kind::PortKind;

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
    /// What is behind the port.
    pub kind: PortKind,
    /// The device of the port: two ports with the same text are parts of one device.
    pub device: String,
}

impl MidiPort {
    /// Make a port. The system tells its kind and its device.
    fn new(id: String, name: String) -> Self {
        #[cfg(target_os = "linux")]
        let (kind, device) = kind::alsa(&id, &name);
        #[cfg(windows)]
        let (kind, device) = kind::windows(&id);
        #[cfg(target_os = "macos")]
        let (kind, device) = core_midi::origin(&id);
        #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
        let (kind, device) = (PortKind::Unknown, id.clone());
        Self {
            id,
            name,
            kind,
            device,
        }
    }

    /// The name that stays the same when the device comes back with another ID.
    ///
    /// On ALSA the name ends with the ID. Windows puts a number before the name of a device
    /// that it saw at another place ("2- Keys").
    pub fn key(&self) -> &str {
        let name = self.name.strip_suffix(self.id.as_str());
        let name = name.unwrap_or(&self.name).trim();
        let rest = name.trim_start_matches(|c: char| c.is_ascii_digit());
        match rest.strip_prefix("- ") {
            Some(rest) if rest.len() + 2 < name.len() => rest,
            _ => name,
        }
    }

    /// The name for a list: it tells if the port is no device.
    pub fn label(&self) -> String {
        match self.kind {
            PortKind::Hardware | PortKind::Unknown => self.name.clone(),
            PortKind::Program => format!("Program: {}", self.name),
            PortKind::System => format!("System: {}", self.name),
        }
    }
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

/// Give the MIDI input ports, the devices first. The ports of Sounder itself are not in the list.
///
/// # Errors
///
/// Gives an error if the system has no MIDI support.
pub fn input_ports() -> Result<Vec<MidiPort>, MidiError> {
    let midi = MidiInput::new(CLIENT_NAME).map_err(|e| MidiError::Unavailable(e.to_string()))?;
    Ok(ports(&midi, |port| port.id()))
}

/// Give the MIDI output ports, the devices first. The ports of Sounder itself are not in the list.
///
/// # Errors
///
/// Gives an error if the system has no MIDI support.
pub fn output_ports() -> Result<Vec<MidiPort>, MidiError> {
    let midi = MidiOutput::new(CLIENT_NAME).map_err(|e| MidiError::Unavailable(e.to_string()))?;
    Ok(ports(&midi, |port| port.id()))
}

/// Prepare the system for a [`PortScan`] on another thread. Call it on the thread of the window.
pub fn prepare_scan() {
    #[cfg(target_os = "macos")]
    core_midi::prepare();
}

/// Reads the lists of ports again and again with one connection to the system.
///
/// A new connection for each read is an event for all MIDI programs of the computer.
#[derive(Default)]
pub struct PortScan {
    clients: Option<(MidiInput, MidiOutput)>,
}

impl PortScan {
    /// Give the input ports and the output ports.
    ///
    /// # Errors
    ///
    /// Gives an error if the system has no MIDI support. The next call tries again.
    pub fn read(&mut self) -> Result<(Vec<MidiPort>, Vec<MidiPort>), MidiError> {
        let clients = match self.clients.take() {
            Some(clients) => clients,
            None => {
                // The ALSA library writes an error to the terminal at each try.
                #[cfg(target_os = "linux")]
                if !std::path::Path::new("/dev/snd/seq").exists() {
                    return Err(MidiError::Unavailable("no /dev/snd/seq".into()));
                }
                let unavailable = |e: midir::InitError| MidiError::Unavailable(e.to_string());
                (
                    MidiInput::new(CLIENT_NAME).map_err(unavailable)?,
                    MidiOutput::new(CLIENT_NAME).map_err(unavailable)?,
                )
            }
        };
        let (input, output) = self.clients.insert(clients);
        Ok((ports(input, |p| p.id()), ports(output, |p| p.id())))
    }
}

fn ports<M: MidiIO>(midi: &M, id: impl Fn(&M::Port) -> String) -> Vec<MidiPort> {
    let mut ports: Vec<MidiPort> = midi
        .ports()
        .iter()
        .filter_map(|port| {
            let name = midi.port_name(port).ok()?;
            (!name.starts_with(CLIENT_NAME)).then(|| MidiPort::new(id(port), name))
        })
        .collect();
    #[cfg(target_os = "macos")]
    ports.retain(|port| core_midi::is_online(&port.id));
    ports.sort_by_key(|port| port.kind);
    ports
}

/// An open MIDI input port. Drop it to close the port.
pub struct MidiInputDevice {
    _connection: MidiInputConnection<()>,
    port: MidiPort,
}

// A port opens on its own thread: a driver can take a long time.
const _: () = {
    const fn is_send<T: Send>() {}
    is_send::<MidiInputDevice>();
};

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
            port: MidiPort::new(id.to_owned(), name),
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
            port: MidiPort::new(id.to_owned(), name),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn port(id: &str, name: &str, kind: PortKind) -> MidiPort {
        MidiPort {
            id: id.into(),
            name: name.into(),
            kind,
            device: String::new(),
        }
    }

    #[test]
    fn the_key_of_a_port_has_no_number_of_the_system() {
        for (id, name, key) in [
            ("24:0", "Keys:Keys MIDI 1 24:0", "Keys:Keys MIDI 1"),
            ("usb#1", "2- Keys", "Keys"),
            ("usb#1", "- Keys", "- Keys"),
            ("7", "88 Keys", "88 Keys"),
        ] {
            assert_eq!(port(id, name, PortKind::Hardware).key(), key);
        }
    }

    #[test]
    fn the_label_tells_a_port_without_a_device() {
        assert_eq!(port("1", "Keys", PortKind::Hardware).label(), "Keys");
        assert_eq!(port("1", "Thru", PortKind::System).label(), "System: Thru");
        assert_eq!(port("1", "Out", PortKind::Program).label(), "Program: Out");
    }
}
