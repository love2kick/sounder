//! MIDI instruments, the notes of the computer keyboard and MIDI learn.

use std::collections::HashMap;
use std::path::PathBuf;

use sounder_core::level::db_to_gain;
use sounder_core::midi::{ControlKind, MidiEvent};
use sounder_dsp::ParamInfo;
use sounder_engine::{
    ChannelParam, Command, InstrumentKind, MidiMessage, TrackId, instrument_model_params,
};
use sounder_io::import::{ImportedAudio, ImportedSource};
use sounder_io::midi::{self as midi_ports, MidiPort};
pub use sounder_model::LearnTarget;
use sounder_model::{AutomationTarget, InstrumentModel, MidiMapping, SamplerSample};

use super::undo::Step;
use super::{Controller, NoticeKind, file_name};
use crate::importer::ImportKind;

/// The lowest level of a learned volume control in dB. Value 0 is silence.
const LEARN_VOLUME_MIN_DB: f32 = -60.0;

/// The controller value from which a learned button is pressed.
const BUTTON_THRESHOLD: u8 = 64;

/// The highest level of a learned volume control in dB.
const LEARN_VOLUME_MAX_DB: f32 = 6.0;

/// The MIDI learn state: the target that waits for a controller, and the connections.
#[derive(Debug, Default)]
pub(super) struct Learn {
    pub waiting: Option<LearnTarget>,
    /// The connections: (channel, controller number) and the target.
    pub map: Vec<((u8, u8), LearnTarget)>,
    /// The last value of each controller (channel, controller number), for the buttons.
    pub values: HashMap<(u8, u8), u8>,
    /// The target that waits for a computer key.
    pub key_waiting: Option<LearnTarget>,
    /// The key mappings: the key name and the target.
    pub keys: Vec<(String, LearnTarget)>,
    /// The on or off state of each mapped key for targets that are not buttons.
    pub key_toggles: HashMap<String, bool>,
    /// Tells if the map mode is on: a click on a control starts its MIDI learn.
    pub map_mode: bool,
    /// The connections and the wait state that the MIDI input knows: the
    /// controller sends them again only after a change.
    pub sent: Option<(Vec<(u8, u8)>, bool)>,
}

/// Give the parameter list of an instrument kind.
pub fn instrument_params(kind: InstrumentKind) -> &'static [ParamInfo] {
    sounder_engine::instrument_params(kind)
}

/// Give the default instrument of a kind.
pub fn default_instrument(kind: InstrumentKind) -> InstrumentModel {
    let rack = (kind == InstrumentKind::Rack).then(|| {
        let mut chain = sounder_model::RackChain::new("Chain 1");
        chain.instrument = Some(default_chain_instrument(InstrumentKind::Synth2));
        Box::new(sounder_model::RackModel {
            chains: vec![chain],
            ..sounder_model::RackModel::default()
        })
    });
    InstrumentModel {
        kind,
        params: sounder_dsp::param::defaults(instrument_params(kind)),
        samples: Vec::new(),
        plugin: None,
        rack,
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: (kind == InstrumentKind::Patch)
            .then(|| Box::new(sounder_patch::factory::init_instrument())),
        compare: None,
    }
}

/// Give the default instrument of a chain of an instrument rack. A Sounder
/// Patch needs an ID from the project too.
pub fn default_chain_instrument(kind: InstrumentKind) -> sounder_model::ChainInstrument {
    sounder_model::ChainInstrument {
        kind,
        params: sounder_dsp::param::defaults(instrument_params(kind)),
        plugin: None,
        id: None,
        sample: None,
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: (kind == InstrumentKind::Patch)
            .then(|| Box::new(sounder_patch::factory::init_instrument())),
        patch_samples: Vec::new(),
        compare: None,
    }
}

/// Give the MIDI input ports.
///
/// # Errors
///
/// Gives a message if the system has no MIDI support.
pub fn midi_inputs() -> Result<Vec<MidiPort>, String> {
    midi_ports::input_ports().map_err(|e| e.to_string())
}

/// Give the MIDI output ports.
///
/// # Errors
///
/// Gives a message if the system has no MIDI support.
pub fn midi_outputs() -> Result<Vec<MidiPort>, String> {
    midi_ports::output_ports().map_err(|e| e.to_string())
}

