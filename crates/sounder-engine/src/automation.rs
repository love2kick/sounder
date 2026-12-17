//! Automation in the audio thread: envelope reads and automated values.
//!
//! The compiler makes a [`LaneNode`] for each automation lane with points.
//! The render graph reads the lanes every [`AUTOMATION_STEP`] frames. A mixer
//! value (volume, pan, send) follows the envelope in straight lines from step
//! to step: an [`Automated`] value ramps to the next envelope value in one
//! step. A device or instrument parameter gets the value at each step, and
//! the device smooths it.
//!
//! When a lane stops (a session clip takes the track, a clip with envelopes
//! stops, the user overrides the lane), the parameter goes back to its value
//! from the model in a short ramp.

use sounder_dsp::{ParamInfo, SmoothedValue};
use sounder_model::automation::shape;
use sounder_model::{
    AutomationLane, AutomationTarget, DeviceId, InstrumentKind, ReturnModel, TrackModel,
};

use crate::devices::param_changes_latency;
use crate::plugins::{instrument_model_params, model_params};

/// The number of frames between two automation reads.
pub(crate) const AUTOMATION_STEP: u32 = 32;

/// Give the parameter list of an instrument kind.
pub fn instrument_params(kind: InstrumentKind) -> &'static [ParamInfo] {
    match kind {
        InstrumentKind::Synth => &sounder_dsp::synth::PARAMS,
        InstrumentKind::Synth2 => &sounder_dsp::synth2::PARAMS,
        InstrumentKind::Sampler => &sounder_dsp::sampler::PARAMS,
        InstrumentKind::Drums => sounder_dsp::drums::params(),
        // The plugin has the list: see `crate::instrument_model_params`.
        InstrumentKind::Plugin => &[],
        InstrumentKind::Rack => crate::rack::rack_params(),
    }
}

/// A parameter of a track in the render graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LaneTarget {
    Volume,
    Pan,
    Mute,
    /// The send to the return track with this index in the graph.
    Send(usize),
    Device(DeviceId, usize),
    Instrument(usize),
    /// The crossfader position (only on the master).
    Crossfader,
}

/// An automation lane in the render graph.
#[derive(Debug, Clone)]
pub(crate) struct LaneNode {
    pub(crate) target: LaneTarget,
    /// The points: position in ticks, value and the curve of the segment after the point.
    points: Box<[(f64, f32, f32)]>,
    /// Tells if each value holds until the next point (toggles and stepped parameters).
    hold: bool,
    /// The index of the last point at or before the last read position.
    cursor: usize,
    /// Tells if the lane set its parameter at the last read.
    pub(crate) applied: bool,
}

impl LaneNode {
    /// Give the value at `tick`. Does not allocate.
    ///
    /// The search starts at the point of the last read, so a read in play
    /// order costs a few comparisons.
    pub(crate) fn value_at(&mut self, tick: f64) -> f32 {
        let points = &self.points;
        let last = points.len() - 1;
        let mut cursor = self.cursor.min(last);
        while cursor < last && points[cursor + 1].0 <= tick {
            cursor += 1;
        }
        while cursor > 0 && points[cursor].0 > tick {
            cursor -= 1;
        }
        self.cursor = cursor;
        let (start, value, curve) = points[cursor];
        if tick <= start || cursor == last || self.hold {
            return value;
        }
        let (end, next, _) = points[cursor + 1];
        value + (next - value) * shape(((tick - start) / (end - start)) as f32, curve)
    }
}

/// Make the lane nodes of a track or a slot.
///
/// Lanes without points, overridden lanes and lanes with a target that the
/// track does not have are left out.
pub(crate) fn compile_lanes(
    lanes: &[AutomationLane],
    track: &TrackModel,
    returns: &[ReturnModel],
) -> Vec<LaneNode> {
    lanes
        .iter()
        .filter(|lane| !lane.overridden && !lane.envelope.is_empty())
        .filter_map(|lane| {
            let (target, hold) = resolve(lane.target, track, returns)?;
            let points = lane
                .envelope
                .points()
                .iter()
                .map(|p| (p.tick, p.value, p.curve))
                .collect();
            Some(LaneNode {
                target,
                points,
                hold,
                cursor: 0,
                applied: false,
            })
        })
        .collect()
}

