//! Modulators: the targets of a modulator and the map mode.
//!
//! A modulator (LFO, envelope follower, step modulator, random modulator)
//! is a device in a chain. Its targets are parameters of the same channel:
//! the volume, the pan, a send, a parameter of a device or of the
//! instrument, or a rack macro. The render graph adds the output of the
//! modulator, times the amount, to the value of each target. The model
//! keeps the values of the knobs: modulation does not change them.
//!
//! The map mode connects a modulator to a knob: the user clicks "Map" on
//! the modulator, then a knob. The new target gets the amount
//! [`MAP_AMOUNT`].

use sounder_engine::DeviceId;
use sounder_model::rack::find_device;
use sounder_model::{AutomationTarget, ChannelTarget, DeviceModel, LearnTarget};

use super::Controller;
use super::automation::{TargetInfo, ValueScale};

/// The amount of a target that the map mode makes.
pub const MAP_AMOUNT: f32 = 0.5;

/// One modulation of a parameter, for the ring around its knob.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulationView {
    /// The modulator.
    pub source: DeviceId,
    /// The parameter that the modulator moves.
    pub target: AutomationTarget,
    /// The amount from -1 to 1.
    pub amount: f32,
    /// The last output of the modulator from the engine, or 0 before the first report.
    pub output: f32,
    /// Tells if the output goes from -1 to 1. Else it goes from 0 to 1.
    pub bipolar: bool,
}

/// Tell if the output of a modulator goes from -1 to 1 (else from 0 to 1).
pub fn is_bipolar(device: &DeviceModel) -> bool {
    use sounder_dsp::modulator::lfo;
    match device.kind {
        sounder_engine::DeviceKind::EnvelopeFollower => false,
        sounder_engine::DeviceKind::Lfo => {
            device.params.get(lfo::POLARITY).is_none_or(|p| *p < 0.5)
        }
        _ => true,
    }
}

/// A group of targets for a new modulation: the mixer, the instrument or one device.
#[derive(Debug, Clone, PartialEq)]
pub struct TargetGroup {
    /// The name of the group, for example `Filter 2`.
    pub name: String,
    /// The targets with their names in the group, for example `Cutoff`.
    pub targets: Vec<(AutomationTarget, String)>,
}

impl Controller {
    /// Give the name of a device for people: the name of its kind or its plugin.
    /// From the second device with the same name in the chain of a channel, a
    /// number follows: `LFO`, `LFO 2`. A device in a rack chain has no number.
    pub fn device_label(&self, device: DeviceId) -> String {
        let Some(model) = self.project.device(device) else {
            return "Device".to_owned();
        };
        let name = model.name();
        let before = self
            .project
            .device_location(device)
            .and_then(|(channel, position)| self.project.devices(channel)?.get(..position))
            .map_or(0, |list| list.iter().filter(|d| d.name() == name).count());
        match before {
            0 => name.to_owned(),
            n => format!("{name} {}", n + 1),
        }
    }

    /// Give the modulators that can move the parameters of `channel`, in the
    /// order of the chain.
    pub fn modulators(&self, channel: ChannelTarget) -> impl Iterator<Item = DeviceId> {
        let devices = self.project.devices(channel).unwrap_or_default();
        devices
            .iter()
            .filter(|d| d.kind.is_modulator())
            .map(|d| d.id)
    }

    /// Give the position (from 0) of a modulator among the modulators of its
    /// channel, or `None` for a device that is not one of them.
    pub fn modulator_position(&self, device: DeviceId) -> Option<usize> {
        let (channel, _) = self.project.device_location(device)?;
        self.modulators(channel).position(|id| id == device)
    }

    /// Give the channel and the target of a control that a modulator can move.
    ///
    /// # Errors
    ///
    /// Gives the reason if no modulator can move the control.
    pub fn modulation_target(
        &self,
        control: LearnTarget,
    ) -> Result<(ChannelTarget, AutomationTarget), String> {
        let (channel, target) = self
            .learn_parameter(control)
            .ok_or("A modulator moves knobs and faders only. Click a knob.")?;
        self.check_modulation_target(channel, target)?;
        Ok((channel, target))
    }

