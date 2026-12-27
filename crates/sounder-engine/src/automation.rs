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
//!
//! Modulation: the compiler makes a [`ModNode`] for each parameter that one
//! or more modulators move. At each automation read, after the lanes, the
//! graph adds the outputs of the modulators (times their amounts) to the
//! value of the parameter: the lane value, or the value from the model. The
//! sum is on the scale of the control (dB for a volume, the log scale for a
//! frequency) and stays in the range of the parameter. Modulation does not
//! change the model.

use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_dsp::{ParamInfo, SmoothedValue};
use sounder_model::automation::shape;
use sounder_model::{
    AutomationLane, AutomationTarget, DeviceId, DeviceModel, InstrumentKind, ReturnModel,
    TrackModel,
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
        InstrumentKind::External => &sounder_dsp::external::PARAMS,
        InstrumentKind::Patch => &sounder_patch::library::DEVICE_PARAMS,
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
    /// The value of the last read.
    pub(crate) last: f32,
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
        let value = if tick <= start || cursor == last || self.hold {
            value
        } else {
            let (end, next, _) = points[cursor + 1];
            value + (next - value) * shape(((tick - start) / (end - start)) as f32, curve)
        };
        self.last = value;
        value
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
                last: 0.0,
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
            if track.chain_patch(id).is_some() {
                let info = instrument_params(InstrumentKind::Patch).get(index);
                return Some((LaneTarget::Device(id, index), stepped(info)?));
            }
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
                last: 0.0,
            })
        })
        .collect()
}

/// The lowest volume of the modulation scale in dB. The bottom of the scale is silence.
const MOD_MIN_DB: f32 = -60.0;

/// The highest volume of the modulation scale in dB.
const MOD_MAX_DB: f32 = 6.0;

/// The control scale of a modulated parameter.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ModScale {
    /// A linear gain on a dB scale from -60 dB to +6 dB.
    Gain,
    /// The pan from -1 to 1.
    Pan,
    /// A device or instrument parameter on the scale of its knob.
    Param(ParamInfo),
}

impl ModScale {
    /// Give the value of `base` moved by `offset` (a part of the scale), in the range.
    pub(crate) fn offset(self, base: f32, offset: f32) -> f32 {
        let base = if base.is_finite() { base } else { 0.0 };
        match self {
            Self::Gain => {
                let position = if base <= 0.0 {
                    0.0
                } else {
                    ((gain_to_db(base) - MOD_MIN_DB) / (MOD_MAX_DB - MOD_MIN_DB)).clamp(0.0, 1.0)
                };
                let position = (position + offset).clamp(0.0, 1.0);
                if position <= 0.0 {
                    0.0
                } else {
                    db_to_gain(MOD_MIN_DB + (MOD_MAX_DB - MOD_MIN_DB) * position)
                }
            }
            Self::Pan => (base + 2.0 * offset).clamp(-1.0, 1.0),
            Self::Param(info) => info.from_normalized(info.to_normalized(base) + offset),
        }
    }
}

/// A parameter that modulators move, in the render graph.
#[derive(Debug, Clone)]
pub(crate) struct ModNode {
    pub(crate) target: LaneTarget,
    pub(crate) scale: ModScale,
    /// The modulators (device IDs in the same chain) and their amounts.
    pub(crate) sources: Box<[(DeviceId, f32)]>,
}

impl ModNode {
    /// Give the value of the parameter: `base` plus the sum of the outputs that
    /// `output` gives for each source, times their amounts. A source without
    /// an output adds nothing. Does not allocate.
    pub(crate) fn value(&self, base: f32, output: impl Fn(DeviceId) -> Option<f32>) -> f32 {
        let offset: f32 = self
            .sources
            .iter()
            .filter_map(|(id, amount)| output(*id).map(|out| out * amount))
            .sum();
        self.scale.offset(base, offset)
    }
}

/// Make the modulation nodes of a channel: one for each target of the
/// modulators in `devices` (the top level of the chain).
///
/// `resolve` gives the graph target and the scale of a model target, or
/// `None` if the channel does not have it. A target can have more than one
/// modulator: their outputs add.
pub(crate) fn compile_mods(
    devices: &[DeviceModel],
    resolve: impl Fn(AutomationTarget) -> Option<(LaneTarget, ModScale)>,
) -> Vec<ModNode> {
    let mut nodes: Vec<ModNode> = Vec::new();
    for device in devices.iter().filter(|d| d.kind.is_modulator()) {
        for route in &device.modulation {
            if route.amount == 0.0 || !route.amount.is_finite() {
                continue;
            }
            let Some((target, scale)) = resolve(route.target) else {
                continue;
            };
            let source = (device.id, route.amount);
            match nodes.iter_mut().find(|node| node.target == target) {
                Some(node) => {
                    node.sources = node.sources.iter().copied().chain([source]).collect();
                }
                None => nodes.push(ModNode {
                    target,
                    scale,
                    sources: Box::new([source]),
                }),
            }
        }
    }
    nodes
}

/// Give the graph target and the scale of a modulation target of a track.
pub(crate) fn resolve_track_mod(
    target: AutomationTarget,
    track: &TrackModel,
    returns: &[ReturnModel],
) -> Option<(LaneTarget, ModScale)> {
    let (lane, _) = resolve(target, track, returns)?;
    let scale = match target {
        AutomationTarget::Volume | AutomationTarget::Send(_) => ModScale::Gain,
        AutomationTarget::Pan => ModScale::Pan,
        AutomationTarget::Device(id, index) => {
            let params = match track.automation_device(id) {
                Some(device) => model_params(device),
                None => instrument_params(track.chain_patch(id)?.kind),
            };
            ModScale::Param(*params.get(index)?)
        }
        AutomationTarget::Instrument(index) => {
            ModScale::Param(*instrument_model_params(track.instrument.as_ref()?).get(index)?)
        }
        AutomationTarget::Mute | AutomationTarget::Crossfader => return None,
    };
    Some((lane, scale))
}

/// Give the graph target and the scale of a modulation target of a return
/// track or the master, with the devices `devices` of the channel.
pub(crate) fn resolve_channel_mod(
    target: AutomationTarget,
    devices: &[DeviceModel],
) -> Option<(LaneTarget, ModScale)> {
    match target {
        AutomationTarget::Volume => Some((LaneTarget::Volume, ModScale::Gain)),
        AutomationTarget::Pan => Some((LaneTarget::Pan, ModScale::Pan)),
        AutomationTarget::Device(id, index) => {
            let device = sounder_model::rack::find_device(devices, id)?;
            if param_changes_latency(device.kind, index) {
                return None;
            }
            let info = model_params(device).get(index)?;
            Some((LaneTarget::Device(id, index), ModScale::Param(*info)))
        }
        _ => None,
    }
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

    /// The current value.
    pub(crate) fn current(&self) -> f32 {
        self.value.current()
    }

    /// Tell if the value changes in the next frames.
    pub(crate) fn is_moving(&self) -> bool {
        self.value.is_moving()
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
            last: 0.0,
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
