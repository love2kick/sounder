//! Presets of devices and instruments: list, load and save.
//!
//! Plugins and built-in devices use the same preset files (see [`crate::presets`]).

use std::path::{Path, PathBuf};

use sounder_dsp::param::ParamInfo;
use sounder_engine::{instrument_model_params, model_params};
use sounder_model::{InstrumentKind, PluginPreset, RackOwner};
use sounder_plugin::Owner;

use super::{Controller, NoticeKind};
use crate::presets::{self, PresetEntry};

impl Controller {
    /// Give the plugin ID of the plugin of `owner`, or `None` for a built-in device.
    fn owner_plugin_id(&self, owner: Owner) -> Option<String> {
        let plugin = match owner {
            Owner::Device(id) => self.project.device(id)?.plugin.as_ref(),
            Owner::Chain(id) => self.project.chain_instrument(id)?.plugin.as_ref(),
            Owner::Instrument(track) => self
                .project
                .track(track)?
                .instrument
                .as_ref()?
                .plugin
                .as_ref(),
        };
        plugin.map(|p| p.id.clone())
    }

    /// Give the preset ID of the device of `owner`: the plugin ID, or
    /// `builtin.<label>` for a built-in device. `None` if `owner` does not exist.
    pub fn preset_id(&self, owner: Owner) -> Option<String> {
        if let Some(id) = self.owner_plugin_id(owner) {
            return Some(id);
        }
        let label = match owner {
            Owner::Device(id) => self.project.device(id)?.kind.label(),
            // A chain instrument with an owner is a plugin: it has a plugin ID.
            Owner::Chain(_) => return None,
            Owner::Instrument(track) => {
                let kind = self.project.track(track)?.instrument.as_ref()?.kind;
                (kind != InstrumentKind::Plugin).then(|| kind.label())?
            }
        };
        Some(presets::builtin_id(label))
    }

    /// Give the rack of `owner`, or `None` if the device or the instrument is not a rack.
    fn rack_owner(&self, owner: Owner) -> Option<RackOwner> {
        let rack = match owner {
            Owner::Device(id) => RackOwner::Device(id),
            Owner::Instrument(track) => RackOwner::Instrument(track),
            Owner::Chain(_) => return None,
        };
        self.project.rack(rack).map(|_| rack)
    }