/// Give the value of a parameter for a MIDI controller value from 0 to 127.
fn learned_value(info: &ParamInfo, value: u8) -> f32 {
    info.from_normalized(f32::from(value) / 127.0)
}

/// Give the volume (linear gain) for a MIDI controller value from 0 to 127.
fn learned_volume(value: u8) -> f32 {
    if value == 0 {
        return 0.0;
    }
    let position = f32::from(value) / 127.0;
    db_to_gain(LEARN_VOLUME_MIN_DB + (LEARN_VOLUME_MAX_DB - LEARN_VOLUME_MIN_DB) * position)
}

impl Controller {
    // --- MIDI tracks and instruments ---

    /// Set a parameter of the instrument of a track. Give the value in the parameter range.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no instrument or the parameter does not exist.
    pub fn set_instrument_param(
        &mut self,
        track: TrackId,
        index: usize,
        value: f32,
    ) -> Result<f32, String> {
        self.check_instrument_params(track, [index])?;
        self.checkpoint(
            "Instrument parameter",
            Some(&format!("instrument {track} {index}")),
        );
        self.apply_instrument_param(track, index, value)
    }

    /// Set more than one parameter of the instrument of a track in one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no instrument or a parameter does not exist.
    pub fn set_instrument_params(
        &mut self,
        track: TrackId,
        changes: &[(usize, f32)],
    ) -> Result<(), String> {
        self.check_instrument_params(track, changes.iter().map(|change| change.0))?;
        let indices: Vec<String> = changes.iter().map(|(index, _)| index.to_string()).collect();
        let key = format!("instrument {track} {}", indices.join(" "));
        self.checkpoint("Instrument parameters", Some(&key));
        for &(index, value) in changes {
            self.apply_instrument_param(track, index, value)?;
        }
        Ok(())
    }

    /// Give an error if `track` has no instrument, or if the instrument has no parameter with
    /// one of the `indexes`.
    fn check_instrument_params(
        &self,
        track: TrackId,
        indexes: impl IntoIterator<Item = usize>,
    ) -> Result<(), String> {
        let count = (self.project.track(track))
            .and_then(|t| t.instrument.as_ref())
            .map(|instrument| instrument_model_params(instrument).len())
            .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
        match indexes.into_iter().find(|index| *index >= count) {
            Some(index) => Err(format!(
                "Parameter {} is gone. Select another parameter.",
                index + 1
            )),
            None => Ok(()),
        }
    }

    /// Give a copy of the project with parameter `index` of the instrument
    /// of `track` at `value`, as [`Self::set_instrument_param`] sets it, and
    /// the clamped value. The project and the engine do not change.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no instrument or the parameter does not exist.
    pub fn project_with_instrument_param(
        &self,
        track: TrackId,
        index: usize,
        value: f32,
    ) -> Result<(sounder_model::Project, f32), String> {
        let mut project = self.project.clone();
        let value = store_instrument_param(&mut project, track, index, value)?;
        Ok((project, value))
    }

    /// Change an instrument parameter without an undo step. Give the clamped value.
    pub(super) fn apply_instrument_param(
        &mut self,
        track: TrackId,
        index: usize,
        value: f32,
    ) -> Result<f32, String> {
        let value = store_instrument_param(&mut self.project, track, index, value)?;
        let Some(instrument) = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
        else {
            return Err(format!("Track {track} is not a MIDI track."));
        };
        if instrument.plugin.is_some() {
            self.plugins
                .sync_param(sounder_plugin::Owner::Instrument(track), index, value);
        }
        // The input channels and the latency of an external instrument are parts of the graph.
        let rebuild = instrument.kind == InstrumentKind::External
            && matches!(
                index,
                sounder_dsp::external::INPUT
                    | sounder_dsp::external::STEREO
                    | sounder_dsp::external::LATENCY
            );
        if rebuild {
            self.rebuild_graph();
        }
        self.send(Command::SetInstrumentParam(track, index, value));
        self.change_impulses_of_macro(sounder_model::RackOwner::Instrument(track), index);
        self.touch_parameter(
            sounder_engine::ChannelTarget::Track(track),
            AutomationTarget::Instrument(index),
            value,
        );
        Ok(value)
    }

