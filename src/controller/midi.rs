//! MIDI tracks, instruments, recording, MIDI devices and MIDI learn.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use sounder_core::level::db_to_gain;
use sounder_dsp::ParamInfo;
use sounder_engine::{
    ChannelParam, ChannelTarget, Command, DeviceId, FinishedRecording, InstrumentKind, MidiMessage,
    Quantization, RecordedEvent, TrackId, instrument_model_params, model_params,
};
use sounder_io::import::{ImportedAudio, ImportedSource};
use sounder_io::midi::{self as midi_ports, MidiPort};
use sounder_model::{
    AutomationTarget, InstrumentModel, MidiArrangementClip, MidiClip, SamplerSample, SlotClip,
    SlotModel, TimelineContent, TrackModel, notes_from_recording,
};

use super::{Controller, NoticeKind, file_name};
use crate::importer::ImportKind;

/// The lowest level of a learned volume control in dB. Value 0 is silence.
const LEARN_VOLUME_MIN_DB: f32 = -60.0;

/// The controller value from which a learned button is pressed.
const BUTTON_THRESHOLD: u8 = 64;

/// The highest level of a learned volume control in dB.
const LEARN_VOLUME_MAX_DB: f32 = 6.0;

/// A value that MIDI learn can connect to a MIDI controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LearnTarget {
    /// The volume of a mixer channel.
    Volume(ChannelTarget),
    /// The pan of a mixer channel.
    Pan(ChannelTarget),
    /// The mute of a mixer channel. Values from 64 mute.
    Mute(ChannelTarget),
    /// The solo of a mixer channel. Values from 64 solo.
    Solo(ChannelTarget),
    /// A parameter of the instrument of a track (track, parameter index).
    Instrument(TrackId, usize),
    /// A parameter of an effect device (device, parameter index).
    Device(DeviceId, usize),
    /// A button that launches a scene (scene index). The controller value is the launch velocity.
    LaunchScene(usize),
    /// A button that launches the selected scene.
    LaunchSelectedScene,
    /// A button that selects the scene above.
    SceneUp,
    /// A button that selects the scene below.
    SceneDown,
}

impl LearnTarget {
    /// Tell if the target is a part of a track: its channel, its instrument or one of its devices.
    pub fn belongs_to(self, track: &TrackModel) -> bool {
        match self {
            Self::Volume(target) | Self::Pan(target) | Self::Mute(target) | Self::Solo(target) => {
                target == ChannelTarget::Track(track.id)
            }
            Self::Instrument(id, _) => id == track.id,
            Self::Device(device, _) => track.devices.iter().any(|d| d.id == device),
            Self::LaunchScene(_) | Self::LaunchSelectedScene | Self::SceneUp | Self::SceneDown => {
                false
            }
        }
    }

    /// Tell if the target is a button: it acts when the value goes from below 64 to 64 or more.
    pub fn is_button(self) -> bool {
        matches!(
            self,
            Self::LaunchScene(_) | Self::LaunchSelectedScene | Self::SceneUp | Self::SceneDown
        )
    }

    /// The effect device of the target, or `None`.
    pub fn device(self) -> Option<DeviceId> {
        match self {
            Self::Device(id, _) => Some(id),
            _ => None,
        }
    }
}

impl fmt::Display for LearnTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Volume(target) => write!(f, "volume of {target}"),
            Self::Pan(target) => write!(f, "pan of {target}"),
            Self::Mute(target) => write!(f, "mute of {target}"),
            Self::Solo(target) => write!(f, "solo of {target}"),
            Self::Instrument(track, index) => write!(f, "parameter {} of track {track}", index + 1),
            Self::Device(device, index) => write!(f, "parameter {} of device {device}", index + 1),
            Self::LaunchScene(scene) => write!(f, "launch of scene {}", scene + 1),
            Self::LaunchSelectedScene => write!(f, "launch of the selected scene"),
            Self::SceneUp => write!(f, "scene selection up"),
            Self::SceneDown => write!(f, "scene selection down"),
        }
    }
}

