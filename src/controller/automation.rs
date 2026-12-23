//! Automation and the notes of MIDI clips: edits for the piano roll and the
//! automation lanes, the override of lanes, and automation recording.
//!
//! Override: a manual change of a parameter with an active arrangement lane
//! turns that lane off (as in Ableton Live). [`Controller::reenable_automation`]
//! turns all lanes on again.
//!
//! Automation recording: with the automation write on and the transport
//! playing, a manual change of a parameter writes points instead. The
//! points go into the arrangement lane, or into the clip envelope of the
//! session clip that plays on the track. A change "touches" the lane: until
//! [`TOUCH_TIMEOUT`] after the last change, the user value plays and the new
//! points replace the old points between two changes.
//!
//! Latch mode: a touch does not end after [`TOUCH_TIMEOUT`]. The last value
//! stays and writes over the old points until the transport stops or the
//! automation write turns off.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_core::midi::ControlPoint;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::ParamInfo;
use sounder_engine::{
    ChannelTarget, Command, TrackId, instrument_model_params, model_params, param_changes_latency,
};
use sounder_model::automation::{lane, lane_or_insert};
use sounder_model::{
    AutomationOwner, AutomationPoint, AutomationTarget, ClipId, MidiClip, Note, Quantization,
    SlotClip, TimelineContent, humanize_notes, legato_notes, quantize_notes,
};

use super::{ChannelPart, Controller, NoticeKind, TargetLabel};

/// The time after the last change of a parameter that ends an automation touch.
pub const TOUCH_TIMEOUT: Duration = Duration::from_millis(400);

/// The time between two points that a latched touch writes to keep its value.
const LATCH_STEP: Duration = Duration::from_millis(100);

/// The distance in ticks of the point that keeps the old curve before a touch.
const ANCHOR_TICKS: f64 = 1.0;

/// The lowest gain of a gain lane in dB. The bottom of the lane is silence.
const LANE_MIN_DB: f32 = -60.0;

/// The highest gain of a gain lane in dB.
const LANE_MAX_DB: f32 = 6.0;

/// A MIDI clip that the piano roll edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClipRef {
    /// A clip on the timeline.
    Timeline(ClipId),
    /// The clip of a slot (track, scene index).
    Slot(TrackId, usize),
}

/// The value scale of an automation target, for the views.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ValueScale {
    /// A linear gain on a dB scale from -60 dB to +6 dB. The bottom is silence.
    Gain,
    /// The pan from -1 to 1.
    Pan,
    /// Off (0) or on (1).
    Toggle,
    /// A device or instrument parameter.
    Param(&'static ParamInfo),
}

impl ValueScale {
    /// Give the position from 0 (bottom) to 1 (top) of a value.
    pub fn position_of(self, value: f32) -> f32 {
        if value.is_nan() {
            return 0.0;
        }
        match self {
            Self::Gain => {
                if value <= 0.0 {
                    0.0
                } else {
                    ((gain_to_db(value) - LANE_MIN_DB) / (LANE_MAX_DB - LANE_MIN_DB))
                        .clamp(0.0, 1.0)
                }
            }
            Self::Pan => ((value + 1.0) / 2.0).clamp(0.0, 1.0),
            Self::Toggle => {
                if value >= 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Param(info) => info.to_normalized(value),
        }
    }

    /// Give the value at a position from 0 (bottom) to 1 (top).
    pub fn value_at(self, position: f32) -> f32 {
        // NaN gives the bottom.
        let position = if position.is_nan() {
            0.0
        } else {
            position.clamp(0.0, 1.0)
        };
        match self {
            Self::Gain => {
                if position <= 0.0 {
                    0.0
                } else {
                    db_to_gain(LANE_MIN_DB + (LANE_MAX_DB - LANE_MIN_DB) * position)
                }
            }
            Self::Pan => position * 2.0 - 1.0,
            Self::Toggle => (position >= 0.5) as u8 as f32,
            Self::Param(info) => info.from_normalized(position),
        }
    }

    /// Tell if each value holds until the next point (toggles and stepped parameters).
    pub fn holds(self) -> bool {
        match self {
            Self::Toggle => true,
            Self::Param(info) => !info.steps.is_empty(),
            Self::Gain | Self::Pan => false,
        }
    }

    /// Give a value in the range of the scale.
    pub fn clamp(self, value: f32) -> f32 {
        match self {
            Self::Gain => value.clamp(0.0, db_to_gain(LANE_MAX_DB)),
            Self::Pan => value.clamp(-1.0, 1.0),
            Self::Toggle => (value >= 0.5) as u8 as f32,
            Self::Param(info) => info.clamp(value),
        }
    }

    /// Give the value as text with its unit.
    pub fn format(self, value: f32) -> String {
        match self {
            Self::Gain => {
                if value <= 0.0 {
                    "-inf dB".to_owned()
                } else {
                    format!("{:.1} dB", gain_to_db(value))
                }
            }
            Self::Pan => {
                let percent = (value * 100.0).round() as i32;
                match percent {
                    0 => "C".to_owned(),
                    p if p < 0 => format!("L{}", -p),
                    p => format!("R{p}"),
                }
            }
            Self::Toggle => if value >= 0.5 { "on" } else { "off" }.to_owned(),
            Self::Param(info) => info.format(value),
        }
    }
}

/// The name and the value scale of an automation target.
#[derive(Debug, Clone, PartialEq)]
pub struct TargetInfo {
    /// The target.
    pub target: AutomationTarget,
    /// The name for people.
    pub label: TargetLabel,
    /// The value scale.
    pub scale: ValueScale,
}

impl TargetInfo {
    /// Give the full name for people (see [`TargetLabel::name`]).
    pub fn name(&self) -> String {
        self.label.name()
    }
}

/// A touch of a lane by the automation recording.
#[derive(Debug, Clone, Copy)]
pub(super) struct Touch {
    /// The position of the last written point in ticks.
    tick: f64,
    /// The value of the last written point.
    value: f32,
    time: Instant,
}

/// The automation recording state.
#[derive(Debug, Default)]
pub(super) struct AutomationState {
    /// Tells if manual changes write automation while the transport plays.
    pub write: bool,
    /// Tells if a touch keeps its last value until the stop (latch mode).
    pub latch: bool,
    pub touches: Vec<((AutomationOwner, AutomationTarget), Touch)>,
    /// The parameter of each channel that the user moved last.
    pub moved: HashMap<ChannelTarget, AutomationTarget>,
}

impl Controller {
    // --- MIDI clip notes ---

