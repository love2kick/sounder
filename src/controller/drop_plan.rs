//! The result of a drop before the drop: the text that the drag label shows.
//!
//! [`Controller::plan_item_drop`] and [`Controller::plan_device_drop`] follow
//! the rules of [`Controller::use_item`] and the device moves, but change
//! nothing. They give the text for the label under the pointer ("Add EQ to 3
//! Bass") and for the toast after the drop ("EQ added to 3 Bass"), or the
//! reason why the place does not take the item.

use std::path::Path;

use sounder_engine::{ChannelTarget, DeviceId, DeviceKind, InstrumentKind, TrackId};
use sounder_model::{ChainRef, RackOwner};
use sounder_plugin::Owner;

use super::browser::{InstrumentPlace, Place, place_track};
use super::mods::ModOwner;
use super::{Controller, DeviceChoice, InstrumentChoice};
use crate::browser::{BrowserItem, instrument_name};
use crate::presets;

/// What a drop does, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropPlan {
    /// The text while the item is over the place, for example "Add EQ to 3 Bass".
    pub doing: String,
    /// The text after the drop, for example "EQ added to 3 Bass".
    pub done: String,
}

impl DropPlan {
    fn new(doing: String, done: String) -> Self {
        Self { doing, done }
    }
}

impl Controller {
    /// Tell what a drop of `item` on `place` does, without a change.
    ///
    /// # Errors
    ///
    /// Gives the reason if the place does not take the item.
    pub fn plan_item_drop(&self, item: &BrowserItem, place: Place) -> Result<DropPlan, String> {
        match item {
            BrowserItem::Instrument(choice) => {
                self.plan_instrument(&self.instrument_choice_name(choice), place)
            }
            BrowserItem::Effect(choice) => self.plan_effect(choice, place),
            BrowserItem::Preset { device, path } => self.plan_preset(device, path, place),
            BrowserItem::Track(path) => {
                let name = file_name(path);
                Ok(match place_track(place) {
                    Some(track) => self.plan_new_track(&format!("the track {name}"), track)?,
                    None => DropPlan::new(
                        format!("Add the track {name}"),
                        format!("Track {name} added"),
                    ),
                })
            }
            BrowserItem::Kit(path) => self.plan_kit(&file_name(path), place),
            BrowserItem::Sample(path) => self.plan_sample(path, place),
            BrowserItem::Wavetable(name) => {
                let track = super::browser::wavetable_track(place)?;
                self.waves(ModOwner::Track(track))?;
                let into = self.track_name(track);
                Ok(DropPlan::new(
                    format!("Put the wavetable {name} on oscillator 1 of {into}"),
                    format!("Wavetable {name} put on oscillator 1 of {into}"),
                ))
            }
        }
    }

    /// Tell what a move (or a copy, `copy`) of device `id` to `position` of `chain` does.
    ///
    /// # Errors
    ///
    /// Gives the reason if the chain does not take the device.
    pub fn plan_device_drop(
        &self,
        id: DeviceId,
        chain: ChainRef,
        position: Option<usize>,
        copy: bool,
    ) -> Result<DropPlan, String> {
        let device = self
            .project
            .device(id)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
        let name = device.name().into_owned();
        if matches!(chain, ChainRef::Rack(rack, _) if rack == id) {
            return Err(format!("{name} cannot go into its own chain."));
        }
        if !self.takes(chain, device.kind) {
            return Err(self.refusal(chain, device.kind));
        }
        let source = self.project.device_place(id);
        if !copy
            && let Some((from, index)) = source
            && from == chain
            && position.is_none_or(|p| p == index || p == index + 1)
            && (position.is_some() || self.chain_len(chain) == index + 1)
        {
            return Ok(DropPlan::new(
                format!("{name} stays here"),
                format!("{name} stays here"),
            ));
        }
        let (verb, past) = if copy {
            ("Copy", "copied")
        } else {
            ("Move", "moved")
        };
        let place = self.position_text(chain, position);
        Ok(DropPlan::new(
            format!("{verb} {name} {place}"),
            format!("{name} {past} {place}"),
        ))
    }