    /// Give the parameter list of the built-in device of `owner`.
    fn builtin_params(&self, owner: Owner) -> Option<&'static [ParamInfo]> {
        match owner {
            Owner::Device(id) => self.project.device(id).map(model_params),
            Owner::Chain(id) => self
                .project
                .chain_instrument(id)
                .map(|i| instrument_model_params(&i.model())),
            Owner::Instrument(track) => self
                .project
                .track(track)?
                .instrument
                .as_ref()
                .map(instrument_model_params),
        }
    }

    /// List the factory and user presets of the device of `owner`.
    pub fn presets(&self, owner: Owner) -> Vec<PresetEntry> {
        let Some(id) = self.preset_id(owner) else {
            return Vec::new();
        };
        presets::list(
            &id,
            presets::factory_root().as_deref(),
            presets::user_root().as_deref(),
        )
    }

    /// The name of the last preset that the device of `owner` loaded or saved.
    pub fn preset_name(&self, owner: Owner) -> Option<&str> {
        self.preset_names.get(&owner).map(String::as_str)
    }

    /// Load the preset file `path` into the device of `owner`. It is one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the file is not a preset of this device or a plugin does not run.
    pub fn load_preset(&mut self, owner: Owner, path: &Path) -> Result<(), String> {
        let (preset, values, kit) = self.preset_values(owner, path, true)?;
        self.checkpoint(&format!("Load preset {}", preset.name), None);
        let rack = self.rack_owner(owner);
        let name = preset.name.clone();
        put_preset(&mut self.project, owner, rack, preset, values);
        self.preset_names.insert(owner, name);
        // A drum kit preset gives the samples of all pads (D121).
        let files = match (owner, kit) {
            (Owner::Instrument(track), Some(kit)) => {
                Some((track, self.put_kit_samples(track, kit.samples)))
            }
            _ => None,
        };
        // The new graph has the new values. A plugin instance or a built-in
        // device with its running state moves to it.
        self.rebuild_graph();
        if let Some((track, files)) = files {
            self.import_kit_samples(track, files);
        }
        Ok(())
    }

    /// Give a copy of the project with the preset `path` in the device of
    /// `owner`, as [`Self::load_preset`] loads it. The project and the
    /// running plugins do not change: a plugin preset loads into a
    /// temporary instance for its values.
    ///
    /// # Errors
    ///
    /// Gives a message if the file is not a preset of this device or a plugin does not run.
    pub fn project_with_preset(
        &mut self,
        owner: Owner,
        path: &Path,
    ) -> Result<(sounder_model::Project, String), String> {
        let (preset, values, _) = self.preset_values(owner, path, false)?;
        let mut project = self.project.clone();
        let name = preset.name.clone();
        put_preset(&mut project, owner, self.rack_owner(owner), preset, values);
        Ok((project, name))
    }

    /// Read a preset of the device of `owner` and give it with its values.
    /// A plugin preset loads into the running plugin when `live` and the
    /// plugin runs, else into a temporary instance. Without audio output no
    /// plugin runs: the state goes into the model and the next graph loads it.
    /// A drum machine preset with a kit file or samples gives the kit
    /// values and the pad samples too (see [`crate::kit::preset_kit`]).
    fn preset_values(
        &mut self,
        owner: Owner,
        path: &Path,
        live: bool,
    ) -> Result<(PluginPreset, Vec<f32>, Option<crate::kit::Kit>), String> {
        let id = self.preset_id(owner).ok_or("The device does not exist.")?;
        let preset = presets::read(path)?;
        if preset.plugin_id != id {
            let catalog = self.plugin_catalog();
            let plugins: Vec<_> = catalog
                .effects()
                .chain(catalog.instruments())
                .cloned()
                .collect();
            let device = crate::browser::preset_device(&preset.plugin_id, &plugins);
            return Err(format!("The preset is for {device}."));
        }
        let state = preset.state.as_deref().ok_or("The preset has no state.")?;
        let mut drum_kit = None;
        let values = if self.owner_plugin_id(owner).is_none() {
            let params = self
                .builtin_params(owner)
                .ok_or("The device does not exist.")?;
            let kit = match owner {
                Owner::Instrument(track) if self.pad_notes(track).is_some() => {
                    crate::kit::preset_kit(&String::from_utf8_lossy(state))?
                }
                _ => None,
            };
            let base = kit.as_ref().map_or(&[][..], |kit| kit.params.as_slice());
            let values = presets::decode_values_over(params, base, state)?;
            drum_kit = kit;
            values
        } else if live && self.plugins.status(owner).is_some() {
            self.plugins
                .load_preset_state(owner, state)
                .map_err(|e| format!("Cannot load the preset: {e}."))?
        } else {
            self.plugins
                .describe_state(&id, state)
                .map_err(|e| format!("Cannot load the preset: {e}."))?
                .1
        };
        Ok((preset, values, drum_kit))
    }

    /// Load the next (`step` = 1) or the previous (`step` = -1) preset of the list.
    ///
    /// # Errors
    ///
    /// Gives a message if the device has no presets or the load fails.
    pub fn step_preset(&mut self, owner: Owner, step: isize) -> Result<(), String> {
        let list = self.presets(owner);
        if list.is_empty() {
            return Err("The device has no presets.".into());
        }
        let current = self
            .preset_name(owner)
            .and_then(|name| list.iter().position(|e| e.name == name));
        let next = match current {
            Some(index) => (index as isize + step).rem_euclid(list.len() as isize) as usize,
            None if step < 0 => list.len() - 1,
            None => 0,
        };
        self.load_preset(owner, &list[next].path)
    }

    /// Give the tags of the current preset of the device of `owner`: the
    /// tags of the preset file with the name of [`Controller::preset_name`].
    /// A Sounder Patch without a preset gives the tags of its patch. Reads
    /// the preset files: call it for a user action, not in each frame.
    pub fn preset_tags(&self, owner: Owner) -> Vec<String> {
        let Some(name) = self.preset_name(owner) else {
            // A patch has its own tags.
            return self
                .patch_owner(owner)
                .and_then(|patch| self.patch(patch).ok())
                .map(|patch| patch.tags)
                .unwrap_or_default();
        };
        self.presets(owner)
            .into_iter()
            .find(|entry| entry.name == name)
            .and_then(|entry| presets::read(&entry.path).ok())
            .map(|preset| preset.tags)
            .unwrap_or_default()
    }

    /// Give the preset state of the device of `owner`: the plugin state, or
    /// the values of a built-in device. A drum machine adds the lines of its
    /// pad samples (see [`crate::kit::encode_pad_samples`]) and leaves out the
    /// mutes and the solos of the pads: all pads of a loaded preset play. A Synth v2 adds the kit line of its
    /// routes (see [`sounder_synths::kit`]), the line of its wavetables
    /// (see [`presets::encode_waves`]) and the line of its voice route (see
    /// [`presets::encode_route`]). A Sounder Patch adds the line of its patch
    /// (see [`presets::encode_patch`]).
    ///
    /// # Errors
    ///
    /// Gives a message if the device does not exist or a plugin does not run.
    pub(super) fn preset_state(&mut self, owner: Owner) -> Result<Vec<u8>, String> {
        if self.owner_plugin_id(owner).is_some() {
            return self
                .base_plugin_state(owner)
                .ok_or_else(|| "The plugin does not run or cannot save its state.".to_owned());
        }
        let mut state = self
            .builtin_state(owner)
            .ok_or_else(|| "The device does not exist.".to_owned())?;
        // A drum machine preset keeps its samples (D121).
        if let Owner::Instrument(track) = owner
            && let Some(samples) = self.pad_samples(track)
        {
            state = crate::kit::without_pad_mutes(&state);
            state.extend(crate::kit::encode_pad_samples(&samples).into_bytes());
        }
        Ok(state)
    }

    /// Give the state of the built-in device of `owner` as
    /// [`Self::preset_state`] saves it, or `None` if it does not exist.
    pub fn builtin_state(&self, owner: Owner) -> Option<Vec<u8>> {
        let params = self.builtin_params(owner)?;
        let values = match owner {
            Owner::Device(id) => self.project.device(id).map(|d| d.params.as_slice()),
            Owner::Chain(id) => self
                .project
                .chain_instrument(id)
                .map(|i| i.params.as_slice()),
            Owner::Instrument(track) => self
                .project
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .map(|i| i.params.as_slice()),
        }
        .unwrap_or_default();
        let mut state = presets::encode_values(params, values);
        if let Owner::Instrument(track) = owner
            && let Ok(place) = self.mods(super::mods::ModOwner::Track(track))
        {
            state.extend(sounder_synths::kit::encode_kit(&place.mods).into_bytes());
        }
        if let Owner::Instrument(track) = owner
            && let Ok(waves) = self.waves(super::mods::ModOwner::Track(track))
        {
            state.extend(presets::encode_waves(&waves).into_bytes());
        }
        if let Owner::Instrument(track) = owner
            && let Ok(route) = self.route(super::mods::ModOwner::Track(track))
        {
            state.extend(presets::encode_route(route).into_bytes());
        }
        let patch_owner = match owner {
            Owner::Instrument(track) => Some(super::PatchOwner::Track(track)),
            Owner::Device(id) => Some(super::PatchOwner::Device(id)),
            Owner::Chain(_) => None,
        };
        if let Some(patch) = patch_owner.and_then(|o| self.patch(o).ok()) {
            state.extend(presets::encode_patch(&patch).into_bytes());
        }
        Some(state)
    }

    /// Put the preset state `state` (as [`Self::builtin_state`] gives it)
    /// into the built-in device of `owner` in one undo step `label`: the
    /// values, and for a Synth v2 the Mod kit, the tables and the voice
    /// route. The preset name stays.
    ///
    /// # Errors
    ///
    /// Gives a message if the device is not a built-in device or the state is not valid.
    pub fn apply_builtin_state(
        &mut self,
        owner: Owner,
        state: Vec<u8>,
        label: &str,
    ) -> Result<(), String> {
        if self.owner_plugin_id(owner).is_some() {
            return Err("A plugin keeps its own state.".into());
        }
        let params = self
            .builtin_params(owner)
            .ok_or("The device does not exist.")?;
        let values = presets::decode_values(params, &state)?;
        let preset = PluginPreset {
            plugin_id: self.preset_id(owner).unwrap_or_default(),
            name: String::new(),
            state: Some(state),
            rack: None,
            tags: Vec::new(),
        };
        self.checkpoint(label, None);
        put_preset(&mut self.project, owner, None, preset, values);
        self.rebuild_graph();
        Ok(())
    }

    /// Save the current state of the device of `owner` as the user preset
    /// `name` with `tags` (the first tag is the category in the browser).
    ///
    /// # Errors
    ///
    /// Gives a message if a plugin does not run or has no state, or the file cannot be written.
    pub fn save_preset(
        &mut self,
        owner: Owner,
        name: &str,
        tags: Vec<String>,
    ) -> Result<PathBuf, String> {
        let plugin_id = self.preset_id(owner).ok_or("The device does not exist.")?;
        // A patch keeps the name and the tags of its preset.
        if let Some(patch_owner) = self.patch_owner(owner) {
            let mut patch = self.patch(patch_owner)?;
            patch.name = name.trim().to_owned();
            patch.tags.clone_from(&tags);
            self.set_patch(patch_owner, patch, "Save patch")?;
        }
        let state = self.preset_state(owner)?;
        let root = presets::user_root().ok_or("The data folder is unknown.")?;
        let rack = self
            .rack_owner(owner)
            .and_then(|rack| self.project.rack(rack))
            .cloned();
        let preset = PluginPreset {
            plugin_id,
            name: name.trim().to_owned(),
            state: Some(state),
            rack,
            tags,
        };
        let path = presets::save(&root, &preset)?;
        self.notice(
            NoticeKind::Info,
            format!("Saved the preset '{}'.", preset.name),
        );
        self.preset_names.insert(owner, preset.name);
        Ok(path)
    }

    /// Tell if the plugin of `owner` is FM6, the plugin that reads SysEx voices.
    pub fn is_fm6(&self, owner: Owner) -> bool {
        self.owner_plugin_id(owner).as_deref() == Some(sounder_fm6::ID)
    }

    /// Import the voices of a SysEx file (one voice or a bank of 32) as user presets of FM6.
    /// Then load the first voice into the plugin of `owner` (one undo step).
    ///
    /// The presets get the file name, the voice number and the voice name. Give the number of voices.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin is not FM6, the file is not a voice or a
    /// bank, or a preset cannot be written.
    pub fn import_sysex(&mut self, owner: Owner, path: &Path) -> Result<usize, String> {
        if !self.is_fm6(owner) {
            return Err("SysEx voices are for the FM6 plugin.".into());
        }
        let bytes =
            std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}.", path.display()))?;
        let decoded = sounder_fm6::sysex::decode(&bytes).map_err(|e| e.to_string())?;
        if !decoded.checksum_ok {
            self.notice(
                NoticeKind::Info,
                format!(
                    "The checksum of {} is wrong. The voices load, but some values can be wrong.",
                    path.display()
                ),
            );
        }
        let root = presets::user_root().ok_or("The data folder is unknown.")?;
        let stem = path
            .file_stem()
            .map_or_else(|| "SysEx".to_owned(), |s| s.to_string_lossy().into_owned());
        let mut first = None;
        for (number, voice) in decoded.voices.iter().enumerate() {
            let name = if decoded.voices.len() == 1 {
                format!("{stem} {}", voice.name())
            } else {
                format!("{stem} {:02} {}", number + 1, voice.name())
            };
            let preset = PluginPreset {
                plugin_id: sounder_fm6::ID.to_owned(),
                name: file_safe(&name),
                state: Some(sounder_fm6::voice_state(voice).into_bytes()),
                rack: None,
                tags: Vec::new(),
            };
            let saved = presets::save(&root, &preset)?;
            first.get_or_insert(saved);
        }
        if let Some(first) = first {
            self.load_preset(owner, &first)?;
        }
        Ok(decoded.voices.len())
    }

    /// Save the state of the VST3 plugin of `owner` as a `.vstpreset` file.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin is not a VST3 plugin in the Sounder
    /// process or the file cannot be written.
    pub fn export_vstpreset(&mut self, owner: Owner, path: &Path) -> Result<(), String> {
        let base = self.plugin_params(owner).unwrap_or_default().to_vec();
        self.plugins
            .export_vstpreset(owner, &base, path)
            .map_err(|e| format!("Cannot save the VST3 preset: {e}."))
    }

    /// Load a `.vstpreset` file into the VST3 plugin of `owner`. It is one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin is not a VST3 plugin in the Sounder
    /// process or the file is not a preset of this plugin.
    pub fn import_vstpreset(&mut self, owner: Owner, path: &Path) -> Result<(), String> {
        let values = self
            .plugins
            .import_vstpreset(owner, path)
            .map_err(|e| format!("Cannot load the VST3 preset: {e}."))?;
        let state = self.plugins.live_state(owner);
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.checkpoint(&format!("Load preset {name}"), None);
        if let Some(plugin) = self.plugin_ref_mut(owner) {
            plugin.state = state;
        }
        if let Some(params) = self.plugin_params_mut(owner) {
            *params = values;
        }
        self.preset_names.insert(owner, name);
        self.rebuild_graph();
        Ok(())
    }

    /// Export the current voice of the FM6 plugin of `owner` as a single voice SysEx file.
    ///
    /// A voice without a name gets the name of the last preset.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin is not FM6, does not run, or the file cannot be written.
    pub fn export_sysex(&mut self, owner: Owner, path: &Path) -> Result<(), String> {
        if !self.is_fm6(owner) {
            return Err("SysEx voices are for the FM6 plugin.".into());
        }
        let state = self
            .base_plugin_state(owner)
            .ok_or("The plugin does not run or cannot save its state.")?;
        let mut voice = sounder_fm6::state_voice(&String::from_utf8_lossy(&state))
            .map_err(|e| format!("Cannot read the plugin state: {e}."))?;
        if voice.name().is_empty()
            && let Some(name) = self.preset_name(owner)
        {
            voice.set_name(name);
        }
        std::fs::write(path, sounder_fm6::sysex::encode_voice(&voice))
            .map_err(|e| format!("Cannot write {}: {e}.", path.display()))
    }
}