    /// Add an LFO that moves the parameter of `control` with the amount
    /// [`MAP_AMOUNT`], in one undo step. Give the LFO.
    ///
    /// The LFO goes after the device of the parameter or after the instrument,
    /// so the knob keeps its place in the window. It also goes after the other
    /// modulators, so they keep their names and colors.
    ///
    /// # Errors
    ///
    /// Gives a message if no modulator can move the parameter.
    pub fn add_lfo_on(&mut self, control: LearnTarget) -> Result<DeviceId, String> {
        let (channel, target) = self.modulation_target(control)?;
        let kind = sounder_engine::DeviceKind::Lfo;
        let (kind, params, plugin) = self.device_model(&super::DeviceChoice::Builtin(kind))?;
        let devices = self.project.devices(channel).unwrap_or_default();
        // The place after the last device that must stay before the LFO.
        let after = |before: &dyn Fn(&DeviceModel) -> bool| {
            devices.iter().rposition(before).map_or(0, |last| last + 1)
        };
        let owner = match target {
            AutomationTarget::Device(id, _) => {
                after(&|d| find_device(std::slice::from_ref(d), id).is_some())
            }
            _ => 0,
        };
        let position = owner.max(after(&|d| d.kind.is_midi() || d.kind.is_modulator()));
        self.checkpoint("New LFO on a knob", None);
        let lfo = self
            .project
            .insert_device(channel, Some(position), kind, params, plugin)
            .ok_or_else(|| format!("Channel {channel} is gone. Select another track."))?;
        self.project.set_modulation(lfo, target, Some(MAP_AMOUNT))?;
        self.rebuild_graph();
        Ok(lfo)
    }

    /// Set the amount of a target of a modulator: add the target, change its
    /// amount, or remove it (`None`). A drag of the amount is one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the device is not a modulator at the top level of
    /// a chain, if the target is not a parameter of its channel, or if the
    /// amount is not a finite number.
    pub fn set_modulation(
        &mut self,
        device: DeviceId,
        target: AutomationTarget,
        amount: Option<f32>,
    ) -> Result<(), String> {
        let channel = self.modulator_channel(device)?;
        let exists = self
            .project
            .device(device)
            .is_some_and(|d| d.modulation.iter().any(|m| m.target == target));
        let label = match amount {
            Some(amount) => {
                if !amount.is_finite() {
                    return Err("The amount is not a number. Give a value from -1 to 1.".into());
                }
                self.check_modulation_target(channel, target)?;
                if exists {
                    "Modulation amount"
                } else {
                    "Add modulation"
                }
            }
            None if exists => "Remove modulation",
            None => return Ok(()),
        };
        let merge = format!("modulation {device} {target}");
        let merge = (amount.is_some() && exists).then_some(merge.as_str());
        self.checkpoint(label, merge);
        self.project.set_modulation(device, target, amount)?;
        self.rebuild_graph();
        Ok(())
    }

    /// Give the channel of a modulator at the top level of a chain.
    fn modulator_channel(&self, device: DeviceId) -> Result<ChannelTarget, String> {
        let model = self
            .project
            .device(device)
            .ok_or_else(|| format!("Device {device} is gone. Select another device."))?;
        if !model.kind.is_modulator() {
            return Err(format!(
                "{} is not a modulator. Select an LFO or another modulator.",
                model.name()
            ));
        }
        let channel = self
            .project
            .device_channel(device)
            .ok_or_else(|| format!("Device {device} is gone. Select another device."))?;
        let top = self
            .project
            .devices(channel)
            .is_some_and(|list| list.iter().any(|d| d.id == device));
        if !top {
            return Err(
                "A modulator in a rack chain does not run. Move it out of the rack.".into(),
            );
        }
        Ok(channel)
    }

    /// Check that a target is a parameter of `channel` that a modulator can move.
    fn check_modulation_target(
        &self,
        channel: ChannelTarget,
        target: AutomationTarget,
    ) -> Result<(), String> {
        if matches!(
            target,
            AutomationTarget::Mute | AutomationTarget::Crossfader
        ) {
            return Err(format!(
                "A modulator cannot move the {target}. Select a knob or a fader."
            ));
        }
        if matches!(channel, ChannelTarget::Return(_) | ChannelTarget::Master)
            && matches!(
                target,
                AutomationTarget::Send(_) | AutomationTarget::Instrument(_)
            )
        {
            return Err(format!("The {channel} has no {target}."));
        }
        if self.target_info(channel, target).is_none() {
            return Err(format!(
                "{target} is not a parameter of the {channel}. Select a knob of the channel."
            ));
        }
        Ok(())
    }