    /// The name of a browser item for people: the device name or the file name.
    pub fn item_name(&self, item: &BrowserItem) -> String {
        match item {
            BrowserItem::Instrument(choice) => self.instrument_choice_name(choice),
            BrowserItem::Effect(choice) => self.device_choice_name(choice),
            BrowserItem::Preset { path, .. }
            | BrowserItem::Track(path)
            | BrowserItem::Kit(path)
            | BrowserItem::Sample(path) => file_name(path),
            BrowserItem::Wavetable(name) => name.clone(),
        }
    }

    /// The plan for a new track with `what` next to `track`.
    fn plan_new_track(&self, what: &str, track: TrackId) -> Result<DropPlan, String> {
        let place = self.place_text(&self.place_next_to(Some(track))?);
        let mut done = format!("{what} added {place}");
        if let Some(first) = done.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        Ok(DropPlan::new(format!("Add {what} {place}"), done))
    }

    /// The plan for an instrument with the name `name` (also the device of a preset).
    fn plan_instrument(&self, name: &str, place: Place) -> Result<DropPlan, String> {
        Ok(match self.instrument_place(place)? {
            InstrumentPlace::Set(track) => {
                let old = self.project.track(track);
                let old = old.and_then(|t| t.instrument.as_ref()).map(|i| i.name());
                let track = self.track_name(track);
                match old {
                    Some(old) => DropPlan::new(
                        format!("Replace {old} with {name} on {track}"),
                        format!("{name} replaces {old} on {track}"),
                    ),
                    None => DropPlan::new(
                        format!("Add {name} to {track}"),
                        format!("{name} added to {track}"),
                    ),
                }
            }
            InstrumentPlace::Chain(track, chain) => {
                let into = self.chain_name(ChainRef::InstrumentRack(track, chain));
                DropPlan::new(
                    format!("Put {name} into {into}"),
                    format!("{name} put into {into}"),
                )
            }
            InstrumentPlace::New(Some(track)) => self.plan_new_track(name, track)?,
            InstrumentPlace::New(None) => DropPlan::new(
                format!("Make a new MIDI track with {name}"),
                format!("New MIDI track with {name}"),
            ),
        })
    }

    /// The plan for an effect.
    fn plan_effect(&self, choice: &DeviceChoice, place: Place) -> Result<DropPlan, String> {
        let name = self.device_choice_name(choice);
        let kind = match choice {
            DeviceChoice::Builtin(kind) => *kind,
            DeviceChoice::Plugin(_) => DeviceKind::Plugin,
        };
        let (chain, position) = match place {
            Place::Replace(Owner::Device(id)) => {
                let old = self
                    .project
                    .device(id)
                    .map_or_else(|| "the device".to_owned(), |d| d.name().into_owned());
                return Ok(DropPlan::new(
                    format!("Replace {old} with {name}"),
                    format!("{name} replaces {old}"),
                ));
            }
            Place::Replace(Owner::Instrument(track)) => {
                (ChainRef::Channel(ChannelTarget::Track(track)), None)
            }
            Place::Replace(Owner::Chain(_)) => {
                return Err("Drop an effect on a track or a device chain.".into());
            }
            Place::Chain(target, position) => (ChainRef::Channel(target), position),
            Place::RackChain(chain, position) => (chain, position),
            Place::Pad(track, pad) => (ChainRef::Pad(track, pad), None),
            Place::Track(track) | Place::Timeline(track, _) | Place::Slot(track, _) => {
                (ChainRef::Channel(ChannelTarget::Track(track)), None)
            }
            Place::After(track) => {
                return self.plan_new_track(&format!("a track with {name}"), track);
            }
            Place::NewTrack => {
                let what = if kind.is_midi() {
                    "MIDI track"
                } else {
                    "track"
                };
                return Ok(DropPlan::new(
                    format!("Make a new {what} with {name}"),
                    format!("New {what} with {name}"),
                ));
            }
        };
        if !self.takes(chain, kind) {
            return Err(self.refusal(chain, kind));
        }
        let into = self.position_text(chain, position);
        Ok(DropPlan::new(
            format!("Add {name} {into}"),
            format!("{name} added {into}"),
        ))
    }

