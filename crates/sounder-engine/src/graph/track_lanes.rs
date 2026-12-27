//! The automation and the modulation of a track.

use sounder_model::{Project, SlotModel, TrackModel};

use super::TrackNode;
use super::instrument::rack_of;
use super::track_channel::SendNode;
use crate::automation::{LaneNode, LaneTarget, compile_lanes, resolve_track_mod};
use crate::modulation::{ModNode, compile_mods};

/// What moves the parameters of a track: the automation lanes and the modulators.
pub(super) struct TrackLanes {
    /// The arrangement automation lanes.
    pub(super) timeline: Vec<LaneNode>,
    /// The clip envelopes of each slot (scene index), in the order of the session slots.
    pub(super) slots: Vec<Vec<LaneNode>>,
    /// The clip envelopes of the timeline clips with envelopes.
    pub(super) clips: Vec<ClipLanes>,
    /// The parameters that the modulators of the chain move.
    pub(super) mods: Box<[ModNode]>,
}

impl TrackLanes {
    /// Make the lanes of `track`.
    pub(super) fn new(track: &TrackModel, project: &Project) -> Self {
        let returns = project.returns();
        let of_slot = |slot: &Option<SlotModel>| {
            slot.as_ref().map_or_else(Vec::new, |slot| {
                compile_lanes(&slot.envelopes, track, returns)
            })
        };
        Self {
            timeline: compile_lanes(&track.automation, track, returns),
            slots: track.slots.iter().map(of_slot).collect(),
            clips: compile_clip_lanes(track, project),
            mods: compile_mods(&track.devices, |target| {
                resolve_track_mod(target, track, returns)
            })
            .into_boxed_slice(),
        }
    }

    /// Tell if no lane can move a parameter.
    pub(super) fn is_empty(&self) -> bool {
        self.timeline.is_empty() && self.slots.iter().all(Vec::is_empty) && self.clips.is_empty()
    }
}

/// The clip envelopes of a timeline clip in the render graph. The point
/// positions are ticks from the clip start.
pub(super) struct ClipLanes {
    /// The clip start in ticks.
    pub(super) start: f64,
    /// The clip end in ticks at the tempo of the compile.
    pub(super) end: f64,
    pub(super) lanes: Vec<LaneNode>,
}

impl ClipLanes {
    /// Tell if the clip plays at `position` (ticks).
    fn plays_at(&self, position: f64) -> bool {
        (self.start..self.end).contains(&position)
    }
}

impl TrackNode {
    /// Read the automation at `position` (ticks) and set the parameters.
    ///
    /// First the lanes that stopped give their parameters back to the values
    /// of the model. Then the active lanes set their values. Give `true` if
    /// the mute changed. Does not allocate.
    pub(super) fn read_automation(&mut self, position: f64, samples_per_tick: f64) -> bool {
        let arrangement = self.session.is_arrangement();
        let playing = self.session.playing_phase(position, samples_per_tick);
        let playing_slot = playing.map(|(slot, _)| slot);
        let mut mute_changed = false;

        for index in 0..self.lanes.timeline.len() {
            let lane = &mut self.lanes.timeline[index];
            if lane.applied && !arrangement {
                lane.applied = false;
                let target = lane.target;
                mute_changed |= self.set_target(target, None);
            }
        }
        for slot in 0..self.lanes.slots.len() {
            for index in 0..self.lanes.slots[slot].len() {
                let lane = &mut self.lanes.slots[slot][index];
                if lane.applied && playing_slot != Some(slot) {
                    lane.applied = false;
                    let target = lane.target;
                    mute_changed |= self.set_target(target, None);
                }
            }
        }

        for clip in 0..self.lanes.clips.len() {
            let active = arrangement && self.lanes.clips[clip].plays_at(position);
            for index in 0..self.lanes.clips[clip].lanes.len() {
                let lane = &mut self.lanes.clips[clip].lanes[index];
                if lane.applied && !active {
                    lane.applied = false;
                    let target = lane.target;
                    mute_changed |= self.set_target(target, None);
                }
            }
        }

        if arrangement {
            for index in 0..self.lanes.timeline.len() {
                let lane = &mut self.lanes.timeline[index];
                let (target, value) = (lane.target, lane.value_at(position));
                lane.applied = true;
                mute_changed |= self.set_target(target, Some(value));
            }
            // The envelopes of the clip at the play position come after the
            // lanes of the track: they replace the lanes of the same parameters.
            for clip in 0..self.lanes.clips.len() {
                if !self.lanes.clips[clip].plays_at(position) {
                    continue;
                }
                let phase = position - self.lanes.clips[clip].start;
                for index in 0..self.lanes.clips[clip].lanes.len() {
                    let lane = &mut self.lanes.clips[clip].lanes[index];
                    let (target, value) = (lane.target, lane.value_at(phase));
                    lane.applied = true;
                    mute_changed |= self.set_target(target, Some(value));
                }
            }
        }
        if let Some((slot, phase)) = playing {
            for index in 0..self.lanes.slots.get(slot).map_or(0, Vec::len) {
                let lane = &mut self.lanes.slots[slot][index];
                let (target, value) = (lane.target, lane.value_at(phase));
                lane.applied = true;
                mute_changed |= self.set_target(target, Some(value));
            }
        }
        mute_changed
    }

