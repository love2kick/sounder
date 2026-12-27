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
                let name = self.chain_patch_label(id);
                let name = name.or_else(|| patch.map(ChainInstrument::name));
                let names = own_names(None, patch.and_then(|p| p.patch.as_deref()));
                (name.unwrap_or_default(), names(index), index)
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
        if !self.agent_editing && target != AutomationTarget::Mute {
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
mod tests {
    use sounder_engine::{DeviceKind, TrackId};
    use sounder_model::{ChainRef, RackOwner};

    use super::*;
    use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack, offline_controller};

    /// Make a controller with a track of the built-in synth.
    fn synth_track() -> (Controller, TrackId) {
        let mut c = offline_controller();
        c.new_project();
        let synth = InstrumentChoice::Builtin(InstrumentKind::Synth2);
        let track = c.add_track(NewTrack::Midi(Some(synth)), None).unwrap();
        (c, track)
    }

    fn insert(c: &mut Controller, channel: ChannelTarget, kind: DeviceKind) -> DeviceId {
        c.insert_device(channel, None, &DeviceChoice::Builtin(kind))
            .unwrap()
    }

    fn param(groups: &[AutomationGroup], target: AutomationTarget) -> Option<&AutomationParam> {
        let mut params = groups.iter().flat_map(|group| &group.params);
        params.find(|param| param.target == target)
    }

    /// AU-1: the groups have the parts in their order, two equal devices get a
    /// number, and a device in a rack chain follows its rack with its place.
    #[test]
    fn the_groups_have_all_parts_with_their_numbers_and_places() {
        let (mut c, track) = synth_track();
        let channel = ChannelTarget::Track(track);
        let first = insert(&mut c, channel, DeviceKind::Eq);
        let rack = insert(&mut c, channel, DeviceKind::AudioRack);
        let owner = RackOwner::Device(rack);
        if c.project().rack(owner).unwrap().chains.is_empty() {
            c.add_rack_chain(owner).unwrap();
        }
        let chain = ChainRef::Rack(rack, 0);
        let eq = DeviceChoice::Builtin(DeviceKind::Eq);
        let inner = c.insert_chain_device(chain, None, &eq).unwrap();
        c.rename_macro(owner, 1, "Dirt").unwrap();

        let groups = c.automation_groups(track);
        let parts: Vec<ChannelPart> = groups.iter().map(|g| g.part).collect();
        let devices = [first, rack, inner].map(ChannelPart::Device);
        assert_eq!(parts[..2], [ChannelPart::Mixer, ChannelPart::Instrument]);
        assert_eq!(parts[2..], devices);
        assert_eq!(groups[2].name, "EQ");
        assert_eq!(groups[4].name, "EQ 2");
        assert_eq!(groups[2].place, None);
        let place = groups[4].place.as_deref().unwrap();
        assert!(place.starts_with(&groups[3].name), "{place}");
        let dirt = param(&groups, AutomationTarget::Device(rack, 1)).unwrap();
        assert_eq!(dirt.name, "Dirt");
        // Each parameter of the list can really have a lane, with the same scale.
        for channel in [channel, ChannelTarget::Master] {
            for param in c.automation_groups(channel).iter().flat_map(|g| &g.params) {
                let info = c.target_info(channel, param.target);
                assert_eq!(info.map(|i| i.scale), Some(param.scale), "{param:?}");
            }
        }
        assert_eq!(
            c.automation_groups(ChannelTarget::Master)[0].params[3].name,
            "Crossfader"
        );
    }

    /// LN-1: the names for people have no ID. The second filter has its number, a
    /// macro has the name of the user, and a gone target has a name too.
    #[test]
    fn the_names_of_targets_have_no_id() {
        let (mut c, track) = synth_track();
        let channel = ChannelTarget::Track(track);
        let owner = AutomationOwner::Track(track);
        let filter = DeviceChoice::Builtin(DeviceKind::Filter);
        let add = |c: &mut Controller| c.insert_device(channel, None, &filter).unwrap();
        let (first, second) = (add(&mut c), add(&mut c));
        let cutoff = sounder_dsp::effects::filter::CUTOFF;
        let name = |c: &Controller, id| {
            let target = AutomationTarget::Device(id, cutoff);
            c.target_info(channel, target).unwrap().name()
        };
        assert_eq!(name(&c, first), "Filter: Cutoff");
        assert_eq!(name(&c, second), "Filter 2: Cutoff");
        let label = c.target_label(channel, AutomationTarget::Volume);
        assert_eq!((label.part(), label.name()), ("Mixer", "Volume".into()));

        // The list of the search window and the single target have the same names.
        for group in c.automation_groups(channel) {
            for param in group.params {
                let single = c.target_info(channel, param.target).unwrap();
                let part = (group.part != ChannelPart::Mixer).then(|| group.name.clone());
                let label = TargetLabel {
                    device: part,
                    param: param.name,
                };
                assert_eq!(single.name(), label.name());
            }
        }

        let learn = LearnTarget::Device(second, cutoff);
        let name = c.project().channel_label(channel);
        let text = format!("Cutoff of Filter 2 on {owner} {name}");
        assert_eq!(c.control_name(learn), text);
        c.start_key_learn(learn);
        c.press_key("Q");
        let target = AutomationTarget::Device(second, cutoff);
        c.add_automation_lane(owner, target).unwrap();
        c.set_device_param(second, cutoff, 500.0).unwrap();
        let texts: Vec<String> = c.take_notices().into_iter().map(|n| n.text).collect();
        assert!(texts.iter().any(|t| t.contains(&text)), "{texts:?}");
        let off = "The automation of Filter 2: Cutoff on";
        assert!(texts.iter().any(|t| t.contains(off)), "{texts:?}");
        let pan = c.remove_automation_lane(owner, AutomationTarget::Pan);
        assert!(pan.unwrap_err().ends_with("has no lane for Pan."));

        c.remove_device(second).unwrap();
        let gone = c.target_label(channel, target).name();
        assert_eq!(gone, format!("Removed device: Parameter {}", cutoff + 1));
        assert_eq!(c.control_name(learn), "parameter of a removed device");
    }

    /// The window "Mappings" and the messages name a track, not only its number.
    #[test]
    fn the_names_of_mixer_controls_have_the_track_name() {
        let (mut c, track) = synth_track();
        c.rename_track(track, "Hook").unwrap();
        let ret = c.add_return("Echo");
        let hook = ChannelTarget::Track(track);
        for (control, text) in [
            (LearnTarget::Mute(hook), format!("mute of {track} Hook")),
            (LearnTarget::Volume(hook), format!("volume of {track} Hook")),
            (
                LearnTarget::Pan(ChannelTarget::Return(ret)),
                format!("pan of {ret} Echo"),
            ),
            (
                LearnTarget::Solo(ChannelTarget::Master),
                "solo of master".to_owned(),
            ),
            (
                LearnTarget::Send(track, ret),
                format!("send of track {track} Hook to {ret} Echo"),
            ),
            (
                LearnTarget::LaunchSlot(track, 2),
                format!("launch of slot 3 of track {track} Hook"),
            ),
            (
                LearnTarget::Mute(ChannelTarget::Track(TrackId(99))),
                "mute of 99".to_owned(),
            ),
        ] {
            assert_eq!(c.control_name(control), text);
        }
    }

    /// LN-1: a frozen track has no devices, but its original names a lane of them.
    #[test]
    fn the_original_of_a_frozen_track_names_its_lanes() {
        let (mut c, track) = synth_track();
        let channel = ChannelTarget::Track(track);
        let choice = DeviceChoice::Builtin(DeviceKind::Reverb);
        let reverb = c.insert_device(channel, None, &choice).unwrap();
        let mut original = c.project.track(track).unwrap().clone();
        let live = c.project.track_mut(track).unwrap();
        live.devices.clear();
        original.instrument = live.instrument.take();
        c.project.set_frozen_original(original);
        for (target, start) in [
            (AutomationTarget::Device(reverb, 0), "Reverb: "),
            (AutomationTarget::Instrument(0), "Synth"),
        ] {
            assert!(c.target_info(channel, target).is_none());
            let name = c.target_label(channel, target).name();
            assert!(name.starts_with(start), "{name}");
            assert!(!name.contains("Parameter"), "{name}");
        }
    }

    /// AU-1: a lane marks its parameter, at the track and at the master.
    #[test]
    fn a_lane_marks_its_parameter() {
        let (mut c, track) = synth_track();
        for channel in [ChannelTarget::Track(track), ChannelTarget::Master] {
            let owner = AutomationOwner::of_channel(channel);
            let volume = AutomationTarget::Volume;
            assert!(!c.has_automation_lane(channel, volume));
            c.add_automation_lane(owner, volume).unwrap();
            assert!(c.has_automation_lane(channel, volume));
            let groups = c.automation_groups(channel);
            assert!(param(&groups, volume).unwrap().has_lane);
            assert!(!param(&groups, AutomationTarget::Pan).unwrap().has_lane);
        }
    }

    /// AU-1: only a move of the user on this channel counts as "last moved".
    #[test]
    fn the_last_moved_parameter_is_from_the_user() {
        let (mut c, track) = synth_track();
        let channel = ChannelTarget::Track(track);
        assert_eq!(c.last_moved(channel), None);
        c.set_instrument_param(track, 0, 0.5).unwrap();
        let first = Some(AutomationTarget::Instrument(0));
        assert_eq!(c.last_moved(channel), first);
        assert_eq!(c.last_moved(ChannelTarget::Master), None);
        c.set_channel(channel, sounder_engine::ChannelParam::Mute(true))
            .unwrap();
        assert_eq!(c.last_moved(channel), first, "a mute does not count");
        c.agent_editing = true;
        c.set_instrument_param(track, 1, 0.5).unwrap();
        c.agent_editing = false;
        assert_eq!(c.last_moved(channel), first, "an agent does not count");
        let eq = insert(&mut c, channel, DeviceKind::Eq);
        c.set_device_param(eq, 0, 200.0).unwrap();
        assert_eq!(c.last_moved(channel), Some(AutomationTarget::Device(eq, 0)));
        c.remove_device(eq).unwrap();
        assert_eq!(c.last_moved(channel), None, "the device is gone");
        c.set_instrument_param(track, 0, 0.6).unwrap();
        c.new_project();
        assert_eq!(c.last_moved(channel), None, "a new project");
    }

    /// AU-4: a control gives its lane or the reason why it has none.
    #[test]
    fn a_control_gives_its_lane_or_the_reason() {
        let (mut c, track) = synth_track();
        let channel = ChannelTarget::Track(track);
        let place = c.automation_place(LearnTarget::Instrument(track, 0));
        assert_eq!(place, Some(Ok((channel, AutomationTarget::Instrument(0)))));
        assert_eq!(c.automation_place(LearnTarget::SceneUp), None);

        let mut latency = 0;
        for kind in DeviceKind::ALL {
            let changes = (0..sounder_engine::device_params(kind).len())
                .find(|index| param_changes_latency(kind, *index));
            let Some(index) = changes else { continue };
            let id = insert(&mut c, channel, kind);
            let reason = c.automation_place(LearnTarget::Device(id, index));
            assert!(reason.unwrap().unwrap_err().contains("latency"), "{kind:?}");
            let target = AutomationTarget::Device(id, index);
            assert!(param(&c.automation_groups(track), target).is_none());
            latency += 1;
        }
        assert!(latency > 0);

        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let drums = c.add_track(NewTrack::Midi(Some(drums)), None).unwrap();
        let filter = DeviceChoice::Builtin(DeviceKind::Filter);
        let pad = c
            .insert_chain_device(ChainRef::Pad(drums, 0), None, &filter)
            .unwrap();
        let reason = c.automation_place(LearnTarget::Device(pad, 0));
        assert!(reason.unwrap().unwrap_err().contains("drum pad"));
        let groups = c.automation_groups(drums);
        assert!(groups.iter().all(|g| g.part != ChannelPart::Device(pad)));
        assert!(groups[1].params.iter().any(|p| p.section == "Pad 12"));
    }

    #[test]
    fn the_section_of_a_pad_is_its_number() {
        assert_eq!(pad_section("Pad 12 Tune"), "Pad 12");
        assert_eq!(pad_section("Pad 3"), "Pad 3");
        assert_eq!(pad_section("Volume"), "");
    }

    /// AU-1: a plugin shows its favorites, else its first continuous parameters.
    #[test]
    fn the_usual_parameters_of_a_plugin_are_its_favorites() {
        let param = |id: u32, steps: &[&str]| sounder_model::PluginParam {
            id,
            name: format!("P{id}"),
            min: 0.0,
            max: 1.0,
            default: 0.0,
            stepped: !steps.is_empty(),
            steps: steps.iter().map(|s| (*s).to_owned()).collect(),
            unit: String::new(),
            module: String::new(),
        };
        let mut plugin = PluginRef {
            id: "org.example.test".into(),
            name: "Test".into(),
            vendor: String::new(),
            version: String::new(),
            params: vec![
                param(0, &["Off", "On"]),
                param(1, &[]),
                param(2, &[]),
                param(3, &[]),
                param(4, &[]),
            ],
            state: None,
            favorites: Vec::new(),
            isolated: false,
            format: Default::default(),
        };
        let indices = |plugin: &PluginRef| -> Vec<usize> {
            let marks = usual_marks(sounder_engine::plugin_params(plugin), &[], Some(plugin));
            marks.iter().map(|(index, _)| *index).collect()
        };
        assert_eq!(indices(&plugin), [1, 2, 3]);
        plugin.favorites = vec![4, 0];
        let mut favorites = indices(&plugin);
        favorites.sort_unstable();
        assert_eq!(favorites, [0, 4]);
    }

    /// RP-3: the list has no parameters of bands that do not run and of points
    /// that the EQ does not have. A parameter with a control stays, and a
    /// control on the number of bands keeps all bands.
    #[test]
    fn parts_that_are_not_there_are_not_in_the_list() {
        use sounder_dsp::effects::{distortion, eq};
        let (mut c, track) = synth_track();
        let channel = ChannelTarget::Track(track);
        let id = insert(&mut c, channel, DeviceKind::Distortion);
        let lfo = insert(&mut c, channel, DeviceKind::Lfo);
        let shown = |c: &Controller, id: DeviceId, index: usize| {
            param(
                &c.automation_groups(track),
                AutomationTarget::Device(id, index),
            )
            .is_some()
        };
        let all = distortion::PARAMS.len();
        let count = |c: &Controller| (0..all).filter(|index| shown(c, id, *index)).count();
        let band = distortion::BAND[0].all().len();
        assert_eq!(count(&c), all - 2 * (band + 1));
        assert!(shown(&c, id, distortion::BAND[1].drive));
        assert!(shown(&c, id, distortion::COUNT));
        assert!(!shown(&c, id, distortion::BAND[2].drive));
        let offered = |c: &Controller, index| {
            let groups = c.modulation_groups(lfo);
            param(&groups, AutomationTarget::Device(id, index)).is_some()
        };
        assert!(offered(&c, distortion::BAND[1].drive));
        assert!(!offered(&c, distortion::BAND[2].drive), "the modulators");

        // A lane and a MIDI controller keep their parameter in the list.
        let owner = AutomationOwner::of_channel(channel);
        let drive = AutomationTarget::Device(id, distortion::BAND[2].drive);
        c.add_automation_lane(owner, drive).unwrap();
        c.learn
            .map
            .push(((0, 20), LearnTarget::Device(id, distortion::BAND[3].mix)));
        assert!(shown(&c, id, distortion::BAND[2].drive));
        assert!(shown(&c, id, distortion::BAND[3].mix));
        assert_eq!(count(&c), all - 2 * (band + 1) + 2);
        // The bands of the panel follow.
        c.set_device_param(id, distortion::COUNT, 2.0).unwrap();
        assert_eq!(count(&c), all - (band + 1) + 1);
        c.set_device_param(id, distortion::COUNT, 0.0).unwrap();
        assert_eq!(count(&c), all - 3 * (band + 1) + 2);
        // A lane can add bands while the song plays.
        let bands = AutomationTarget::Device(id, distortion::COUNT);
        c.add_automation_lane(owner, bands).unwrap();
        assert_eq!(count(&c), all);

        c.set_eq_start_points(3);
        let id = insert(&mut c, channel, DeviceKind::Eq);
        assert!(shown(&c, id, eq::POINT[2].gain));
        assert!(!shown(&c, id, eq::POINT[3].gain));
        assert!(!shown(&c, id, eq::POINT[3].state));
        let point = c.add_eq_point(id, 500.0, 0.0).unwrap();
        assert!(shown(&c, id, eq::POINT[point].gain));
    }

    /// RP-3: a macro keeps its parameter in the list and still moves it.
    #[test]
    fn a_macro_on_a_band_that_does_not_run_stays() {
        use sounder_dsp::effects::distortion::BAND;
        let (mut c, track) = synth_track();
        let rack = insert(&mut c, ChannelTarget::Track(track), DeviceKind::AudioRack);
        let owner = RackOwner::Device(rack);
        if c.project().rack(owner).unwrap().chains.is_empty() {
            c.add_rack_chain(owner).unwrap();
        }
        let choice = DeviceChoice::Builtin(DeviceKind::Distortion);
        let id = c
            .insert_chain_device(ChainRef::Rack(rack, 0), None, &choice)
            .unwrap();
        let target = AutomationTarget::Device(id, BAND[3].shape);
        assert!(param(&c.automation_groups(track), target).is_none());
        let source = sounder_model::MacroTarget::Device(id, BAND[3].shape);
        c.map_macro(owner, 0, source).unwrap();
        assert!(param(&c.automation_groups(track), target).is_some());
        c.set_device_param(rack, 0, 1.0).unwrap();
        let params = &c.project().device(id).unwrap().params;
        assert_eq!(params[BAND[3].shape], 1.0);
    }
}