    /// The plan for a preset: a load into the device of a hot-swap, or a new device.
    fn plan_preset(&self, device: &str, path: &Path, place: Place) -> Result<DropPlan, String> {
        let preset = file_name(path);
        if let Some(owner) = self.preset_owner(device, place) {
            let into = match (place, owner) {
                (Place::Replace(_), _) => String::new(),
                (_, Owner::Instrument(track)) => format!(" into {}", self.track_name(track)),
                (Place::RackChain(chain, _), _) => format!(" into {}", self.chain_name(chain)),
                _ => String::new(),
            };
            return Ok(DropPlan::new(
                format!("Load preset {preset}{into}"),
                format!("Preset {preset} loaded{into}"),
            ));
        }
        let plan = if let Some(label) = presets::builtin_label(device) {
            match InstrumentKind::parse(label) {
                Some(kind) => {
                    self.plan_instrument(instrument_name(kind), Self::preset_place(place))?
                }
                None => {
                    let kind = DeviceKind::parse(label)
                        .ok_or_else(|| format!("Sounder has no device {label}."))?;
                    self.plan_effect(&DeviceChoice::Builtin(kind), place)?
                }
            }
        } else {
            let plugin = self
                .plugin_catalog()
                .find(device)
                .ok_or_else(|| format!("The plugin {device} is not installed."))?;
            if plugin.is_instrument() {
                self.plan_instrument(&plugin.name, Self::preset_place(place))?
            } else {
                self.plan_effect(&DeviceChoice::Plugin(device.to_owned()), place)?
            }
        };
        Ok(DropPlan::new(
            format!("{} · preset {preset}", plan.doing),
            format!("{} · preset {preset}", plan.done),
        ))
    }

    /// The plan for a drum kit: the drum machine of the place, or a new drum machine.
    fn plan_kit(&self, kit: &str, place: Place) -> Result<DropPlan, String> {
        if let Some(track) = self.kit_track(place) {
            let track = self.track_name(track);
            return Ok(DropPlan::new(
                format!("Load kit {kit} into {track}"),
                format!("Kit {kit} loaded into {track}"),
            ));
        }
        let place = Self::preset_place(place);
        if self.instrument_place(place)? == InstrumentPlace::New(None) {
            return Ok(DropPlan::new(
                format!("Make a new drum track with kit {kit}"),
                format!("New drum track with kit {kit}"),
            ));
        }
        let plan = self.plan_instrument(instrument_name(InstrumentKind::Drums), place)?;
        Ok(DropPlan::new(
            format!("{} · kit {kit}", plan.doing),
            format!("{} · kit {kit}", plan.done),
        ))
    }

