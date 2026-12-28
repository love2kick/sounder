//! The changes of the values in the graph: channels, sends, devices, instruments and live input.

use sounder_core::midi::MidiEvent;
use sounder_model::{ChannelTarget, DeviceId, Monitor, ReturnId, Tap, TrackId};

use super::instrument::rack_of;
use super::live_input::KeysInput;
use super::{RenderGraph, TrackNode};
use crate::devices::DeviceChain;
use crate::midi::{ALL_PORTS, NO_PORT};
use crate::mixer::ChannelParam;
use crate::rack::Rack;
use crate::routing::tap_slot;

impl RenderGraph {
    /// Set the crossfader position: -1 is side A, 1 is side B.
    pub(crate) fn set_crossfader(&mut self, position: f32) {
        self.model_crossfader = position.clamp(-1.0, 1.0);
        self.crossfader = self.model_crossfader;
    }

    /// Start or end a drum pad note of the window on a track (velocity 0 ends
    /// it). It plays and records like the MIDI input, at the next frame.
    pub(crate) fn pad_note(&mut self, track: TrackId, pitch: u8, velocity: u8) {
        if let Some(node) = self.track_mut(track).filter(|t| t.midi)
            && node.midi_in.pad_count < node.midi_in.pads.len()
        {
            node.midi_in.pads[node.midi_in.pad_count] = MidiEvent::NoteOn { pitch, velocity };
            node.midi_in.pad_count += 1;
        }
    }

    /// Start or end a note on the instrument of a track (velocity 0 ends it).
    /// The user hears a note of the piano roll this way.
    pub(crate) fn track_note(&mut self, track: TrackId, pitch: u8, velocity: u8) {
        if let Some(node) = self.track_mut(track).filter(|t| t.midi) {
            node.midi_in
                .repeat
                .live(MidiEvent::NoteOn { pitch, velocity }, &mut node.notes);
        }
    }

    /// Set the note repeat of a track: the step length in ticks, 0 for off.
    pub fn set_note_repeat(&mut self, track: TrackId, rate: f64) {
        if let Some(node) = self.track_mut(track) {
            node.midi_in.repeat.set_rate(rate);
        }
    }

    /// Change a value of a mixer channel. Give `false` if the channel does not exist.
    pub(crate) fn set_channel(&mut self, target: ChannelTarget, param: ChannelParam) -> bool {
        let strip = match target {
            ChannelTarget::Track(id) => self
                .tracks
                .iter_mut()
                .find(|t| t.id == id)
                .map(|t| &mut t.strip),
            ChannelTarget::Return(id) => self
                .returns
                .iter_mut()
                .find(|r| r.id == id)
                .map(|r| &mut r.strip),
            ChannelTarget::Master => Some(&mut self.master),
        };
        let Some(strip) = strip else {
            return false;
        };
        strip.set(param);
        if matches!(param, ChannelParam::Mute(_) | ChannelParam::Solo(_)) {
            self.update_solo();
        }
        true
    }

    /// Change a send. Give `false` if the track or the return track is not in the graph.
    pub(crate) fn set_send(
        &mut self,
        track: TrackId,
        target: ReturnId,
        level: f32,
        pre_fader: bool,
    ) -> bool {
        let Some(index) = self.returns.iter().position(|r| r.id == target) else {
            return false;
        };
        let Some(send) = self
            .tracks
            .iter_mut()
            .find(|t| t.id == track)
            .and_then(|t| t.sends.get_mut(index))
        else {
            return false;
        };
        send.level.set_target(level.max(0.0));
        send.pre_fader = pre_fader;
        true
    }

    /// All device chains of the graph.
    pub(super) fn chains_mut(&mut self) -> impl Iterator<Item = &mut DeviceChain> {
        self.tracks
            .iter_mut()
            .map(|t| &mut t.devices)
            .chain(self.returns.iter_mut().map(|r| &mut r.devices))
            .chain(std::iter::once(&mut self.master_devices))
    }

    /// End the processing of all devices and instruments: the graph goes back to the UI thread.
    pub(crate) fn stop_processing(&mut self) {
        for chain in self.chains_mut() {
            chain.stop_processing();
        }
        for node in self.tracks.iter_mut().filter_map(|t| t.instrument.as_mut()) {
            node.instrument.stop_processing();
        }
    }