/// The MIDI learn state: the target that waits for a controller, and the connections.
#[derive(Debug, Default)]
pub(super) struct Learn {
    pub waiting: Option<LearnTarget>,
    /// The connections: (channel, controller number) and the target.
    pub map: Vec<((u8, u8), LearnTarget)>,
    /// The last value of each controller (channel, controller number), for the buttons.
    pub values: HashMap<(u8, u8), u8>,
}

/// Give the parameter list of an instrument kind.
pub fn instrument_params(kind: InstrumentKind) -> &'static [ParamInfo] {
    sounder_engine::instrument_params(kind)
}

/// Give the default instrument of a kind.
pub fn default_instrument(kind: InstrumentKind) -> InstrumentModel {
    InstrumentModel {
        kind,
        params: sounder_dsp::param::defaults(instrument_params(kind)),
        sample: None,
        plugin: None,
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
        if !self.project.track(track).is_some_and(|t| t.is_midi()) {
            return Err(format!("Track {track} is not a MIDI track."));
        }
        self.checkpoint(
            "Instrument parameter",
            Some(&format!("instrument {track} {index}")),
        );
        let instrument = self
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
            .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
        let info = instrument_model_params(instrument)
            .get(index)
            .ok_or_else(|| format!("No parameter {}.", index + 1))?;
        let value = info.clamp(value);
        if let Some(stored) = instrument.params.get_mut(index) {
            *stored = value;
        }
        self.send(Command::SetInstrumentParam(track, index, value));
        self.touch_parameter(track, AutomationTarget::Instrument(index), value);
        Ok(value)
    }

    /// Start the import of a sample for the sampler of a track.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no sampler or the audio output does not run.
    pub fn load_sample(&mut self, track: TrackId, path: PathBuf) -> Result<(), String> {
        let kind = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .map(|i| i.kind);
        if kind != Some(InstrumentKind::Sampler) {
            return Err(format!("Track {track} has no sampler."));
        }
        let rate = self
            .sample_rate()
            .ok_or("The audio output does not run. Try again later.")?;
        self.importer.start(path, ImportKind::Sample(track), rate);
        Ok(())
    }

    /// Put an imported sample into the sampler of a track.
    pub(super) fn set_sample(&mut self, track: TrackId, path: PathBuf, audio: ImportedAudio) {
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
        let Some(instrument) = self
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
        else {
            // The user removed the track during the import.
            return;
        };
        instrument.sample = Some(SamplerSample {
            buffer,
            file: Some(path.clone()),
        });
        match self.sample_rate() {
            Some(rate) if rate != audio.sample_rate => {
                self.importer.start(path, ImportKind::Sample(track), rate);
            }
            Some(_) => self.rebuild_graph(),
            None => {}
        }
    }

    /// Arm a track for the recording, or disarm it.
    ///
    /// An armed MIDI track gets the MIDI input and takes the arm from all
    /// other MIDI tracks. An armed audio track records the audio input in the
    /// arrangement recording. More than one audio track can be armed.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn set_armed(&mut self, track: TrackId, armed: bool) -> Result<(), String> {
        let is_midi = self
            .project
            .track(track)
            .ok_or_else(|| format!("No track {track}."))?
            .is_midi();
        if !is_midi {
            if let Some(model) = self.project.track_mut(track) {
                model.armed = armed;
            }
            return Ok(());
        }
        let others: Vec<TrackId> = self
            .project
            .tracks()
            .iter()
            .filter(|t| t.armed && t.id != track && t.is_midi())
            .map(|t| t.id)
            .collect();
        if armed {
            for other in others {
                if let Some(model) = self.project.track_mut(other) {
                    model.armed = false;
                }
                self.send(Command::SetArmed(other, false));
            }
        }
        if let Some(model) = self.project.track_mut(track) {
            model.armed = armed;
        }
        self.send(Command::SetArmed(track, armed));
        Ok(())
    }

    /// The armed track, or `None`.
    pub fn armed_track(&self) -> Option<TrackId> {
        self.project.tracks().iter().find(|t| t.armed).map(|t| t.id)
    }

    /// Send the notes of a track to the MIDI output device, or stop it.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track.
    pub fn set_midi_out(&mut self, track: TrackId, enabled: bool) -> Result<(), String> {
        let model = self
            .project
            .track_mut(track)
            .filter(|t| t.is_midi())
            .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
        model.midi_out = enabled;
        self.send(Command::SetMidiOut(track, enabled));
        Ok(())
    }

    // --- Recording ---

    /// Record MIDI notes into an empty clip slot from the next grid step. The track gets the arm.
    ///
    /// A press on the slot ends the recording at the next grid step. Then the
    /// new clip plays in a loop.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track or the slot is not empty.
    pub fn record_slot(&mut self, track: TrackId, scene: usize) -> Result<(), String> {
        self.check_slot(track, scene)?;
        if !self.project.track(track).is_some_and(|t| t.is_midi()) {
            return Err(format!("Track {track} is not a MIDI track."));
        }
        if self.project.slot(track, scene).is_some() {
            return Err(format!(
                "The slot of track {track} in scene {} is not empty.",
                scene + 1
            ));
        }
        if self.armed_track() != Some(track) {
            self.set_armed(track, true)?;
        }
        self.recorded.remove(&track);
        self.send(Command::RecordSlot(track, scene));
        Ok(())
    }

    /// The grid for the note starts of a recording.
    pub fn record_quantization(&self) -> Quantization {
        self.record_quantization
    }

    /// Set the grid for the note starts of a recording. `None` keeps the played timing.
    pub fn set_record_quantization(&mut self, quantization: Quantization) {
        self.record_quantization = quantization;
    }

    /// Keep a note event of a recording until the recording ends.
    pub(super) fn add_recorded(&mut self, track: TrackId, event: RecordedEvent) {
        self.recorded.entry(track).or_default().push(event);
    }

    /// Make the clip of a recording that ended, put it into its slot and play it.
    pub(super) fn finish_recording(&mut self, track: TrackId, finished: FinishedRecording) {
        let events = self.recorded.remove(&track).unwrap_or_default();
        let length = finished.end - finished.start;
        let notes = notes_from_recording(&events, finished.start, finished.end);
        if notes.is_empty() || length < 1.0 {
            self.notice(
                NoticeKind::Info,
                format!("Track {track}: no notes recorded."),
            );
            return;
        }
        let mut clip = MidiClip::new(notes, length, true);
        if let Some(step) = self.record_quantization.ticks(self.settings.time_signature) {
            clip = clip.quantized(step);
        }
        let count = clip.notes().len();
        let slot = SlotModel::new(
            format!("Rec {}", finished.slot + 1),
            None,
            SlotClip::Midi(Arc::new(clip)),
        );
        if self.project.slot(track, finished.slot).is_none() {
            self.checkpoint("Record MIDI", None);
        }
        if self.project.slot(track, finished.slot).is_some()
            || self
                .project
                .set_slot(track, finished.slot, Some(slot))
                .is_none()
        {
            self.notice(
                NoticeKind::Error,
                format!("Track {track}: the slot of the recording is not free."),
            );
            return;
        }
        self.notice(
            NoticeKind::Info,
            format!("Track {track}: recorded {count} notes."),
        );
        self.rebuild_graph();
        if self.settings.playing {
            // The clip continues at the recording end: its loop starts there.
            self.send(Command::PlaySlotFrom(track, finished.slot, finished.end));
        }
    }

    /// Copy the MIDI clip of a slot to the timeline of its track, from the start of a bar.
    ///
    /// The timeline clip plays the content `repeats` times.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no MIDI clip.
    pub fn put_on_timeline(
        &mut self,
        track: TrackId,
        scene: usize,
        bar: u64,
        repeats: u32,
    ) -> Result<(), String> {
        let clip = self
            .project
            .slot(track, scene)
            .and_then(|slot| slot.clip.midi())
            .cloned()
            .ok_or_else(|| {
                format!(
                    "The slot of track {track} in scene {} has no MIDI clip.",
                    scene + 1
                )
            })?;
        let start = sounder_core::time::bar_to_ticks(bar, self.settings.time_signature);
        let length = clip.length() * f64::from(repeats.max(1));
        let name = self
            .project
            .slot(track, scene)
            .map_or_else(String::new, |slot| slot.name.clone());
        self.checkpoint("Put on timeline", None);
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip,
            start,
            length,
            offset: 0.0,
        });
        self.project.add_clip(track, name, None, content);
        self.rebuild_graph();
        Ok(())
    }

    // --- MIDI devices and notes ---

    /// Open a MIDI input port by its ID, or close the input (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the port cannot be opened.
    pub fn open_midi_input(&mut self, id: Option<&str>) -> Result<(), String> {
        self.midi.open_input(id)
    }

    /// Open a MIDI output port by its ID, or close the output (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the port cannot be opened.
    pub fn open_midi_output(&mut self, id: Option<&str>) -> Result<(), String> {
        self.midi.open_output(id)
    }

    /// The open MIDI input port, or `None`.
    pub fn midi_input_port(&self) -> Option<&MidiPort> {
        self.midi.input_port()
    }

    /// The open MIDI output port, or `None`.
    pub fn midi_output_port(&self) -> Option<MidiPort> {
        self.midi.output_port()
    }

    /// Start a note on the armed track, as if it came from a MIDI device.
    pub fn play_note(&mut self, pitch: u8, velocity: u8) {
        self.midi.send_input(MidiMessage::NoteOn {
            channel: 0,
            pitch: pitch.min(127),
            velocity: velocity.clamp(1, 127),
        });
    }

    /// End a note on the armed track.
    pub fn release_note(&mut self, pitch: u8) {
        self.midi.send_input(MidiMessage::NoteOff {
            channel: 0,
            pitch: pitch.min(127),
        });
    }

    // --- MIDI learn ---

    /// Wait for a MIDI controller to connect to `target`. The next controller message makes the connection.
    pub fn start_learn(&mut self, target: LearnTarget) {
        self.learn.waiting = Some(target);
    }

    /// Stop the wait of MIDI learn.
    pub fn cancel_learn(&mut self) {
        self.learn.waiting = None;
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

    /// Use the controller messages from the MIDI input: connect a waiting
    /// target, or change the connected values.
    pub(super) fn handle_controls(&mut self) {
        let controls = self.midi.take_controls();
        self.apply_controls(controls);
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
                        "MIDI learn: controller {controller} (channel {}) controls the {target}.",
                        channel + 1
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
    fn apply_control(&mut self, target: LearnTarget, value: u8) {
        let result = match target {
            LearnTarget::Volume(channel) => {
                self.set_channel(channel, ChannelParam::Volume(learned_volume(value)))
            }
            LearnTarget::Pan(channel) => self.set_channel(
                channel,
                ChannelParam::Pan(f32::from(value) / 127.0 * 2.0 - 1.0),
            ),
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
                    None => Err(format!("The {target} does not exist.")),
                }
            }
            LearnTarget::Device(device, index) => {
                let info = self
                    .project
                    .device(device)
                    .and_then(|d| model_params(d).get(index));
                match info {
                    Some(info) => self
                        .set_device_param(device, index, learned_value(info, value))
                        .map(|_| ()),
                    None => Err(format!("The {target} does not exist.")),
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
        };
        if let Err(text) = result {
            tracing::debug!(text, "MIDI learn target not available");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert!(model.sample.is_none());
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
}