    /// The plan for an audio file or a MIDI file.
    fn plan_sample(&self, path: &Path, place: Place) -> Result<DropPlan, String> {
        let file = file_name(path);
        let load = |into: String| {
            DropPlan::new(
                format!("Load {file} into {into}"),
                format!("{file} loaded into {into}"),
            )
        };
        if let Place::Timeline(track, tick) = place
            && self.lands_on_timeline(track, path)
        {
            let bar =
                sounder_core::time::MusicalPosition::from_ticks(tick, self.settings.time_signature)
                    .bar;
            let track = self.track_name(track);
            return Ok(DropPlan::new(
                format!("Put {file} on {track} at bar {bar}"),
                format!("{file} put on {track} at bar {bar}"),
            ));
        }
        let track = match place {
            Place::Slot(track, _) if self.project.track(track).is_some_and(|t| t.routing.group) => {
                return Err(super::scenes::GROUP_HAS_NO_CLIPS.into());
            }
            Place::Slot(track, scene) => return Ok(load(self.slot_name(track, scene))),
            Place::Pad(track, pad) => return Ok(load(self.chain_name(ChainRef::Pad(track, pad)))),
            Place::NewTrack | Place::After(_) => {
                return Ok(DropPlan::new(
                    format!("Make a new track with {file}"),
                    format!("New track with {file}"),
                ));
            }
            Place::Track(track)
            | Place::Timeline(track, _)
            | Place::Chain(ChannelTarget::Track(track), _)
            | Place::Replace(Owner::Instrument(track)) => track,
            Place::RackChain(ChainRef::InstrumentRack(track, chain), _) => {
                let rack = self.project.rack(RackOwner::Instrument(track));
                if let Some(id) = rack.and_then(|rack| rack.chain_patch_id(chain)) {
                    let slot = self.patch_drop_slot(id)? + 1;
                    let chain = self.chain_name(ChainRef::InstrumentRack(track, chain));
                    return Ok(load(format!("sample {slot} of {chain}")));
                }
                return Ok(load(
                    self.chain_name(ChainRef::InstrumentRack(track, chain)),
                ));
            }
            Place::Replace(Owner::Device(id))
                if self
                    .project
                    .device(id)
                    .is_some_and(|d| d.kind == DeviceKind::Convolution) =>
            {
                return Ok(DropPlan::new(
                    format!("Use {file} as the impulse of the convolution reverb"),
                    format!("{file} is the impulse"),
                ));
            }
            Place::Chain(..) | Place::RackChain(..) | Place::Replace(_) => {
                return Err("Drop a sample on a track, a slot or a pad.".into());
            }
        };
        let model = self
            .project
            .track(track)
            .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
        let name = self.track_name(track);
        match model.instrument.as_ref().map(|i| i.kind) {
            Some(InstrumentKind::Sampler) => Ok(load(format!("the sampler of {name}"))),
            Some(InstrumentKind::Drums) => {
                let instrument = model
                    .instrument
                    .as_ref()
                    .ok_or("The track has no drum machine. Add one first.")?;
                let pad = (0..sounder_dsp::drums::PADS)
                    .find(|&pad| instrument.sample(pad).is_none())
                    .ok_or("All pads have a sample. Drop the sample on a pad.")?;
                Ok(load(format!("pad {} of {name}", pad + 1)))
            }
            _ if model.is_midi() && !crate::midi_file::is_midi_file(path) => {
                Err("Drop the sample on a sampler, a drum machine or an audio track.".into())
            }
            _ => Ok(match model.slots.iter().position(Option::is_none) {
                Some(scene) => load(self.slot_name(track, scene)),
                None => load(format!("a new scene on {name}")),
            }),
        }
    }

    /// Tell if `chain` takes a device of `kind`. A pad chain that does not exist yet takes audio effects.
    fn takes(&self, chain: ChainRef, kind: DeviceKind) -> bool {
        match chain {
            ChainRef::Pad(track, _) => !kind.is_midi() && self.pad_notes(track).is_some(),
            _ => self.project.chain_takes(chain, kind),
        }
    }

    /// The reason why `chain` does not take a device of `kind`.
    fn refusal(&self, chain: ChainRef, kind: DeviceKind) -> String {
        let into = self.chain_name(chain);
        if kind.is_midi() {
            format!("{} is a MIDI effect: {into} cannot take it.", kind.name())
        } else if matches!(chain, ChainRef::Rack(rack, _)
            if self.project.device(rack).is_some_and(|d| d.kind == DeviceKind::MidiRack))
        {
            format!("{into} is a MIDI rack chain: only MIDI effects go there.")
        } else {
            format!("{into} cannot take a {}.", kind.name())
        }
    }

    /// The words for a place in a chain: "before Reverb on 3 Bass" or "to the end of 3 Bass".
    fn position_text(&self, chain: ChainRef, position: Option<usize>) -> String {
        let name = self.chain_name(chain);
        let next = position.and_then(|p| self.project.chain(chain)?.get(p));
        match next {
            Some(device) => format!("before {} on {name}", device.name()),
            None => format!("to the end of {name}"),
        }
    }

    /// The number of devices in `chain`.
    fn chain_len(&self, chain: ChainRef) -> usize {
        self.project.chain(chain).map_or(0, <[_]>::len)
    }