    /// Start the import of a sample for the sampler of a track (`index` 0) or
    /// for pad `index` of a drum machine.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no sampler or drum machine, the pad
    /// does not exist, or the audio output does not run.
    pub fn load_sample(
        &mut self,
        track: TrackId,
        index: usize,
        path: PathBuf,
    ) -> Result<(), String> {
        self.check_sample_index(track, index)?;
        let rate = self.import_rate();
        self.importer
            .start(path, ImportKind::Sample(track, index), rate);
        Ok(())
    }

    /// Wait until the imports in progress end, at most `timeout`, and put
    /// their audio in the project. Tells if all imports ended.
    pub fn wait_for_imports(&mut self, timeout: std::time::Duration) -> bool {
        let end = std::time::Instant::now() + timeout;
        while self.importer.pending() > 0 {
            if let Some(done) = self.importer.poll() {
                self.handle_import(done);
            } else if std::time::Instant::now() >= end {
                return false;
            } else {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        true
    }

    /// Give the file of sample `index` of the instrument of a track, or `None`.
    pub fn sample_file(&self, track: TrackId, index: usize) -> Option<&std::path::Path> {
        self.project
            .track(track)?
            .instrument
            .as_ref()?
            .sample(index)?
            .file
            .as_deref()
    }

    /// Remove the sample of a sampler or of a drum machine pad.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no sampler or drum machine, or the pad does not exist.
    pub fn clear_sample(&mut self, track: TrackId, index: usize) -> Result<(), String> {
        self.check_sample_index(track, index)?;
        self.edit(Step::graph("Clear sample"), |project| {
            if let Some(instrument) = project.track_mut(track).and_then(|t| t.instrument.as_mut()) {
                instrument.set_sample(index, None);
            }
        });
        Ok(())
    }

    /// Check that a track has a sample with this index: index 0 of a sampler or a drum machine pad.
    fn check_sample_index(&self, track: TrackId, index: usize) -> Result<(), String> {
        let kind = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .map(|i| i.kind);
        let samples = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .map_or(0, |i| i.samples.len());
        match kind {
            Some(InstrumentKind::Sampler) if index == 0 || index < samples => Ok(()),
            Some(InstrumentKind::Patch) if index < sounder_patch::library::SAMPLES => Ok(()),
            Some(InstrumentKind::Patch) => Err(format!(
                "A Sounder Patch has samples 1 to {}.",
                sounder_patch::library::SAMPLES
            )),
            Some(InstrumentKind::Drums) if index < sounder_dsp::drums::PADS => Ok(()),
            Some(InstrumentKind::Drums) => Err(format!("Pad {} does not exist.", index + 1)),
            // The samples of an instrument rack belong to its chain samplers and patches.
            Some(InstrumentKind::Rack)
                if self
                    .project
                    .rack(sounder_model::RackOwner::Instrument(track))
                    .is_some_and(|rack| {
                        rack.chain_instruments()
                            .any(|i| i.used_samples().any(|used| used == index))
                    }) =>
            {
                Ok(())
            }
            _ => Err(format!(
                "Track {track} has no sampler, drum machine or Sounder Patch."
            )),
        }
    }

    /// Put an imported sample into the sampler of a track or into a drum machine pad.
    ///
    /// A load by the user (`user`) is one undo step, and a pad that gets its
    /// first sample also gets the voice "Sample" and full sustain. A reload of
    /// the same file (a project load, a kit, a relink or a new sample rate)
    /// changes the sample in all undo states and makes no undo step.
    pub(super) fn set_sample(
        &mut self,
        track: TrackId,
        index: usize,
        path: PathBuf,
        audio: ImportedAudio,
        user: bool,
    ) {
        let ImportedSource::Memory(buffer) = audio.source else {
            self.notice(
                NoticeKind::Error,
                format!(
                    "{} is too long for the sampler. Use a shorter file.",
                    file_name(&path)
                ),
            );
            return;
        };
        if self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .is_none()
        {
            // The user removed the track during the import.
            return;
        }
        let sample = SamplerSample {
            buffer,
            file: Some(path.clone()),
            warp: None,
            render: None,
        };
        if user {
            self.checkpoint("Load sample", None);
            if let Some(instrument) = self
                .project
                .track_mut(track)
                .and_then(|t| t.instrument.as_mut())
            {
                instrument.set_sample(index, Some(sample));
                sample_voice(instrument, index);
            }
        } else {
            self.apply_everywhere(|project| {
                let Some(instrument) = project.track_mut(track).and_then(|t| t.instrument.as_mut())
                else {
                    return;
                };
                // An undo state with another file at the index keeps it. The
                // reload keeps the warp, and the warp queue renders it again.
                if let Some(old) = instrument
                    .sample(index)
                    .filter(|old| old.file.as_ref() == Some(&path))
                {
                    let warp = old.warp;
                    instrument.set_sample(
                        index,
                        Some(SamplerSample {
                            warp,
                            ..sample.clone()
                        }),
                    );
                }
            });
        }
        match self.sample_rate() {
            Some(rate) if rate != audio.sample_rate => {
                self.importer
                    .start(path, ImportKind::ReloadSample(track, index), rate);
            }
            Some(_) => {
                self.refresh_warp();
                self.rebuild_graph();
            }
            None => {}
        }
    }

    // --- Notes ---

    /// Start a note on the tracks that play the computer keyboard input, as if it came from a MIDI device.
    pub fn play_note(&mut self, pitch: u8, velocity: u8) {
        self.midi.send_input(MidiMessage::NoteOn {
            channel: 0,
            pitch: pitch.min(127),
            velocity: velocity.clamp(1, 127),
        });
    }

    /// Send a controller value on the computer keyboard input, as if it came
    /// from a MIDI device: pitch bend, a control change or a pressure.
    pub fn send_control(&mut self, kind: ControlKind, value: u16) {
        let event = MidiEvent::Control { kind, value };
        self.midi.send_input(MidiMessage::from_event(0, event));
    }

    /// End a note of [`Controller::play_note`].
    pub fn release_note(&mut self, pitch: u8) {
        self.midi.send_input(MidiMessage::NoteOff {
            channel: 0,
            pitch: pitch.min(127),
            velocity: sounder_core::midi::DEFAULT_RELEASE_VELOCITY,
        });
    }

    // --- MIDI learn ---

    /// Wait for a MIDI controller to connect to `target`. The next controller message makes the connection.
    pub fn start_learn(&mut self, target: LearnTarget) {
        self.learn.key_waiting = None;
        self.learn.waiting = Some(target);
    }

    /// Stop the wait of MIDI learn.
    pub fn cancel_learn(&mut self) {
        self.learn.waiting = None;
        self.learn.key_waiting = None;
    }

    /// Tell if the map mode is on: a click on a parameter control starts its
    /// MIDI learn instead of a value change.
    pub fn map_mode(&self) -> bool {
        self.learn.map_mode
    }

    /// Turn the map mode on or off. Off also cancels a learn that waits.
    pub fn set_map_mode(&mut self, on: bool) {
        self.learn.map_mode = on;
        if !on && self.learn.waiting.is_some() {
            self.cancel_learn();
        }
    }

    /// The target that waits for a MIDI controller, or `None`.
    pub fn learn_waiting(&self) -> Option<LearnTarget> {
        self.learn.waiting
    }

    /// The MIDI learn connections: (channel, controller number) and the target.
    pub fn learned(&self) -> &[((u8, u8), LearnTarget)] {
        &self.learn.map
    }

    /// Remove the connection of a target.
    pub fn forget_learn(&mut self, target: LearnTarget) {
        self.learn.map.retain(|(_, t)| *t != target);
    }

    /// The MIDI learn connections for the project file.
    pub(super) fn midi_map(&self) -> Vec<MidiMapping> {
        self.learn
            .map
            .iter()
            .map(|&((channel, controller), target)| MidiMapping {
                channel,
                controller,
                target,
            })
            .collect()
    }

    /// Use the MIDI learn connections of a project file.
    pub(super) fn set_midi_map(&mut self, map: &[MidiMapping]) {
        self.learn.waiting = None;
        self.learn.values.clear();
        self.learn.map = map
            .iter()
            .map(|m| ((m.channel & 0x0f, m.controller & 0x7f), m.target))
            .collect();
    }

    /// Use the controller messages from the MIDI input: connect a waiting
    /// target, or change the connected values. Then tell the MIDI input
    /// which controllers go only to MIDI learn.
    pub(super) fn handle_controls(&mut self) {
        let controls = self.midi.take_controls();
        self.apply_controls(controls);
        let waiting = self.learn.waiting.is_some();
        let changed = self.learn.sent.as_ref().is_none_or(|(keys, was_waiting)| {
            *was_waiting != waiting
                || keys.len() != self.learn.map.len()
                || keys.iter().zip(&self.learn.map).any(|(a, (b, _))| a != b)
        });
        if changed {
            let keys: Vec<(u8, u8)> = self.learn.map.iter().map(|(key, _)| *key).collect();
            self.midi.set_learned(keys.iter().copied(), waiting);
            self.learn.sent = Some((keys, waiting));
        }
    }

    /// Use controller messages (channel, controller number, value): connect a
    /// waiting target, or change the connected values.
    fn apply_controls(&mut self, controls: Vec<crate::midi_io::ControlChange>) {
        for (channel, controller, value) in controls {
            let key = (channel, controller);
            if let Some(target) = self.learn.waiting.take() {
                self.learn.map.retain(|(k, t)| *k != key && *t != target);
                self.learn.map.push((key, target));
                self.notice(
                    NoticeKind::Info,
                    format!(
                        "MIDI learn: controller {controller} (channel {}) controls the {}.",
                        channel + 1,
                        self.control_name(target)
                    ),
                );
            }
            let previous = self.learn.values.insert(key, value).unwrap_or(0);
            let pressed = value >= BUTTON_THRESHOLD && previous < BUTTON_THRESHOLD;
            let targets: Vec<LearnTarget> = self
                .learn
                .map
                .iter()
                .filter(|(k, t)| *k == key && (pressed || !t.is_button()))
                .map(|(_, t)| *t)
                .collect();
            for target in targets {
                self.apply_control(target, value);
            }
        }
    }

    /// Set the value of a target from a MIDI controller value from 0 to 127.
    pub(super) fn apply_control(&mut self, target: LearnTarget, value: u8) {
        let result = match target {
            LearnTarget::Volume(channel) => {
                self.set_channel(channel, ChannelParam::Volume(learned_volume(value)))
            }
            LearnTarget::Pan(channel) => self.set_channel(
                channel,
                ChannelParam::Pan(f32::from(value) / 127.0 * 2.0 - 1.0),
            ),
            LearnTarget::Send(track, ret) => {
                let sends = self.project.track(track).map(|t| &t.sends);
                let pre_fader = sends
                    .and_then(|sends| sends.iter().find(|s| s.target == ret))
                    .is_some_and(|send| send.pre_fader);
                self.set_send(track, ret, learned_volume(value), pre_fader)
            }
            LearnTarget::Mute(channel) => {
                self.set_channel(channel, ChannelParam::Mute(value >= 64))
            }
            LearnTarget::Solo(channel) => {
                self.set_channel(channel, ChannelParam::Solo(value >= 64))
            }
            LearnTarget::Instrument(track, index) => {
                let info = self
                    .project
                    .track(track)
                    .and_then(|t| t.instrument.as_ref())
                    .and_then(|i| instrument_model_params(i).get(index));
                match info {
                    Some(info) => self
                        .set_instrument_param(track, index, learned_value(info, value))
                        .map(|_| ()),
                    None => Err(format!("The {} does not exist.", self.control_name(target))),
                }
            }
            LearnTarget::Device(device, index) => {
                let info = self
                    .device_param_list(device)
                    .and_then(|params| params.get(index));
                match info {
                    Some(info) => self
                        .set_device_param(device, index, learned_value(info, value))
                        .map(|_| ()),
                    None => Err(format!("The {} does not exist.", self.control_name(target))),
                }
            }
            LearnTarget::LaunchScene(scene) => self.launch_scene_with_velocity(scene, value),
            LearnTarget::LaunchSelectedScene => {
                self.launch_scene_with_velocity(self.selected_scene(), value)
            }
            LearnTarget::SceneUp => {
                self.move_scene_selection(-1);
                Ok(())
            }
            LearnTarget::SceneDown => {
                self.move_scene_selection(1);
                Ok(())
            }
            LearnTarget::Crossfader => {
                self.set_crossfader(f32::from(value) / 127.0 * 2.0 - 1.0);
                Ok(())
            }
            LearnTarget::NextLocator => self.jump_to_locator(true).map(|_| ()),
            LearnTarget::PreviousLocator => self.jump_to_locator(false).map(|_| ()),
            LearnTarget::LaunchSlot(track, scene) => {
                // A learned button acts like a short press: trigger, gate and
                // repeat slots start, and the release ends a gate.
                self.press_slot(track, scene);
                self.release_slot(track, scene);
                Ok(())
            }
        };
        if let Err(text) = result {
            tracing::debug!(text, "MIDI learn target not available");
        }
    }
}

/// Give a drum pad that gets its first sample the voice "Sample" and full
/// sustain: a new sample plays to its end. A pad that plays a sample keeps its values.
pub(super) fn sample_voice(instrument: &mut InstrumentModel, index: usize) {
    use sounder_dsp::drums::{SUSTAIN, VOICE, Voice, pad_param};
    if instrument.kind != InstrumentKind::Drums {
        return;
    }
    let voice = pad_param(index, VOICE);
    if instrument.params.get(voice) != Some(&Voice::Sample.value()) {
        for (param, value) in [(VOICE, Voice::Sample.value()), (SUSTAIN, 1.0)] {
            if let Some(slot) = instrument.params.get_mut(pad_param(index, param)) {
                *slot = value;
            }
        }
    }
}

/// Set parameter `index` of the instrument of `track` in `project`, and the
/// parameters that it controls as a rack macro. Give the clamped value.
pub(super) fn store_instrument_param(
    project: &mut sounder_model::Project,
    track: TrackId,
    index: usize,
    value: f32,
) -> Result<f32, String> {
    let instrument = project
        .track_mut(track)
        .and_then(|t| t.instrument.as_mut())
        .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
    let all = instrument_model_params(instrument);
    let info = all
        .get(index)
        .ok_or_else(|| format!("Parameter {} is gone. Select another parameter.", index + 1))?;
    let value = info.clamp(value);
    let all = instrument.plugin.is_none().then_some(all);
    super::devices::store_value(&mut instrument.params, all, index, value);
    if instrument.kind == InstrumentKind::Rack {
        super::racks::apply_macro_to(
            project,
            sounder_model::RackOwner::Instrument(track),
            index,
            value,
        );
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use sounder_engine::{ChannelTarget, DeviceId};

    use super::*;

    fn imported(rate: u32, value: f32) -> ImportedAudio {
        let buffer = sounder_core::buffer::AudioBuffer::new(rate, vec![vec![value; 64]]);
        ImportedAudio {
            source_rate: Some(rate),
            sample_rate: rate,
            channels: 1,
            frames: 64,
            source: ImportedSource::Memory(std::sync::Arc::new(buffer)),
        }
    }

    fn sample_value(controller: &Controller, track: TrackId, pad: usize) -> Option<f32> {
        let instrument = controller.project().track(track)?.instrument.as_ref()?;
        let sample = instrument.sample(pad)?;
        sample.buffer.channel(0)?.first().copied()
    }

    #[test]
    fn a_sample_load_is_one_undo_step() {
        // D38: a user load of a sample changed the project with no undo step.
        use crate::controller::{InstrumentChoice, NewTrack};

        let mut controller = crate::controller::offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let track = controller
            .add_track(NewTrack::Midi(Some(drums)), None)
            .unwrap();
        let depth = controller.history_depth();
        controller.set_sample(track, 0, "/x/kick.wav".into(), imported(44_100, 0.5), true);
        assert_eq!(controller.history_depth(), depth + 1);
        assert_eq!(controller.undo_label(), Some("Load sample"));
        assert_eq!(sample_value(&controller, track, 0), Some(0.5));
        controller.undo().unwrap();
        assert_eq!(sample_value(&controller, track, 0), None);
        controller.redo().unwrap();
        // A reload of the same file (a new sample rate) changes all states, with no step.
        controller.set_sample(
            track,
            0,
            "/x/kick.wav".into(),
            imported(48_000, 0.25),
            false,
        );
        assert_eq!(controller.history_depth(), depth + 1);
        controller.undo().unwrap();
        controller.redo().unwrap();
        assert_eq!(sample_value(&controller, track, 0), Some(0.25));
    }

    #[test]
    fn map_mode_off_cancels_the_waiting_learn() {
        let mut controller = crate::controller::offline_controller();
        controller.set_map_mode(true);
        assert!(controller.map_mode());
        let target = LearnTarget::Volume(ChannelTarget::Master);
        controller.start_learn(target);
        assert_eq!(controller.learn_waiting(), Some(target));
        controller.set_map_mode(false);
        assert!(!controller.map_mode());
        assert_eq!(controller.learn_waiting(), None);
    }

    #[test]
    fn learned_volume_covers_silence_to_plus_six_db() {
        assert_eq!(learned_volume(0), 0.0);
        assert!((learned_volume(127) - db_to_gain(6.0)).abs() < 1e-4);
        assert!(learned_volume(64) < 1.0);
    }

    #[test]
    fn learned_value_uses_parameter_scale() {
        let cutoff = &sounder_dsp::synth::PARAMS[sounder_dsp::synth::CUTOFF];
        assert_eq!(learned_value(cutoff, 0), cutoff.min);
        assert_eq!(learned_value(cutoff, 127), cutoff.max);
        let wave = &sounder_dsp::synth::PARAMS[sounder_dsp::synth::WAVEFORM];
        assert_eq!(learned_value(wave, 127), 3.0);
    }

    #[test]
    fn default_instruments_have_all_parameters() {
        for kind in InstrumentKind::ALL {
            let model = default_instrument(kind);
            assert_eq!(model.params.len(), instrument_params(kind).len());
            assert!(model.samples.is_empty());
        }
    }

    #[test]
    fn learn_targets_have_names() {
        assert_eq!(
            LearnTarget::Volume(ChannelTarget::Master).to_string(),
            "volume of master"
        );
        assert_eq!(
            LearnTarget::Instrument(TrackId(2), 3).to_string(),
            "parameter 4 of track 2"
        );
        assert_eq!(
            LearnTarget::Device(DeviceId(5), 0).to_string(),
            "parameter 1 of device d5"
        );
        assert_eq!(
            LearnTarget::Device(DeviceId(5), 0).device(),
            Some(DeviceId(5))
        );
    }

    #[test]
    fn a_learned_send_keeps_its_pre_fader_switch() {
        use crate::controller::NewTrack;
        let mut controller = super::super::offline_controller();
        let track = controller.add_track(NewTrack::Audio, None).unwrap();
        let ret = controller.add_return("Reverb");
        controller.set_send(track, ret, 0.0, true).unwrap();
        let target = LearnTarget::Send(track, ret);
        assert!(!target.is_button());
        assert_eq!(
            target.to_string(),
            format!("send of track {track} to {ret}")
        );
        controller.start_learn(target);
        controller.apply_controls(vec![(0, 20, 127)]);
        let send = controller.project().track(track).unwrap().sends[0];
        assert!(send.pre_fader);
        assert_eq!(send.level, learned_volume(127));
        controller.remove_track(track).unwrap();
        assert!(controller.learned().is_empty());
    }

    #[test]
    fn learned_scene_buttons_act_on_press_only() {
        let mut controller = super::super::offline_controller();
        for _ in 0..3 {
            controller.add_scene("");
        }
        controller.start_learn(LearnTarget::SceneDown);
        // The learn message is a press: it moves the selection one time.
        controller.apply_controls(vec![(0, 20, 127)]);
        assert_eq!(controller.selected_scene(), 1);
        // Held and released: no new press.
        controller.apply_controls(vec![(0, 20, 100), (0, 20, 0)]);
        assert_eq!(controller.selected_scene(), 1);
        controller.apply_controls(vec![(0, 20, 127), (0, 20, 0), (0, 20, 127)]);
        assert_eq!(controller.selected_scene(), 2);

        controller.start_learn(LearnTarget::SceneUp);
        controller.apply_controls(vec![(0, 21, 127)]);
        assert_eq!(controller.selected_scene(), 1);
        assert!(LearnTarget::SceneUp.is_button());
        assert!(!LearnTarget::Volume(ChannelTarget::Master).is_button());
        assert_eq!(LearnTarget::LaunchScene(1).to_string(), "launch of scene 2");
    }

    #[test]
    fn learn_connections_go_into_the_project_file() {
        let dir = sounder_test_dir::TestDir::new("learn");
        let path = dir.join("learn.sounder");
        let mut controller = crate::controller::offline_controller();
        controller.add_scene("one");
        controller.learn.map = vec![
            ((0, 20), LearnTarget::LaunchScene(0)),
            ((2, 7), LearnTarget::Volume(ChannelTarget::Master)),
        ];
        controller.save_project(Some(path.clone())).unwrap();
        controller.new_project();
        assert!(controller.learned().is_empty());
        controller.open_project(&path).unwrap();
        assert_eq!(
            controller.learned(),
            [
                ((0, 20), LearnTarget::LaunchScene(0)),
                ((2, 7), LearnTarget::Volume(ChannelTarget::Master))
            ]
        );
    }
}