/// Put the values and the state of `preset` into the device of `owner` in
/// `project`, and its rack into `rack`.
fn put_preset(
    project: &mut sounder_model::Project,
    owner: Owner,
    rack: Option<RackOwner>,
    preset: PluginPreset,
    values: Vec<f32>,
) {
    let model = match owner {
        Owner::Device(id) => project
            .device_mut(id)
            .map(|d| (&mut d.params, d.plugin.as_mut())),
        Owner::Chain(id) => project
            .chain_instrument_mut(id)
            .map(|i| (&mut i.params, i.plugin.as_mut())),
        Owner::Instrument(track) => project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
            .map(|i| (&mut i.params, i.plugin.as_mut())),
    };
    let patch = preset
        .state
        .as_deref()
        .and_then(|state| presets::decode_patch(&String::from_utf8_lossy(state)));
    if let Some((params, plugin_ref)) = model {
        *params = values;
        if let Some(plugin_ref) = plugin_ref {
            plugin_ref.state = preset.state;
        } else if let Owner::Instrument(track) = owner
            && let Some(instrument) = project.track_mut(track).and_then(|t| t.instrument.as_mut())
            && instrument.kind == InstrumentKind::Synth2
        {
            // A Synth v2 preset has its routes in the kit line, its tables in
            // the wavetable line and its voice route in the route line. A
            // preset without them has none.
            let state = String::from_utf8_lossy(preset.state.as_deref().unwrap_or_default());
            instrument.mods = sounder_synths::kit::decode_kit(&state);
            instrument.waves = presets::decode_waves(&state);
            instrument.route = presets::decode_route(&state);
        }
    }
    // A Sounder Patch preset has its patch in the patch line. A preset
    // without it, or with a patch of the other kind, keeps the patch.
    let slot = match owner {
        Owner::Device(id) => project
            .device_mut(id)
            .filter(|d| d.kind == sounder_engine::DeviceKind::Patch)
            .map(|d| (&mut d.patch, sounder_patch::PatchKind::Effect)),
        Owner::Instrument(track) => project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
            .filter(|i| i.kind == InstrumentKind::Patch)
            .map(|i| (&mut i.patch, sounder_patch::PatchKind::Instrument)),
        Owner::Chain(_) => None,
    };
    if let (Some((slot, kind)), Some(patch)) = (slot, patch)
        && patch.kind == kind
    {
        *slot = Some(Box::new(patch));
    }
    if let (Some(rack_model), Some(owner)) = (preset.rack, rack) {
        project.replace_rack(owner, rack_model);
    }
}

