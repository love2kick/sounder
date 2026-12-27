//! The automation and the modulation of the channels of the return tracks and the master.

use super::RenderGraph;
use crate::automation::{LaneNode, LaneTarget};
use crate::devices::DeviceChain;
use crate::mixer::ChannelStrip;
use crate::modulation::ModNode;
use crate::session::Source;

/// Give the new value of a modulated parameter of a return track or the master:
/// the lane value (or the model value) plus the modulation of the chain `devices`.
/// `None` if there is nothing to set (see [`ModNode::update`]).
fn channel_mod_value(
    node: &mut ModNode,
    lanes: &[LaneNode],
    strip: &ChannelStrip,
    devices: &DeviceChain,
) -> Option<f32> {
    let lane = lanes.iter().find(|lane| lane.target == node.target);
    let base = match lane {
        Some(lane) => lane.last,
        None => match node.target {
            LaneTarget::Volume => strip.model_volume(),
            LaneTarget::Pan => strip.model_pan(),
            LaneTarget::Device(id, index) => devices.param(id, index).unwrap_or(0.0),
            _ => 0.0,
        },
    };
    node.update(base, lane.is_some(), |id| devices.modulation(id))
}

/// The automation lanes that [`RenderGraph::read_channel_automation`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lanes {
    Returns,
    Master,
}

/// Give the parameters of the lanes of a return track or the master back to
/// the values of the model.
pub(super) fn restore_channel(
    strip: &mut ChannelStrip,
    devices: &mut DeviceChain,
    lanes: &[LaneNode],
) {
    for lane in lanes {
        match lane.target {
            LaneTarget::Volume => strip.automate_volume(None),
            LaneTarget::Pan => strip.automate_pan(None),
            LaneTarget::Mute => {
                strip.automate_mute(None);
            }
            LaneTarget::Device(id, index) => devices.restore_param(id, index),
            LaneTarget::Crossfader | LaneTarget::Send(_) | LaneTarget::Instrument(_) => {}
        }
    }
}

/// Set a parameter of a return track or the master from automation.
fn apply_channel_target(
    strip: &mut ChannelStrip,
    devices: &mut DeviceChain,
    crossfader: Option<&mut f32>,
    target: LaneTarget,
    value: f32,
) {
    match target {
        LaneTarget::Volume => strip.automate_volume(Some(value)),
        LaneTarget::Pan => strip.automate_pan(Some(value)),
        LaneTarget::Mute => {
            strip.automate_mute(Some(value >= 0.5));
        }
        LaneTarget::Device(id, index) => devices.automate_param(id, index, value),
        LaneTarget::Crossfader => {
            if let Some(position) = crossfader {
                *position = value.clamp(-1.0, 1.0);
            }
        }
        LaneTarget::Send(_) | LaneTarget::Instrument(_) => {}
    }
}

impl RenderGraph {
    /// Read the automation of the return tracks and the master at `position` (ticks).
    ///
    /// `all` sets all targets, else only the volume and the pan: the device
    /// parameters and the crossfader change once for each block. Does not allocate.
    pub(super) fn read_channel_automation(&mut self, position: f64, all: bool, lanes: Lanes) {
        let strip_only =
            |target: LaneTarget| matches!(target, LaneTarget::Volume | LaneTarget::Pan);
        // The grid does not read the lanes: `set_source` gave the values back.
        let reads = self.source == Source::Arrangement;
        if lanes == Lanes::Returns {
            for ret in &mut self.returns {
                for lane in ret
                    .automation
                    .iter_mut()
                    .filter(|l| reads && (all || strip_only(l.target)))
                {
                    let value = lane.value_at(position);
                    apply_channel_target(
                        &mut ret.strip,
                        &mut ret.devices,
                        None,
                        lane.target,
                        value,
                    );
                }
                for node in ret.mods.iter_mut() {
                    if !all && !strip_only(node.target) {
                        continue;
                    }
                    let lanes = if reads { &ret.automation[..] } else { &[] };
                    let value = channel_mod_value(node, lanes, &ret.strip, &ret.devices);
                    let Some(value) = value else {
                        continue;
                    };
                    apply_channel_target(
                        &mut ret.strip,
                        &mut ret.devices,
                        None,
                        node.target,
                        value,
                    );
                }
            }
            return;
        }
        for lane in self
            .master_automation
            .iter_mut()
            .filter(|l| reads && (all || strip_only(l.target)))
        {
            let value = lane.value_at(position);
            apply_channel_target(
                &mut self.master,
                &mut self.master_devices,
                Some(&mut self.crossfader),
                lane.target,
                value,
            );
        }
        for node in self
            .master_mods
            .iter_mut()
            .filter(|m| all || strip_only(m.target))
        {
            let value = channel_mod_value(
                node,
                if reads { &self.master_automation } else { &[] },
                &self.master,
                &self.master_devices,
            );
            let Some(value) = value else {
                continue;
            };
            apply_channel_target(
                &mut self.master,
                &mut self.master_devices,
                Some(&mut self.crossfader),
                node.target,
                value,
            );
        }
    }
}