    /// Give the parameters that a modulator can move and that it does not move
    /// yet, in groups: the mixer, the instrument, then each device.
    pub fn modulation_groups(&self, device: DeviceId) -> Vec<TargetGroup> {
        /// The part of a channel that a target belongs to.
        #[derive(PartialEq)]
        enum Part {
            Mixer,
            Instrument,
            Device(DeviceId),
        }
        let mut last = None;
        let mut groups: Vec<TargetGroup> = Vec::new();
        for info in self.modulation_choices(device) {
            let part = match info.target {
                AutomationTarget::Device(id, _) => Part::Device(id),
                AutomationTarget::Instrument(_) => Part::Instrument,
                _ => Part::Mixer,
            };
            let name = match info.scale {
                ValueScale::Param(param) => param.name.to_owned(),
                _ => info.name.clone(),
            };
            if last.as_ref() != Some(&part) {
                let group = match part {
                    Part::Mixer => "Mixer".to_owned(),
                    Part::Device(id) => self.device_label(id),
                    // `Supernova: Cutoff` without the parameter.
                    Part::Instrument => info
                        .name
                        .strip_suffix(name.as_str())
                        .map_or("Instrument", |group| group.trim_end_matches(": "))
                        .to_owned(),
                };
                groups.push(TargetGroup {
                    name: group,
                    targets: Vec::new(),
                });
                last = Some(part);
            }
            if let Some(group) = groups.last_mut() {
                group.targets.push((info.target, name));
            }
        }
        groups
    }

    /// Give the parameters that a modulator can move and that it does not move yet.
    pub fn modulation_choices(&self, device: DeviceId) -> Vec<TargetInfo> {
        let Ok(channel) = self.modulator_channel(device) else {
            return Vec::new();
        };
        let used: Vec<AutomationTarget> = self
            .project
            .device(device)
            .map(|d| d.modulation.iter().map(|m| m.target).collect())
            .unwrap_or_default();
        self.automation_targets(channel)
            .into_iter()
            .filter(|info| !used.contains(&info.target))
            .filter(|info| self.check_modulation_target(channel, info.target).is_ok())
            .collect()
    }

    /// Give the name of a target of a modulator for people, for example
    /// `Filter 2: Cutoff`, or `None` if the channel does not have it (for
    /// example a removed device).
    pub fn modulation_target_name(
        &self,
        device: DeviceId,
        target: AutomationTarget,
    ) -> Option<String> {
        let channel = self.project.device_channel(device)?;
        let info = self.target_info(channel, target)?;
        Some(match (target, info.scale) {
            (AutomationTarget::Device(id, _), ValueScale::Param(param)) => {
                format!("{}: {}", self.device_label(id), param.name)
            }
            _ => info.name,
        })
    }

    /// Give the last output of a modulator from the engine, or `None`
    /// before the first report.
    pub fn modulator_output(&self, device: DeviceId) -> Option<f32> {
        self.device_status(device)
            .map(|status| status.display)
            .filter(|value| value.is_finite())
    }

    /// Give the modulations of the parameter of a control (its MIDI learn
    /// target), in the order of the devices.
    pub fn modulations_on(&self, control: LearnTarget) -> Vec<ModulationView> {
        let Some((channel, target)) = self.learn_parameter(control) else {
            return Vec::new();
        };
        let Some(devices) = self.project.devices(channel) else {
            return Vec::new();
        };
        devices
            .iter()
            .filter(|d| d.kind.is_modulator())
            .flat_map(|d| {
                d.modulation
                    .iter()
                    .filter(|m| m.target == target)
                    .map(|m| ModulationView {
                        source: d.id,
                        target,
                        amount: m.amount,
                        output: self.modulator_output(d.id).unwrap_or(0.0),
                        bipolar: is_bipolar(d),
                    })
            })
            .collect()
    }