/// Give the graph target of a model target and tell if its values hold.
fn resolve(
    target: AutomationTarget,
    track: &TrackModel,
    returns: &[ReturnModel],
) -> Option<(LaneTarget, bool)> {
    let stepped = |info: Option<&ParamInfo>| info.map(|info| !info.steps.is_empty());
    match target {
        AutomationTarget::Volume => Some((LaneTarget::Volume, false)),
        AutomationTarget::Pan => Some((LaneTarget::Pan, false)),
        AutomationTarget::Mute => Some((LaneTarget::Mute, true)),
        AutomationTarget::Send(id) => {
            let index = returns.iter().position(|r| r.id == id)?;
            Some((LaneTarget::Send(index), false))
        }
        AutomationTarget::Device(id, index) => {
            let device = track.automation_device(id)?;
            // A latency change needs a new render graph: automation cannot change it.
            if param_changes_latency(device.kind, index) {
                return None;
            }
            let hold = stepped(model_params(device).get(index))?;
            Some((LaneTarget::Device(id, index), hold))
        }
        AutomationTarget::Instrument(index) => {
            let instrument = track.instrument.as_ref()?;
            let hold = stepped(instrument_model_params(instrument).get(index))?;
            Some((LaneTarget::Instrument(index), hold))
        }
        AutomationTarget::Crossfader => None,
    }
}

/// Make the lane nodes of a return track or the master (`master` is true).
///
/// The targets are the volume, the pan, the mute, the parameters of the
/// devices in `devices`, and the crossfader of the master. Other lanes are left out.
pub(crate) fn compile_channel_lanes(
    lanes: &[AutomationLane],
    devices: &[sounder_model::DeviceModel],
    master: bool,
) -> Vec<LaneNode> {
    lanes
        .iter()
        .filter(|lane| !lane.overridden && !lane.envelope.is_empty())
        .filter_map(|lane| {
            let (target, hold) = match lane.target {
                AutomationTarget::Volume => (LaneTarget::Volume, false),
                AutomationTarget::Pan => (LaneTarget::Pan, false),
                AutomationTarget::Mute => (LaneTarget::Mute, true),
                AutomationTarget::Crossfader if master => (LaneTarget::Crossfader, false),
                AutomationTarget::Device(id, index) => {
                    let device = sounder_model::rack::find_device(devices, id)?;
                    if param_changes_latency(device.kind, index) {
                        return None;
                    }
                    let info = model_params(device).get(index)?;
                    (LaneTarget::Device(id, index), !info.steps.is_empty())
                }
                _ => return None,
            };
            Some(LaneNode {
                target,
                points: lane
                    .envelope
                    .points()
                    .iter()
                    .map(|p| (p.tick, p.value, p.curve))
                    .collect(),
                hold,
                cursor: 0,
                applied: false,
            })
        })
        .collect()
}

/// A mixer value that automation controls now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Automated {
    value: SmoothedValue,
    /// The frames left of the slow ramp at the start, so the start has no click.
    settle: u32,
    /// The length of the slow ramp at the start and at the end.
    slow: u32,
}

impl Automated {
    /// Start automation from the value `current` toward `target` in a slow ramp of `slow` frames.
    pub(crate) fn start(current: f32, target: f32, slow: u32) -> Self {
        let mut value = SmoothedValue::new(current, slow);
        value.set_target(target);
        Self {
            value,
            settle: slow,
            slow,
        }
    }

    /// Ramp to the next envelope value. The ramp ends at the next automation read.
    pub(crate) fn follow(&mut self, target: f32) {
        self.settle = self.settle.saturating_sub(AUTOMATION_STEP);
        self.value
            .set_target_in(target, self.settle.max(AUTOMATION_STEP));
    }

    pub(crate) fn next_value(&mut self) -> f32 {
        self.value.next_value()
    }

    /// End the automation: give a value that ramps from the current value to
    /// `target` (the value from the model) in the slow ramp.
    pub(crate) fn release(self, target: f32) -> SmoothedValue {
        let mut value = SmoothedValue::new(self.value.current(), self.slow);
        value.set_target(target);
        value
    }
}

/// Set an automated value: start it, or move it to the next envelope value.
pub(crate) fn automate(slot: &mut Option<Automated>, current: f32, target: f32, slow: u32) {
    match slot {
        Some(value) => value.follow(target),
        None => *slot = Some(Automated::start(current, target, slow)),
    }
}

#[cfg(test)]
mod tests {
    use sounder_model::{AutomationPoint, Envelope, Project};

    use super::*;

