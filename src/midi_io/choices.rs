//! Which MIDI input ports Sounder opens by itself: the choices of the person and the rules.

use serde::{Deserialize, Serialize};
use sounder_io::midi::{MidiPort, PortKind};

/// The MIDI input ports that the person opened and closed. The names have no number of the
/// system (see [`MidiPort::key`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MidiChoices {
    /// Tells if a new device gets connected by itself.
    pub connect_new: bool,
    /// The ports that the person opened. They open when they are there.
    pub opened: Vec<String>,
    /// The ports that the person closed. They stay closed until the person opens them.
    pub closed: Vec<String>,
    /// Tells if the lists have the choices of an older settings file (see
    /// [`MidiChoices::adopt`]).
    pub adopted: bool,
}

impl Default for MidiChoices {
    fn default() -> Self {
        Self {
            connect_new: true,
            opened: Vec::new(),
            closed: Vec::new(),
            adopted: false,
        }
    }
}

/// The ports of the computer and what holds them now. The texts are port IDs.
pub struct PortState<'a> {
    /// The input ports of the computer.
    pub ports: &'a [MidiPort],
    /// The ports that are open or open now.
    pub busy: &'a [String],
    /// The ports that did not open, or that a command closed for this run.
    pub resting: &'a [String],
    /// The input ports of the control surfaces.
    pub surfaces: &'a [String],
}

impl MidiChoices {
    /// Keep that the person opened (`true`) or closed `port`.
    pub fn choose(&mut self, port: &MidiPort, open: bool) {
        let key = port.key();
        self.opened.retain(|other| other != key);
        self.closed.retain(|other| other != key);
        let list = if open {
            &mut self.opened
        } else {
            &mut self.closed
        };
        list.push(key.to_owned());
    }

    /// Take the choices of an older settings file, which has only the IDs of the open ports.
    ///
    /// A person who opened one device and not the other one made a choice: the other one stays
    /// closed. An open port of the system tells nothing about the devices.
    pub fn adopt(&mut self, ids: &[String], ports: &[MidiPort]) {
        if std::mem::replace(&mut self.adopted, true) {
            return;
        }
        let (chosen, others): (Vec<_>, Vec<_>) = ports.iter().partition(|p| ids.contains(&p.id));
        for port in &chosen {
            self.choose(port, true);
        }
        if chosen.iter().any(|p| p.kind == PortKind::Hardware) {
            for port in others.iter().filter(|p| p.kind == PortKind::Hardware) {
                if !self.opened.iter().any(|key| key == port.key()) {
                    self.choose(port, false);
                }
            }
        }
    }

    /// Give the ports to open now.
    ///
    /// The ports that the person opened come back. A new device gets one connection: more than
    /// one port of a device can send the same notes. A device with a port that is open, that the
    /// person closed or that a control surface uses gets no connection by itself. A port that is
    /// not surely a device never gets one: it can bring back the notes that Sounder sends.
    pub fn to_open<'a>(&self, state: &PortState<'a>) -> Vec<&'a MidiPort> {
        let has = |list: &[String], text: &str| list.iter().any(|other| other == text);
        let taken = |port: &MidiPort| {
            has(state.busy, &port.id)
                || has(state.resting, &port.id)
                || has(state.surfaces, &port.id)
        };
        let ports = state.ports;
        let mut open: Vec<&MidiPort> = ports
            .iter()
            .filter(|port| has(&self.opened, port.key()) && !taken(port))
            .collect();
        if !self.connect_new {
            return open;
        }
        for port in ports.iter().filter(|p| p.kind == PortKind::Hardware) {
            let parts = || ports.iter().filter(|other| other.device == port.device);
            let known = |part: &MidiPort| {
                taken(part) || has(&self.closed, part.key()) || has(&self.opened, part.key())
            };
            let first = parts().min_by_key(|part| is_extra(part));
            if first == Some(port) && !parts().any(known) {
                open.push(port);
            }
        }
        open
    }
}

/// Tell if Windows marks a port as an extra port of its device ("MIDIIN2 (Keys)").
fn is_extra(port: &MidiPort) -> bool {
    port.name.starts_with("MIDIIN")
}

#[cfg(test)]
mod tests;
