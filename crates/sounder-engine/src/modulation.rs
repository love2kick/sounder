//! Modulation in the audio thread: the parameters that modulators move.
//!
//! The compiler makes a [`ModNode`] for each parameter that one or more
//! modulators move. At each automation read, after the lanes, the graph adds
//! the outputs of the modulators (times their amounts) to the value of the
//! parameter: the lane value, or the value from the model. The sum is on the
//! scale of the control (dB for a volume, the log scale for a frequency) and
//! stays in the range of the parameter. Modulation does not change the model.
//!
//! A modulator that is off (its bypass) fades out in 10 ms, with the fade of
//! the bypass. Then the parameter has its own value again, the modulator does
//! not run, and the node sets nothing until the value changes.

use sounder_model::{AutomationTarget, DeviceId, DeviceModel, ModulationTarget};

use crate::automation::{LaneTarget, ModScale};

/// The output of a modulator now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ModOutput {
    /// The output: from -1 to 1 for a bipolar modulator, else from 0 to 1.
    pub(crate) value: f32,
    pub(crate) is_bipolar: bool,
    /// The part of the output that counts: 1 is on, 0 is off, between them is a fade.
    pub(crate) active: f32,
}

/// A modulator of a parameter.
#[derive(Debug, Clone, Copy)]
struct ModSource {
    /// The modulator: a device in the same chain.
    device: DeviceId,
    /// The target in the model, with the amount and the polarity.
    route: ModulationTarget,
}

impl ModSource {
    /// Give the change of the position for the `output` of the modulator.
    fn offset(&self, output: ModOutput) -> f32 {
        let value = self.route.shaped(output.value, output.is_bipolar);
        value * self.route.amount * output.active
    }
}

/// A parameter that modulators move, in the render graph.
#[derive(Debug, Clone)]
pub(crate) struct ModNode {
    pub(crate) target: LaneTarget,
    scale: ModScale,
    sources: Box<[ModSource]>,
    /// The value without modulation that the parameter got while all modulators
    /// are off, or `None` while one runs.
    rest: Option<f32>,
}

impl ModNode {
    /// Give the new value of the parameter: `base` plus the outputs that `output`
    /// gives for the sources. A source without an output adds nothing.
    ///
    /// Give `None` if there is nothing to set: all modulators are off and the
    /// parameter has the value for `base` already. A lane that plays (`by_lane`) sets
    /// the parameter at each read, so its value is always set. Does not allocate.
    pub(crate) fn update(
        &mut self,
        base: f32,
        by_lane: bool,
        output: impl Fn(DeviceId) -> Option<ModOutput>,
    ) -> Option<f32> {
        let mut is_on = false;
        let sources = self.sources.iter();
        let offset: f32 = sources
            .filter_map(|source| Some((source, output(source.device)?)))
            .filter(|(_, output)| output.active > 0.0)
            .map(|(source, output)| {
                is_on = true;
                source.offset(output)
            })
            .sum();
        if !is_on && !by_lane && self.rest == Some(base) {
            return None;
        }
        self.rest = (!is_on).then_some(base);
        Some(self.scale.offset(base, offset))
    }

    /// Tell if the parameter has its value without modulation: all modulators were off
    /// at the last read.
    pub(crate) fn is_at_rest(&self) -> bool {
        self.rest.is_some()
    }

    /// Set the amount and the polarity of `route` of the modulator `device`. Give
    /// `false` if the node does not have it.
    pub(crate) fn set_route(&mut self, device: DeviceId, route: &ModulationTarget) -> bool {
        let is_route = |s: &&mut ModSource| s.device == device && s.route.target == route.target;
        let source = self.sources.iter_mut().find(is_route);
        source.map(|source| source.route = *route).is_some()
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
            let source = ModSource {
                device: device.id,
                route: *route,
            };
            match nodes.iter_mut().find(|node| node.target == target) {
                Some(node) => {
                    node.sources = node.sources.iter().copied().chain([source]).collect();
                }
                None => nodes.push(ModNode {
                    target,
                    scale,
                    sources: Box::new([source]),
                    rest: None,
                }),
            }
        }
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    const LFO: DeviceId = DeviceId(1);

    /// Give a node of the pan with one source and its polarity.
    fn node(amount: f32, bipolar: Option<bool>) -> ModNode {
        let route = ModulationTarget {
            bipolar,
            ..ModulationTarget::new(AutomationTarget::Pan, amount)
        };
        ModNode {
            target: LaneTarget::Pan,
            scale: ModScale::Pan,
            sources: Box::new([ModSource { device: LFO, route }]),
            rest: None,
        }
    }

    fn output(value: f32, is_bipolar: bool, active: f32) -> impl Fn(DeviceId) -> Option<ModOutput> {
        move |id| {
            (id == LFO).then_some(ModOutput {
                value,
                is_bipolar,
                active,
            })
        }
    }

    /// RP-11: each kind of output moves the parameter to one side or to both sides.
    #[test]
    fn the_polarity_belongs_to_the_target() {
        // A pan of 0 with an amount of 0.25 moves by 0.5.
        for (is_bipolar, polarity, ends) in [
            (true, None, [-0.5, 0.5]),
            (true, Some(true), [-0.5, 0.5]),
            (true, Some(false), [0.0, 0.5]),
            (false, None, [0.0, 0.5]),
            (false, Some(false), [0.0, 0.5]),
            (false, Some(true), [-0.5, 0.5]),
        ] {
            let mut node = node(0.25, polarity);
            let low = if is_bipolar { -1.0 } else { 0.0 };
            let moved = [low, 1.0].map(|value| {
                let output = output(value, is_bipolar, 1.0);
                node.update(0.0, false, output).unwrap()
            });
            assert_eq!(moved, ends, "{is_bipolar} {polarity:?}");
        }
    }

    /// RP-11: a node without a running modulator sets its value one time.
    #[test]
    fn a_node_at_rest_sets_a_value_only_after_a_change() {
        let mut node = node(0.25, Some(true));
        assert_eq!(
            node.update(0.25, false, output(0.0, false, 1.0)),
            Some(-0.25)
        );
        assert_eq!(node.update(0.25, false, output(0.0, false, 0.5)), Some(0.0));
        assert_eq!(
            node.update(0.25, false, output(0.0, false, 0.0)),
            Some(0.25)
        );
        assert_eq!(node.update(0.25, false, output(0.0, false, 0.0)), None);
        assert_eq!(node.update(0.5, false, output(0.0, false, 0.0)), Some(0.5));
        // The lane set the parameter before.
        assert_eq!(node.update(0.5, true, output(0.0, false, 0.0)), Some(0.5));
        assert_eq!(node.update(0.5, false, output(1.0, false, 1.0)), Some(1.0));
    }

    #[test]
    fn a_route_changes_in_place() {
        let mut node = node(0.25, None);
        let route = ModulationTarget::new(AutomationTarget::Pan, -0.25);
        assert!(node.set_route(LFO, &route));
        assert_eq!(node.update(0.0, false, output(1.0, true, 1.0)), Some(-0.5));
        assert!(!node.set_route(DeviceId(2), &route));
        let volume = ModulationTarget::new(AutomationTarget::Volume, 0.5);
        assert!(!node.set_route(LFO, &volume));
    }
}