    /// The track and the MIDI clip of a clip reference, or `None`.
    pub fn midi_clip(&self, clip: ClipRef) -> Option<(TrackId, Arc<MidiClip>)> {
        match clip {
            ClipRef::Timeline(id) => {
                let (track, timeline) = self.project.clip(id)?;
                match &timeline.content {
                    TimelineContent::Midi(midi) => Some((track, Arc::clone(&midi.clip))),
                    TimelineContent::Audio(_) => None,
                }
            }
            ClipRef::Slot(track, scene) => {
                let clip = self.project.slot(track, scene)?.clip.midi()?;
                Some((track, Arc::clone(clip)))
            }
        }
    }

    /// Replace the notes of a MIDI clip. The edit is one undo step named `label`.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn set_notes(
        &mut self,
        clip: ClipRef,
        notes: Vec<Note>,
        label: &str,
    ) -> Result<(), String> {
        let (_, old) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        self.replace_midi_clip(clip, old.with_notes(notes), label);
        Ok(())
    }

    /// Replace the controller values of a MIDI clip. The edit is one undo step named `label`.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn set_controls(
        &mut self,
        clip: ClipRef,
        controls: Vec<ControlPoint>,
        label: &str,
    ) -> Result<(), String> {
        let (_, old) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        self.replace_midi_clip(clip, old.with_controls(controls), label);
        Ok(())
    }

    /// Put a new version of a MIDI clip in its place. A slot clip that plays continues with it.
    pub(super) fn replace_midi_clip(&mut self, clip: ClipRef, new: MidiClip, label: &str) {
        let new = Arc::new(new);
        self.checkpoint(label, None);
        match clip {
            ClipRef::Timeline(id) => {
                self.project.change_clip(id, |timeline| {
                    if let TimelineContent::Midi(midi) = &mut timeline.content {
                        midi.clip = Arc::clone(&new);
                    }
                });
                self.rebuild_graph();
            }
            ClipRef::Slot(track, scene) => {
                if let Some(slot) = self.project.slot_mut(track, scene) {
                    slot.clip = SlotClip::Midi(new);
                }
                self.rebuild_graph_with_edits(&[(track, scene)]);
            }
        }
    }

    /// Quantize all notes of a MIDI clip. `strength` and `swing` are from 0 to 1.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip or the grid is `none`.
    pub fn quantize_clip(
        &mut self,
        clip: ClipRef,
        grid: Quantization,
        strength: f32,
        swing: f32,
        ends: bool,
    ) -> Result<(), String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let step = grid
            .ticks(self.settings.time_signature)
            .ok_or("Select a grid for the quantization.")?;
        let notes = quantize_notes(midi.notes(), step, strength, swing, ends, midi.length());
        self.set_notes(clip, notes, "Quantize")
    }

    /// Make each note of a MIDI clip end at the start of the next note.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn legato_clip(&mut self, clip: ClipRef) -> Result<(), String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let notes = legato_notes(midi.notes(), midi.length());
        self.set_notes(clip, notes, "Legato")
    }

    /// Move the notes of a MIDI clip by at most `timing` ticks and change
    /// their velocities by at most `velocity`, by chance.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn humanize_clip(
        &mut self,
        clip: ClipRef,
        timing: f64,
        velocity: u8,
    ) -> Result<(), String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        // Each humanize gives other random amounts.
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |time| time.as_nanos() as u64);
        let notes = humanize_notes(midi.notes(), timing, velocity, seed, midi.length());
        self.set_notes(clip, notes, "Humanize")
    }

    /// Play a note on the instrument of a track, or end it (velocity 0).
    pub fn preview_note(&mut self, track: TrackId, pitch: u8, velocity: u8) {
        self.send(Command::TrackNote(track, pitch.min(127), velocity.min(127)));
    }

    // --- Automation lanes ---

    /// The name and the value scale of a target of a channel, or `None` if the channel does not have it.
    pub fn target_info(
        &self,
        channel: impl Into<ChannelTarget>,
        target: AutomationTarget,
    ) -> Option<TargetInfo> {
        let channel = channel.into();
        let devices = self.project.devices(channel)?;
        let track = match channel {
            ChannelTarget::Track(id) => self.project.track(id),
            _ => None,
        };
        let scale = match target {
            AutomationTarget::Volume => ValueScale::Gain,
            AutomationTarget::Pan => ValueScale::Pan,
            AutomationTarget::Mute => ValueScale::Toggle,
            AutomationTarget::Crossfader if channel == ChannelTarget::Master => ValueScale::Pan,
            AutomationTarget::Crossfader => return None,
            AutomationTarget::Send(id) => {
                track?;
                self.project.return_track(id)?;
                ValueScale::Gain
            }
            AutomationTarget::Device(id, index) => {
                let device = match track {
                    Some(track) => track.automation_device(id)?,
                    None => sounder_model::rack::find_device(devices, id)?,
                };
                // A latency change needs a new render graph: automation cannot change it.
                if param_changes_latency(device.kind, index) {
                    return None;
                }
                ValueScale::Param(model_params(device).get(index)?)
            }
            AutomationTarget::Instrument(index) => {
                let instrument = track?.instrument.as_ref()?;
                ValueScale::Param(instrument_model_params(instrument).get(index)?)
            }
        };
        Some(TargetInfo {
            target,
            label: self.target_label(channel, target),
            scale,
        })
    }

    /// All targets of a channel that automation can change, in the order of
    /// [`Self::automation_groups`].
    pub fn automation_targets(&self, channel: impl Into<ChannelTarget>) -> Vec<TargetInfo> {
        let mut targets = Vec::new();
        for group in self.automation_groups(channel) {
            let device = (group.part != ChannelPart::Mixer).then_some(group.name);
            targets.extend(group.params.into_iter().map(|param| TargetInfo {
                target: param.target,
                label: TargetLabel {
                    device: device.clone(),
                    param: param.name,
                },
                scale: param.scale,
            }));
        }
        targets
    }

    /// Give the value of a target without automation: the fader, the knob or
    /// the switch in the mixer and the device panel. `None` if the channel
    /// does not have the target.
    pub fn target_value(
        &self,
        channel: impl Into<ChannelTarget>,
        target: AutomationTarget,
    ) -> Option<f32> {
        let channel = channel.into();
        let info = self.target_info(channel, target)?;
        self.value_on(channel, target, info.scale)
    }

    /// Give the value of a target like [`Self::target_value`], with the `scale` that
    /// the caller knows (see [`super::AutomationParam::scale`]). This is fast for a
    /// plugin with many parameters: [`Self::target_info`] reads all of them.
    pub fn value_on(
        &self,
        channel: ChannelTarget,
        target: AutomationTarget,
        scale: ValueScale,
    ) -> Option<f32> {
        let mixer = match channel {
            ChannelTarget::Track(id) => self.project.track(id).map(|t| t.channel),
            ChannelTarget::Return(id) => self.project.return_track(id).map(|r| r.channel),
            ChannelTarget::Master => Some(*self.project.master()),
        }?;
        let track = match channel {
            ChannelTarget::Track(id) => self.project.track(id),
            _ => None,
        };
        let value = match target {
            AutomationTarget::Volume => Some(mixer.volume),
            AutomationTarget::Pan => Some(mixer.pan),
            AutomationTarget::Mute => Some(f32::from(u8::from(mixer.mute))),
            AutomationTarget::Crossfader => Some(self.project.crossfader()),
            AutomationTarget::Send(id) => Some(
                track?
                    .sends
                    .iter()
                    .find(|send| send.target == id)
                    .map_or(0.0, |send| send.level),
            ),
            AutomationTarget::Device(id, index) => self
                .project
                .device(id)
                .and_then(|d| d.params.get(index).copied()),
            AutomationTarget::Instrument(index) => {
                track?.instrument.as_ref()?.params.get(index).copied()
            }
        };
        let value = match (value, scale) {
            (Some(value), _) => value,
            (None, ValueScale::Param(param)) => param.default,
            (None, _) => return None,
        };
        Some(scale.clamp(value))
    }

    /// Show the arrangement lanes of a channel as one thin strip, or all of them.
    /// The lanes keep their points and play. The project file keeps the state,
    /// but it is not an undo step, as the fold of a group.
    ///
    /// # Errors
    ///
    /// Gives a message if the channel does not exist.
    pub fn set_lanes_folded(&mut self, channel: ChannelTarget, folded: bool) -> Result<(), String> {
        let owner = AutomationOwner::of_channel(channel);
        self.project
            .set_lanes_folded(owner, folded)
            .then_some(())
            .ok_or_else(|| format!("The {owner} is gone. Select another one."))
    }

    /// Add a lane for a target with one point at the start: a flat line at
    /// the value of the target (for the volume, the fader). A lane that
    /// exists stays as it is.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner or the target does not exist.
    pub fn add_automation_lane(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
    ) -> Result<(), String> {
        self.check_target(owner, target)?;
        if self
            .project
            .lanes(owner)
            .is_some_and(|lanes| lane(lanes, target).is_some())
        {
            return Ok(());
        }
        let value = self.target_value(owner.channel(), target);
        self.checkpoint("Add automation lane", None);
        let lanes = self.lanes_mut(owner)?;
        let envelope = &mut lane_or_insert(lanes, target).envelope;
        if let Some(value) = value {
            envelope.insert(AutomationPoint::new(0.0, value));
            self.rebuild_graph();
        }
        Ok(())
    }

    /// Remove the lane of a target with all its points.
    ///
    /// # Errors
    ///
    /// Gives a message if the lane does not exist.
    pub fn remove_automation_lane(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
    ) -> Result<(), String> {
        self.lane_index(owner, target)?;
        self.checkpoint("Remove automation lane", None);
        let lanes = self.lanes_mut(owner)?;
        lanes.retain(|lane| lane.target != target);
        self.rebuild_graph();
        Ok(())
    }

    /// Add a point at `tick` (ticks on the timeline, or from the clip start
    /// for a slot). A missing lane is added. The value is clamped to the range
    /// of the target. Give the index of the point.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner or the target does not exist.
    pub fn add_automation_point(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
        tick: f64,
        value: f32,
    ) -> Result<usize, String> {
        let info = self.check_target(owner, target)?;
        let point = AutomationPoint::new(tick.max(0.0), info.scale.clamp(value));
        if !point.tick.is_finite() || !point.value.is_finite() {
            return Err(
                "The point is not valid. Give a number for the position and the value.".into(),
            );
        }
        self.checkpoint("Add automation point", None);
        let lanes = self.lanes_mut(owner)?;
        let index = lane_or_insert(lanes, target)
            .envelope
            .insert(point)
            .ok_or("The point is not valid.")?;
        self.rebuild_graph();
        Ok(index)
    }

    /// Move a point to a new position and value. Give its new index.
    ///
    /// # Errors
    ///
    /// Gives a message if the lane or the point does not exist.
    pub fn move_automation_point(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
        index: usize,
        tick: f64,
        value: f32,
    ) -> Result<usize, String> {
        let info = self.check_target(owner, target)?;
        let lane_index = self.lane_index(owner, target)?;
        let curve = self
            .project
            .lanes(owner)
            .and_then(|lanes| lanes[lane_index].envelope.points().get(index))
            .map(|p| p.curve)
            .ok_or_else(|| format!("Point {} is gone. Select another point.", index + 1))?;
        let point = AutomationPoint {
            tick: tick.max(0.0),
            value: info.scale.clamp(value),
            curve,
        };
        if !point.tick.is_finite() || !point.value.is_finite() {
            return Err(
                "The point is not valid. Give a number for the position and the value.".into(),
            );
        }
        self.checkpoint("Move automation point", None);
        let lanes = self.lanes_mut(owner)?;
        let new_index = lanes[lane_index]
            .envelope
            .move_point(index, point)
            .ok_or_else(|| format!("Point {} is gone. Select another point.", index + 1))?;
        self.rebuild_graph();
        Ok(new_index)
    }

    /// Remove a point.
    ///
    /// # Errors
    ///
    /// Gives a message if the lane or the point does not exist.
    pub fn remove_automation_point(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
        index: usize,
    ) -> Result<(), String> {
        let lane_index = self.lane_index(owner, target)?;
        if self
            .project
            .lanes(owner)
            .is_some_and(|lanes| lanes[lane_index].envelope.points().len() <= index)
        {
            return Err(format!(
                "Point {} is gone. Select another point.",
                index + 1
            ));
        }
        self.checkpoint("Remove automation point", None);
        let lanes = self.lanes_mut(owner)?;
        lanes[lane_index].envelope.remove(index);
        self.rebuild_graph();
        Ok(())
    }

    /// Remove all points of one lane, or of all lanes of the owner (`None`). The lanes stay.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner or the lane does not exist.
    pub fn clear_automation(
        &mut self,
        owner: AutomationOwner,
        target: Option<AutomationTarget>,
    ) -> Result<(), String> {
        if let Some(target) = target {
            self.lane_index(owner, target)?;
        } else {
            self.project
                .lanes(owner)
                .ok_or_else(|| format!("The {owner} is gone. Select another one."))?;
        }
        self.checkpoint("Clear automation", None);
        let lanes = self.lanes_mut(owner)?;
        for lane in lanes
            .iter_mut()
            .filter(|lane| target.is_none_or(|t| t == lane.target))
        {
            lane.envelope = Default::default();
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Tell if a manual change turned off a lane: of a track, a clip
    /// envelope, a return track or the master.
    pub fn has_automation_overrides(&self) -> bool {
        self.project.all_lanes().any(|lane| lane.overridden)
    }

    /// Turn all lanes that a manual change turned off on again: the lanes of
    /// all owners, also the lanes of touches that did not end yet.
    pub fn reenable_automation(&mut self) {
        if !self.has_automation_overrides() {
            return;
        }
        self.apply_everywhere(|project| {
            for lane in project.all_lanes_mut() {
                lane.overridden = false;
            }
        });
        self.automation.touches.clear();
        self.rebuild_graph();
    }

    /// Tell if manual changes write automation while the transport plays.
    pub fn automation_write(&self) -> bool {
        self.automation.write
    }

    /// Tell if the automation recording uses the latch mode.
    pub fn automation_latch(&self) -> bool {
        self.automation.latch
    }

    /// Use the latch mode (`true`) or the touch mode for the automation recording.
    ///
    /// In the latch mode a touch keeps its last value until the transport
    /// stops. A change to the touch mode ends the touches that had no change
    /// for [`TOUCH_TIMEOUT`].
    pub fn set_automation_latch(&mut self, on: bool) {
        self.automation.latch = on;
    }

    /// Turn the automation recording on or off.
    pub fn set_automation_write(&mut self, on: bool) {
        self.automation.write = on;
        if !on {
            self.end_touches(true);
        }
    }

    /// Use a manual change of a parameter: write automation, or override the lane.
    ///
    /// The setters of the mixer, the devices and the instruments call this
    /// after the change. MIDI learn uses the same setters, so a MIDI
    /// controller also writes automation.
    ///
    /// The channel can be a track, a return track or the master. A target
    /// that a lane cannot play (a device in a pad chain) writes nothing.
    pub(super) fn touch_parameter(
        &mut self,
        channel: ChannelTarget,
        target: AutomationTarget,
        value: f32,
    ) {
        let Some(info) = self.target_info(channel, target) else {
            return;
        };
        self.note_moved(channel, target);
        if self.automation.write && self.settings.playing {
            self.write_automation(channel, target, value);
            return;
        }
        if self.is_grid_playing() {
            // The lanes of the song are silent: the change does not fight with one.
            return;
        }
        let owner = AutomationOwner::of_channel(channel);
        let active = self
            .project
            .lanes(owner)
            .and_then(|lanes| lane(lanes, target))
            .is_some_and(|lane| !lane.overridden && !lane.envelope.is_empty());
        if !active {
            return;
        }
        self.set_overridden(owner, target, true);
        self.notice(
            NoticeKind::Info,
            format!(
                "The automation of {} on {owner} is off now. \
                 Use \"Re-enable automation\" to turn it on.",
                info.name()
            ),
        );
        self.rebuild_graph();
    }

    /// End the touches that had no change for [`TOUCH_TIMEOUT`], or all touches.
    /// Their lanes play again. In the latch mode only `all` ends a touch: the
    /// other touches write their last value at the play position.
    pub(super) fn end_touches(&mut self, all: bool) {
        if self.automation.latch {
            // The end of a latched touch keeps its value up to the stop.
            self.extend_latched_touches(all);
            if !all {
                return;
            }
        }
        let now = Instant::now();
        let mut ended = Vec::new();
        self.automation.touches.retain(|(key, touch)| {
            let done = all || now.duration_since(touch.time) >= TOUCH_TIMEOUT;
            if done {
                ended.push((*key, *touch));
            }
            !done
        });
        if ended.is_empty() {
            return;
        }
        for (key, touch) in ended {
            self.hold_touch_value(key, touch, now);
            self.set_overridden(key.0, key.1, false);
        }
        self.rebuild_graph();
    }

    /// Keep the last value of an ended touch up to the time of the end.
    ///
    /// Without this point, the playback goes from the last written point to
    /// the next old point in a ramp: the value that the user heard does not stay.
    fn hold_touch_value(
        &mut self,
        (owner, target): (AutomationOwner, AutomationTarget),
        touch: Touch,
        now: Instant,
    ) {
        let seconds = now
            .duration_since(touch.time)
            .min(TOUCH_TIMEOUT)
            .as_secs_f64();
        let ticks = seconds * self.settings.tempo / 60.0 * f64::from(TICKS_PER_QUARTER);
        let end = touch.tick + ticks.max(ANCHOR_TICKS);
        let Some(lanes) = self.project.lanes_mut(owner) else {
            return;
        };
        let Some(lane) = lanes.iter_mut().find(|lane| lane.target == target) else {
            return;
        };
        // Only old points after the touch need the hold.
        if !lane.envelope.points().iter().any(|p| p.tick > end) {
            return;
        }
        lane.envelope.clear_range(touch.tick, end);
        lane.envelope.insert(AutomationPoint::new(end, touch.value));
    }

    /// Write the last value of each latched touch at the play position, at
    /// most each [`LATCH_STEP`] (or at once with `now_all`). The old points under it go.
    fn extend_latched_touches(&mut self, now_all: bool) {
        let now = Instant::now();
        let position = self.settings.position;
        let due: Vec<_> = self
            .automation
            .touches
            .iter()
            .filter(|(_, touch)| now_all || now.duration_since(touch.time) >= LATCH_STEP)
            .map(|(key, touch)| (*key, *touch))
            .collect();
        for ((owner, target), touch) in due {
            // The arrangement lanes use the play position. A clip envelope (or a
            // loop back to the start) has no later position: the touch waits.
            if position <= touch.tick || matches!(owner, AutomationOwner::Slot(..)) {
                continue;
            }
            let Some(lanes) = self.project.lanes_mut(owner) else {
                continue;
            };
            let Some(lane) = lanes.iter_mut().find(|lane| lane.target == target) else {
                continue;
            };
            lane.envelope.clear_range(touch.tick, position);
            lane.envelope
                .insert(AutomationPoint::new(position, touch.value));
            if let Some((_, stored)) = self
                .automation
                .touches
                .iter_mut()
                .find(|(key, _)| *key == (owner, target))
            {
                stored.tick = position;
                stored.time = now;
            }
        }
    }

    /// Write one point of a touch at the current position.
    fn write_automation(&mut self, channel: ChannelTarget, target: AutomationTarget, value: f32) {
        let Some((owner, tick)) = self.write_position(channel) else {
            return;
        };
        let now = Instant::now();
        let key = (owner, target);
        let touch = self
            .automation
            .touches
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, touch)| *touch);
        // No checkpoint here: the setter of the parameter made the undo step.
        let hold = target.is_toggle();
        let Ok(lanes) = self.lanes_mut(owner) else {
            return;
        };
        let lane = lane_or_insert(lanes, target);
        let started = touch.is_none();
        match touch {
            // A later point of the touch replaces the old points since the last point.
            Some(touch) if tick > touch.tick => lane.envelope.clear_range(touch.tick, tick),
            Some(_) => {}
            // The first point of a touch keeps the old curve up to the touch.
            None => {
                if let Some(old) = lane.envelope.value_at(tick - ANCHOR_TICKS, hold)
                    && tick >= ANCHOR_TICKS
                {
                    lane.envelope
                        .insert(AutomationPoint::new(tick - ANCHOR_TICKS, old));
                }
            }
        }
        lane.envelope.insert(AutomationPoint::new(tick, value));
        // The user value plays during the touch.
        lane.overridden = true;
        self.automation.touches.retain(|(k, _)| *k != key);
        self.automation.touches.push((
            key,
            Touch {
                tick,
                value,
                time: now,
            },
        ));
        if started {
            self.rebuild_graph();
        }
    }

    /// Give the owner and the position for an automation point of a channel
    /// now: the clip envelope of the session clip that plays on the track, or
    /// the arrangement lane. A return track and the master have only
    /// arrangement lanes. `None` for a lane of the song while the grid plays:
    /// its position is not a place of the song.
    fn write_position(&self, channel: ChannelTarget) -> Option<(AutomationOwner, f64)> {
        let position = self.play_position();
        let song = |owner| (!self.is_grid_playing()).then_some((owner, position));
        let ChannelTarget::Track(track) = channel else {
            return song(AutomationOwner::of_channel(channel));
        };
        let lane_status = self.lane_status(track);
        let Some((scene, since)) = lane_status
            .filter(|lane| !lane.arrangement)
            .and_then(|lane| Some((lane.playing?, lane.since)))
        else {
            return song(AutomationOwner::Track(track));
        };
        let slot = self.project.slot(track, scene)?;
        let elapsed = (position - since).max(0.0);
        // The same phase as the engine (`SlotPlayer::phase`): a MIDI clip
        // repeats from its loop start, an audio clip from its content start.
        let tick = match &slot.clip {
            SlotClip::Midi(clip) => clip.loop_position(elapsed).1,
            SlotClip::Audio(clip) => {
                let length = clip.content_ticks(self.play_tempo());
                if clip.clip.params.looped && length > 0.0 {
                    elapsed % length
                } else {
                    elapsed
                }
            }
        };
        Some((AutomationOwner::Slot(track, scene), tick))
    }

    /// Set the override flag of a lane in the project and in all undo states.
    fn set_overridden(&mut self, owner: AutomationOwner, target: AutomationTarget, value: bool) {
        self.apply_everywhere(|project| {
            if let Some(lanes) = project.lanes_mut(owner) {
                for lane in lanes.iter_mut().filter(|lane| lane.target == target) {
                    lane.overridden = value;
                }
            }
        });
    }

    pub(super) fn lanes_mut(
        &mut self,
        owner: AutomationOwner,
    ) -> Result<&mut Vec<sounder_model::AutomationLane>, String> {
        self.project
            .lanes_mut(owner)
            .ok_or_else(|| format!("The {owner} is gone. Select another one."))
    }

    pub(super) fn lane_index(
        &self,
        owner: AutomationOwner,
        target: AutomationTarget,
    ) -> Result<usize, String> {
        let lanes = self
            .project
            .lanes(owner)
            .ok_or_else(|| format!("The {owner} is gone. Select another one."))?;
        lanes
            .iter()
            .position(|lane| lane.target == target)
            .ok_or_else(|| {
                let name = self.target_label(owner.channel(), target).name();
                format!("The {owner} has no lane for {name}.")
            })
    }

    fn check_target(
        &self,
        owner: AutomationOwner,
        target: AutomationTarget,
    ) -> Result<TargetInfo, String> {
        self.project
            .lanes(owner)
            .ok_or_else(|| format!("The {owner} is gone. Select another one."))?;
        self.target_info(owner.channel(), target)
            .ok_or_else(|| format!("The {} has no {target}.", owner.channel()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_scale_has_silence_at_bottom() {
        assert_eq!(ValueScale::Gain.position_of(0.0), 0.0);
        assert_eq!(ValueScale::Gain.value_at(0.0), 0.0);
        let unity = ValueScale::Gain.position_of(1.0);
        assert!((ValueScale::Gain.value_at(unity) - 1.0).abs() < 1e-4);
        assert_eq!(ValueScale::Gain.format(0.0), "-inf dB");
        assert_eq!(ValueScale::Gain.format(0.5), "-6.0 dB");
    }

    #[test]
    fn scales_give_finite_numbers_for_nan() {
        for scale in [ValueScale::Gain, ValueScale::Pan, ValueScale::Toggle] {
            assert_eq!(scale.position_of(f32::NAN), 0.0, "{scale:?}");
            assert!(scale.value_at(f32::NAN).is_finite(), "{scale:?}");
        }
    }

    #[test]
    fn pan_and_toggle_scales() {
        assert_eq!(ValueScale::Pan.position_of(-1.0), 0.0);
        assert_eq!(ValueScale::Pan.value_at(0.75), 0.5);
        assert_eq!(ValueScale::Pan.format(-0.5), "L50");
        assert_eq!(ValueScale::Pan.format(0.0), "C");
        assert_eq!(ValueScale::Toggle.value_at(0.7), 1.0);
        assert_eq!(ValueScale::Toggle.clamp(0.2), 0.0);
        assert_eq!(ValueScale::Toggle.format(1.0), "on");
    }

    #[test]
    fn new_lane_starts_at_the_value_of_the_target() {
        use sounder_engine::ChannelParam;

        use crate::controller::{DeviceChoice, NewTrack, offline_controller};

        // D15: a new lane is a flat line at the fader, the knob or the send.
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Audio, None).unwrap();
        let channel = ChannelTarget::Track(track);
        controller
            .set_channel(channel, ChannelParam::Volume(0.5))
            .unwrap();
        controller
            .set_channel(channel, ChannelParam::Pan(-0.25))
            .unwrap();
        let ret = controller.add_return("Verb");
        controller.set_send(track, ret, 0.3, false).unwrap();
        let eq = controller
            .insert_device(
                channel,
                None,
                &DeviceChoice::Builtin(sounder_engine::DeviceKind::Eq),
            )
            .unwrap();
        let knob = controller.set_device_param(eq, 0, 440.0).unwrap();
        let owner = AutomationOwner::Track(track);
        let first_point = |c: &Controller, target| {
            let lanes = c.project().lanes(owner).unwrap();
            let points = lane(lanes, target).unwrap().envelope.points().to_vec();
            assert_eq!(points.len(), 1, "{target}");
            (points[0].tick, points[0].value)
        };
        for (target, value) in [
            (AutomationTarget::Volume, 0.5),
            (AutomationTarget::Pan, -0.25),
            (AutomationTarget::Send(ret), 0.3),
            (AutomationTarget::Device(eq, 0), knob),
            (AutomationTarget::Mute, 0.0),
        ] {
            controller.add_automation_lane(owner, target).unwrap();
            assert_eq!(first_point(&controller, target), (0.0, value), "{target}");
        }
        // A lane that exists keeps its points.
        controller
            .add_automation_point(owner, AutomationTarget::Volume, 960.0, 1.0)
            .unwrap();
        controller
            .add_automation_lane(owner, AutomationTarget::Volume)
            .unwrap();
        let lanes = controller.project().lanes(owner).unwrap();
        let volume = lane(lanes, AutomationTarget::Volume).unwrap();
        assert_eq!(volume.envelope.points().len(), 2);
        // One undo removes the new lane.
        controller.undo().unwrap();
        controller.undo().unwrap();
        let lanes = controller.project().lanes(owner).unwrap();
        assert!(lane(lanes, AutomationTarget::Mute).is_none());
    }

    mod defects {
        use sounder_engine::{ChannelParam, DeviceKind, LaneStatus};
        use sounder_model::{SlotModel, automation::lane};

        use super::*;
        use crate::controller::{DeviceChoice, NewTrack, offline_controller};

        fn ticks(c: &Controller, owner: AutomationOwner, target: AutomationTarget) -> Vec<f64> {
            lane(c.project().lanes(owner).unwrap(), target)
                .unwrap()
                .envelope
                .points()
                .iter()
                .map(|p| p.tick)
                .collect()
        }

        fn overridden(c: &Controller, owner: AutomationOwner, target: AutomationTarget) -> bool {
            lane(c.project().lanes(owner).unwrap(), target)
                .unwrap()
                .overridden
        }

        fn play_slot(c: &mut Controller, track: TrackId, scene: usize, since: f64) {
            c.session.insert(
                track,
                LaneStatus {
                    playing: Some(scene),
                    queued: None,
                    arrangement: false,
                    recording: None,
                    since,
                    changed_at: since,
                    ..LaneStatus::default()
                },
            );
        }

        #[test]
        fn curve_edits_on_two_lanes_are_two_undo_steps() {
            // D39: the merge key had no owner and no target.
            let mut c = offline_controller();
            let track = c.add_track(NewTrack::Audio, None).unwrap();
            let owner = AutomationOwner::Track(track);
            for target in [AutomationTarget::Volume, AutomationTarget::Pan] {
                c.add_automation_point(owner, target, 0.0, 0.5).unwrap();
                c.add_automation_point(owner, target, 960.0, 0.5).unwrap();
            }
            let depth = c.history_depth();
            c.set_automation_curve(owner, AutomationTarget::Volume, 0, 0.5)
                .unwrap();
            c.set_automation_curve(owner, AutomationTarget::Pan, 0, -0.5)
                .unwrap();
            assert_eq!(c.history_depth() - depth, 2);
            // Two drags of two lanes are two steps too.
            let depth = c.history_depth();
            c.move_automation_points(owner, AutomationTarget::Volume, &[1], 10.0, 0.0)
                .unwrap();
            c.move_automation_points(owner, AutomationTarget::Pan, &[1], 10.0, 0.0)
                .unwrap();
            assert_eq!(c.history_depth() - depth, 2);
        }

        #[test]
        fn failed_automation_edits_make_no_undo_step() {
            // D39: the checkpoint came before the checks.
            let mut c = offline_controller();
            let track = c.add_track(NewTrack::Audio, None).unwrap();
            let owner = AutomationOwner::Track(track);
            let target = AutomationTarget::Volume;
            c.add_automation_point(owner, target, 0.0, 1.0).unwrap();
            let depth = c.history_depth();
            assert!(
                c.move_automation_point(owner, target, 7, 100.0, 0.5)
                    .is_err()
            );
            assert!(
                c.add_automation_point(owner, target, 10.0, f32::NAN)
                    .is_err()
            );
            assert!(
                c.move_automation_point(owner, target, 0, 10.0, f32::NAN)
                    .is_err()
            );
            assert_eq!(c.history_depth(), depth, "{:?}", c.history_labels());
        }

        #[test]
        fn a_drag_past_tick_zero_keeps_all_points() {
            // D43: each point was clamped to 0 on its own, then the points merged.
            let mut c = offline_controller();
            let track = c.add_track(NewTrack::Audio, None).unwrap();
            let owner = AutomationOwner::Track(track);
            let target = AutomationTarget::Pan;
            for (tick, value) in [(0.0, 0.0), (480.0, 0.5), (960.0, -0.5), (1920.0, 1.0)] {
                c.add_automation_point(owner, target, tick, value).unwrap();
            }
            let moved = c
                .move_automation_points(owner, target, &[1, 2], -960.0, 0.0)
                .unwrap();
            // The shift stops at -480: the first moved point lands on tick 0.
            assert_eq!(ticks(&c, owner, target), [0.0, 480.0, 1920.0]);
            assert_eq!(moved.len(), 2);
            let moved = c
                .move_automation_points(owner, target, &[0, 1, 2], -100.0, 0.0)
                .unwrap();
            assert_eq!(moved.len(), 3);
            assert_eq!(ticks(&c, owner, target), [0.0, 480.0, 1920.0]);
        }

        #[test]
        fn a_move_with_a_bad_value_keeps_the_point() {
            // D44: the point was removed, then the insert of NaN failed.
            let mut c = offline_controller();
            let track = c.add_track(NewTrack::Audio, None).unwrap();
            let owner = AutomationOwner::Track(track);
            let target = AutomationTarget::Volume;
            c.add_automation_point(owner, target, 0.0, 1.0).unwrap();
            c.add_automation_point(owner, target, 960.0, 0.5).unwrap();
            assert!(
                c.move_automation_point(owner, target, 1, 1000.0, f32::NAN)
                    .is_err()
            );
            assert_eq!(ticks(&c, owner, target), [0.0, 960.0]);
        }

        #[test]
        fn manual_changes_override_return_master_and_crossfader_lanes() {
            // D45: only track lanes knew a touch.
            let mut c = offline_controller();
            let ret = c.add_return("Verb");
            let eq = c
                .insert_device(
                    ChannelTarget::Return(ret),
                    None,
                    &DeviceChoice::Builtin(DeviceKind::Eq),
                )
                .unwrap();
            let cases = [
                (AutomationOwner::Master, AutomationTarget::Volume),
                (AutomationOwner::Master, AutomationTarget::Crossfader),
                (AutomationOwner::Return(ret), AutomationTarget::Pan),
                (
                    AutomationOwner::Return(ret),
                    AutomationTarget::Device(eq, 1),
                ),
            ];
            for (owner, target) in cases {
                c.add_automation_point(owner, target, 0.0, 0.2).unwrap();
                c.add_automation_point(owner, target, 960.0, 0.4).unwrap();
            }
            c.set_channel(ChannelTarget::Master, ChannelParam::Volume(0.3))
                .unwrap();
            c.set_crossfader(0.5);
            c.set_channel(ChannelTarget::Return(ret), ChannelParam::Pan(0.1))
                .unwrap();
            c.set_device_param(eq, 1, 0.0).unwrap();
            for (owner, target) in cases {
                assert!(overridden(&c, owner, target), "{owner} {target}");
            }
            assert!(c.has_automation_overrides());
            c.reenable_automation();
            for (owner, target) in cases {
                assert!(!overridden(&c, owner, target), "{owner} {target}");
            }
        }

        #[test]
        fn automation_record_writes_master_and_return_lanes() {
            // D45: nothing was written for the master and the return tracks.
            let mut c = offline_controller();
            let ret = c.add_return("Verb");
            c.set_automation_write(true);
            c.settings.playing = true;
            c.settings.position = 1920.0;
            c.set_channel(ChannelTarget::Master, ChannelParam::Volume(0.3))
                .unwrap();
            c.set_channel(ChannelTarget::Return(ret), ChannelParam::Pan(0.1))
                .unwrap();
            c.set_crossfader(-0.5);
            assert_eq!(
                ticks(&c, AutomationOwner::Master, AutomationTarget::Volume),
                [1920.0]
            );
            assert_eq!(
                ticks(&c, AutomationOwner::Master, AutomationTarget::Crossfader),
                [1920.0]
            );
            assert_eq!(
                ticks(&c, AutomationOwner::Return(ret), AutomationTarget::Pan),
                [1920.0]
            );
        }

        /// LN-2: a recording writes into folded lanes and does not unfold them. The
        /// fold is no undo step: an undo gives the fold of the state before the edit.
        #[test]
        fn folded_lanes_stay_folded_in_a_recording() {
            let mut c = offline_controller();
            let owner = AutomationOwner::Master;
            c.add_automation_lane(owner, AutomationTarget::Volume)
                .unwrap();
            let steps = c.history_depth();
            c.set_lanes_folded(ChannelTarget::Master, true).unwrap();
            assert_eq!(c.history_depth(), steps);
            c.set_automation_write(true);
            c.settings.playing = true;
            c.settings.position = 1920.0;
            c.set_channel(ChannelTarget::Master, ChannelParam::Volume(0.3))
                .unwrap();
            c.set_crossfader(-0.5);
            assert_eq!(c.project().lanes(owner).unwrap().len(), 2);
            assert!(c.project().lanes_folded(owner));

            c.set_automation_write(false);
            c.settings.playing = false;
            c.add_automation_point(owner, AutomationTarget::Volume, 3840.0, 0.5)
                .unwrap();
            c.set_lanes_folded(ChannelTarget::Master, false).unwrap();
            c.undo().unwrap();
            assert!(c.project().lanes_folded(owner), "as the fold of a group");
            let gone = ChannelTarget::Track(TrackId(99));
            assert!(c.set_lanes_folded(gone, true).is_err());
        }

        #[test]
        fn clip_envelope_record_uses_the_loop_start() {
            // D46: the write position was the elapsed time modulo the length.
            let mut c = offline_controller();
            let track = c.add_track(NewTrack::Midi(None), None).unwrap();
            c.add_scene("");
            let clip = Arc::new(MidiClip::new(Vec::new(), 1920.0, true).with_loop(960.0, 1920.0));
            let slot = SlotModel::new("a", None, SlotClip::Midi(Arc::clone(&clip)));
            c.project.set_slot(track, 0, Some(slot)).unwrap();
            play_slot(&mut c, track, 0, 0.0);
            c.set_automation_write(true);
            c.settings.playing = true;
            c.settings.position = 2400.0;
            c.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(0.3))
                .unwrap();
            let expect = clip.loop_position(2400.0).1;
            assert_eq!(expect, 1440.0);
            let written = ticks(&c, AutomationOwner::Slot(track, 0), AutomationTarget::Pan);
            assert!(written.contains(&expect), "{written:?}");
        }

        #[test]
        fn reenable_turns_on_touched_clip_envelopes() {
            // D47: the slot lane stayed off after "Re-enable automation".
            let mut c = offline_controller();
            let track = c.add_track(NewTrack::Midi(None), None).unwrap();
            c.add_scene("");
            let clip = Arc::new(MidiClip::new(Vec::new(), 1920.0, true));
            let slot = SlotModel::new("a", None, SlotClip::Midi(clip));
            c.project.set_slot(track, 0, Some(slot)).unwrap();
            play_slot(&mut c, track, 0, 0.0);
            c.set_automation_write(true);
            c.settings.playing = true;
            c.settings.position = 480.0;
            c.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(0.3))
                .unwrap();
            let owner = AutomationOwner::Slot(track, 0);
            assert!(overridden(&c, owner, AutomationTarget::Pan));
            assert!(c.has_automation_overrides());
            c.reenable_automation();
            assert!(!overridden(&c, owner, AutomationTarget::Pan));
            assert!(c.automation.touches.is_empty());
        }

        #[test]
        fn a_device_in_a_rack_chain_has_a_lane_that_plays() {
            // D48: the lane of a device inside a rack had no target.
            let mut c = offline_controller();
            let track = c.add_track(NewTrack::Audio, None).unwrap();
            let channel = ChannelTarget::Track(track);
            let eq = c
                .insert_device(channel, None, &DeviceChoice::Builtin(DeviceKind::Eq))
                .unwrap();
            let owner = AutomationOwner::Track(track);
            c.add_automation_point(owner, AutomationTarget::Device(eq, 1), 0.0, 0.2)
                .unwrap();
            c.group_into_rack(eq).unwrap();
            assert!(
                c.target_info(channel, AutomationTarget::Device(eq, 1))
                    .is_some()
            );
            c.add_automation_point(owner, AutomationTarget::Device(eq, 1), 960.0, 0.4)
                .unwrap();
            assert_eq!(
                c.automated_value(owner, AutomationTarget::Device(eq, 1)),
                Some(0.2)
            );
        }

        #[test]
        fn a_touch_end_holds_the_last_value() {
            // D49: after the touch, the playback ramped back to the old points.
            let mut c = offline_controller();
            let track = c.add_track(NewTrack::Audio, None).unwrap();
            let owner = AutomationOwner::Track(track);
            let target = AutomationTarget::Pan;
            c.add_automation_point(owner, target, 0.0, -1.0).unwrap();
            c.add_automation_point(owner, target, 7680.0, 1.0).unwrap();
            c.set_automation_write(true);
            c.settings.playing = true;
            c.settings.position = 960.0;
            c.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(0.5))
                .unwrap();
            c.settings.position = 1920.0;
            c.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(0.5))
                .unwrap();
            c.end_touches(true);
            let lanes = c.project().lanes(owner).unwrap();
            let envelope = &lane(lanes, target).unwrap().envelope;
            let points = envelope.points();
            let last_written = points.iter().position(|p| p.tick == 1920.0).unwrap();
            let hold = points[last_written + 1];
            assert!(hold.tick > 1920.0 && hold.tick < 7680.0, "{points:?}");
            assert_eq!(hold.value, 0.5);
            assert_eq!(points.last().unwrap().tick, 7680.0);
        }

        #[test]
        fn a_latched_touch_keeps_its_value_until_the_stop() {
            let mut c = offline_controller();
            let track = c.add_track(NewTrack::Audio, None).unwrap();
            let owner = AutomationOwner::Track(track);
            let target = AutomationTarget::Pan;
            c.add_automation_point(owner, target, 0.0, -1.0).unwrap();
            c.add_automation_point(owner, target, 3840.0, -0.5).unwrap();
            c.add_automation_point(owner, target, 15360.0, 1.0).unwrap();
            c.set_automation_write(true);
            c.set_automation_latch(true);
            assert!(c.automation_latch());
            c.settings.playing = true;
            c.settings.position = 960.0;
            c.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(0.5))
                .unwrap();
            // Long after the touch timeout, the touch stays and writes at the play position.
            for (key, touch) in &mut c.automation.touches {
                assert_eq!(key.1, target);
                touch.time -= TOUCH_TIMEOUT * 4;
            }
            c.settings.position = 7680.0;
            c.end_touches(false);
            assert_eq!(c.automation.touches.len(), 1);
            // The stop ends the touch at the stop position.
            c.settings.position = 9600.0;
            c.end_touches(true);
            assert!(c.automation.touches.is_empty());
            let lanes = c.project().lanes(owner).unwrap();
            let envelope = &lane(lanes, target).unwrap().envelope;
            let ticks: Vec<f64> = envelope.points().iter().map(|p| p.tick).collect();
            // The old point at 3840 is gone, the value holds to 9600, the point at 15360 stays.
            assert!(!ticks.contains(&3840.0), "{ticks:?}");
            assert_eq!(envelope.value_at(5000.0, false), Some(0.5));
            assert_eq!(envelope.value_at(9600.0, false), Some(0.5));
            assert_eq!(ticks.last(), Some(&15360.0));
            assert!(!overridden(&c, owner, target));
        }
    }

    #[test]
    fn param_scale_uses_parameter_range() {
        let info = &sounder_dsp::synth::PARAMS[sounder_dsp::synth::CUTOFF];
        let scale = ValueScale::Param(info);
        assert_eq!(scale.clamp(1.0e9), info.max);
        let middle = scale.value_at(0.5);
        assert!((scale.position_of(middle) - 0.5).abs() < 1e-4);
    }
}