    /// Change a device parameter. Give `false` if the device is not in the graph.
    pub(crate) fn set_device_param(&mut self, device: DeviceId, index: usize, value: f32) -> bool {
        self.tracks
            .iter_mut()
            .any(|t| t.midi_fx.set_param(device, index, value))
            || self
                .chains_mut()
                .any(|chain| chain.set_param(device, index, value))
            || self
                .instrument_racks_mut()
                .any(|rack| rack.set_device_param(device, index, value))
    }

    /// Give a device a value that the project does not have, for example the
    /// solo of a band of a distortion. Call this before the graph goes to the
    /// engine: the device then has it from the first frame. Give `false` if the
    /// device is not in the graph.
    pub fn add_device_value(&mut self, device: DeviceId, index: usize, value: f32) -> bool {
        self.chains_mut()
            .any(|chain| chain.add_value(device, index, value))
            || self
                .instrument_racks_mut()
                .any(|rack| rack.add_device_value(device, index, value))
    }

    /// Store the value of a parameter that a plugin device changed itself: the
    /// base for modulators and for the end of an automation. Give `false` if
    /// the device is not in the graph.
    pub(crate) fn note_device_param(&mut self, device: DeviceId, index: usize, value: f32) -> bool {
        self.chains_mut()
            .any(|chain| chain.note_param(device, index, value))
            || self
                .instrument_racks_mut()
                .any(|rack| rack.note_device_param(device, index, value))
    }

    /// The racks of the track instruments: instrument racks and drum machines.
    pub(super) fn instrument_racks_mut(&mut self) -> impl Iterator<Item = &mut Rack> {
        self.tracks
            .iter_mut()
            .filter_map(|t| t.instrument.as_mut().and_then(rack_of))
    }

    /// Start the loudness values of a device again, also in a rack.
    pub(crate) fn reset_loudness(&mut self, device: DeviceId) {
        for chain in self.chains_mut() {
            chain.reset_loudness(device);
        }
        for rack in self.instrument_racks_mut() {
            for chain in rack.device_chains_mut() {
                chain.reset_loudness(device);
            }
        }
    }

    /// Turn the bypass of a device on or off. Give `false` if the device is not in the graph.
    pub(crate) fn set_device_bypass(&mut self, device: DeviceId, bypass: bool) -> bool {
        self.tracks
            .iter_mut()
            .any(|t| t.midi_fx.set_bypass(device, bypass))
            || self
                .chains_mut()
                .any(|chain| chain.set_bypass(device, bypass))
            || self
                .instrument_racks_mut()
                .any(|rack| rack.set_device_bypass(device, bypass))
    }

    /// Tell if the graph has the device.
    pub fn has_device(&self, device: DeviceId) -> bool {
        self.tracks
            .iter()
            .any(|t| t.devices.has_device(device) || t.midi_fx.has_device(device))
            || self.returns.iter().any(|r| r.devices.has_device(device))
            || self.master_devices.has_device(device)
    }

    /// The signal of a track at a tap in the last block, or `None` if the
    /// graph does not keep it. The post-mixer signal falls back to the direct
    /// output of the track.
    pub(crate) fn track_signal(&self, track: TrackId, tap: Tap) -> Option<&[(f32, f32)]> {
        let node = self.tracks.iter().find(|t| t.id == track)?;
        let signal = &node.buffers.taps[tap_slot(tap)];
        if !signal.is_empty() {
            Some(signal)
        } else if tap == Tap::PostMixer {
            Some(&node.buffers.direct)
        } else {
            None
        }
    }

    /// Change a parameter of the instrument of a track.
    pub(crate) fn set_instrument_param(&mut self, track: TrackId, index: usize, value: f32) {
        if let Some(node) = self.track_mut(track).and_then(|t| t.instrument.as_mut()) {
            if let Some(stored) = node.params.get_mut(index) {
                *stored = value;
            }
            node.instrument.set_param(index, value);
        }
    }

    /// Store the value of a parameter that a plugin instrument changed itself
    /// (see [`RenderGraph::note_device_param`]).
    pub(crate) fn note_instrument_param(&mut self, track: TrackId, index: usize, value: f32) {
        if let Some(node) = self.track_mut(track).and_then(|t| t.instrument.as_mut())
            && let Some(stored) = node.params.get_mut(index)
        {
            *stored = value;
        }
    }

