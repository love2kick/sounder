//! The parameters of a channel that automation can change, in groups: the
//! mixer, the instrument and each device, also the devices in rack chains.
//!
//! The chooser of "Add automation" and the target menu of the modulators use
//! the same groups. A group marks its usual parameters (see
//! [`super::usual_params`]) and the parameters that have a lane.
//!
//! The controller also knows the parameter of each channel that the user
//! moved last ([`Controller::last_moved`]): this is most often the parameter
//! that the user wants to automate.

use std::borrow::Cow;

use sounder_dsp::ParamInfo;
use sounder_engine::{
    ChannelTarget, DeviceId, InstrumentKind, idle_param, instrument_model_params,
    instrument_params, model_params, param_changes_latency,
};
use sounder_model::automation::lane;
use sounder_model::rack::{MACROS, RackModel};
use sounder_model::{
    AutomationOwner, AutomationTarget, ChainInstrument, DeviceModel, InstrumentModel, LearnTarget,
    PluginRef,
};

use super::usual_params::{self, USUAL_MAX};
use super::{Controller, ValueScale};

/// The part of a channel that a parameter belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelPart {
    /// The volume, the pan, the mute, the sends and the crossfader.
    Mixer,
    /// The instrument of the track.
    Instrument,
    /// A device of the chain or of a rack chain.
    Device(DeviceId),
}

/// The name of an automation target for people, in two parts. It has no ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetLabel {
    /// The name of the device or the instrument, for example `Filter 2`, or
    /// `None` for a control of the mixer.
    pub device: Option<String>,
    /// The name of the parameter, for example `Cutoff`.
    pub param: Cow<'static, str>,
}

impl TargetLabel {
    /// Give the name of the part: the device, the instrument or `Mixer`.
    pub fn part(&self) -> &str {
        self.device.as_deref().unwrap_or(MIXER)
    }

    /// Give the full name, for example `Filter 2: Cutoff` or `Volume`.
    pub fn name(&self) -> String {
        match &self.device {
            Some(device) => format!("{device}: {}", self.param),
            None => self.param.to_string(),
        }
    }
}

/// The name of the part with the volume, the pan, the mute and the sends.
const MIXER: &str = "Mixer";

/// The mark of a parameter that people automate often.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usual {
    /// The place in the usual parameters of the device, from 0.
    pub rank: usize,
    /// A plain word for a beginner, for example `brightness`, or an empty text.
    pub word: &'static str,
}

/// One parameter that automation can change.
#[derive(Debug, Clone, PartialEq)]
pub struct AutomationParam {
    /// The parameter.
    pub target: AutomationTarget,
    /// The name in its group, for example `Cutoff`.
    pub name: Cow<'static, str>,
    /// The section of the device, for example `Filter`, or an empty text.
    pub section: &'static str,
    /// The mark of a usual parameter, or `None`.
    pub usual: Option<Usual>,
    /// The value scale.
    pub scale: ValueScale,
    /// Tells if the arrangement has a lane for the parameter.
    pub has_lane: bool,
}

/// The parameters of one part of a channel.
#[derive(Debug, Clone, PartialEq)]
pub struct AutomationGroup {
    /// The part.
    pub part: ChannelPart,
    /// The name for people, for example `Mixer` or `Filter 2`.
    pub name: String,
    /// The rack chains around a device, for example `Audio rack › Chain 1`, or `None`.
    pub place: Option<String>,
    /// The parameters in the order of the device.
    pub params: Vec<AutomationParam>,
}

impl Controller {
    /// Give all parameters of a channel that automation can change, in groups:
    /// the mixer, the instrument, then each device. A device in a rack chain
    /// follows its rack.
    ///
    /// The drum pad chains are not in the list: they cannot have a lane. The
    /// parameters of a part that a device does not have now are not in the list
    /// too, for example of band 4 of a distortion with 2 bands (see
    /// [`Self::is_idle`]).
    pub fn automation_groups(&self, channel: impl Into<ChannelTarget>) -> Vec<AutomationGroup> {
        let channel = channel.into();
        let Some(devices) = self.project.devices(channel) else {
            return Vec::new();
        };
        let owner = AutomationOwner::of_channel(channel);
        let lanes = self.project.lanes(owner).unwrap_or_default();
        let has_lane = |target| lane(lanes, target).is_some();
        let mut groups = vec![self.mixer_group(channel, &has_lane)];
        let track = match channel {
            ChannelTarget::Track(id) => self.project.track(id),
            _ => None,
        };
        if let Some(instrument) = track.and_then(|t| t.instrument.as_ref()) {
            groups.push(instrument_group(instrument, &has_lane));
            if let Some(rack) = &instrument.rack {
                self.chain_groups(rack, instrument.name(), &has_lane, &mut groups);
            }
        }
        for device in devices {
            self.device_groups(device, None, &has_lane, &mut groups);
        }
        groups.retain(|group| !group.params.is_empty());
        groups
    }

