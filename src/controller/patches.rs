//! The patches of the Sounder Patch instruments and effects.
//!
//! A Sounder Patch instrument keeps its [`Patch`] in its instrument model, a
//! Sounder Patch effect in its device model. An edit makes one undo step and
//! a new render graph: the new device compiles the patch, and the graph swap
//! moves the program into the running device (see `sounder_patch::runtime`).
//! An edit can leave a patch that does not compile (a cable is still
//! missing): the device is silent then, and [`Controller::patch_errors`]
//! gives the errors.

use std::fmt;
use std::path::Path;

use sounder_engine::{DeviceId, DeviceKind, InstrumentKind, TrackId};
use sounder_model::{ClipId, TimelineContent};
use sounder_patch::Patch;
use sounder_patch::model::EditError;
use sounder_plugin::Owner;

use super::Controller;

/// The device that has a patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchOwner {
    /// The Sounder Patch instrument of a MIDI track.
    Track(TrackId),
    /// A Sounder Patch effect device.
    Device(DeviceId),
}

impl fmt::Display for PatchOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Track(track) => write!(f, "track {track}"),
            Self::Device(device) => write!(f, "device {device}"),
        }
    }
}

impl Controller {
    /// Give the patch of `owner`, or `None` if it has none (a new device
    /// has the default patch of its kind, see [`Self::patch`]). It does not copy.
    pub fn patch_ref(&self, owner: PatchOwner) -> Option<&Patch> {
        match owner {
            PatchOwner::Track(track) => self
                .project
                .track(track)?
                .instrument
                .as_ref()
                .filter(|i| i.kind == InstrumentKind::Patch)?
                .patch
                .as_deref(),
            PatchOwner::Device(id) => self
                .project
                .device(id)
                .filter(|d| d.kind == DeviceKind::Patch)?
                .patch
                .as_deref(),
        }
    }

    /// Give the patch owner of the device of `owner`, or `None` if it is not a Sounder Patch.
    pub fn patch_owner(&self, owner: Owner) -> Option<PatchOwner> {
        match owner {
            Owner::Instrument(track) => self
                .project
                .track(track)?
                .instrument
                .as_ref()
                .filter(|i| i.kind == InstrumentKind::Patch)
                .map(|_| PatchOwner::Track(track)),
            Owner::Device(id) => self
                .project
                .device(id)
                .filter(|d| d.kind == DeviceKind::Patch)
                .map(|_| PatchOwner::Device(id)),
            Owner::Chain(_) => None,
        }
    }

    /// Start the load of the audio of clip `clip` (its file) into sample
    /// `index` (from 0) of the Sounder Patch of `track`.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip has no audio file or the track has no Sounder Patch.
    pub fn load_sample_from_clip(
        &mut self,
        track: TrackId,
        index: usize,
        clip: ClipId,
    ) -> Result<(), String> {
        let (_, timeline) = self
            .project
            .clip(clip)
            .ok_or_else(|| format!("No clip {clip}."))?;
        if !matches!(timeline.content, TimelineContent::Audio(_)) {
            return Err(format!("Clip {clip} is not an audio clip."));
        }
        let file = timeline
            .file
            .clone()
            .ok_or_else(|| format!("Clip {clip} has no audio file. Save the project first."))?;
        self.load_sample(track, index, file)
    }

    /// Give the patch of `owner`. A Sounder Patch without a patch gives the
    /// default patch of its kind.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner is not a Sounder Patch instrument or effect.
    pub fn patch(&self, owner: PatchOwner) -> Result<Patch, String> {
        match owner {
            PatchOwner::Track(track) => {
                let instrument = self
                    .project
                    .track(track)
                    .and_then(|t| t.instrument.as_ref())
                    .filter(|i| i.kind == InstrumentKind::Patch)
                    .ok_or_else(|| format!("Track {track} has no Sounder Patch instrument."))?;
                Ok(instrument
                    .patch
                    .as_deref()
                    .cloned()
                    .unwrap_or_else(sounder_patch::factory::init_instrument))
            }
            PatchOwner::Device(id) => {
                let device = self
                    .project
                    .device(id)
                    .filter(|d| d.kind == DeviceKind::Patch)
                    .ok_or_else(|| format!("Device {id} is not a Sounder Patch effect."))?;
                Ok(device
                    .patch
                    .as_deref()
                    .cloned()
                    .unwrap_or_else(sounder_patch::factory::init_effect))
            }
        }
    }

    /// Change the patch of `owner` with `edit` in one undo step `label`, and
    /// make a new render graph. Give the result of `edit`.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner has no patch or the edit fails. Then
    /// nothing changes.
    pub fn edit_patch<T>(
        &mut self,
        owner: PatchOwner,
        label: &str,
        edit: impl FnOnce(&mut Patch) -> Result<T, EditError>,
    ) -> Result<T, String> {
        let mut patch = self.patch(owner)?;
        let result = edit(&mut patch).map_err(|e| e.to_string())?;
        self.set_patch(owner, patch, label)?;
        Ok(result)
    }

