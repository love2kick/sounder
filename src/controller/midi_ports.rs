//! The MIDI input ports that open by themselves: a new keyboard, and the ports that the person
//! opened before.
//!
//! Only a window with sound looks for ports ([`Controller::watch_midi_ports`]). The console, MCP,
//! `--no-audio`, screenshots and the tests open only the ports that they get told.

use sounder_io::midi::{MidiPort, PortKind};
use sounder_model::TrackModel;

use super::{Controller, NoticeKind};
use crate::midi_io::{MidiChoices, PortLists, PortState, PortWatch};
use crate::settings::SurfaceSetting;

/// The state of the search for ports and the choices of the person.
#[derive(Default)]
pub(super) struct Ports {
    watch: Option<PortWatch>,
    /// The ports of the computer, or `None` before the first list.
    lists: Option<PortLists>,
    /// Counts the changes of the lists.
    revision: u64,
    /// The IDs of the input ports that the person opened.
    ids: Vec<String>,
    choices: MidiChoices,
    /// The IDs of the ports that did not open, or that a command closed: they rest until the
    /// device goes away.
    resting: Vec<String>,
    /// The input ports of the control surfaces.
    surfaces: Vec<String>,
    /// Tells if the ports of the project get a check after the first ports are open.
    check_routes: bool,
    /// Tells if the hint about notes without a track did not show yet.
    hint_waits: bool,
    /// The quiet messages for the status bar.
    news: Vec<String>,
}

impl Controller {
    /// Look for new MIDI ports from now on, on another thread. Call it on the thread of the window.
    pub fn watch_midi_ports(&mut self) {
        self.ports.watch = self.midi.watch_ports();
        self.ports.hint_waits = true;
    }

    /// Use the choices of the settings: the IDs of the ports that the person opened, and the
    /// choices for the search. No port opens or closes.
    pub fn use_midi_choices(&mut self, ids: &[String], choices: &MidiChoices) {
        self.ports.ids = ids.to_vec();
        self.ports.choices = choices.clone();
    }

    /// Change the choices: a port that is not open by choice any more closes, then the ports
    /// open by the new choices.
    pub fn change_midi_choices(&mut self, ids: &[String], choices: &MidiChoices) {
        for port in self.midi_input_ports() {
            let was =
                self.ports.ids.contains(&port.id) || has(&self.ports.choices.opened, port.key());
            let is = ids.contains(&port.id) || has(&choices.opened, port.key());
            if was && !is {
                self.close_midi_input(&port.id);
            }
        }
        self.use_midi_choices(ids, choices);
        self.ports.resting.clear();
        self.connect_ports();
    }

    /// The choices of the person for the settings.
    pub fn midi_choices(&self) -> (&[String], &MidiChoices) {
        (&self.ports.ids, &self.ports.choices)
    }

    /// Open or close an input port because the person asks for it, and keep the choice.
    ///
    /// # Errors
    ///
    /// Gives a message if the port cannot be opened. While Sounder looks for ports, the port
    /// opens on another thread and a message tells the error later.
    pub fn choose_midi_input(&mut self, port: &MidiPort, open: bool) -> Result<(), String> {
        self.ports.choices.choose(port, open);
        self.ports.ids.retain(|id| *id != port.id);
        self.ports.resting.retain(|id| *id != port.id);
        if !open {
            self.close_midi_input(&port.id);
            return Ok(());
        }
        self.ports.ids.push(port.id.clone());
        if self.ports.watch.is_some() {
            self.midi.start_input(port)
        } else {
            self.open_midi_input(&port.id)
        }
    }

    /// Give the MIDI ports of the computer: the last lists of the search, or new lists.
    ///
    /// # Errors
    ///
    /// Gives a message if the system has no MIDI support.
    pub fn midi_port_lists(&self) -> Result<PortLists, String> {
        match &self.ports.lists {
            Some(lists) => Ok(lists.clone()),
            None => self.midi.read_ports(),
        }
    }

    /// Counts the changes of the ports of the computer.
    pub fn midi_ports_revision(&self) -> u64 {
        self.ports.revision
    }

    /// Tell if an input port is open or opens now.
    pub fn midi_input_is_on(&self, id: &str) -> bool {
        self.midi.busy_inputs().iter().any(|busy| busy == id)
    }

