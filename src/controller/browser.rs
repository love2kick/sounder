//! Browser items in the project: add, replace and preview.
//!
//! [`Controller::use_item`] puts a [`BrowserItem`] at a [`Place`]: a track,
//! a place in a device chain, a clip slot, a drum pad, a new track, or the
//! device that a hot-swap replaces. [`Controller::preview`] plays a sample or
//! the first sample of a kit once, through the master output.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_engine::{ChannelTarget, Command, DeviceKind, InstrumentKind, TrackId};
use sounder_model::ChainRef;
use sounder_plugin::Owner;

use super::mods::ModOwner;
use super::{Controller, DeviceChoice, InstrumentChoice, NewTrack, NoticeKind};
use crate::browser::BrowserItem;
use crate::importer::ImportKind;
use crate::presets;

/// Where the user puts a browser item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// A track: its header, or the selected track for a double-click.
    Track(TrackId),
    /// A position on the timeline of a track in ticks: a lane of the
    /// Arrangement view. A sample or a MIDI file lands there as a clip, other
    /// items go to the track as for [`Place::Track`].
    Timeline(TrackId, f64),
    /// A position in the device chain of a channel, or its end (`None`).
    Chain(ChannelTarget, Option<usize>),
    /// A position in a rack chain or a pad chain, or its end (`None`).
    RackChain(ChainRef, Option<usize>),
    /// A clip slot (track, scene index).
    Slot(TrackId, usize),
    /// A drum pad (track, pad).
    Pad(TrackId, usize),
    /// The empty area of a view: a new track.
    NewTrack,
    /// The device that the item replaces (hot-swap).
    Replace(Owner),
}

/// The state of the preview.
#[derive(Default)]
pub(super) struct PreviewState {
    /// The file of the last preview request. A finished import of another file does not play.
    file: Option<PathBuf>,
    /// The buffers that the engine got. The UI thread frees each one after the engine let it go.
    buffers: Vec<Arc<AudioBuffer>>,
}

/// Give the track of a place that takes a wavetable: a track or its instrument.
///
/// # Errors
///
/// Gives a message for the other places.
pub(super) fn wavetable_track(place: Place) -> Result<TrackId, String> {
    match place {
        Place::Track(track)
        | Place::Timeline(track, _)
        | Place::Slot(track, _)
        | Place::Chain(ChannelTarget::Track(track), _)
        | Place::Replace(Owner::Instrument(track)) => Ok(track),
        _ => Err("Drop a wavetable on a track with Synth v2.".into()),
    }
}

/// Give the track of a place, or `None` for a place without one track.
pub(super) fn place_track(place: Place) -> Option<TrackId> {
    match place {
        Place::Track(track)
        | Place::Timeline(track, _)
        | Place::Slot(track, _)
        | Place::Pad(track, _)
        | Place::Chain(ChannelTarget::Track(track), _)
        | Place::Replace(Owner::Instrument(track)) => Some(track),
        _ => None,
    }
}

impl Controller {
    /// Put a browser item at a place. Instruments, effects, presets, kits and
    /// samples each find the fitting action: a new instrument, a new device,
    /// a preset load, a kit load or a sample load.
    ///
    /// # Errors
    ///
    /// Gives a message if the item does not fit the place, for example an
    /// audio effect on a drum pad.
    pub fn use_item(&mut self, item: &BrowserItem, place: Place) -> Result<(), String> {
        self.use_item_owner(item, place).map(|_| ())
    }

    /// Put a browser item at a place like [`Self::use_item`]. Give the owner of
    /// the new instrument or device, or `None` for a preset, a kit or a sample.
    ///
    /// # Errors
    ///
    /// Gives a message if the item does not fit the place.
    pub fn use_item_owner(
        &mut self,
        item: &BrowserItem,
        place: Place,
    ) -> Result<Option<Owner>, String> {
        match item {
            BrowserItem::Instrument(choice) => self.use_instrument(choice, place).map(Some),
            BrowserItem::Effect(choice) => self.use_effect(choice, place).map(Some),
            BrowserItem::Preset { device, path } => {
                self.use_preset(device, path, place).map(|()| None)
            }
            BrowserItem::Track(path) => self
                .add_track_preset(path, place_track(place))
                .map(|_| None),
            BrowserItem::Kit(path) => self.use_kit(path, place).map(|()| None),
            BrowserItem::Sample(path) => self.use_sample(path, place).map(|()| None),
            BrowserItem::Wavetable(name) => {
                let track = wavetable_track(place)?;
                self.factory_wavetable(ModOwner::Track(track), 0, name)
                    .map(|()| None)
            }
        }
    }

