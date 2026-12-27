//! Automation and the notes of MIDI clips: edits for the piano roll and the
//! automation lanes, the override of lanes, and automation recording.
//!
//! Override: a manual change of a parameter with an active arrangement lane
//! turns that lane off. [`Controller::reenable_automation`]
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
    ChannelTarget, Command, InstrumentKind, TrackId, instrument_model_params, instrument_params,
    model_params, param_changes_latency,
};
use sounder_model::automation::{lane, lane_or_insert};
use sounder_model::{
    AutomationOwner, AutomationPoint, AutomationTarget, ClipId, MidiClip, Note, Quantization,
    SlotClip, TimelineContent, humanize_notes, legato_notes, quantize_notes,
};

use super::{Controller, NoticeKind, TargetLabel};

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
            AutomationTarget::Device(id, index)
                if track.is_some_and(|t| t.chain_patch(id).is_some()) =>
            {
                ValueScale::Param(instrument_params(InstrumentKind::Patch).get(index)?)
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
            AutomationTarget::Device(id, index) => {
                let params = self.device_param_values(id);
                params.and_then(|params| params.get(index).copied())
            }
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
mod tests;