    /// Give the quiet messages about the ports since the last call.
    pub fn take_midi_news(&mut self) -> Vec<String> {
        std::mem::take(&mut self.ports.news)
    }

    /// Tell if the window shows the lights of the input ports.
    pub fn show_midi_lights(&self, shown: bool) {
        self.midi.show_lights(shown);
    }

    /// Give the rest of the light time of an open input port, or `None` for a dark light.
    pub fn midi_light(&self, id: &str) -> Option<std::time::Duration> {
        self.midi.light(id)
    }

    /// Follow the search: use the new lists and the ports that opened.
    pub(super) fn midi_ports_tick(&mut self) {
        for end in self.midi.finish_inputs() {
            match end {
                Ok(port) => self.port_opened(&port),
                Err((port, text)) => self.port_failed(&port, &text),
            }
        }
        let news = self.ports.watch.as_ref().and_then(PortWatch::take);
        let read = news.is_some();
        match news {
            Some(Ok(lists)) => self.use_port_lists(lists),
            Some(Err(text)) => tracing::warn!(text, "Cannot read the MIDI ports"),
            None => {}
        }
        if (read || self.ports.lists.is_some())
            && !self.midi.is_opening()
            && std::mem::take(&mut self.ports.check_routes)
        {
            self.check_route_ports();
        }
        self.hint_at_silent_notes();
    }

    /// Tell if the check of the ports of a project must wait for the first ports. It runs later.
    pub(super) fn routes_wait_for_ports(&mut self) -> bool {
        let waits =
            self.ports.watch.is_some() && (self.ports.lists.is_none() || self.midi.is_opening());
        self.ports.check_routes = waits;
        waits
    }

    /// Keep the input ports of the control surfaces, and close those that opened by themselves:
    /// a fader must not play notes, and some systems open a port only one time.
    pub(super) fn keep_surface_inputs(&mut self, settings: &[SurfaceSetting]) {
        self.ports.surfaces = settings.iter().map(|s| s.input.clone()).collect();
        for port in self.midi_input_ports() {
            if self.ports.surfaces.contains(&port.id) && self.opened_by_itself(&port) {
                self.midi.close_input(&port.id);
            }
        }
    }

    /// Keep a port closed that a command closed: it opens again after the device was gone.
    pub(super) fn rest_port(&mut self, id: &str) {
        if self.ports.watch.is_some() && !has(&self.ports.resting, id) {
            self.ports.resting.push(id.to_owned());
        }
    }

    /// Tell if a port opened without a choice of the person.
    fn opened_by_itself(&self, port: &MidiPort) -> bool {
        self.ports.watch.is_some()
            && !self.ports.ids.contains(&port.id)
            && !has(&self.ports.choices.opened, port.key())
    }

    /// Use new lists of ports: close what is gone and open what is new.
    fn use_port_lists(&mut self, lists: PortLists) {
        let first = self.ports.lists.is_none();
        let old = self.ports.lists.replace(lists).unwrap_or_default().inputs;
        self.ports.revision += 1;
        let inputs = self.port_inputs();
        let gone = old.iter().filter(|port| !inputs.contains(port));
        for port in gone {
            self.port_gone(port);
        }
        self.ports.choices.adopt(&self.ports.ids, &inputs);
        self.connect_ports();
        self.tell_unknown_ports(first, inputs.iter().filter(|port| !old.contains(port)));
    }

    /// The input ports of the computer from the last list.
    fn port_inputs(&self) -> Vec<MidiPort> {
        let lists = self.ports.lists.as_ref();
        lists.map_or_else(Vec::new, |lists| lists.inputs.clone())
    }

    /// Open the ports that the choices allow, each on its own thread.
    fn connect_ports(&mut self) {
        let ports = self.port_inputs();
        let busy = self.midi.busy_inputs();
        let open = self.ports.choices.to_open(&PortState {
            ports: &ports,
            busy: &busy,
            resting: &self.ports.resting,
            surfaces: &self.ports.surfaces,
        });
        let open: Vec<MidiPort> = open.into_iter().cloned().collect();
        for port in open {
            if let Err(text) = self.midi.start_input(&port) {
                self.port_failed(&port, &text);
            }
        }
    }