    /// Give the channel and the target of the parameter of a control, or
    /// `None` for a control that is not a parameter (a launch button).
    pub fn learn_parameter(
        &self,
        control: LearnTarget,
    ) -> Option<(ChannelTarget, AutomationTarget)> {
        match control {
            LearnTarget::Volume(channel) => Some((channel, AutomationTarget::Volume)),
            LearnTarget::Pan(channel) => Some((channel, AutomationTarget::Pan)),
            LearnTarget::Send(track, ret) => {
                Some((ChannelTarget::Track(track), AutomationTarget::Send(ret)))
            }
            LearnTarget::Instrument(track, index) => Some((
                ChannelTarget::Track(track),
                AutomationTarget::Instrument(index),
            )),
            LearnTarget::Device(id, index) => Some((
                self.project.device_channel(id)?,
                AutomationTarget::Device(id, index),
            )),
            _ => None,
        }
    }

    /// The modulator that waits in the map mode for a click on a knob, or `None`.
    pub fn modulation_mapping(&self) -> Option<DeviceId> {
        self.modulation_map
    }

    /// Give the modulator in the map mode and the target that a click on
    /// `control` makes, or `None` if the modulator cannot move the control.
    pub fn mapping_target(&self, control: LearnTarget) -> Option<(DeviceId, AutomationTarget)> {
        let device = self.modulation_map?;
        let (channel, target) = self.modulation_target(control).ok()?;
        (self.project.device_channel(device) == Some(channel)).then_some((device, target))
    }

    /// Start the map mode for a modulator, or end it (`None`).
    pub fn set_modulation_mapping(&mut self, device: Option<DeviceId>) {
        self.modulation_map = device.filter(|id| self.modulator_channel(*id).is_ok());
    }

    /// Make the parameter of a control a target of the modulator that waits
    /// in the map mode, with the amount [`MAP_AMOUNT`]. The map mode ends.
    ///
    /// # Errors
    ///
    /// Gives a message if no modulator waits, or the control is not a
    /// parameter of the channel of the modulator.
    pub fn map_modulation(&mut self, control: LearnTarget) -> Result<String, String> {
        let device = self
            .modulation_map
            .take()
            .ok_or("No modulator waits for a knob. Click Map on a modulator first.")?;
        let (channel, target) = self.modulation_target(control)?;
        if self.project.device_channel(device) != Some(channel) {
            return Err(
                "A modulator moves only knobs of its own track. Click another knob.".into(),
            );
        }
        if self
            .project
            .device(device)
            .is_some_and(|d| d.modulation.iter().any(|m| m.target == target))
        {
            return Err(
                "The modulator moves this parameter already. Click the ring of its knob.".into(),
            );
        }
        self.set_modulation(device, target, Some(MAP_AMOUNT))?;
        let name = self
            .modulation_target_name(device, target)
            .unwrap_or_else(|| target.to_string());
        Ok(format!("The modulator moves {name}."))
    }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::param::defaults;
    use sounder_engine::{DeviceKind, TrackId, device_params};

    use super::*;
    use crate::controller::{DeviceChoice, NewTrack, offline_controller};

    fn device(c: &mut Controller, track: TrackId, kind: DeviceKind) -> DeviceId {
        c.insert_device(
            ChannelTarget::Track(track),
            None,
            &DeviceChoice::Builtin(kind),
        )
        .unwrap()
    }

    /// Give the choice of a MIDI track with the built-in synth.
    fn midi_synth() -> NewTrack {
        use crate::controller::InstrumentChoice;
        NewTrack::Midi(Some(InstrumentChoice::Builtin(
            sounder_engine::InstrumentKind::Synth2,
        )))
    }

    /// Make a controller with an audio track with a filter and an LFO.
    fn with_lfo() -> (Controller, TrackId, DeviceId, DeviceId) {
        let mut c = offline_controller();
        c.new_project();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let filter = device(&mut c, track, DeviceKind::Filter);
        let lfo = device(&mut c, track, DeviceKind::Lfo);
        (c, track, filter, lfo)
    }