    /// Give the group of the mixer of a channel.
    fn mixer_group(
        &self,
        channel: ChannelTarget,
        has_lane: &impl Fn(AutomationTarget) -> bool,
    ) -> AutomationGroup {
        let mut targets: Vec<(AutomationTarget, Cow<'static, str>)> = vec![
            (AutomationTarget::Volume, "Volume".into()),
            (AutomationTarget::Pan, "Pan".into()),
            (AutomationTarget::Mute, "Mute".into()),
        ];
        match channel {
            ChannelTarget::Master => {
                targets.push((AutomationTarget::Crossfader, "Crossfader".into()));
            }
            ChannelTarget::Track(_) => targets.extend(self.project.returns().iter().map(|r| {
                let name = format!("Send to {}", r.name);
                (AutomationTarget::Send(r.id), name.into())
            })),
            ChannelTarget::Return(_) => {}
        }
        let params = targets.into_iter().enumerate();
        AutomationGroup {
            part: ChannelPart::Mixer,
            name: MIXER.to_owned(),
            place: None,
            params: params
                .map(|(rank, (target, name))| AutomationParam {
                    target,
                    name,
                    section: "",
                    usual: Some(Usual { rank, word: "" }),
                    scale: match target {
                        AutomationTarget::Pan | AutomationTarget::Crossfader => ValueScale::Pan,
                        AutomationTarget::Mute => ValueScale::Toggle,
                        _ => ValueScale::Gain,
                    },
                    has_lane: has_lane(target),
                })
                .collect(),
        }
    }

    /// Add the group of `device` in the rack chain `place`, and the groups of
    /// the devices in its own chains.
    fn device_groups(
        &self,
        device: &DeviceModel,
        place: Option<&str>,
        has_lane: &impl Fn(AutomationTarget) -> bool,
        groups: &mut Vec<AutomationGroup>,
    ) {
        let infos = model_params(device);
        let names = own_names(device.rack.as_deref(), device.patch.as_deref());
        let usual = usual_marks(
            infos,
            usual_params::device(device.kind),
            device.plugin.as_ref(),
        );
        let params = infos.iter().enumerate();
        let name = self.device_label(device.id);
        groups.push(AutomationGroup {
            part: ChannelPart::Device(device.id),
            place: place.map(str::to_owned),
            params: params
                .filter(|(index, _)| !param_changes_latency(device.kind, *index))
                .filter(|(index, _)| !self.is_idle(device, *index))
                .map(|(index, info)| {
                    let target = AutomationTarget::Device(device.id, index);
                    AutomationParam {
                        target,
                        name: names(index).unwrap_or(info.name.into()),
                        section: info.group,
                        usual: usual_at(&usual, index),
                        scale: ValueScale::Param(info),
                        has_lane: has_lane(target),
                    }
                })
                .collect(),
            name: name.clone(),
        });
        if let Some(rack) = &device.rack {
            let place = place.map_or_else(|| name.clone(), |place| format!("{place} › {name}"));
            self.chain_groups(rack, &place, has_lane, groups);
        }
    }

    /// Tell if a parameter belongs to a part that the device does not have now
    /// ([`idle_param`]), and nothing controls the parameter or the switch of
    /// the part. A lane on the switch can start the part while the song plays.
    fn is_idle(&self, device: &DeviceModel, index: usize) -> bool {
        idle_param(device.kind, &device.params, index).is_some_and(|idle| {
            !self.is_controlled(device.id, index) && !self.is_controlled(device.id, idle.switch)
        })
    }

    /// Give the group of the Sounder Patch `id` of the rack chain `place`.
    fn chain_patch_group(
        &self,
        id: DeviceId,
        patch: &ChainInstrument,
        place: &str,
        has_lane: &impl Fn(AutomationTarget) -> bool,
    ) -> AutomationGroup {
        let infos = instrument_params(patch.kind);
        let names = own_names(None, patch.patch.as_deref());
        let usual = usual_marks(infos, usual_params::instrument(patch.kind), None);
        let params = infos.iter().enumerate();
        AutomationGroup {
            part: ChannelPart::Device(id),
            name: self.device_label(id),
            place: Some(place.to_owned()),
            params: params
                .map(|(index, info)| {
                    let target = AutomationTarget::Device(id, index);
                    AutomationParam {
                        target,
                        name: names(index).unwrap_or(info.name.into()),
                        section: info.group,
                        usual: usual_at(&usual, index),
                        scale: ValueScale::Param(info),
                        has_lane: has_lane(target),
                    }
                })
                .collect(),
        }
    }