    /// Apply one change of the Mod kit patch of the instrument of a track.
    pub(crate) fn edit_instrument_mods(&mut self, track: TrackId, edit: &sounder_modkit::ModEdit) {
        if let Some(node) = self.track_mut(track).and_then(|t| t.instrument.as_mut()) {
            node.instrument.edit_mods(edit);
        }
    }

    /// Arm a track for the MIDI recording, or disarm it. A track that stops
    /// to play its input ends the live notes in the next block.
    pub(crate) fn set_armed(&mut self, track: TrackId, armed: bool) {
        if let Some(node) = self.track_mut(track) {
            node.armed = armed;
        }
    }

    /// Change when a track plays its MIDI input.
    pub(crate) fn set_monitor(&mut self, track: TrackId, monitor: Monitor) {
        if let Some(node) = self.track_mut(track) {
            node.monitor = monitor;
        }
    }

    /// Change the track that the live MIDI input plays without the arm.
    pub(crate) fn set_keys(&mut self, keys: KeysInput) {
        self.keys = keys;
    }

    /// Record the MIDI input of the armed tracks for the arrangement, or stop it.
    pub(crate) fn set_record_midi(&mut self, on: bool) {
        self.record_midi = on;
    }

    /// Record the MIDI input of the armed tracks into the session clips that play, or stop it.
    pub(crate) fn set_overdub(&mut self, on: bool) {
        self.overdub = on;
    }

    /// Find the port indices of the MIDI routes of the tracks. `inputs` and
    /// `outputs` are the names of the open ports in index order. A route to a
    /// port that is not open gets no messages. Call this before the graph goes
    /// to the engine.
    pub fn set_midi_ports(&mut self, inputs: &[String], outputs: &[String]) {
        let index = |ports: &[String], name: &str| {
            ports
                .iter()
                .position(|p| p == name)
                .and_then(|i| u8::try_from(i).ok())
                .filter(|i| *i < NO_PORT)
                .unwrap_or(NO_PORT)
        };
        for track in &mut self.tracks {
            track.midi_in.port = track
                .midi_in
                .route
                .port
                .as_deref()
                .map(|p| index(inputs, p));
            track.midi_out.port = track.midi_out.route.as_ref().map(|route| {
                let port = route
                    .port
                    .as_deref()
                    .map_or(ALL_PORTS, |p| index(outputs, p));
                (port, route.channel)
            });
        }
    }

    /// Calculate the solo state of the tracks and of the return tracks again.
    ///
    /// A soloed track silences the tracks without solo. A soloed return track
    /// silences the return tracks without solo. The two groups are separate.
    pub(super) fn update_solo(&mut self) {
        let track_solo = self.tracks.iter().any(|t| t.strip.is_solo());
        let return_solo = self.returns.iter().any(|r| r.strip.is_solo());
        for index in 0..self.tracks.len() {
            let keep = solo_kept(&self.tracks, index);
            let track = &mut self.tracks[index];
            track.solo_keep = keep;
            track.strip.update_activity_kept(track_solo, keep);
        }
        for ret in &mut self.returns {
            ret.strip.update_activity(return_solo);
        }
        self.master.update_activity(false);
    }
}

/// Tell if track `index` plays while tracks are soloed: it is soloed, a
/// group around it is soloed, or a track inside it is soloed.
fn solo_kept(tracks: &[TrackNode], index: usize) -> bool {
    // Walk from `start` to the master through the outputs. The routing has
    // no cycles, but the walk stops after all tracks anyway.
    let reaches = |start: usize, found: &dyn Fn(usize) -> bool| {
        let mut current = Some(start);
        for _ in 0..=tracks.len() {
            match current {
                Some(i) if found(i) => return true,
                Some(i) => current = tracks[i].wires.output,
                None => return false,
            }
        }
        false
    };
    reaches(index, &|i| tracks[i].strip.is_solo())
        || tracks
            .iter()
            .enumerate()
            .any(|(j, t)| t.strip.is_solo() && reaches(j, &|i| i == index))
}