    /// The name of a chain for people: "3 Bass", "Master", "chain 2 of Rack", "pad 5 of 2 Drums".
    pub fn chain_name(&self, chain: ChainRef) -> String {
        match chain {
            ChainRef::Channel(ChannelTarget::Track(track)) => self.track_name(track),
            ChainRef::Channel(ChannelTarget::Return(id)) => self
                .project
                .return_track(id)
                .map_or_else(|| "the return track".to_owned(), |r| r.name.clone()),
            ChainRef::Channel(ChannelTarget::Master) => "Master".to_owned(),
            ChainRef::Rack(rack, index) => {
                let rack = self
                    .project
                    .device(rack)
                    .map_or("the rack".into(), |d| d.name());
                format!("chain {} of {rack}", index + 1)
            }
            ChainRef::InstrumentRack(track, index) => {
                format!("chain {} of {}", index + 1, self.track_name(track))
            }
            ChainRef::Pad(track, pad) => format!("pad {} of {}", pad + 1, self.track_name(track)),
        }
    }

    /// The name of a track for people: its ID and its name, for example
    /// "3 Bass", as in the track headers and the mixer.
    pub(super) fn track_name(&self, track: TrackId) -> String {
        match self.project.track(track) {
            Some(model) => format!("{track} {}", model.name),
            None => format!("track {track}"),
        }
    }

    /// The name of a slot for people: "slot 3:2" (track ID, scene number).
    fn slot_name(&self, track: TrackId, scene: usize) -> String {
        format!("slot {track}:{}", scene + 1)
    }

    /// The name of an instrument choice for people.
    fn instrument_choice_name(&self, choice: &InstrumentChoice) -> String {
        match choice {
            InstrumentChoice::Builtin(kind) => instrument_name(*kind).to_owned(),
            InstrumentChoice::Plugin(id) => self.plugin_name(id),
        }
    }

    /// The name of an effect choice for people.
    fn device_choice_name(&self, choice: &DeviceChoice) -> String {
        match choice {
            DeviceChoice::Builtin(kind) => kind.name().to_owned(),
            DeviceChoice::Plugin(id) => self.plugin_name(id),
        }
    }

    /// The name of a plugin, or its ID if it is not installed.
    fn plugin_name(&self, id: &str) -> String {
        self.plugin_catalog()
            .find(id)
            .map_or_else(|| id.to_owned(), |p| p.name.clone())
    }
}