    /// Add the groups of the patches and the devices in the chains of `rack`.
    fn chain_groups(
        &self,
        rack: &RackModel,
        place: &str,
        has_lane: &impl Fn(AutomationTarget) -> bool,
        groups: &mut Vec<AutomationGroup>,
    ) {
        for chain in &rack.chains {
            let place = format!("{place} › {}", chain.name);
            if let Some(patch) = &chain.instrument
                && let Some(id) = patch.id.filter(|_| patch.is_patch())
            {
                groups.push(self.chain_patch_group(id, patch, &place, has_lane));
            }
            for device in &chain.devices {
                self.device_groups(device, Some(&place), has_lane, groups);
            }
        }
    }

    /// Give the name of `target` of `channel` for people. A target that the channel
    /// does not have now gets a name too: the original of a frozen track names it,
    /// else it is a parameter with its number.
    pub fn target_label(&self, channel: ChannelTarget, target: AutomationTarget) -> TargetLabel {
        let mixer = |param: Cow<'static, str>| TargetLabel {
            device: None,
            param,
        };
        let track = match channel {
            ChannelTarget::Track(id) => self.project.track(id),
            _ => None,
        };
        let original = track.and_then(|t| self.project.frozen_original(t.id));
        let (device, name, index) = match target {
            AutomationTarget::Volume => return mixer("Volume".into()),
            AutomationTarget::Pan => return mixer("Pan".into()),
            AutomationTarget::Mute => return mixer("Mute".into()),
            AutomationTarget::Crossfader => return mixer("Crossfader".into()),
            AutomationTarget::Send(id) => {
                return mixer(match self.project.return_track(id) {
                    Some(ret) => format!("Send to {}", ret.name).into(),
                    None => "Send to a removed return track".into(),
                });
            }
            AutomationTarget::Device(id, index)
                if track.is_some_and(|t| t.chain_patch(id).is_some())
                    || original.is_some_and(|t| t.chain_patch(id).is_some()) =>
            {
                let live = track.and_then(|t| t.chain_patch(id));
                let patch = live.or_else(|| original?.chain_patch(id));
                let name = self.chain_instrument_label(id);
                let name = name.or_else(|| patch.map(ChainInstrument::name));
                let names = own_names(None, patch.and_then(|p| p.patch.as_deref()));
                (name.unwrap_or_default(), names(index), index)
            }
            AutomationTarget::Device(id, index) if self.chain_instrument_block(id).is_some() => {
                let info = self.device_param_list(id).and_then(|all| all.get(index));
                let name = info.map(|info| Cow::from(info.name));
                (self.device_label(id), name, index)
            }
            AutomationTarget::Device(id, index) => {
                let live = self.project.device(id);
                let model = live.or_else(|| original?.automation_device(id));
                let name = match (live, model) {
                    (Some(_), _) => self.device_label(id),
                    (None, Some(model)) => model.name().into_owned(),
                    (None, None) => "Removed device".to_owned(),
                };
                (name, model.and_then(|m| device_param_name(m, index)), index)
            }
            AutomationTarget::Instrument(index) => {
                let live = track.and_then(|t| t.instrument.as_ref());
                let model = live.or_else(|| original?.instrument.as_ref());
                let name = model.map_or("Removed instrument", InstrumentModel::name);
                let param = model.and_then(|m| {
                    let names = own_names(m.rack.as_deref(), m.patch.as_deref());
                    let info = instrument_model_params(m).get(index)?;
                    Some(names(index).unwrap_or(info.name.into()))
                });
                (name.to_owned(), param, index)
            }
        };
        TargetLabel {
            device: Some(device),
            param: name.unwrap_or_else(|| format!("Parameter {}", index + 1).into()),
        }
    }

    /// Give the name of the control with the MIDI learn target `control` for people,
    /// for example `Cutoff of Filter 2 on track 3 Bass` or `mute of 8 Hook`.
    pub fn control_name(&self, control: LearnTarget) -> String {
        let (channel, target) = match control {
            LearnTarget::Instrument(track, index) => (
                Some(ChannelTarget::Track(track)),
                AutomationTarget::Instrument(index),
            ),
            LearnTarget::Device(id, index) => (
                self.project.device_channel(id),
                AutomationTarget::Device(id, index),
            ),
            LearnTarget::Volume(channel)
            | LearnTarget::Pan(channel)
            | LearnTarget::Mute(channel)
            | LearnTarget::Solo(channel) => return self.add_name(control, channel),
            LearnTarget::LaunchSlot(track, _) => {
                return self.add_name(control, ChannelTarget::Track(track));
            }
            LearnTarget::Send(track, id) => {
                let from = format!("send of track {track}");
                let from = self.add_name(from, ChannelTarget::Track(track));
                let to = self.add_name(id, ChannelTarget::Return(id));
                return format!("{from} to {to}");
            }
            _ => return control.to_string(),
        };
        let Some(channel) = channel else {
            return "parameter of a removed device".to_owned();
        };
        let label = self.target_label(channel, target);
        let owner = AutomationOwner::of_channel(channel);
        let owner = self.add_name(owner, channel);
        format!("{} of {} on {owner}", label.param, label.part())
    }

    /// Give `text`, which ends with the number of `channel`, with the name of
    /// the track or the return after it. The master and a removed channel have only `text`.
    fn add_name(&self, text: impl std::fmt::Display, channel: ChannelTarget) -> String {
        match self.project.channel_label(channel) {
            name if channel != ChannelTarget::Master && !name.is_empty() => {
                format!("{text} {name}")
            }
            _ => text.to_string(),
        }
    }

    /// Give the parameter of a channel that the user moved last with the mouse,
    /// the keys, a MIDI controller or the window of a plugin, or `None`.
    ///
    /// Automation, agents and the load of a project do not count. A mute does
    /// not count too: people mute tracks while they listen. The project file
    /// does not keep it.
    pub fn last_moved(&self, channel: ChannelTarget) -> Option<AutomationTarget> {
        let target = *self.automation.moved.get(&channel)?;
        self.target_info(channel, target).map(|_| target)
    }

    /// Keep `target` as the parameter of `channel` that the user moved last.
    pub(super) fn note_moved(&mut self, channel: ChannelTarget, target: AutomationTarget) {
        if !self.agents.is_editing() && target != AutomationTarget::Mute {
            self.automation.moved.insert(channel, target);
        }
    }

    /// Give the channel and the target of the lane of a control, or `None`
    /// for a control that is not a parameter (a solo button, a clip).
    ///
    /// # Errors
    ///
    /// Gives the reason if the parameter cannot have a lane.
    pub fn automation_place(
        &self,
        control: LearnTarget,
    ) -> Option<Result<(ChannelTarget, AutomationTarget), &'static str>> {
        let (channel, target) = self.learn_parameter(control)?;
        if self.target_info(channel, target).is_some() {
            return Some(Ok((channel, target)));
        }
        if let AutomationTarget::Device(id, _) = target
            && let Some(reason) = self.chain_instrument_block(id)
        {
            return Some(Err(reason));
        }
        let latency = match target {
            AutomationTarget::Device(id, index) => self
                .project
                .device(id)
                .is_some_and(|device| param_changes_latency(device.kind, index)),
            _ => false,
        };
        Some(Err(if latency {
            "This knob changes the latency of the device: it cannot move while the song plays."
        } else {
            "This device is in the chain of a drum pad: these devices have no automation. Put \
             the device after the drum machine."
        }))
    }

    /// Tell if the arrangement has a lane for `target` of `channel`.
    pub fn has_automation_lane(&self, channel: ChannelTarget, target: AutomationTarget) -> bool {
        let lanes = self.project.lanes(AutomationOwner::of_channel(channel));
        lanes.is_some_and(|lanes| lane(lanes, target).is_some())
    }

    /// Give the devices of a channel in the order of their numbers: first the
    /// chain, then the devices in the rack chains.
    pub(super) fn numbered_devices(&self, channel: ChannelTarget) -> Vec<&DeviceModel> {
        /// Add the devices of all chains of `rack`, also of racks in it.
        fn chains<'a>(rack: &'a RackModel, list: &mut Vec<&'a DeviceModel>) {
            for device in rack.chains.iter().flat_map(|chain| &chain.devices) {
                list.push(device);
                if let Some(rack) = &device.rack {
                    chains(rack, list);
                }
            }
        }
        let devices = self.project.devices(channel).unwrap_or_default();
        let mut list: Vec<&DeviceModel> = devices.iter().collect();
        if let ChannelTarget::Track(id) = channel {
            let instrument = self.project.track(id).and_then(|t| t.instrument.as_ref());
            if let Some(rack) = instrument.and_then(|i| i.rack.as_ref()) {
                chains(rack, &mut list);
            }
        }
        for rack in devices.iter().filter_map(|device| device.rack.as_ref()) {
            chains(rack, &mut list);
        }
        list
    }
}