    /// Put an instrument at a place. Give the owner of the new instrument.
    fn use_instrument(&mut self, choice: &InstrumentChoice, place: Place) -> Result<Owner, String> {
        let midi = |c: &Self, track: TrackId| c.project.track(track).is_some_and(|t| t.is_midi());
        let track = match place {
            Place::Replace(Owner::Instrument(track)) => Some(track),
            Place::Replace(Owner::Device(_) | Owner::Chain(_)) => {
                return Err("Drop an instrument on an instrument or a track.".into());
            }
            Place::Track(track)
            | Place::Timeline(track, _)
            | Place::Chain(ChannelTarget::Track(track), _)
            | Place::Slot(track, _)
            | Place::Pad(track, _) => Some(track),
            Place::RackChain(ChainRef::InstrumentRack(track, chain), _) => {
                match choice {
                    InstrumentChoice::Builtin(kind) => {
                        self.set_chain_instrument(track, chain, Some(*kind))?;
                    }
                    InstrumentChoice::Plugin(id) => self.set_chain_plugin(track, chain, id)?,
                }
                return Ok(Owner::Instrument(track));
            }
            Place::RackChain(..) => {
                return Err(
                    "Drop an instrument on an instrument, a track or an instrument rack chain."
                        .into(),
                );
            }
            Place::Chain(..) | Place::NewTrack => None,
        };
        match track {
            Some(track) if midi(self, track) => {
                self.set_instrument(track, Some(choice.clone()))?;
                Ok(Owner::Instrument(track))
            }
            // An audio track gets a new MIDI track after it.
            after => {
                let id = self.add_track(NewTrack::Midi(Some(choice.clone())), after)?;
                Ok(Owner::Instrument(id))
            }
        }
    }