/// The file name without the folder and the extension.
fn file_name(path: &Path) -> String {
    path.file_stem().map_or_else(
        || path.display().to_string(),
        |s| s.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::NewTrack;
    use crate::controller::offline_controller as controller;

    fn eq() -> BrowserItem {
        BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq))
    }

    #[test]
    fn effect_on_a_track_names_the_track() {
        let mut c = controller();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let name = c.project().track(track).unwrap().name.clone();
        let plan = c.plan_item_drop(&eq(), Place::Track(track)).unwrap();
        assert_eq!(plan.doing, format!("Add EQ to the end of 1 {name}"));
        assert_eq!(plan.done, format!("EQ added to the end of 1 {name}"));
    }

    #[test]
    fn plan_matches_the_drop_result() {
        let mut c = controller();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let arp = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Arpeggiator));
        // A MIDI effect on an audio track: the plan gives the reason, and the drop fails too.
        let reason = c.plan_item_drop(&arp, Place::Track(track)).unwrap_err();
        assert!(reason.contains("MIDI effect"), "{reason}");
        assert!(c.use_item(&arp, Place::Track(track)).is_err());
        // An EQ works in both.
        c.plan_item_drop(&eq(), Place::Track(track)).unwrap();
        c.use_item(&eq(), Place::Track(track)).unwrap();
        // The next EQ goes before the first one.
        let plan = c
            .plan_item_drop(&eq(), Place::Chain(ChannelTarget::Track(track), Some(0)))
            .unwrap();
        assert!(
            plan.doing.starts_with("Add EQ before EQ on 1 "),
            "{}",
            plan.doing
        );
    }

    #[test]
    fn instrument_on_an_audio_track_makes_a_midi_track() {
        let mut c = controller();
        let audio = c.add_track(NewTrack::Audio, None).unwrap();
        let synth = BrowserItem::Instrument(InstrumentChoice::Builtin(InstrumentKind::Sampler));
        let plan = c.plan_item_drop(&synth, Place::Track(audio)).unwrap();
        assert_eq!(plan.doing, "Add Sampler after 1 Audio 1");
        let midi = c
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
                None,
            )
            .unwrap();
        // A row or a header adds, the instrument replaces.
        let plan = c.plan_item_drop(&synth, Place::Track(midi)).unwrap();
        assert_eq!(plan.doing, "Add Sampler after 2 Synth 1");
        let instrument = Place::Replace(Owner::Instrument(midi));
        let plan = c.plan_item_drop(&synth, instrument).unwrap();
        assert!(
            plan.doing.starts_with("Replace Synth with Sampler on 2 "),
            "{}",
            plan.doing
        );
    }

    #[test]
    fn device_moves_name_the_place() {
        let mut c = controller();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let chain = ChainRef::Channel(ChannelTarget::Track(track));
        c.use_item(&eq(), Place::Track(track)).unwrap();
        let reverb = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Reverb));
        c.use_item(&reverb, Place::Track(track)).unwrap();
        let devices: Vec<_> = c
            .project()
            .chain(chain)
            .unwrap()
            .iter()
            .map(|d| d.id)
            .collect();
        let plan = c
            .plan_device_drop(devices[1], chain, Some(0), false)
            .unwrap();
        assert!(
            plan.doing.starts_with("Move Reverb before EQ"),
            "{}",
            plan.doing
        );
        let plan = c
            .plan_device_drop(devices[0], chain, Some(1), false)
            .unwrap();
        assert_eq!(plan.doing, "EQ stays here");
        let plan = c.plan_device_drop(devices[0], chain, None, true).unwrap();
        assert!(
            plan.doing.starts_with("Copy EQ to the end of"),
            "{}",
            plan.doing
        );
    }

    #[test]
    fn sample_on_a_synth_track_gives_the_reason() {
        let mut c = controller();
        let midi = c
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
                None,
            )
            .unwrap();
        let sample = BrowserItem::Sample("loop.wav".into());
        let reason = c.plan_item_drop(&sample, Place::Track(midi)).unwrap_err();
        assert!(reason.contains("sampler"), "{reason}");
        let plan = c.plan_item_drop(&sample, Place::Slot(midi, 1)).unwrap();
        assert_eq!(plan.doing, "Load loop into slot 1:2");
    }

    /// D68: after a track delete the plans name a track by its ID, as the headers do.
    #[test]
    fn plans_name_tracks_by_their_id_after_a_delete() {
        let mut c = controller();
        let first = c.add_track(NewTrack::Audio, None).unwrap();
        let second = c.add_track(NewTrack::Audio, None).unwrap();
        c.remove_track(first).unwrap();
        let name = c.project.track(second).unwrap().name.clone();
        let sample = BrowserItem::Sample("loop.wav".into());
        let plan = c.plan_item_drop(&sample, Place::Slot(second, 0)).unwrap();
        // Before phase 73: "slot 1:1", the position of the track.
        assert_eq!(plan.doing, format!("Load loop into slot {second}:1"));
        let plan = c.plan_item_drop(&eq(), Place::Track(second)).unwrap();
        assert!(
            plan.doing.contains(&format!("{second} {name}")),
            "{}",
            plan.doing
        );
    }

    /// D56 and D57: a sample over a lane goes on the timeline, and a track
    /// with no free slot gets a new scene.
    #[test]
    fn a_sample_plan_names_the_timeline_bar_or_a_new_scene() {
        let mut c = controller();
        let audio = c.add_track(NewTrack::Audio, None).unwrap();
        let sample = BrowserItem::Sample("loop.wav".into());
        let plan = c
            .plan_item_drop(&sample, Place::Timeline(audio, 4.0 * 3_840.0))
            .unwrap();
        assert!(plan.doing.ends_with("at bar 5"), "{}", plan.doing);
        for scene in 0..c.project.scenes().len() {
            let slot =
                sounder_model::SlotModel::new(
                    "x",
                    None,
                    sounder_model::SlotClip::Midi(std::sync::Arc::new(
                        sounder_model::MidiClip::new(Vec::new(), 3_840.0, true),
                    )),
                );
            c.project.set_slot(audio, scene, Some(slot)).unwrap();
        }
        // Before phase 73: "The track has no empty slot."
        let plan = c.plan_item_drop(&sample, Place::Track(audio)).unwrap();
        assert!(plan.doing.contains("a new scene"), "{}", plan.doing);
    }
}
