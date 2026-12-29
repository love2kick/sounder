//! One change of the full state of a synth: the parameters, the Mod kit,
//! the wavetables, the voice route, the sample zones, the frame tables and the Sounder Patch.
//!
//! The MCP tool `synth_patch_write` reads its JSON into a [`SynthEdit`] and
//! applies it here with the setters of each part, as one undo step.
//! `render_variants` puts the same edit into a copy of the project.

use sounder_core::route::RoutePatch;
use sounder_core::wave::WavePatch;
use sounder_core::zones::{ZoneMap, replace_zones};
use sounder_engine::{DeviceId, TrackId};
use sounder_mdrc::{FrameTables, replace_frame_tables};
use sounder_model::{PluginRef, Project};
use sounder_modkit::ModPatch;
use sounder_patch::Patch;
use sounder_synths::kit::replace_kit;

use super::Controller;
use super::mods::ModOwner;
use super::patches::PatchOwner;

/// The synth whose state an edit changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SynthOwner {
    /// The instrument of a MIDI track.
    Track(TrackId),
    /// A Sounder Patch effect device.
    Device(DeviceId),
}

impl std::fmt::Display for SynthOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Track(track) => write!(f, "track {track}"),
            Self::Device(device) => write!(f, "device {device}"),
        }
    }
}

/// The new state of the parts of a synth. `None` keeps a part.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SynthEdit {
    /// The parameter changes: index and value.
    pub params: Vec<(usize, f32)>,
    /// The new Mod kit patch.
    pub mods: Option<ModPatch>,
    /// The new wavetables and remap curves.
    pub waves: Option<WavePatch>,
    /// The new voice route and drawn filter responses.
    pub route: Option<RoutePatch>,
    /// The new Sounder Patch.
    pub patch: Option<Patch>,
    /// The new sample zones of a Workstation.
    pub zones: Option<ZoneMap>,
    /// The new frame tables of an MDRC.
    pub frame_tables: Option<FrameTables>,
}

impl SynthEdit {
    /// Tell if the edit changes nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Give the state text of a Sounder synth, or a state without values if it has none.
fn state_text(plugin: &PluginRef) -> String {
    plugin.state.as_deref().map_or_else(
        || sounder_synths::params::STATE_HEADER.to_owned(),
        |state| String::from_utf8_lossy(state).into_owned(),
    )
}

impl Controller {
    /// Apply `edit` to the synth of `owner` as one undo step `label`. If a
    /// part fails, the parts before it are undone.
    ///
    /// # Errors
    ///
    /// Gives the message of the part that failed.
    pub fn apply_synth_edit(
        &mut self,
        owner: SynthOwner,
        edit: SynthEdit,
        label: &str,
    ) -> Result<(), String> {
        self.in_one_step(label, |c| c.apply_synth_parts(owner, edit))
    }

    /// Run `change` as one undo step `label`. If it fails, its edits are undone
    /// and leave no redo step.
    ///
    /// # Errors
    ///
    /// Gives the message of `change`.
    pub fn in_one_step<T>(
        &mut self,
        label: &str,
        change: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        // The try gets its own step: it must not go into the step of `change`.
        self.keep_try_for_edit();
        // A mark: a full history keeps its length while it gets new steps.
        let mark = self.history_mark();
        let result = change(self);
        let steps = self.history_steps_to(mark).unwrap_or(0);
        if steps > 0 {
            if result.is_ok() {
                self.squash_history(self.history_depth() - steps, label);
            } else {
                self.step_history(-(steps as i32));
                self.history.clear_redo();
            }
        }
        result
    }

    /// Apply each part of `edit` with its own setter.
    fn apply_synth_parts(&mut self, owner: SynthOwner, edit: SynthEdit) -> Result<(), String> {
        match owner {
            SynthOwner::Track(track) => {
                let kit = ModOwner::Track(track);
                if let Some(waves) = edit.waves {
                    self.set_waves(kit, waves, &[])?;
                }
                if let Some(route) = edit.route {
                    self.set_route(kit, route, &[])?;
                }
                if let Some(mods) = edit.mods {
                    self.set_mods(kit, mods)?;
                }
                if let Some(zones) = edit.zones {
                    self.set_zones(kit, zones)?;
                }
                if let Some(tables) = edit.frame_tables {
                    self.set_frame_tables(kit, &tables)?;
                }
                if !edit.params.is_empty() {
                    self.set_instrument_params(track, &edit.params)?;
                }
                if let Some(patch) = edit.patch {
                    self.set_patch(PatchOwner::Track(track), patch, "Patch")?;
                }
            }
            SynthOwner::Device(id) => {
                if edit.mods.is_some()
                    || edit.waves.is_some()
                    || edit.route.is_some()
                    || edit.zones.is_some()
                    || edit.frame_tables.is_some()
                {
                    return Err(format!(
                        "Device {id} takes only a patch, no other part of a synth."
                    ));
                }
                if let Some(patch) = edit.patch {
                    self.set_patch(PatchOwner::Device(id), patch, "Patch")?;
                }
                for (index, value) in edit.params {
                    self.set_device_param(id, index, value)?;
                }
            }
        }
        Ok(())
    }

