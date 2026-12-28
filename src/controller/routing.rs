//! MIDI ports, the MIDI routes of the tracks, the arm and monitor settings, and the MIDI clock.
//!
//! The track routes name the ports. Each new render graph gets the port
//! indices of the open ports ([`Controller::compile_graph`]), so a change of
//! the open ports needs a new render graph.

use std::collections::VecDeque;

use sounder_core::time::TICKS_PER_QUARTER;
use sounder_engine::{
    ClockSettings, Command, MidiMessage, RenderGraph, Source, TrackId, compile_with,
};
use sounder_io::midi::MidiPort;
use sounder_model::{MidiInputRoute, MidiOutputRoute, Monitor};

use super::undo::Step;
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
    /// The position of the external clock in ticks: set by start and song
    /// position, one pulse is a 24th of a quarter note. `None` before the first start.
    external_tick: Option<f64>,
}

/// The phase error in ticks over which the clock follow jumps to the external position.
const FOLLOW_JUMP_TICKS: f64 = TICKS_PER_QUARTER as f64;

/// The largest tempo change of the phase correction, as a part of the tempo.
const FOLLOW_CORRECTION: f64 = 0.03;

/// Give the tempo that corrects a phase error of `error` ticks (positive: Sounder
/// is ahead of the external clock) within about one bar of four quarter notes.
fn phase_corrected_tempo(bpm: f64, error: f64) -> f64 {
    let part =
        (error / (4.0 * f64::from(TICKS_PER_QUARTER))).clamp(-FOLLOW_CORRECTION, FOLLOW_CORRECTION);
    bpm * (1.0 - part)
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
        self.rest_port(id);
        // A button that was down on this port has no release.
        self.learn.buttons.clear();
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
    pub(crate) fn compile_graph(&mut self, rate: u32) -> Box<RenderGraph> {
        // The clips of recordings that end soon are only in the graph.
        let prepared: Vec<(TrackId, usize)> = (self.record.prepared.iter())
            .map(|(&track, &(scene, _))| (track, scene))
            .filter(|&(track, scene)| self.project.slot(track, scene).is_none())
            .collect();
        for &(track, scene) in &prepared {
            let slot = self.record.prepared[&track].1.clone();
            let _ = self.project.set_slot(track, scene, Some(slot));
        }
        let mut graph = compile_with(&self.project, rate, &mut self.plugins);
        for (track, scene) in prepared {
            let _ = self.project.set_slot(track, scene, None);
        }
        graph.set_tempo_timeline(&self.tempo_timeline(f64::from(rate)));
        graph.set_line_times(
            &self.project,
            self.settings.tempo,
            self.settings.time_signature,
        );
        let mut inputs = self.midi.input_names();
        inputs.resize(usize::from(KEYBOARD_PORT), String::new());
        inputs.push(KEYBOARD_PORT_NAME.to_owned());
        graph.set_midi_ports(&inputs, &self.midi.output_names());
        if let Some((track, rate)) = self.note_repeat {
            graph.set_note_repeat(track, rate);
        }
        self.add_band_solo(&mut graph);
        self.add_side_listen(&mut graph);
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
        // Check the source track (a cycle) before the undo step.
        let before = self.project.track(track).and_then(|t| t.midi_input.track);
        self.project.set_midi_input_track(track, route.track)?;
        self.project.set_midi_input_track(track, before)?;
        self.edit(Step::graph("MIDI input"), |project| {
            if let Some(model) = project.track_mut(track) {
                model.midi_input = route;
            }
        });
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
        self.edit(Step::graph("MIDI output"), |project| {
            if let Some(model) = project.track_mut(track) {
                model.midi_output = route;
            }
        });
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
    /// setting "Auto" it plays the input. The keys play a track without the
    /// arm too (see [`Controller::set_keys_track`]). An armed audio track records the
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
            .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
        model.armed = armed;
        self.send(Command::SetArmed(track, armed));
        self.sync_keys();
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

    /// Give the test whether Sounder follows the clock of an input port (index).
    pub(super) fn clock_ports(&self) -> impl Fn(u8) -> bool + use<> {
        let follow = self.clock.follow.clone();
        let names = self.midi.input_names();
        move |port| follow.is_some() && names.get(usize::from(port)) == follow.as_ref()
    }

    /// Use the clock messages of the followed input port. Start, stop and continue of another
    /// port are buttons for MIDI learn.
    pub(super) fn handle_sync(&mut self) {
        let messages = self.midi.take_sync();
        if messages.is_empty() {
            return;
        }
        let followed = self.clock_ports();
        for (time, port, message) in messages {
            if !followed(port) {
                self.use_clock_button(time, port, message);
                continue;
            }
            match message {
                MidiMessage::Clock => self.follow_pulse(time),
                MidiMessage::Start => {
                    self.clock.external_tick = Some(0.0);
                    self.locate(0.0);
                    self.play();
                }
                MidiMessage::Continue => self.play(),
                MidiMessage::Stop => self.stop(),
                MidiMessage::SongPosition(sixteenths) => {
                    let sixteenth = f64::from(TICKS_PER_QUARTER / 4);
                    let tick = f64::from(sixteenths) * sixteenth;
                    self.clock.external_tick = Some(tick);
                    self.locate(tick);
                }
                _ => {}
            }
        }
    }

    /// Keep the time of a clock pulse and follow the tempo of the last quarter note.
    ///
    /// While the transport plays, the tempo also corrects the phase: the
    /// distance between the transport position and the pulse count since the
    /// last start or song position. A distance of a quarter note or more is a jump.
    fn follow_pulse(&mut self, time: u64) {
        let pulse = f64::from(TICKS_PER_QUARTER) / FOLLOW_PULSES as f64;
        let song_plays = self.settings.playing && self.source() == Source::Arrangement;
        let error = match &mut self.clock.external_tick {
            // The clips of the grid are not at a place of the song: the clock
            // gives them only the tempo.
            Some(tick) if song_plays => {
                *tick += pulse;
                Some(self.settings.position - *tick)
            }
            _ => None,
        };
        if let Some(error) = error
            && error.abs() >= FOLLOW_JUMP_TICKS
            && let Some(tick) = self.clock.external_tick
        {
            // A correction of the phase, not a jump of the user.
            self.send(Command::Locate(tick));
        }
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
        let mut bpm = tempo_of_pulses(first, last, FOLLOW_PULSES);
        if let Some(error) = error {
            // With a known phase the tempo changes once each quarter note, so
            // the correction holds for a whole beat.
            let on_beat = self
                .clock
                .external_tick
                .is_some_and(|tick| (tick / f64::from(TICKS_PER_QUARTER)).fract() < 1e-6);
            if !on_beat {
                return;
            }
            if error.abs() < FOLLOW_JUMP_TICKS {
                bpm = phase_corrected_tempo(bpm, error);
            }
        }
        if (bpm - self.play_tempo()).abs() >= FOLLOW_STEP {
            self.apply_tempo((bpm * 100.0).round() / 100.0);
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

    #[test]
    fn phase_error_changes_the_tempo_a_little() {
        // Sounder is a sixteenth note ahead: it plays slower for a while.
        let slower = phase_corrected_tempo(120.0, f64::from(TICKS_PER_QUARTER) / 4.0);
        assert!(slower < 120.0 && slower > 120.0 * (1.0 - FOLLOW_CORRECTION) - 1e-9);
        assert!(phase_corrected_tempo(120.0, -60.0) > 120.0);
        assert_eq!(phase_corrected_tempo(120.0, 0.0), 120.0);
        // A large error gives at most the largest correction.
        let fastest = phase_corrected_tempo(100.0, -100_000.0);
        assert!((fastest - 103.0).abs() < 1e-9);
    }

    #[test]
    fn clock_follow_corrects_the_phase_on_each_beat() {
        let mut controller = crate::controller::offline_controller();
        controller.clock.external_tick = Some(0.0);
        controller.settings.playing = true;
        controller.settings.tempo = 120.0;
        // 120 BPM pulses, but Sounder is a sixteenth note ahead.
        controller.settings.position = f64::from(TICKS_PER_QUARTER) * 2.25;
        let interval = 500_000_000 / 24;
        for n in 0..48 {
            controller.follow_pulse(n * interval);
        }
        assert!(controller.settings.tempo < 120.0);
        assert_eq!(
            controller.clock.external_tick,
            Some(f64::from(TICKS_PER_QUARTER) * 2.0)
        );
    }
}