/// Give the group of the instrument of a track.
fn instrument_group(
    instrument: &InstrumentModel,
    has_lane: &impl Fn(AutomationTarget) -> bool,
) -> AutomationGroup {
    let infos = instrument_model_params(instrument);
    let names = own_names(instrument.rack.as_deref(), instrument.patch.as_deref());
    let usual = usual_marks(
        infos,
        usual_params::instrument(instrument.kind),
        instrument.plugin.as_ref(),
    );
    let params = infos.iter().enumerate();
    AutomationGroup {
        part: ChannelPart::Instrument,
        name: instrument.name().to_owned(),
        place: None,
        params: params
            .map(|(index, info)| {
                let target = AutomationTarget::Instrument(index);
                AutomationParam {
                    target,
                    name: names(index).unwrap_or(info.name.into()),
                    section: if instrument.kind == InstrumentKind::Drums {
                        pad_section(info.name)
                    } else {
                        info.group
                    },
                    usual: usual_at(&usual, index),
                    scale: ValueScale::Param(info),
                    has_lane: has_lane(target),
                }
            })
            .collect(),
    }
}

/// Give the name of parameter `index` of `device`, or `None` if it has no such parameter.
fn device_param_name(device: &DeviceModel, index: usize) -> Option<Cow<'static, str>> {
    let info = model_params(device).get(index)?;
    let names = own_names(device.rack.as_deref(), device.patch.as_deref());
    Some(names(index).unwrap_or(info.name.into()))
}