/// Give a preset name that is a valid file name on all systems.
fn file_safe(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    safe.trim().trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_names_become_safe_file_names() {
        assert_eq!(file_safe("bank 01 E.PIANO 1"), "bank 01 E.PIANO 1");
        assert_eq!(file_safe("bank 02 A/B:C*?"), "bank 02 A-B-C--");
        assert_eq!(file_safe(" name.\u{7}"), "name");
    }

    #[test]
    fn a_plugin_preset_loads_without_audio_output() {
        use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
        use sounder_plugin::catalog::{self, Scanner};

        crate::controller::register_builtin_synths();
        let empty = std::env::temp_dir().join(format!(
            "sounder-test-preset-offline-{}",
            std::process::id()
        ));
        let mut controller = offline_controller();
        controller
            .plugins
            .set_catalog(catalog::scan(&[empty], &Scanner::InProcess, None, false));
        // D97: the presets of all four synth plugins, also with sample zones.
        for (id, preset) in [
            (sounder_supernova::ID, "Acid Saw"),
            (sounder_mono::ID, "Seq Acid Line"),
            (sounder_fm6::ID, "Matrix Bell 8"),
            (sounder_workstation::ID, "Bright Piano"),
            (sounder_workstation::ID, "Demo Drum Kit"),
        ] {
            let choice = InstrumentChoice::Plugin(id.into());
            let track = controller
                .add_track(NewTrack::Midi(Some(choice)), None)
                .unwrap();
            let owner = Owner::Instrument(track);
            let before = controller.plugin_params_mut(owner).unwrap().clone();
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("presets")
                .join(id)
                .join(format!("{preset}.sounderpreset"));
            controller.load_preset(owner, &path).unwrap();
            let state = presets::read(&path).unwrap().state;
            assert_eq!(controller.plugin_ref(owner).unwrap().state, state);
            assert_ne!(
                controller.plugin_params_mut(owner).unwrap(),
                &before,
                "{preset}"
            );
            assert_eq!(controller.preset_name(owner), Some(preset));
        }
    }

    #[test]
    fn a_synth2_preset_keeps_its_routes() {
        use crate::controller::mods::ModOwner;
        use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
        use sounder_modkit::{LfoDef, ModPatch, Route, Source};

        let mut controller = offline_controller();
        let mut add = || {
            controller
                .add_track(
                    NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
                    None,
                )
                .unwrap()
        };
        let (first, second) = (add(), add());
        let patch = ModPatch {
            routes: vec![Route::new(Source::Lfo(2), 36, 0.5)],
            lfos: vec![LfoDef::default()],
            ..ModPatch::default()
        };
        controller
            .set_mods(ModOwner::Track(first), patch.clone())
            .unwrap();
        let owner = Owner::Instrument(first);
        let preset = PluginPreset {
            plugin_id: controller.preset_id(owner).unwrap(),
            name: "Moving".into(),
            state: Some(controller.preset_state(owner).unwrap()),
            rack: None,
            tags: Vec::new(),
        };
        let root =
            std::env::temp_dir().join(format!("sounder-test-kit-preset-{}", std::process::id()));
        let path = presets::save(&root, &preset).unwrap();
        controller
            .load_preset(Owner::Instrument(second), &path)
            .unwrap();
        let loaded = controller.mods(ModOwner::Track(second)).unwrap().mods;
        assert_eq!(*loaded, patch);
        // The values still read: the kit line is not a value.
        assert_eq!(
            controller
                .project()
                .track(second)
                .unwrap()
                .instrument
                .as_ref()
                .unwrap()
                .params,
            controller
                .project()
                .track(first)
                .unwrap()
                .instrument
                .as_ref()
                .unwrap()
                .params
        );
        std::fs::remove_dir_all(&root).ok();
    }
}
