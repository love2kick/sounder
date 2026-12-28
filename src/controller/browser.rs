//! Browser items in the project: add, replace and preview.
//!
//! [`Controller::use_item`] puts a [`BrowserItem`] at a [`Place`]: a track,
//! a place in a device chain, a clip slot, a drum pad, a new track, or the
//! device that a hot-swap replaces. [`Controller::preview`] plays a sample or
//! the first sample of a kit once, through the master output.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_engine::{ChannelTarget, Command, DeviceId, DeviceKind, InstrumentKind, TrackId};
use sounder_model::{ChainRef, RackOwner};
use sounder_plugin::Owner;

use super::mods::ModOwner;
use super::{Controller, DeviceChoice, InstrumentChoice, NewTrack, NoticeKind};
use crate::browser::{BrowserItem, ScanInput};
use crate::candidates::Candidates;
use crate::importer::ImportKind;
use crate::presets;
use crate::preview_level::{FIXED_GAIN, PreviewLevel};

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
    /// The empty area of a view: a new track at the end.
    NewTrack,
    /// A new track next to a track, in its group (see [`Controller::place_next_to`]).
    After(TrackId),
    /// The device that the item replaces (hot-swap).
    Replace(Owner),
}

/// What an instrument does at a place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum InstrumentPlace {
    /// It becomes the instrument of a MIDI track.
    Set(TrackId),
    /// It goes into a chain of the instrument rack of a track.
    Chain(TrackId, usize),
    /// It gets a new MIDI track next to a track, or at the end.
    New(Option<TrackId>),
}

/// The state of the preview.
pub(super) struct PreviewState {
    /// The file of the last preview request. A finished import of another file does not play.
    file: Option<PathBuf>,
    /// The item of the last preview request, until its sound starts.
    waiting: Option<BrowserItem>,
    /// Tells if all files play at one loudness (see [`PreviewLevel::gain`]).
    equal_loudness: bool,
    /// The item whose sound started last, with the number of starts.
    heard: Option<(u64, BrowserItem)>,
    /// The buffers that the engine got. The UI thread frees each one after the engine let it go.
    buffers: Vec<Arc<AudioBuffer>>,
}

impl Default for PreviewState {
    fn default() -> Self {
        Self {
            file: None,
            waiting: None,
            equal_loudness: true,
            heard: None,
            buffers: Vec::new(),
        }
    }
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
        | Place::After(track)
        | Place::Replace(Owner::Instrument(track)) => Some(track),
        _ => None,
    }
}