    #[test]
    fn a_target_is_one_undo_step_and_a_drag_of_its_amount_is_one_more() {
        let (mut c, _, filter, lfo) = with_lfo();
        let cutoff = AutomationTarget::Device(filter, 0);
        let steps = c.history_labels().0.len();
        c.set_modulation(lfo, cutoff, Some(0.5)).unwrap();
        for amount in [0.4, 0.3, -0.2] {
            c.set_modulation(lfo, cutoff, Some(amount)).unwrap();
        }
        assert_eq!(c.history_labels().0.len(), steps + 2);
        let model = c.project().device(lfo).unwrap();
        assert_eq!(model.modulation[0].amount, -0.2);
        c.undo().unwrap();
        assert_eq!(c.project().device(lfo).unwrap().modulation[0].amount, 0.5);
        c.undo().unwrap();
        assert!(c.project().device(lfo).unwrap().modulation.is_empty());
    }

    #[test]
    fn targets_must_be_knobs_of_the_same_channel() {
        let (mut c, _, filter, lfo) = with_lfo();
        let other = c.add_track(NewTrack::Audio, None).unwrap();
        let eq = device(&mut c, other, DeviceKind::Eq);
        assert!(
            c.set_modulation(lfo, AutomationTarget::Device(eq, 0), Some(0.5))
                .is_err()
        );
        assert!(
            c.set_modulation(lfo, AutomationTarget::Mute, Some(0.5))
                .is_err()
        );
        assert!(
            c.set_modulation(lfo, AutomationTarget::Volume, Some(f32::NAN))
                .is_err()
        );
        assert!(
            c.set_modulation(filter, AutomationTarget::Volume, Some(0.5))
                .is_err()
        );
        let choices = c.modulation_choices(lfo);
        assert!(choices.iter().any(|i| i.target == AutomationTarget::Volume));
        assert!(choices.iter().all(|i| i.target != AutomationTarget::Mute));
        c.set_modulation(lfo, AutomationTarget::Volume, Some(0.5))
            .unwrap();
        assert!(
            !c.modulation_choices(lfo)
                .iter()
                .any(|i| i.target == AutomationTarget::Volume)
        );
    }

    #[test]
    fn the_map_mode_connects_the_clicked_knob_and_ends() {
        let (mut c, track, filter, lfo) = with_lfo();
        assert!(c.map_modulation(LearnTarget::Device(filter, 0)).is_err());
        c.set_modulation_mapping(Some(lfo));
        assert_eq!(c.modulation_mapping(), Some(lfo));
        c.map_modulation(LearnTarget::Device(filter, 0)).unwrap();
        assert_eq!(c.modulation_mapping(), None);
        let views = c.modulations_on(LearnTarget::Device(filter, 0));
        assert_eq!(views.len(), 1);
        assert_eq!((views[0].source, views[0].amount), (lfo, MAP_AMOUNT));
        c.set_modulation_mapping(Some(lfo));
        c.map_modulation(LearnTarget::Volume(ChannelTarget::Track(track)))
            .unwrap();
        assert_eq!(c.project().device(lfo).unwrap().modulation.len(), 2);
        // An EQ is not a modulator: no map mode.
        c.set_modulation_mapping(Some(filter));
        assert_eq!(c.modulation_mapping(), None);
    }