    /// Replace the patch of `owner` in one undo step `label`, and make a new render graph.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner has no patch, or the patch is of the
    /// other kind (an effect patch for an instrument).
    pub fn set_patch(
        &mut self,
        owner: PatchOwner,
        patch: Patch,
        label: &str,
    ) -> Result<(), String> {
        self.set_patch_merged(owner, patch, label, None)
    }

    /// Replace the patch of `owner` like [`Self::set_patch`]. A change with
    /// the same `merge` key as the last change, soon after it, goes into the
    /// same undo step (a knob drag in the editor).
    ///
    /// # Errors
    ///
    /// Gives a message if the owner has no patch, or the patch is of the other kind.
    pub fn set_patch_merged(
        &mut self,
        owner: PatchOwner,
        patch: Patch,
        label: &str,
        merge: Option<&str>,
    ) -> Result<(), String> {
        let old = self.patch(owner)?;
        if old.kind != patch.kind {
            return Err(format!(
                "The {owner} takes an {} patch, not an {} patch.",
                old.kind.label(),
                patch.kind.label()
            ));
        }
        let patch = patch.normalized();
        if old == patch {
            return Ok(());
        }
        self.checkpoint(label, merge);
        let slot = match owner {
            PatchOwner::Track(track) => self
                .project
                .track_mut(track)
                .and_then(|t| t.instrument.as_mut())
                .map(|i| &mut i.patch),
            PatchOwner::Device(id) => self.project.device_mut(id).map(|d| &mut d.patch),
        };
        if let Some(slot) = slot {
            *slot = Some(Box::new(patch));
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Compile the patch of `owner` and give the errors, or an empty list.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner has no patch.
    pub fn patch_errors(&self, owner: PatchOwner) -> Result<Vec<String>, String> {
        let patch = self.patch(owner)?;
        Ok(sounder_patch::compile(&patch)
            .err()
            .map(|e| e.lines)
            .unwrap_or_default())
    }

    /// Load a patch file, or the factory patch `factory:<NAME>`, into `owner`.
    ///
    /// # Errors
    ///
    /// Gives a message if the file cannot be read or has the other kind.
    pub fn load_patch(&mut self, owner: PatchOwner, source: &str) -> Result<String, String> {
        let patch = match source.strip_prefix("factory:") {
            Some(name) => sounder_patch::factory::by_name(name.trim()).ok_or_else(|| {
                let names: Vec<String> = sounder_patch::factory::all()
                    .into_iter()
                    .map(|p| p.name)
                    .collect();
                format!(
                    "No factory patch `{}`. Factory patches: {}.",
                    name.trim(),
                    names.join(", ")
                )
            })?,
            None => sounder_patch::file::load(Path::new(source))
                .map_err(|e| format!("Cannot load the patch: {e}."))?,
        };
        let name = patch.name.clone();
        self.set_patch(owner, patch, "Load patch")?;
        Ok(name)
    }

    /// Save the patch of `owner` into a `.sounderpatch` file.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner has no patch or the file cannot be written.
    pub fn save_patch(&self, owner: PatchOwner, path: &Path) -> Result<(), String> {
        let patch = self.patch(owner)?;
        sounder_patch::file::save(&patch, path).map_err(|e| format!("Cannot save the patch: {e}."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
    use sounder_patch::ModuleKind;

    #[test]
    fn edits_of_a_patch_are_undo_steps() {
        let mut c = offline_controller();
        let track = c
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Patch))),
                None,
            )
            .unwrap();
        let owner = PatchOwner::Track(track);
        assert_eq!(c.patch(owner).unwrap().name, "Init");
        assert!(c.patch_errors(owner).unwrap().is_empty());
        let id = c
            .edit_patch(owner, "Add module", |p| p.graph.add(ModuleKind::Noise))
            .unwrap();
        assert!(c.patch(owner).unwrap().graph.module(id).is_some());
        c.undo().unwrap();
        assert!(c.patch(owner).unwrap().graph.module(id).is_none());
        assert!(
            c.edit_patch(owner, "Connect", |p| p.graph.connect_named(
                id,
                "Out",
                sounder_patch::ModuleId(1),
                "In"
            ))
            .is_err()
        );
        // An effect patch does not go into an instrument.
        assert!(c.load_patch(owner, "factory:dub delay").is_err());
        assert!(c.load_patch(owner, "factory:nothing").is_err());
        assert_eq!(
            c.load_patch(owner, "factory:Classic subtractive").unwrap(),
            "Classic subtractive"
        );
        assert!(c.patch(PatchOwner::Track(TrackId(99))).is_err());
    }
}