impl ScanInput {
    /// Give the scan input for the plugins of a controller, the preset
    /// folders, the demo folder and the user folders `folders`.
    pub fn new(controller: &Controller, folders: Vec<PathBuf>) -> Self {
        let catalog = controller.plugin_catalog();
        Self {
            plugins: catalog
                .effects()
                .chain(catalog.instruments())
                .cloned()
                .collect(),
            factory_presets: presets::factory_root(),
            user_presets: presets::user_root(),
            demo: crate::demo::find_dir(),
            impulses: crate::impulses::find_dir(),
            folders,
        }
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
    /// The change is one undo step. An item that fails changes nothing.
    ///
    /// # Errors
    ///
    /// Gives a message if the item does not fit the place.
    pub fn use_item_owner(
        &mut self,
        item: &BrowserItem,
        place: Place,
    ) -> Result<Option<Owner>, String> {
        let label = self
            .plan_item_drop(item, place)
            .map_or_else(|_| self.item_name(item), |plan| plan.doing);
        self.in_one_step(&label, |c| c.put_item(item, place))
    }

    /// Put a browser item at a place. A preset or a kit on a new track makes two undo steps.
    pub(super) fn put_item(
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

    /// Tell what an instrument does at `place`. A track with an instrument keeps
    /// it: the new instrument gets a track next to it. Only the instrument
    /// itself, its device chain and its pads replace it.
    pub(super) fn instrument_place(&self, place: Place) -> Result<InstrumentPlace, String> {
        let model = |track| self.project.track(track);
        let midi = |track| model(track).is_some_and(|t| t.is_midi());
        let empty = |track| model(track).is_some_and(|t| t.is_midi() && t.instrument.is_none());
        Ok(match place {
            Place::Replace(Owner::Device(_)) => {
                return Err("Drop an instrument on an instrument or a track.".into());
            }
            Place::Replace(Owner::Chain(id)) => {
                let place = self.project.chain_instrument_place(id);
                let (track, chain) =
                    place.ok_or("The rack chain is gone. Select another chain.")?;
                InstrumentPlace::Chain(track, chain)
            }
            Place::RackChain(ChainRef::InstrumentRack(track, chain), _) => {
                InstrumentPlace::Chain(track, chain)
            }
            Place::RackChain(..) => {
                return Err(
                    "Drop an instrument on an instrument, a track or an instrument rack chain."
                        .into(),
                );
            }
            Place::Replace(Owner::Instrument(track))
            | Place::Chain(ChannelTarget::Track(track), _)
            | Place::Pad(track, _)
                if midi(track) =>
            {
                InstrumentPlace::Set(track)
            }
            Place::Track(track) | Place::Timeline(track, _) | Place::Slot(track, _)
                if empty(track) =>
            {
                InstrumentPlace::Set(track)
            }
            _ => InstrumentPlace::New(place_track(place)),
        })
    }

    /// Give the place of a preset or a kit of an instrument: in a device
    /// chain it does not replace another instrument.
    pub(super) fn preset_place(place: Place) -> Place {
        match place {
            Place::Chain(ChannelTarget::Track(track), _) => Place::Track(track),
            place => place,
        }
    }

    /// Give the device at `place` that takes a preset of `device`: the device
    /// of a hot-swap, or the instrument of the track.
    pub(super) fn preset_owner(&self, device: &str, place: Place) -> Option<Owner> {
        let owner = match place {
            Place::Replace(owner) => owner,
            Place::RackChain(ChainRef::InstrumentRack(track, chain), _) => {
                Owner::Chain(self.chain_owner(track, chain)?)
            }
            Place::Track(track)
            | Place::Timeline(track, _)
            | Place::Slot(track, _)
            | Place::Chain(ChannelTarget::Track(track), _) => Owner::Instrument(track),
            _ => return None,
        };
        (self.preset_id(owner).as_deref() == Some(device)).then_some(owner)
    }

    /// Give the ID of the plugin or the Sounder Patch in chain `chain` of the
    /// instrument rack of `track`. Another chain instrument has no ID.
    fn chain_owner(&self, track: TrackId, chain: usize) -> Option<DeviceId> {
        let rack = self.project.rack(RackOwner::Instrument(track))?;
        rack.chains.get(chain)?.instrument.as_ref()?.id
    }

    /// Give the track with a drum machine that takes a kit at `place`.
    pub(super) fn kit_track(&self, place: Place) -> Option<TrackId> {
        let track = match place {
            Place::After(_) => None,
            Place::RackChain(ChainRef::Pad(track, _), _) => Some(track),
            place => place_track(place),
        };
        track.filter(|t| self.pad_notes(*t).is_some())
    }

    /// Put an instrument at a place. Give the owner of the new instrument.
    fn use_instrument(&mut self, choice: &InstrumentChoice, place: Place) -> Result<Owner, String> {
        let track = match self.instrument_place(place)? {
            InstrumentPlace::Set(track) => {
                self.set_instrument(track, Some(choice.clone()))?;
                track
            }
            InstrumentPlace::Chain(track, chain) => {
                match choice {
                    InstrumentChoice::Builtin(kind) => {
                        self.set_chain_instrument(track, chain, Some(*kind))?;
                    }
                    InstrumentChoice::Plugin(id) => self.set_chain_plugin(track, chain, id)?,
                }
                if let Some(id) = self.chain_owner(track, chain) {
                    return Ok(Owner::Chain(id));
                }
                track
            }
            InstrumentPlace::New(after) => {
                self.add_track(NewTrack::Midi(Some(choice.clone())), after)?
            }
        };
        Ok(Owner::Instrument(track))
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
            Place::NewTrack | Place::After(_) => {
                let midi_effect = matches!(choice, DeviceChoice::Builtin(kind) if kind.is_midi());
                let new = if midi_effect {
                    NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2)))
                } else {
                    NewTrack::Audio
                };
                (
                    ChannelTarget::Track(self.add_track(new, place_track(place))?),
                    None,
                )
            }
        };
        self.insert_device(target, position, choice)
            .map(Owner::Device)
    }

    /// Tell why a click on the preset `name` plays nothing: `device` is an effect, or
    /// a plugin that is not installed.
    pub fn explain_preset(&mut self, name: &str, device: &str) {
        let text = match self.preset_item(device) {
            Ok(item) => format!(
                "{name} is a preset of the effect {}. It has no preview. Double-click it to add \
                 the effect.",
                self.item_name(&item)
            ),
            Err(message) => message,
        };
        self.notice(NoticeKind::Info, text);
    }

    /// Load a preset: into a device of the same kind at the place, else into a new device.
    fn use_preset(&mut self, device: &str, path: &Path, place: Place) -> Result<(), String> {
        if let Some(owner) = self.preset_owner(device, place) {
            return self.load_preset(owner, path);
        }
        let owner = match self.preset_item(device)? {
            BrowserItem::Instrument(choice) => {
                self.use_instrument(&choice, Self::preset_place(place))?
            }
            BrowserItem::Effect(choice) => self.use_effect(&choice, place)?,
            _ => return Err("The preset has no device.".into()),
        };
        self.load_preset(owner, path)
    }

    /// Give the instrument or effect of a preset ID.
    pub(super) fn preset_item(&self, device: &str) -> Result<BrowserItem, String> {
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

    /// Load a kit into the drum machine of the place, or into a new drum machine.
    fn use_kit(&mut self, path: &Path, place: Place) -> Result<(), String> {
        let track = match self.kit_track(place) {
            Some(track) => track,
            None => {
                let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
                match self.use_instrument(&drums, Self::preset_place(place))? {
                    Owner::Instrument(track) => track,
                    _ => return Err("Drop a kit on a track.".into()),
                }
            }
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
            Place::NewTrack | Place::After(_) => return self.load(path),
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
        // The tests have no audio output.
        let rate = self
            .sample_rate()
            .or(cfg!(test).then_some(48_000))
            .ok_or("The audio output does not run. Try again later.")?;
        self.preview.file = Some(path.clone());
        self.preview.waiting = Some(item.clone());
        self.importer.start(path, ImportKind::Preview, rate);
        Ok(())
    }

    /// Stop the preview with a short fade.
    pub fn stop_preview(&mut self) {
        self.preview.file = None;
        self.send(Command::Preview(None));
    }

    /// The browser items that the person or an agent put aside.
    pub fn candidates(&self) -> &Candidates {
        &self.candidates
    }

    /// The candidates, to change. They are not in the project: a change makes no undo step.
    pub fn candidates_mut(&mut self) -> &mut Candidates {
        &mut self.candidates
    }

    /// Play all previews at one loudness (`true`), or each file with the same gain.
    /// The next preview uses the change.
    pub fn set_preview_loudness(&mut self, equal: bool) {
        self.preview.equal_loudness = equal;
    }

    /// The browser item whose sound started last (a preview or a try), with the
    /// number of starts so far. `None` before the first sound.
    pub fn heard_item(&self) -> Option<(u64, &BrowserItem)> {
        self.preview.heard.as_ref().map(|(n, item)| (*n, item))
    }

    /// Keep an item whose sound starts now for [`Controller::heard_item`].
    pub(super) fn note_heard(&mut self, item: BrowserItem) {
        let count = self.preview.heard.as_ref().map_or(0, |(n, _)| *n);
        self.preview.heard = Some((count + 1, item));
    }

    /// The file that the preview plays or loads now, or `None`.
    pub fn preview_file(&self) -> Option<&Path> {
        self.preview.file.as_deref()
    }

    /// Play the audio of a finished preview import, if it is still the file that the user asked for.
    /// `sound` is `None` for a file that streams from disk.
    pub(super) fn play_preview(
        &mut self,
        path: &Path,
        sound: Option<(Arc<AudioBuffer>, PreviewLevel)>,
    ) {
        if self.preview.file.as_deref() != Some(path) {
            return;
        }
        // Two requests of one file (away and back) start its sound one time.
        let Some(item) = self.preview.waiting.take() else {
            return;
        };
        let Some((buffer, level)) = sound else {
            self.preview.file = None;
            self.notice(
                NoticeKind::Info,
                format!("{} is too long for the preview.", path.display()),
            );
            return;
        };
        self.preview.buffers.push(Arc::clone(&buffer));
        let gain = if self.preview.equal_loudness {
            level.gain()
        } else {
            FIXED_GAIN
        };
        self.send(Command::Preview(Some((buffer, gain))));
        self.note_heard(item);
    }

    /// Free the preview buffers that the engine does not use any more.
    pub(super) fn preview_tick(&mut self) {
        self.preview
            .buffers
            .retain(|buffer| Arc::strong_count(buffer) > 1);
    }
}

#[cfg(test)]
mod tests;
