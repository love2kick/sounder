//! MIDI ports, the MIDI routes of the tracks, the arm and monitor settings, and the MIDI clock.
//!
//! The track routes name the ports. Each new render graph gets the port
//! indices of the open ports ([`Controller::compile_graph`]), so a change of
//! the open ports needs a new render graph.

use std::collections::VecDeque;

use sounder_engine::{ClockSettings, Command, MidiMessage, RenderGraph, TrackId, compile_with};
use sounder_io::midi::MidiPort;
use sounder_model::{MidiInputRoute, MidiOutputRoute, Monitor};

use super::{Controller, NoticeKind};
use crate::midi_io::KEYBOARD_PORT;

/// The port name of the computer keyboard input, for the input route of a track.
pub const KEYBOARD_PORT_NAME: &str = "Computer keyboard";

/// The number of clock pulses for the tempo of an external clock: one quarter note.
const FOLLOW_PULSES: usize = 24;

/// The smallest tempo change in BPM that the clock follow applies.
const FOLLOW_STEP: f64 = 0.05;

/// The MIDI clock settings and the state of the clock follow.
#[derive(Debug, Default)]
pub(super) struct ClockState {
    /// The output ports (names) that get the MIDI clock.
    outputs: Vec<String>,
    /// The input port (name) of the external clock that Sounder follows, or `None`.
    follow: Option<String>,
    /// The times of the last clock pulses of the followed port in nanoseconds.
    pulses: VecDeque<u64>,
}

impl Controller {
    // --- Ports ---

    /// Open a MIDI input port by its ID. The tracks get its messages at once.
    ///
    /// # Errors
    ///
    /// Gives a message if the port cannot be opened.
    pub fn open_midi_input(&mut self, id: &str) -> Result<(), String> {
        self.midi.open_input(id)?;
        self.rebuild_graph();
        Ok(())
    }

    /// Close a MIDI input port by its ID.
    pub fn close_midi_input(&mut self, id: &str) {
        self.midi.close_input(id);
        self.rebuild_graph();
    }

    /// Open a MIDI output port by its ID.
    ///
    /// # Errors
    ///
    /// Gives a message if the port cannot be opened.
    pub fn open_midi_output(&mut self, id: &str) -> Result<(), String> {
        self.midi.open_output(id)?;
        self.rebuild_graph();
        self.send_clock_settings();
        Ok(())
    }

    /// Close a MIDI output port by its ID.
    pub fn close_midi_output(&mut self, id: &str) {
        self.midi.close_output(id);
        self.rebuild_graph();
        self.send_clock_settings();
    }

    /// The open MIDI input ports.
    pub fn midi_input_ports(&self) -> Vec<MidiPort> {
        self.midi.input_ports()
    }

    /// The open MIDI output ports.
    pub fn midi_output_ports(&self) -> Vec<MidiPort> {
        self.midi.output_ports()
    }

    /// Compile the project into a render graph with the port indices of the open MIDI ports.
    pub(super) fn compile_graph(&mut self, rate: u32) -> Box<RenderGraph> {
        let mut graph = compile_with(&self.project, rate, &mut self.plugins);
        graph.set_tempo_timeline(&self.tempo_timeline(f64::from(rate)));
        let mut inputs = self.midi.input_names();
        inputs.resize(usize::from(KEYBOARD_PORT), String::new());
        inputs.push(KEYBOARD_PORT_NAME.to_owned());
        graph.set_midi_ports(&inputs, &self.midi.output_names());
        if let Some((track, rate)) = self.note_repeat {
            graph.set_note_repeat(track, rate);
        }
        graph
    }

    // --- Track routes ---