    /// The device of a port is gone. Its next connection starts from the beginning.
    fn port_gone(&mut self, port: &MidiPort) {
        self.ports.resting.retain(|id| *id != port.id);
        let was_open = self.midi_input_ports().iter().any(|p| p.id == port.id);
        self.midi.lose_input(&port.id);
        if was_open {
            // A button that was down on this port has no release.
            self.learn.buttons.clear();
            self.find_port_again(port);
            self.tell(format!("MIDI input not there any more: {}.", port.name));
        }
    }

    /// A port opened on its thread.
    fn port_opened(&mut self, port: &MidiPort) {
        if self.ports.surfaces.contains(&port.id) && self.opened_by_itself(port) {
            self.midi.close_input(&port.id);
            return;
        }
        self.find_port_again(port);
        self.tell(format!("MIDI input connected: {}.", port.name));
    }

    /// A port did not open. The person gets an error only for a port that they opened.
    fn port_failed(&mut self, port: &MidiPort, text: &str) {
        self.rest_port(&port.id);
        let message = format!("The MIDI input {} does not open: {text}.", port.name);
        if self.opened_by_itself(port) {
            self.tell(format!("{message} Another program can use it."));
        } else {
            self.notice(NoticeKind::Error, message);
        }
    }

    /// Give the index of a port to the engine, if a track names the port. All other tracks get
    /// the notes of all ports without a new graph.
    fn find_port_again(&mut self, port: &MidiPort) {
        let names = |track: &TrackModel| track.midi_input.port.as_ref() == Some(&port.name);
        if self.project.tracks().iter().any(names) {
            self.rebuild_graph();
        }
    }

    /// Tell about a port that can be a device: Sounder does not connect it. The first list tells
    /// it only if no port opens.
    fn tell_unknown_ports<'a>(&mut self, first: bool, new: impl Iterator<Item = &'a MidiPort>) {
        if !self.ports.choices.connect_new || (first && !self.midi.busy_inputs().is_empty()) {
            return;
        }
        for port in new.filter(|port| port.kind == PortKind::Unknown) {
            let choices = &self.ports.choices;
            if !has(&choices.opened, port.key()) && !has(&choices.closed, port.key()) {
                self.tell(format!(
                    "New MIDI input: {}. Settings → MIDI opens it.",
                    port.name
                ));
            }
        }
    }

    /// Tell one time what to do when notes come in and no track plays them.
    fn hint_at_silent_notes(&mut self) {
        if !self.ports.hint_waits {
            return;
        }
        let silent = !self.plays_midi_input();
        self.midi.want_note(silent);
        let Some(port) = self.midi.take_note().filter(|_| silent) else {
            return;
        };
        self.ports.hint_waits = false;
        self.midi.want_note(false);
        let to_do = if self.project.tracks().iter().any(plays_notes) {
            "Click a MIDI track with an instrument, or arm it with ●."
        } else {
            "Add a MIDI track with an instrument: Ctrl+Shift+T."
        };
        self.notice(
            NoticeKind::Info,
            format!(
                "Notes come in from {}, but no track plays them. {to_do}",
                port.name
            ),
        );
    }

    /// Tell if a track plays or sends the notes of the MIDI inputs now.
    fn plays_midi_input(&self) -> bool {
        let live = self.live_tracks();
        let mut tracks = self.project.tracks().iter();
        tracks.any(|t| plays_notes(t) && t.monitor.plays(live.contains(&t.id)))
    }

    /// Keep a quiet message for the status bar.
    fn tell(&mut self, text: String) {
        self.ports.news.push(text);
    }

    /// Use the MIDI ports of a test.
    #[cfg(test)]
    pub(crate) fn set_midi_system(
        &mut self,
        system: std::sync::Arc<dyn crate::midi_io::MidiSystem>,
    ) {
        self.midi.set_system(system);
    }
}

/// Tell if a track can play or send notes of a MIDI input.
fn plays_notes(track: &TrackModel) -> bool {
    track.is_midi()
        && track.midi_input.track.is_none()
        && (track.instrument.is_some() || track.midi_output.is_some())
}

fn has(list: &[String], text: &str) -> bool {
    list.iter().any(|other| other == text)
}

#[cfg(test)]
mod tests;