    fn lane_with(points: &[(f64, f32)], hold: bool) -> LaneNode {
        LaneNode {
            target: LaneTarget::Volume,
            points: points
                .iter()
                .map(|&(tick, value)| (tick, value, 0.0))
                .collect(),
            hold,
            cursor: 0,
            applied: false,
        }
    }

    #[test]
    fn value_follows_points_in_both_directions() {
        let mut lane = lane_with(&[(0.0, 0.0), (100.0, 1.0), (200.0, 0.0)], false);
        assert_eq!(lane.value_at(50.0), 0.5);
        assert_eq!(lane.value_at(150.0), 0.5);
        assert_eq!(lane.value_at(500.0), 0.0);
        assert_eq!(
            lane.value_at(25.0),
            0.25,
            "a jump back finds the earlier segment"
        );
        assert_eq!(lane.value_at(-10.0), 0.0);
    }

    #[test]
    fn hold_lane_has_steps() {
        let mut lane = lane_with(&[(0.0, 0.0), (100.0, 1.0)], true);
        assert_eq!(lane.value_at(99.0), 0.0);
        assert_eq!(lane.value_at(100.0), 1.0);
    }

    #[test]
    fn compile_skips_empty_overridden_and_unknown_lanes() {
        let mut project = Project::new();
        let id = project.add_track("t");
        let track = project.track_mut(id).unwrap();
        let point = AutomationPoint::new(0.0, 0.5);
        let full = |target| AutomationLane {
            target,
            envelope: Envelope::new(vec![point]),
            overridden: false,
        };
        track.automation = vec![
            full(AutomationTarget::Volume),
            AutomationLane::new(AutomationTarget::Pan),
            AutomationLane {
                overridden: true,
                ..full(AutomationTarget::Mute)
            },
            full(AutomationTarget::Device(DeviceId(9), 0)),
            full(AutomationTarget::Instrument(0)),
        ];
        let track = project.track(id).unwrap();
        let lanes = compile_lanes(&track.automation, track, project.returns());
        assert_eq!(lanes.len(), 1);
        assert_eq!(lanes[0].target, LaneTarget::Volume);
    }

    #[test]
    fn lanes_of_devices_in_racks_compile() {
        // D48: the lane of a device inside a rack had no target.
        use sounder_model::{ChannelTarget, DeviceKind};

        let mut project = Project::new();
        let id = project.add_track("t");
        let params = sounder_dsp::param::defaults(crate::device_params(DeviceKind::Eq));
        let eq = project
            .add_device(ChannelTarget::Track(id), DeviceKind::Eq, params.clone())
            .unwrap();
        let rack_params = sounder_dsp::param::defaults(crate::device_params(DeviceKind::AudioRack));
        project
            .group_device(eq, DeviceKind::AudioRack, rack_params)
            .unwrap();
        let ret = project.add_return("r".to_owned());
        let verb = project
            .add_device(ChannelTarget::Return(ret), DeviceKind::Eq, params)
            .unwrap();
        let rack_params = sounder_dsp::param::defaults(crate::device_params(DeviceKind::AudioRack));
        project
            .group_device(verb, DeviceKind::AudioRack, rack_params)
            .unwrap();
        let lane = |target| AutomationLane {
            target,
            envelope: Envelope::new(vec![AutomationPoint::new(0.0, 0.5)]),
            overridden: false,
        };
        let track = project.track(id).unwrap();
        let lanes = compile_lanes(
            &[lane(AutomationTarget::Device(eq, 1))],
            track,
            project.returns(),
        );
        assert_eq!(lanes.len(), 1);
        let devices = &project.return_track(ret).unwrap().devices;
        let lanes =
            compile_channel_lanes(&[lane(AutomationTarget::Device(verb, 1))], devices, false);
        assert_eq!(lanes.len(), 1);
    }

    #[test]
    fn automated_value_settles_slowly_then_follows_in_one_step() {
        let mut value = Automated::start(0.0, 1.0, 64);
        for _ in 0..32 {
            value.next_value();
        }
        value.follow(1.0);
        let mut last = 0.0;
        for _ in 0..32 {
            last = value.next_value();
        }
        assert_eq!(last, 1.0, "the slow ramp ends after 64 frames");
        value.follow(0.0);
        for _ in 0..32 {
            last = value.next_value();
        }
        assert_eq!(
            last, 0.0,
            "after the settle time, one step reaches the target"
        );
        let released = value.release(0.5);
        assert_eq!(released.current(), 0.0);
        assert_eq!(released.target(), 0.5);
    }
}