    /// Put an effect at a place. Give the owner of the new device.
    fn use_effect(&mut self, choice: &DeviceChoice, place: Place) -> Result<Owner, String> {
        let (target, position) = match place {
            Place::Replace(Owner::Device(id)) => {
                return self.replace_device(id, choice).map(Owner::Device);
            }
            Place::Replace(Owner::Instrument(track)) => (ChannelTarget::Track(track), None),
            Place::Replace(Owner::Chain(_)) => {
                return Err("Drop an effect on a track or a device chain.".into());
            }
            Place::Chain(target, position) => (target, position),
            Place::RackChain(chain, position) => {
                return self
                    .insert_chain_device(chain, position, choice)
                    .map(Owner::Device);
            }
            Place::Pad(track, pad) => {
                return self
                    .insert_chain_device(ChainRef::Pad(track, pad), None, choice)
                    .map(Owner::Device);
            }
            Place::Track(track) | Place::Timeline(track, _) | Place::Slot(track, _) => {
                (ChannelTarget::Track(track), None)
            }
            Place::NewTrack => {
                let midi_effect = matches!(choice, DeviceChoice::Builtin(kind) if kind.is_midi());
                let new = if midi_effect {
                    NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2)))
                } else {
                    NewTrack::Audio
                };
                (ChannelTarget::Track(self.add_track(new, None)?), None)
            }
        };
        self.insert_device(target, position, choice)
            .map(Owner::Device)
    }

    /// Tell why a click on a preset plays nothing: the selected track has
    /// another device. The notice gives the ways to use the preset.
    pub fn explain_preset(&mut self, name: &str, device: &str) {
        self.notice(
            NoticeKind::Info,
            format!(
                "{name} is a {device} preset. Double-click it to make a new track with it, \
                 or select a {device} track and click it again."
            ),
        );
    }

    /// Load a preset: into the device of a hot-swap of the same kind, else into a new device.
    fn use_preset(&mut self, device: &str, path: &Path, place: Place) -> Result<(), String> {
        if let Place::Replace(owner) = place
            && self.preset_id(owner).as_deref() == Some(device)
        {
            return self.load_preset(owner, path);
        }
        let owner = match self.preset_item(device)? {
            BrowserItem::Instrument(choice) => {
                // A preset of another instrument does not replace the instrument
                // of a track: it gets a new track after it.
                let other = |track| {
                    self.preset_id(Owner::Instrument(track))
                        .is_some_and(|id| id != device)
                };
                let place = match place {
                    Place::Track(track) | Place::Chain(ChannelTarget::Track(track), _)
                        if other(track) =>
                    {
                        let id =
                            self.add_track(NewTrack::Midi(Some(choice.clone())), Some(track))?;
                        return self.load_preset(Owner::Instrument(id), path);
                    }
                    place => place,
                };
                self.use_instrument(&choice, place)?
            }
            BrowserItem::Effect(choice) => self.use_effect(&choice, place)?,
            _ => return Err("The preset has no device.".into()),
        };
        self.load_preset(owner, path)
    }

    /// Give the instrument or effect of a preset ID.
    fn preset_item(&self, device: &str) -> Result<BrowserItem, String> {
        if let Some(label) = presets::builtin_label(device) {
            if let Some(kind) = InstrumentKind::parse(label) {
                return Ok(BrowserItem::Instrument(InstrumentChoice::Builtin(kind)));
            }
            return DeviceKind::parse(label)
                .map(|kind| BrowserItem::Effect(DeviceChoice::Builtin(kind)))
                .ok_or_else(|| format!("Sounder has no device {label}."));
        }
        let plugin = self
            .plugin_catalog()
            .find(device)
            .ok_or_else(|| format!("The plugin {device} is not installed."))?;
        Ok(if plugin.is_instrument() {
            BrowserItem::Instrument(InstrumentChoice::Plugin(device.to_owned()))
        } else {
            BrowserItem::Effect(DeviceChoice::Plugin(device.to_owned()))
        })
    }

    /// Load a kit into the drum machine of the place, or into a new drum machine track.
    fn use_kit(&mut self, path: &Path, place: Place) -> Result<(), String> {
        let track = match place {
            Place::Track(track)
            | Place::Timeline(track, _)
            | Place::Chain(ChannelTarget::Track(track), _)
            | Place::Slot(track, _)
            | Place::Pad(track, _)
            | Place::RackChain(ChainRef::Pad(track, _), _)
            | Place::Replace(Owner::Instrument(track)) => Some(track),
            _ => None,
        };
        let track = match track {
            Some(track) if self.pad_notes(track).is_some() => track,
            after => self.add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Drums))),
                after,
            )?,
        };
        self.load_kit(track, path)
    }

    /// Load a sample: into a slot, a pad, a sampler, the first free pad of a
    /// drum machine, onto the timeline of an audio track, into the first free
    /// slot of an audio track (a new scene if no slot is free), or a new track.
    fn use_sample(&mut self, path: &Path, place: Place) -> Result<(), String> {
        let path = path.to_owned();
        if let Place::Timeline(track, tick) = place
            && self.lands_on_timeline(track, &path)
        {
            return self.add_clip_from_file(track, path, tick);
        }
        let track = match place {
            Place::Slot(track, scene) => return self.load_into_slot(path, track, scene, true),
            Place::Pad(track, pad) => return self.load_sample(track, pad, path),
            Place::NewTrack => return self.load(path),
            Place::Track(track)
            | Place::Timeline(track, _)
            | Place::Chain(ChannelTarget::Track(track), _)
            | Place::Replace(Owner::Instrument(track)) => track,
            Place::RackChain(ChainRef::InstrumentRack(track, chain), _) => {
                return self.load_chain_sample(track, chain, path);
            }
            Place::Replace(Owner::Device(id))
                if self
                    .project
                    .device(id)
                    .is_some_and(|d| d.kind == DeviceKind::Convolution) =>
            {
                return self.set_impulse(id, Some(path));
            }
            Place::Chain(..)
            | Place::RackChain(..)
            | Place::Replace(Owner::Device(_) | Owner::Chain(_)) => {
                return Err("Drop a sample on a track, a slot or a pad.".into());
            }
        };
        let model = self
            .project
            .track(track)
            .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
        match model.instrument.as_ref().map(|i| i.kind) {
            Some(InstrumentKind::Sampler) => self.load_sample(track, 0, path),
            Some(InstrumentKind::Drums) => {
                let instrument = model
                    .instrument
                    .as_ref()
                    .ok_or("The track has no drum machine. Add one first.")?;
                let pad = (0..sounder_dsp::drums::PADS)
                    .find(|&pad| instrument.sample(pad).is_none())
                    .ok_or("All pads have a sample. Drop the sample on a pad.")?;
                self.load_sample(track, pad, path)
            }
            _ if model.is_midi() && !crate::midi_file::is_midi_file(&path) => {
                Err("Drop the sample on a sampler, a drum machine or an audio track.".into())
            }
            _ => {
                // A full column gets a new scene without a name: the button shows its number.
                let (scene, added) = match model.slots.iter().position(Option::is_none) {
                    Some(scene) => (scene, false),
                    None => (self.add_scene(""), true),
                };
                let result = self.load_into_slot(path, track, scene, true);
                if result.is_err() && added {
                    let _ = self.remove_scene(scene);
                }
                result
            }
        }
    }

    /// Tell if a sample or a MIDI file at `path` lands as a clip on the
    /// timeline of `track`: audio on an audio track, a MIDI file on a MIDI track.
    pub(super) fn lands_on_timeline(&self, track: TrackId, path: &Path) -> bool {
        self.project
            .track(track)
            .is_some_and(|model| model.is_midi() == crate::midi_file::is_midi_file(path))
    }

    /// Play a file once through the master output, or the first sample of a
    /// kit file. A new preview stops the last one.
    ///
    /// # Errors
    ///
    /// Gives a message if the kit has no sample or the audio output does not run.
    pub fn preview(&mut self, item: &BrowserItem) -> Result<(), String> {
        let path = match item {
            BrowserItem::Sample(path) => path.clone(),
            BrowserItem::Kit(path) => crate::kit::read_kit(path)?
                .samples
                .into_iter()
                .flatten()
                .next()
                .ok_or("The kit has no sample to play.")?,
            _ => return Err("Only samples and kits have a preview.".into()),
        };
        let rate = self
            .sample_rate()
            .ok_or("The audio output does not run. Try again later.")?;
        self.preview.file = Some(path.clone());
        self.importer.start(path, ImportKind::Preview, rate);
        Ok(())
    }

    /// Stop the preview with a short fade.
    pub fn stop_preview(&mut self) {
        self.preview.file = None;
        self.send(Command::Preview(None));
    }

    /// The file that the preview plays or loads now, or `None`.
    pub fn preview_file(&self) -> Option<&Path> {
        self.preview.file.as_deref()
    }

    /// Play the audio of a finished preview import, if it is still the file that the user asked for.
    pub(super) fn play_preview(&mut self, path: &Path, buffer: Option<Arc<AudioBuffer>>) {
        if self.preview.file.as_deref() != Some(path) {
            return;
        }
        let Some(buffer) = buffer else {
            self.preview.file = None;
            self.notice(
                NoticeKind::Info,
                format!("{} is too long for the preview.", path.display()),
            );
            return;
        };
        self.preview.buffers.push(Arc::clone(&buffer));
        self.send(Command::Preview(Some(buffer)));
    }

    /// Free the preview buffers that the engine does not use any more.
    pub(super) fn preview_tick(&mut self) {
        self.preview
            .buffers
            .retain(|buffer| Arc::strong_count(buffer) > 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::offline_controller as controller;

    /// D71 review: a preset of another instrument makes a new track with it and
    /// keeps the instrument of the selected track.
    #[test]
    fn a_preset_of_another_instrument_gets_a_new_track() {
        let mut c = controller();
        let synth = c
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth))),
                None,
            )
            .unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("presets/builtin.drums/Tight.sounderpreset");
        let kick = BrowserItem::Preset {
            device: "builtin.drums".into(),
            path,
        };
        c.use_item(&kick, Place::Track(synth)).unwrap();
        let kind = |c: &Controller, track| {
            c.project()
                .track(track)
                .unwrap()
                .instrument
                .as_ref()
                .unwrap()
                .kind
        };
        assert_eq!(kind(&c, synth), InstrumentKind::Synth);
        assert_eq!(c.project().tracks().len(), 2);
        assert_eq!(kind(&c, c.project().tracks()[1].id), InstrumentKind::Drums);
    }

    #[test]
    fn instrument_goes_into_midi_track_or_new_track() {
        let mut c = controller();
        let audio = c.add_track(NewTrack::Audio, None).unwrap();
        let synth = InstrumentChoice::Builtin(InstrumentKind::Synth);
        let sampler = BrowserItem::Instrument(InstrumentChoice::Builtin(InstrumentKind::Sampler));
        // An audio track gets a new MIDI track after it.
        c.use_item(&BrowserItem::Instrument(synth), Place::Track(audio))
            .unwrap();
        let tracks = c.project().tracks();
        assert_eq!(tracks.len(), 2);
        let midi = tracks[1].id;
        assert!(tracks[1].is_midi());
        // A MIDI track gets the new instrument.
        c.use_item(&sampler, Place::Track(midi)).unwrap();
        let kind = c
            .project()
            .track(midi)
            .unwrap()
            .instrument
            .as_ref()
            .unwrap()
            .kind;
        assert_eq!(kind, InstrumentKind::Sampler);
        assert_eq!(c.project().tracks().len(), 2);
        assert!(c.use_item(&sampler, Place::NewTrack).is_ok());
        assert_eq!(c.project().tracks().len(), 3);
    }

    #[test]
    fn effects_go_into_chains_and_replace_devices() {
        let mut c = controller();
        let audio = c.add_track(NewTrack::Audio, None).unwrap();
        let target = ChannelTarget::Track(audio);
        let eq = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq));
        let reverb = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Reverb));
        c.use_item(&eq, Place::Track(audio)).unwrap();
        c.use_item(&reverb, Place::Chain(target, Some(0))).unwrap();
        let kinds = |c: &Controller| -> Vec<DeviceKind> {
            c.project()
                .devices(target)
                .unwrap()
                .iter()
                .map(|d| d.kind)
                .collect()
        };
        assert_eq!(kinds(&c), [DeviceKind::Reverb, DeviceKind::Eq]);
        let eq_id = c.project().devices(target).unwrap()[1].id;
        let utility = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Utility));
        c.use_item(&utility, Place::Replace(Owner::Device(eq_id)))
            .unwrap();
        assert_eq!(kinds(&c), [DeviceKind::Reverb, DeviceKind::Utility]);
        // A MIDI effect on the empty area makes a MIDI track for it.
        let arp = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Arpeggiator));
        c.use_item(&arp, Place::NewTrack).unwrap();
        assert!(c.project().tracks()[1].is_midi());
        // A MIDI effect does not go on an audio track.
        assert!(c.use_item(&arp, Place::Track(audio)).is_err());
    }

    #[test]
    fn effects_go_into_rack_chains_and_pad_chains() {
        let mut c = controller();
        let audio = c.add_track(NewTrack::Audio, None).unwrap();
        let rack = c
            .insert_device(
                ChannelTarget::Track(audio),
                None,
                &DeviceChoice::Builtin(DeviceKind::AudioRack),
            )
            .unwrap();
        c.add_rack_chain(sounder_model::RackOwner::Device(rack))
            .unwrap();
        let eq = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq));
        c.use_item(&eq, Place::RackChain(ChainRef::Rack(rack, 0), None))
            .unwrap();
        let chain = c.project().chain(ChainRef::Rack(rack, 0)).unwrap();
        assert_eq!(chain[0].kind, DeviceKind::Eq);
        // An effect on a pad goes into the chain of the pad.
        let drums = c
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Drums))),
                None,
            )
            .unwrap();
        c.use_item(&eq, Place::Pad(drums, 3)).unwrap();
        let pad = c.project().chain(ChainRef::Pad(drums, 3)).unwrap();
        assert_eq!(pad[0].kind, DeviceKind::Eq);
        // A sample has no place in an effect rack chain.
        let sample = BrowserItem::Sample("kick.wav".into());
        assert!(
            c.use_item(&sample, Place::RackChain(ChainRef::Rack(rack, 0), None))
                .is_err()
        );
    }

    #[test]
    fn preset_loads_into_hot_swap_target_or_new_device() {
        let mut c = controller();
        let root = std::env::temp_dir().join("sounder-test-browser-preset");
        let _ = std::fs::remove_dir_all(&root);
        let preset = sounder_model::PluginPreset {
            plugin_id: presets::builtin_id("reverb"),
            name: "Big".into(),
            state: Some(b"Size = 0.95\nMix = 0.5\n".to_vec()),
            rack: None,
            tags: Vec::new(),
        };
        let path = presets::save(&root, &preset).unwrap();
        let item = BrowserItem::Preset {
            device: presets::builtin_id("reverb"),
            path,
        };
        let audio = c.add_track(NewTrack::Audio, None).unwrap();
        let target = ChannelTarget::Track(audio);
        c.use_item(&item, Place::Track(audio)).unwrap();
        let device = &c.project().devices(target).unwrap()[0];
        assert_eq!(device.kind, DeviceKind::Reverb);
        assert_eq!(&device.params[..2], &[0.95, 0.5]);
        let id = device.id;
        assert_eq!(c.preset_name(Owner::Device(id)), Some("Big"));
        // The hot-swap of a reverb loads into it: no new device.
        c.set_device_param(id, 0, 0.1).unwrap();
        c.use_item(&item, Place::Replace(Owner::Device(id)))
            .unwrap();
        let devices = c.project().devices(target).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].params[0], 0.95);
    }

    #[test]
    fn samples_need_a_place_that_takes_audio() {
        let mut c = controller();
        let synth = c
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth))),
                None,
            )
            .unwrap();
        let sample = BrowserItem::Sample(PathBuf::from("/no/such.wav"));
        assert!(c.use_item(&sample, Place::Track(synth)).is_err());
        let eq = c
            .insert_device(
                ChannelTarget::Track(synth),
                None,
                &DeviceChoice::Builtin(DeviceKind::Eq),
            )
            .unwrap();
        assert!(
            c.use_item(&sample, Place::Replace(Owner::Device(eq)))
                .is_err()
        );
        assert!(
            c.preview(&BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq)))
                .is_err()
        );
    }
}
