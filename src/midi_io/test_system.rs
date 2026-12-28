//! MIDI ports for the tests: they exist only in the memory of the test.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use sounder_io::midi::{MidiPort, PortKind};

use super::system::{InputCallback, MidiSystem, OpenInput, PortLists, Scanner};

/// What the ports of a test do and what came in.
#[derive(Default)]
struct State {
    lists: PortLists,
    /// The function of each open port, by ID.
    open: HashMap<String, InputCallback>,
    /// The IDs of all calls that opened a port.
    calls: Vec<String>,
    /// The ports that hang at the open until the test drops the sender.
    hanging: HashMap<String, Receiver<()>>,
    /// The ports that give an error.
    broken: Vec<String>,
}

/// The ports of a test. Clones share them.
#[derive(Clone, Default)]
pub struct TestMidi(Arc<Mutex<State>>);

/// Make a port. The ID has the form `device:port`, and the name ends with it as on ALSA.
pub fn test_port(id: &str, name: &str, kind: PortKind) -> MidiPort {
    MidiPort {
        id: id.into(),
        name: format!("{name} {id}"),
        kind,
        device: id.split(':').next().unwrap_or_default().into(),
    }
}

impl TestMidi {
    /// Plug and unplug: the computer has these input ports now. An unplugged port sends no more.
    pub fn set_inputs(&self, ports: &[MidiPort]) {
        let mut state = self.0.lock().unwrap();
        state.lists.inputs = ports.to_vec();
        state.open.retain(|id, _| ports.iter().any(|p| p.id == *id));
    }

    /// Let the open of a port hang until the test drops the sender.
    pub fn hang(&self, id: &str) -> Sender<()> {
        let (sender, wait) = mpsc::channel();
        self.0.lock().unwrap().hanging.insert(id.into(), wait);
        sender
    }

    /// Let the open of a port give an error.
    pub fn break_port(&self, id: &str) {
        self.0.lock().unwrap().broken.push(id.into());
    }

    /// Send a message from the device at the port `id`. Tell if the port is open.
    pub fn send(&self, id: &str, bytes: &[u8]) -> bool {
        let mut state = self.0.lock().unwrap();
        state.open.get_mut(id).map(|port| port(bytes)).is_some()
    }

    /// The IDs of all calls that opened a port.
    pub fn calls(&self) -> Vec<String> {
        self.0.lock().unwrap().calls.clone()
    }
}

impl MidiSystem for TestMidi {
    fn scanner(&self) -> Scanner {
        let ports = self.clone();
        Box::new(move || Ok(ports.0.lock().unwrap().lists.clone()))
    }

    fn open_input(&self, id: &str, callback: InputCallback) -> Result<OpenInput, String> {
        let wait = {
            let mut state = self.0.lock().unwrap();
            state.calls.push(id.into());
            state.hanging.remove(id)
        };
        if let Some(wait) = wait {
            let _ = wait.recv();
        }
        let mut state = self.0.lock().unwrap();
        let port = state.lists.inputs.iter().find(|p| p.id == id).cloned();
        let port = port.ok_or("no such port")?;
        if state.broken.iter().any(|broken| broken == id) {
            return Err("the port is in use".into());
        }
        state.open.insert(id.into(), callback);
        Ok(OpenInput::new(port, ()))
    }
}
