//! The MIDI ports of the computer behind a trait: the tests have ports of their own and never
//! open a port of the user.

use sounder_io::midi::{self, MidiInputDevice, MidiPort, PortScan};

/// Gets the bytes of each message of an input port, on the thread of the driver.
pub type InputCallback = Box<dyn FnMut(&[u8]) + Send>;

/// Reads the lists of ports.
pub type Scanner = Box<dyn FnMut() -> Result<PortLists, String>>;

/// The ports of the computer, the devices first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PortLists {
    /// The input ports.
    pub inputs: Vec<MidiPort>,
    /// The output ports.
    pub outputs: Vec<MidiPort>,
}

/// An open input port. Drop it to close the port.
pub struct OpenInput {
    /// The port.
    pub port: MidiPort,
    /// Holds the connection.
    _connection: Box<dyn Send>,
}

impl OpenInput {
    /// Hold `connection`: its drop closes `port`.
    pub fn new(port: MidiPort, connection: impl Send + 'static) -> Self {
        Self {
            port,
            _connection: Box::new(connection),
        }
    }
}

/// Lists and opens MIDI ports.
pub trait MidiSystem: Send + Sync {
    /// Make a reader of the port lists for the thread that calls this.
    fn scanner(&self) -> Scanner;

    /// Open an input port by its ID.
    ///
    /// # Errors
    ///
    /// Gives a message if the port cannot be opened.
    fn open_input(&self, id: &str, callback: InputCallback) -> Result<OpenInput, String>;
}

/// The MIDI ports of the computer.
pub struct ComputerMidi;

impl MidiSystem for ComputerMidi {
    fn scanner(&self) -> Scanner {
        let mut scan = PortScan::default();
        Box::new(move || {
            let (inputs, outputs) = scan.read().map_err(|error| error.to_string())?;
            Ok(PortLists { inputs, outputs })
        })
    }

    fn open_input(&self, id: &str, callback: InputCallback) -> Result<OpenInput, String> {
        let device = MidiInputDevice::open(id, callback).map_err(|error| error.to_string())?;
        Ok(OpenInput::new(device.port().clone(), device))
    }
}

/// Prepare the system for a scan on another thread. Call it on the thread of the window.
pub fn prepare_scan() {
    midi::prepare_scan();
}