    /// Set a parameter from automation, or give it back to the model value (`None`).
    /// Give `true` if the mute changed.
    fn set_target(&mut self, target: LaneTarget, value: Option<f32>) -> bool {
        match target {
            LaneTarget::Volume => self.strip.automate_volume(value),
            LaneTarget::Pan => self.strip.automate_pan(value),
            LaneTarget::Mute => return self.strip.automate_mute(value.map(|v| v >= 0.5)),
            LaneTarget::Send(index) => {
                if let Some(send) = self.sends.get_mut(index) {
                    send.automate(value);
                }
            }
            LaneTarget::Device(id, index) => {
                if self.devices.has_device(id) {
                    match value {
                        Some(value) => self.devices.automate_param(id, index, value),
                        None => self.devices.restore_param(id, index),
                    }
                } else if let Some(rack) = self.instrument.as_mut().and_then(rack_of) {
                    rack.automate_device_param(id, index, value);
                }
            }
            LaneTarget::Instrument(index) => {
                if let Some(node) = &mut self.instrument {
                    let model = node.params.get(index).copied();
                    if let Some(value) = value.or(model) {
                        node.instrument.set_param(index, value);
                    }
                }
            }
            // Tracks have no crossfader lane: the master has it.
            LaneTarget::Crossfader => {}
        }
        false
    }

    /// Tell if a lane of the track (arrangement or clip envelope) or a modulator has the target.
    fn has_lane(&self, target: LaneTarget) -> bool {
        self.lanes
            .timeline
            .iter()
            .chain(self.lanes.slots.iter().flatten())
            .chain(self.lanes.clips.iter().flat_map(|c| &c.lanes))
            .any(|lane| lane.target == target)
            || self.lanes.mods.iter().any(|node| node.target == target)
    }

    /// Set the parameters that the modulators move: the value of the
    /// applied lane, or the model value, plus the modulation. Call it after
    /// [`Self::read_automation`]. Does not allocate.
    pub(super) fn modulate(&mut self) {
        for index in 0..self.lanes.mods.len() {
            let target = self.lanes.mods[index].target;
            let (base, by_lane) = self.mod_base(target);
            let devices = &self.devices;
            let value = self.lanes.mods[index].update(base, by_lane, |id| devices.modulation(id));
            if value.is_some() {
                self.set_target(target, value);
            }
        }
    }

    /// Give the value of a modulated parameter without the modulation: the
    /// value of the lane that set it at the last read, or the model value. Tell
    /// if it is the value of a lane.
    fn mod_base(&mut self, target: LaneTarget) -> (f32, bool) {
        let lane = self
            .lanes
            .timeline
            .iter()
            .chain(self.lanes.slots.iter().flatten())
            .chain(self.lanes.clips.iter().flat_map(|c| &c.lanes))
            .find(|lane| lane.applied && lane.target == target);
        if let Some(lane) = lane {
            return (lane.last, true);
        }
        let value = match target {
            LaneTarget::Volume => self.strip.model_volume(),
            LaneTarget::Pan => self.strip.model_pan(),
            LaneTarget::Send(index) => self.sends.get(index).map_or(0.0, |s| s.level.target()),
            LaneTarget::Device(id, index) => match self.devices.param(id, index) {
                Some(value) => value,
                None => self
                    .instrument
                    .as_mut()
                    .and_then(rack_of)
                    .and_then(|rack| rack.device_param(id, index))
                    .unwrap_or(0.0),
            },
            LaneTarget::Instrument(index) => self
                .instrument
                .as_ref()
                .and_then(|node| node.params.get(index).copied())
                .unwrap_or(0.0),
            LaneTarget::Mute | LaneTarget::Crossfader => 0.0,
        };
        (value, false)
    }

    /// After a graph swap: mark the lanes of the mixer values that automation
    /// controls as applied, and end the automation of mixer values without a
    /// lane. Does not allocate.
    ///
    /// The device and instrument parameters need nothing here: the swap sets
    /// them to the model values, and the next automation read sets them again.
    pub(super) fn continue_automation(&mut self) {
        let (volume, pan, mute) = self.strip.automated();
        let is_automated = |target: LaneTarget, sends: &[SendNode]| match target {
            LaneTarget::Volume => volume,
            LaneTarget::Pan => pan,
            LaneTarget::Mute => mute,
            LaneTarget::Send(index) => sends.get(index).is_some_and(|s| s.auto.is_some()),
            LaneTarget::Device(..) | LaneTarget::Instrument(_) | LaneTarget::Crossfader => false,
        };
        for lane in self
            .lanes
            .timeline
            .iter_mut()
            .chain(self.lanes.slots.iter_mut().flatten())
            .chain(self.lanes.clips.iter_mut().flat_map(|c| &mut c.lanes))
        {
            lane.applied = is_automated(lane.target, &self.sends);
        }
        if volume && !self.has_lane(LaneTarget::Volume) {
            self.strip.automate_volume(None);
        }
        if pan && !self.has_lane(LaneTarget::Pan) {
            self.strip.automate_pan(None);
        }
        if mute && !self.has_lane(LaneTarget::Mute) {
            self.strip.automate_mute(None);
        }
        for index in 0..self.sends.len() {
            if self.sends[index].auto.is_some() && !self.has_lane(LaneTarget::Send(index)) {
                self.sends[index].automate(None);
            }
        }
    }
}

/// Make the clip envelopes of the timeline clips of a track. The end of a
/// clip without warp depends on the tempo: the compile uses the tempo of
/// the project transport.
fn compile_clip_lanes(track: &TrackModel, project: &Project) -> Vec<ClipLanes> {
    let tempo = if project.transport.tempo > 0.0 {
        project.transport.tempo
    } else {
        120.0
    };
    track
        .clips
        .iter()
        .filter(|clip| !clip.envelopes.is_empty())
        .map(|clip| ClipLanes {
            start: clip.start(),
            end: clip.end(tempo),
            lanes: compile_lanes(&clip.envelopes, track, project.returns()),
        })
        .filter(|clip| !clip.lanes.is_empty())
        .collect()
}