    /// M-4: the LFO and its target are one undo step. The LFO goes after the
    /// device of the knob and after the other modulators.
    #[test]
    fn a_new_lfo_on_a_knob_is_one_undo_step() {
        let mut c = offline_controller();
        c.new_project();
        let track = c.add_track(midi_synth(), None).unwrap();
        let channel = ChannelTarget::Track(track);
        let arp = device(&mut c, track, DeviceKind::Arpeggiator);
        let filter = device(&mut c, track, DeviceKind::Filter);
        let eq = device(&mut c, track, DeviceKind::Eq);
        let chain = |c: &Controller| -> Vec<DeviceId> {
            let devices = c.project().devices(channel).unwrap();
            devices.iter().map(|d| d.id).collect()
        };
        let steps = c.history_labels().0.len();
        let next = c.project().next_device_id();
        let lfo = c.add_lfo_on(LearnTarget::Device(filter, 0)).unwrap();
        assert_eq!(lfo, next);
        assert_eq!(chain(&c), [arp, filter, lfo, eq]);
        let views = c.modulations_on(LearnTarget::Device(filter, 0));
        assert_eq!((views[0].source, views[0].amount), (lfo, MAP_AMOUNT));
        assert_eq!(c.history_labels().0.len(), steps + 1);
        c.undo().unwrap();
        assert_eq!(chain(&c), [arp, filter, eq]);
        c.redo().unwrap();
        assert_eq!(c.modulations_on(LearnTarget::Device(filter, 0)).len(), 1);

        let second = c.add_lfo_on(LearnTarget::Instrument(track, 0)).unwrap();
        assert_eq!(chain(&c), [arp, filter, lfo, second, eq]);
        assert_eq!(c.device_label(lfo), "LFO");
        assert_eq!(c.device_label(second), "LFO 2");
        let third = c.add_lfo_on(LearnTarget::Device(arp, 0)).unwrap();
        assert_eq!(chain(&c), [arp, filter, lfo, second, third, eq]);
        // The mute is not a knob: no device and no undo step.
        let steps = c.history_labels().0.len();
        assert!(c.add_lfo_on(LearnTarget::Mute(channel)).is_err());
        assert_eq!(c.history_labels().0.len(), steps);
    }

    /// M-7: equal devices of a chain get numbers in the order of the chain.
    #[test]
    fn equal_devices_have_numbers_in_their_names() {
        let (mut c, track, filter, lfo) = with_lfo();
        let second = device(&mut c, track, DeviceKind::Lfo);
        let steps = device(&mut c, track, DeviceKind::StepModulator);
        assert_eq!(c.device_label(filter), "Filter");
        assert_eq!(c.device_label(lfo), "LFO");
        assert_eq!(c.device_label(second), "LFO 2");
        assert_eq!(
            [filter, lfo, second, steps].map(|id| c.modulator_position(id)),
            [None, Some(0), Some(1), Some(2)]
        );
        let other = device(&mut c, track, DeviceKind::Filter);
        assert_eq!(
            c.modulation_target_name(lfo, AutomationTarget::Device(other, 0)),
            Some(format!(
                "Filter 2: {}",
                device_params(DeviceKind::Filter)[0].name
            ))
        );
        c.remove_device(lfo).unwrap();
        assert_eq!(c.device_label(second), "LFO");
    }

    /// M-6: the targets are in groups, and a group names its device.
    #[test]
    fn the_target_choices_are_in_groups() {
        let mut c = offline_controller();
        c.new_project();
        let track = c.add_track(midi_synth(), None).unwrap();
        device(&mut c, track, DeviceKind::Filter);
        let second = device(&mut c, track, DeviceKind::Filter);
        let lfo = device(&mut c, track, DeviceKind::Lfo);
        let groups = c.modulation_groups(lfo);
        let instrument = c.project().track(track).unwrap().instrument.as_ref();
        let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Mixer",
                instrument.unwrap().name(),
                "Filter",
                "Filter 2",
                "LFO"
            ]
        );
        assert_eq!(
            groups[0].targets[0],
            (AutomationTarget::Volume, "Volume".into())
        );
        let cutoff = device_params(DeviceKind::Filter)[0].name;
        assert_eq!(
            groups[3].targets[0],
            (AutomationTarget::Device(second, 0), cutoff.to_owned())
        );
        let count: usize = groups.iter().map(|g| g.targets.len()).sum();
        assert_eq!(count, c.modulation_choices(lfo).len());
    }

    #[test]
    fn modulation_keeps_the_knob_values_and_the_saved_mark() {
        let (mut c, _, filter, lfo) = with_lfo();
        c.set_modulation(lfo, AutomationTarget::Device(filter, 0), Some(0.5))
            .unwrap();
        c.set_project_file(None);
        let knob = c.project().device(filter).unwrap().params.clone();
        for _ in 0..20 {
            c.tick();
        }
        assert_eq!(c.project().device(filter).unwrap().params, knob);
        assert!(!c.is_dirty(), "the modulation does not change the project");
        let params = defaults(device_params(DeviceKind::Filter));
        assert_eq!(knob, params);
    }
}