    /// Set the MIDI input route of a MIDI track: the port name (`None` for
    /// all ports) and the channel from 0 to 15 (`None` for all channels).
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track or the channel is not valid.
    pub fn set_midi_input(&mut self, track: TrackId, route: MidiInputRoute) -> Result<(), String> {
        if route.channel.is_some_and(|c| c > 15) {
            return Err("A MIDI channel is from 1 to 16.".into());
        }
        self.midi_track(track)?;
        self.checkpoint("MIDI input", None);
        if let Some(model) = self.project.track_mut(track) {
            model.midi_input = route;
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Set the MIDI output route of a MIDI track, or stop its MIDI output (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track or the channel is not valid.
    pub fn set_midi_output(
        &mut self,
        track: TrackId,
        route: Option<MidiOutputRoute>,
    ) -> Result<(), String> {
        if route.as_ref().is_some_and(|r| r.channel > 15) {
            return Err("A MIDI channel is from 1 to 16.".into());
        }
        self.midi_track(track)?;
        self.checkpoint("MIDI output", None);
        if let Some(model) = self.project.track_mut(track) {
            model.midi_output = route;
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Set when a track plays its input: the MIDI input of a MIDI track, the
    /// input device channels of an audio track.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist or is a group track.
    pub fn set_monitor(&mut self, track: TrackId, monitor: Monitor) -> Result<(), String> {
        if !self.project.track(track).is_some_and(|t| !t.routing.group) {
            return Err(format!("Track {track} has no input."));
        }
        if let Some(model) = self.project.track_mut(track) {
            model.monitor = monitor;
        }
        self.send(Command::SetMonitor(track, monitor));
        Ok(())
    }

    /// Arm a track for the recording, or disarm it.
    ///
    /// An armed MIDI track records its MIDI input, and with the monitor
    /// setting "Auto" it plays the input. An armed audio track records the
    /// audio input in the arrangement recording, and with "Auto" it plays
    /// the input device channels. More than one track can be armed.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn set_armed(&mut self, track: TrackId, armed: bool) -> Result<(), String> {
        let model = self
            .project
            .track_mut(track)
            .ok_or_else(|| format!("No track {track}."))?;
        model.armed = armed;
        self.send(Command::SetArmed(track, armed));
        Ok(())
    }

    /// Arm a MIDI track and disarm all other MIDI tracks. The armed audio tracks stay armed.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn arm_only(&mut self, track: TrackId) -> Result<(), String> {
        let others: Vec<TrackId> = self
            .project
            .tracks()
            .iter()
            .filter(|t| t.armed && t.is_midi() && t.id != track)
            .map(|t| t.id)
            .collect();
        for other in others {
            self.set_armed(other, false)?;
        }
        self.set_armed(track, true)
    }

    /// The first armed track, or `None`.
    pub fn armed_track(&self) -> Option<TrackId> {
        self.project.tracks().iter().find(|t| t.armed).map(|t| t.id)
    }

    pub(super) fn midi_track(&self, track: TrackId) -> Result<(), String> {
        self.project
            .track(track)
            .filter(|t| t.is_midi())
            .map(|_| ())
            .ok_or_else(|| format!("Track {track} is not a MIDI track."))
    }

    // --- MIDI clock ---

    /// The output ports (names) that get the MIDI clock.
    pub fn clock_outputs(&self) -> &[String] {
        &self.clock.outputs
    }

    /// Send the MIDI clock to an output port (by name), or stop it.
    pub fn set_clock_output(&mut self, port: &str, on: bool) {
        self.clock.outputs.retain(|p| p != port);
        if on {
            self.clock.outputs.push(port.to_owned());
        }
        self.send_clock_settings();
    }

    /// The input port (name) of the external clock that Sounder follows, or `None`.
    pub fn clock_follow(&self) -> Option<&str> {
        self.clock.follow.as_deref()
    }

    /// Follow the MIDI clock of an input port (by name): tempo, start, stop
    /// and song position. `None` stops the follow.
    pub fn set_clock_follow(&mut self, port: Option<String>) {
        self.clock.follow = port;
        self.clock.pulses.clear();
    }

    /// Send the clock output ports to the engine.
    pub(super) fn send_clock_settings(&mut self) {
        let names = self.midi.output_names();
        let ports = names
            .iter()
            .enumerate()
            .filter(|(_, name)| !name.is_empty() && self.clock.outputs.contains(name))
            .fold(0u32, |mask, (index, _)| mask | 1 << index);
        self.send(Command::SetClock(ClockSettings { ports }));
    }

    /// Use the clock messages of the followed input port.
    pub(super) fn handle_sync(&mut self) {
        let messages = self.midi.take_sync();
        let Some(follow) = self.clock.follow.clone() else {
            return;
        };
        let names = self.midi.input_names();
        for (time, port, message) in messages {
            if names.get(usize::from(port)) != Some(&follow) {
                continue;
            }
            match message {
                MidiMessage::Clock => self.follow_pulse(time),
                MidiMessage::Start => {
                    self.locate(0.0);
                    self.play();
                }
                MidiMessage::Continue => self.play(),
                MidiMessage::Stop => self.stop(),
                MidiMessage::SongPosition(sixteenths) => {
                    let sixteenth = f64::from(sounder_core::time::TICKS_PER_QUARTER / 4);
                    self.locate(f64::from(sixteenths) * sixteenth);
                }
                _ => {}
            }
        }
    }

    /// Keep the time of a clock pulse and follow the tempo of the last quarter note.
    fn follow_pulse(&mut self, time: u64) {
        let pulses = &mut self.clock.pulses;
        pulses.push_back(time);
        if pulses.len() > FOLLOW_PULSES + 1 {
            pulses.pop_front();
        }
        let (Some(&first), Some(&last)) = (pulses.front(), pulses.back()) else {
            return;
        };
        if pulses.len() <= FOLLOW_PULSES || last <= first {
            return;
        }
        let bpm = tempo_of_pulses(first, last, FOLLOW_PULSES);
        if (bpm - self.settings.tempo).abs() >= FOLLOW_STEP {
            self.set_tempo((bpm * 100.0).round() / 100.0);
        }
    }

    /// Tell the user about a port of a project route that is not open.
    pub(super) fn check_route_ports(&mut self) {
        let inputs = self.midi.input_names();
        let outputs = self.midi.output_names();
        let mut missing: Vec<String> = Vec::new();
        for track in self.project.tracks() {
            if let Some(port) = &track.midi_input.port
                && port != KEYBOARD_PORT_NAME
                && !inputs.contains(port)
            {
                missing.push(port.clone());
            }
            if let Some(port) = track.midi_output.as_ref().and_then(|r| r.port.as_ref())
                && !outputs.contains(port)
            {
                missing.push(port.clone());
            }
        }
        missing.sort();
        missing.dedup();
        if !missing.is_empty() {
            self.notice(
                NoticeKind::Info,
                format!(
                    "MIDI ports of the project are not open: {}. Open them in Settings.",
                    missing.join(", ")
                ),
            );
        }
    }
}

/// Give the tempo in BPM of `count` clock pulse intervals from `first` to `last` nanoseconds.
fn tempo_of_pulses(first: u64, last: u64, count: usize) -> f64 {
    let pulse = (last - first) as f64 / count as f64;
    60.0e9 / (pulse * 24.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulse_intervals_give_tempo() {
        // 120 BPM: a quarter note is 0.5 s, 24 pulses.
        assert!((tempo_of_pulses(0, 500_000_000, 24) - 120.0).abs() < 1e-9);
        assert!((tempo_of_pulses(10, 10 + 1_000_000_000, 48) - 120.0).abs() < 1e-9);
    }
}