/// Give the function that names the macros of a rack and the knobs of a patch
/// with the names of the user.
fn own_names<'a>(
    rack: Option<&'a RackModel>,
    patch: Option<&'a sounder_patch::Patch>,
) -> impl Fn(usize) -> Option<Cow<'static, str>> + 'a {
    move |index| match (rack, patch) {
        (Some(rack), _) if index < MACROS => Some(rack.macro_name(index).into()),
        (None, Some(patch)) => Some(patch.knob_name(index).into()),
        _ => None,
    }
}

/// Give the section of a parameter of the drum machine: `Pad 12` for
/// `Pad 12 Tune`, or an empty text for the parameters of the full machine.
fn pad_section(name: &'static str) -> &'static str {
    let Some(rest) = name.strip_prefix("Pad ") else {
        return "";
    };
    let number = rest.find(' ').unwrap_or(rest.len());
    &name[..name.len() - rest.len() + number]
}

/// Give the usual parameters of a device as index and mark, in their order.
///
/// They come from `table`. A Sounder synth has its own table. Another plugin
/// gives the favorites of the user, else its first continuous parameters: a
/// plugin then always shows that automation can move it.
fn usual_marks(
    infos: &[ParamInfo],
    table: usual_params::Usual,
    plugin: Option<&PluginRef>,
) -> Vec<(usize, Usual)> {
    let of_table = |table: usual_params::Usual| -> Vec<(usize, &'static str)> {
        let entries = table.iter();
        entries
            .filter_map(|(name, word)| {
                let index = infos.iter().position(|info| info.name == *name)?;
                Some((index, *word))
            })
            .collect()
    };
    let without_words = |indices: Vec<usize>| indices.into_iter().map(|i| (i, "")).collect();
    let found: Vec<(usize, &'static str)> = match plugin {
        None => of_table(table),
        Some(plugin) if !plugin.favorites.is_empty() => without_words(plugin.favorite_indices()),
        Some(plugin) => match usual_params::plugin(&plugin.id) {
            Some(table) => of_table(table),
            None => without_words(
                (0..infos.len())
                    .filter(|index| infos[*index].steps.is_empty())
                    .take(USUAL_MAX)
                    .collect(),
            ),
        },
    };
    let ranks = found.into_iter().enumerate();
    ranks
        .map(|(rank, (index, word))| (index, Usual { rank, word }))
        .collect()
}

/// Give the mark of parameter `index`, or `None`.
fn usual_at(marks: &[(usize, Usual)], index: usize) -> Option<Usual> {
    let mark = marks.iter().find(|(i, _)| *i == index);
    mark.map(|(_, usual)| *usual)
}

#[cfg(test)]
mod tests;