    /// Give a copy of the project with `edit` applied to the synth of
    /// `owner`, as [`Self::apply_synth_edit`] applies it. The project and
    /// the engine do not change. Call [`Self::store_plugin_states`] first, so
    /// that the plugin states of the copy are new.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner does not exist or a parameter is gone.
    pub fn project_with_synth_edit(
        &self,
        owner: SynthOwner,
        edit: &SynthEdit,
    ) -> Result<Project, String> {
        let mut project = self.project.clone();
        match owner {
            SynthOwner::Track(track) => {
                for &(index, value) in &edit.params {
                    super::midi::store_instrument_param(&mut project, track, index, value)?;
                }
                let instrument = project
                    .track_mut(track)
                    .and_then(|t| t.instrument.as_mut())
                    .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
                if let Some(mods) = &edit.mods {
                    let mods = mods.clone().normalized();
                    match &mut instrument.plugin {
                        // The plugins with the kit keep it in their state (see `set_mods`).
                        Some(plugin) => {
                            let state = state_text(plugin);
                            plugin.state = Some(replace_kit(&state, &mods).into_bytes());
                        }
                        None => instrument.mods = mods,
                    }
                }
                if let (Some(zones), Some(plugin)) = (&edit.zones, &mut instrument.plugin) {
                    let state = state_text(plugin);
                    plugin.state =
                        Some(replace_zones(&state, &zones.clone().normalized()).into_bytes());
                }
                if let (Some(tables), Some(plugin)) = (&edit.frame_tables, &mut instrument.plugin) {
                    let state = state_text(plugin);
                    plugin.state = Some(replace_frame_tables(&state, tables).into_bytes());
                }
                if let Some(waves) = &edit.waves {
                    instrument.waves = waves.clone().normalized();
                }
                if let Some(route) = &edit.route {
                    instrument.route = route.clone().normalized();
                }
                if let Some(patch) = &edit.patch {
                    instrument.patch = Some(Box::new(patch.clone().normalized()));
                }
            }
            SynthOwner::Device(id) => {
                for &(index, value) in &edit.params {
                    super::devices::store_device_param(&mut project, id, index, value)?;
                }
                if let Some(patch) = &edit.patch {
                    let patch = Some(Box::new(patch.clone().normalized()));
                    if let Some(chain) = project.chain_patch_mut(id) {
                        chain.patch = patch;
                    } else {
                        let device = project.device_mut(id);
                        device
                            .ok_or_else(|| format!("Device {id} does not exist."))?
                            .patch = patch;
                    }
                }
            }
        }
        Ok(project)
    }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::synth2;
    use sounder_engine::InstrumentKind;
    use sounder_modkit::{Route, Source};

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    #[test]
    fn an_edit_is_one_undo_step_and_a_copy_gets_the_same_state() {
        let mut c = offline_controller();
        let track = c
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
                None,
            )
            .unwrap();
        let cutoff = synth2::FILTER1 + synth2::CUTOFF;
        let mut mods = ModPatch::default();
        mods.routes
            .push(Route::new(Source::Lfo(2), cutoff as u16, 0.4));
        let edit = SynthEdit {
            params: vec![(cutoff, 900.0)],
            mods: Some(mods),
            route: Some(RoutePatch {
                links: RoutePatch::classic_links(true),
                ..RoutePatch::default()
            }),
            ..SynthEdit::default()
        };
        let copy = c
            .project_with_synth_edit(SynthOwner::Track(track), &edit)
            .unwrap();
        let depth = c.history_depth();
        c.apply_synth_edit(SynthOwner::Track(track), edit, "Synth patch")
            .unwrap();
        assert_eq!(c.history_depth(), depth + 1);
        let now = c
            .project()
            .track(track)
            .unwrap()
            .instrument
            .clone()
            .unwrap();
        let other = copy.track(track).unwrap().instrument.clone().unwrap();
        assert_eq!(now.params, other.params);
        assert_eq!(now.mods, other.mods);
        assert_eq!(now.route, other.route);
        assert_eq!(now.mods.routes.len(), 1);
        c.undo().unwrap();
        let before = c
            .project()
            .track(track)
            .unwrap()
            .instrument
            .clone()
            .unwrap();
        assert!(before.mods.routes.is_empty() && before.route.is_empty());
        // A part that fails takes back the parts before it.
        let wrong = SynthEdit {
            params: vec![(cutoff, 500.0)],
            patch: Some(sounder_patch::factory::init_instrument()),
            ..SynthEdit::default()
        };
        assert!(
            c.apply_synth_edit(SynthOwner::Track(track), wrong, "Synth patch")
                .is_err()
        );
        assert_eq!(c.history_depth(), depth);
    }
}
