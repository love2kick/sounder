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
//! of [`Controller::start_amount`]. The polarity of a target is in
//! [`super::modulation_route`].

use sounder_engine::DeviceId;
use sounder_model::rack::find_device;
use sounder_model::{AutomationTarget, ChannelTarget, DeviceModel, LearnTarget};

use super::Controller;
use super::automation_groups::AutomationGroup;

/// The amount of a new target (see [`Controller::start_amount`]).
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
    /// The last output of the modulator from the engine with the polarity of the target, or
    /// 0 before the first report.
    pub output: f32,
    /// Tells if the output goes from -1 to 1 (both directions). Else it goes from 0 to 1.
    pub bipolar: bool,
    /// Tells if the modulator is on.
    pub on: bool,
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

impl Controller {
    /// Give the name of a device for people: the name of its kind or its plugin.
    /// From the second device with the same name on the channel, a number
    /// follows: `Filter`, `Filter 2`. The devices of the chain come first, then the
    /// devices in its rack chains. A device in a pad chain has no number.
    /// A modulator always has its own number, which stays: `LFO 1`
    /// (see [`sounder_model::ModulatorMark`]). A Sounder Patch in a rack chain
    /// has the name of its chain: `Sounder Patch (Chain 2)`.
    pub fn device_label(&self, device: DeviceId) -> String {
        let Some(model) = self.project.device(device) else {
            let patch = self.chain_patch_label(device);
            return patch.unwrap_or_else(|| "Device".to_owned());
        };
        let name = model.name();
        let channel = self.project.device_channel(device);
        let list = channel
            .map(|c| self.numbered_devices(c))
            .unwrap_or_default();
        let position = list.iter().position(|d| d.id == device).unwrap_or(0);
        let before = list[..position].iter().filter(|d| d.name() == name).count();
        match before {
            0 => name.into_owned(),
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
            .ok_or("A modulator moves the controls of devices and faders only. Click a knob.")?;
        self.check_modulation_target(channel, target)?;
        Ok((channel, target))
    }

    /// Add an LFO that moves the parameter of `control` with the amount of
    /// [`Self::start_amount`], in one undo step. Give the LFO.
    ///
    /// The LFO goes after the device of the parameter or after the instrument,
    /// so the knob keeps its place in the window. It also goes after the other
    /// modulators.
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
        let amount = self.start_amount(channel, target);
        self.project.set_modulation(lfo, target, Some(amount))?;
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
        let before = self
            .project
            .device(device)
            .and_then(|d| d.modulation.iter().find(|m| m.target == target))
            .map(|m| m.amount);
        let exists = before.is_some();
        let label = match amount {
            Some(amount) => {
                if !amount.is_finite() {
                    return Err("The amount is not a number. Give a value from -1 to 1.".into());
                }
                if exists {
                    "Modulation amount"
                } else {
                    self.check_modulation_target(channel, target)?;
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
        // The graph has no node for an amount of 0.
        let in_graph = |amount: Option<f32>| amount.is_some_and(|amount| amount != 0.0);
        if in_graph(before) && in_graph(amount) {
            self.send_modulation(device, target);
        } else {
            self.rebuild_graph();
        }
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
        if let Some(reason) = self.modulation_block(target) {
            return Err(reason.to_owned());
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
            let in_channel = matches!(target, AutomationTarget::Device(id, _)
                if self.project.device_channel(id) == Some(channel));
            return Err(if in_channel {
                "The device is in the chain of a drum pad: the modulators of the track do not \
                 reach it."
                    .to_owned()
            } else {
                format!(
                    "{target} is not a parameter of the {channel}. Select a knob of the channel."
                )
            });
        }
        Ok(())
    }

    /// Give the parameters that a modulator can move and that it does not move
    /// yet, in the groups of [`Self::automation_groups`].
    pub fn modulation_groups(&self, device: DeviceId) -> Vec<AutomationGroup> {
        let Ok(channel) = self.modulator_channel(device) else {
            return Vec::new();
        };
        let model = self.project.device(device);
        let used = model.map_or(&[][..], |d| &d.modulation);
        let mut groups = self.automation_groups(channel);
        for group in &mut groups {
            group.params.retain(|param| {
                used.iter().all(|m| m.target != param.target)
                    && self.check_modulation_target(channel, param.target).is_ok()
            });
        }
        groups.retain(|group| !group.params.is_empty());
        groups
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
        Some(self.target_info(channel, target)?.name())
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
                let routes = d.modulation.iter().filter(|m| m.target == target);
                routes.map(|m| self.modulation_view(d, m))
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
            LearnTarget::Mute(channel) => Some((channel, AutomationTarget::Mute)),
            LearnTarget::Crossfader => Some((ChannelTarget::Master, AutomationTarget::Crossfader)),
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
    /// in the map mode, with the amount of [`Self::start_amount`]. The map mode ends.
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
        let amount = self.start_amount(channel, target);
        self.set_modulation(device, target, Some(amount))?;
        let name = self
            .modulation_target_name(device, target)
            .unwrap_or_else(|| "the parameter".to_owned());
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
        let offers = |c: &Controller, target| {
            let groups = c.modulation_groups(lfo);
            let mut params = groups.iter().flat_map(|g| &g.params);
            params.any(|p| p.target == target)
        };
        assert!(offers(&c, AutomationTarget::Volume));
        assert!(!offers(&c, AutomationTarget::Mute));
        c.set_modulation(lfo, AutomationTarget::Volume, Some(0.5))
            .unwrap();
        assert!(!offers(&c, AutomationTarget::Volume));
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
        assert_eq!(c.device_label(lfo), "LFO 1");
        assert_eq!(c.device_label(second), "LFO 2");
        // The mute is not a knob, and an arpeggiator is before the instrument: no
        // device and no undo step.
        let steps = c.history_labels().0.len();
        let error = c.add_lfo_on(LearnTarget::Device(arp, 0)).unwrap_err();
        assert!(error.contains("notes"), "{error}");
        assert!(c.add_lfo_on(LearnTarget::Mute(channel)).is_err());
        assert_eq!(c.history_labels().0.len(), steps);
    }

    /// M-7: equal devices of a chain get numbers in the order of the chain.
    #[test]
    fn equal_devices_have_numbers_in_their_names() {
        let (mut c, track, filter, lfo) = with_lfo();
        let other = device(&mut c, track, DeviceKind::Filter);
        assert_eq!(c.device_label(filter), "Filter");
        assert_eq!(c.device_label(other), "Filter 2");
        assert_eq!(
            c.modulation_target_name(lfo, AutomationTarget::Device(other, 0)),
            Some(format!(
                "Filter 2: {}",
                device_params(DeviceKind::Filter)[0].name
            ))
        );
    }

    /// RP-9: the number of a modulator stays when another one moves or goes away.
    #[test]
    fn modulators_keep_their_names() {
        let (mut c, track, _, first) = with_lfo();
        let channel = ChannelTarget::Track(track);
        assert_eq!(c.device_label(first), "LFO 1", "alone in the chain");
        let second = device(&mut c, track, DeviceKind::Lfo);
        let steps = device(&mut c, track, DeviceKind::StepModulator);
        let names = |c: &Controller, ids: &[DeviceId]| -> Vec<String> {
            ids.iter().map(|id| c.device_label(*id)).collect()
        };
        let all = [first, second, steps];
        let expected = ["LFO 1", "LFO 2", "Step modulator 1"];
        assert_eq!(names(&c, &all), expected);
        c.move_device(second, 0).unwrap();
        assert_eq!(names(&c, &all), expected, "after a move");
        c.remove_device(first).unwrap();
        assert_eq!(names(&c, &all[1..]), expected[1..], "after a removal");
        let place = AutomationTarget::Device(second, 0);
        assert!(
            c.target_label(channel, place).name().starts_with("LFO 2: "),
            "the lane"
        );

        // The next LFO takes the free number, and an undo gives the names back.
        let next = device(&mut c, track, DeviceKind::Lfo);
        assert_eq!(c.device_label(next), "LFO 1");
        c.undo().unwrap();
        c.undo().unwrap();
        assert_eq!(names(&c, &all), expected, "after the undo of the removal");

        // A copy gets a new name in its channel. In another channel it keeps its name.
        let copy = c.duplicate_device(second).unwrap();
        assert_eq!(c.device_label(copy), "LFO 3");
        assert_eq!(names(&c, &all), expected);
        let twin = c.duplicate_track(track).unwrap();
        let labels = |c: &Controller, track| -> Vec<String> {
            let ids: Vec<DeviceId> = c.modulators(ChannelTarget::Track(track)).collect();
            names(c, &ids)
        };
        assert_eq!(labels(&c, twin), labels(&c, track));
        let other = c.add_track(NewTrack::Audio, None).unwrap();
        device(&mut c, other, DeviceKind::RandomModulator);
        let away = c
            .move_device_to(copy, ChannelTarget::Track(other), None, true)
            .unwrap();
        assert_eq!(c.device_label(away), "LFO 3", "its number is free there");
        let away = c
            .move_device_to(first, ChannelTarget::Track(other), None, true)
            .unwrap();
        assert_eq!(c.device_label(away), "LFO 1", "only its color is taken");

        // A cut and a paste, and a move into a rack chain and out of it, keep the name.
        c.cut_device(second).unwrap();
        let second = c.paste_device(channel, None).unwrap();
        assert_eq!(c.device_label(second), "LFO 2");
        let rack = c.group_into_rack(second).unwrap();
        assert_eq!(c.device_label(second), "LFO 2", "in a rack");
        let chain = sounder_model::ChainRef::Rack(rack, 0);
        let nested = c
            .insert_chain_device(chain, None, &DeviceChoice::Builtin(DeviceKind::Lfo))
            .unwrap();
        assert_eq!(c.device_label(nested), "LFO 4", "one count for the channel");
        let out = c
            .move_device_to_chain(
                second,
                sounder_model::ChainRef::Channel(channel),
                Some(0),
                false,
            )
            .unwrap();
        assert_eq!(c.device_label(out), "LFO 2");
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
                "LFO 1"
            ]
        );
        let first = |group: usize| {
            (
                groups[group].params[0].target,
                &*groups[group].params[0].name,
            )
        };
        assert_eq!(first(0), (AutomationTarget::Volume, "Volume"));
        let cutoff = device_params(DeviceKind::Filter)[0].name;
        assert_eq!(first(3), (AutomationTarget::Device(second, 0), cutoff));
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
