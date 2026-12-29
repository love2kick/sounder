//! The sample zones of the plugin Workstation (phase 110).
//!
//! The zones are a line of the plugin state (see [`sounder_core::zones`]).
//! A change loads the state with the new line into the running plugin: the
//! plugin reads the files off the audio thread. The model keeps the state.
//! The paths in the model are absolute, a project file has them relative to
//! its folder.

use std::path::{Path, PathBuf};

use sounder_core::zones::{
    EmbeddedSample, MAX_EMBED_SECONDS, MAX_ZONES, ZoneDef, ZoneMap, decode_zones, key_from_name,
};
use sounder_model::{ClipId, RackOwner, TimelineContent};
use sounder_plugin::Owner;
use sounder_workstation::samples::USER_SAMPLE;

use super::Controller;
use super::mods::ModOwner;

/// The undo label of a change of the zones.
const LABEL: &str = "Sample zones";

/// The keys of a new zone from one file: an octave down and up from its root.
const ONE_FILE_SPAN: u8 = 12;

impl Controller {
    /// Give the plugin owner of the Workstation of `owner`.
    pub(super) fn workstation(&self, owner: ModOwner) -> Result<Owner, String> {
        self.synth_plugin(
            owner,
            sounder_workstation::ID,
            ("sample zones", "Workstation"),
        )
    }

    /// Give the plugin owner of the instrument of `owner` if it is the plugin with the ID `id`.
    ///
    /// # Errors
    ///
    /// Gives a message for another instrument: it does not have the `parts` that `synth` has.
    pub(super) fn synth_plugin(
        &self,
        owner: ModOwner,
        id: &str,
        (parts, synth): (&str, &str),
    ) -> Result<Owner, String> {
        let (plugin, plugin_owner) = match owner {
            ModOwner::Track(track) => {
                let instrument = self
                    .project
                    .track(track)
                    .and_then(|t| t.instrument.as_ref())
                    .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
                (&instrument.plugin, Some(Owner::Instrument(track)))
            }
            ModOwner::Chain(track, chain) => {
                let instrument = self
                    .project
                    .rack(RackOwner::Instrument(track))
                    .and_then(|r| r.chains.get(chain))
                    .and_then(|c| c.instrument.as_ref())
                    .ok_or_else(|| format!("The {owner} has no instrument."))?;
                (&instrument.plugin, instrument.id.map(Owner::Chain))
            }
        };
        match plugin {
            Some(plugin) if plugin.id == id => {
                plugin_owner.ok_or_else(|| format!("The instrument of the {owner} does not run."))
            }
            _ => Err(format!(
                "The instrument of the {owner} has no {parts}. {synth} has them."
            )),
        }
    }

    /// Give the sample zones of the Workstation of `owner`.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not a Workstation.
    pub fn zones(&self, owner: ModOwner) -> Result<ZoneMap, String> {
        let plugin = self.workstation(owner)?;
        Ok(self
            .plugin_ref(plugin)
            .and_then(|p| p.state.as_deref())
            .map(|state| decode_zones(&String::from_utf8_lossy(state)))
            .unwrap_or_default())
    }

    /// Replace the sample zones of the Workstation of `owner` in one undo
    /// step. A map with zones sets "Osc 1 sample" to "User" if no
    /// oscillator plays the user multisample.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not a Workstation or the plugin
    /// cannot load the state.
    pub fn set_zones(&mut self, owner: ModOwner, map: ZoneMap) -> Result<(), String> {
        let map = map.normalized();
        if self.zones(owner)? == map {
            return Ok(());
        }
        let plugin = self.workstation(owner)?;
        let state = self.load_zones(plugin, &map)?;
        self.keep_zones(owner, plugin, state, &map, None)
    }

    /// Replace the sample zones of the Workstation of `owner` for a step of a drag of the value
    /// `value` (any name). All steps of the drag are one undo step.
    ///
    /// The project gets the zones at once. The plugin reads its samples again for new zones, so
    /// it gets only some steps of a fast drag, and the last one always (see [`super::zone_loads`]).
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not a Workstation or the plugin cannot load the state.
    pub fn drag_zones(&mut self, owner: ModOwner, map: ZoneMap, value: &str) -> Result<(), String> {
        let map = map.normalized();
        if self.zones(owner)? == map {
            return Ok(());
        }
        let plugin = self.workstation(owner)?;
        let state = match self.state_before_load(plugin, &map) {
            Some(state) => state,
            None => self.load_zones(plugin, &map)?,
        };
        let merge = format!("zones {owner} {value}");
        self.keep_zones(owner, plugin, state, &map, Some(&merge))
    }

    /// Keep `state`, the state of `plugin` with the zones `map`, in the project.
    fn keep_zones(
        &mut self,
        owner: ModOwner,
        plugin: Owner,
        state: Vec<u8>,
        map: &ZoneMap,
        merge: Option<&str>,
    ) -> Result<(), String> {
        self.checkpoint(LABEL, merge);
        if let Some(plugin_ref) = self.plugin_ref_mut(plugin) {
            plugin_ref.state = Some(state);
        }
        if !map.is_empty() {
            self.play_user_sample(owner, plugin)?;
        }
        Ok(())
    }

    /// Set "Osc 1 sample" of the Workstation of `owner` to "User" if no
    /// oscillator plays the user multisample.
    fn play_user_sample(&mut self, owner: ModOwner, plugin: Owner) -> Result<(), String> {
        use sounder_workstation::index::{OSC_MODE, OSC1_SAMPLE, OSC2_SAMPLE};
        let params = self.plugin_params_mut(plugin).cloned().unwrap_or_default();
        let value = |index: usize| params.get(index).copied().unwrap_or_default();
        let user = USER_SAMPLE as f32;
        let plays =
            value(OSC1_SAMPLE) == user || (value(OSC_MODE) >= 0.5 && value(OSC2_SAMPLE) == user);
        if plays {
            return Ok(());
        }
        match owner {
            ModOwner::Track(track) => self
                .apply_instrument_param(track, OSC1_SAMPLE, user)
                .map(drop),
            ModOwner::Chain(track, chain) => {
                if let Some(slot) = self
                    .project
                    .rack_mut(RackOwner::Instrument(track))
                    .and_then(|r| r.chains.get_mut(chain))
                    .and_then(|c| c.instrument.as_mut())
                    .and_then(|i| i.params.get_mut(OSC1_SAMPLE))
                {
                    *slot = user;
                }
                self.plugins.sync_param(plugin, OSC1_SAMPLE, user);
                Ok(())
            }
        }
    }

    /// Add a zone for each audio file of `files` to the Workstation of
    /// `owner`, from `key` up. One file gets the keys an octave around its
    /// root (the note name in the file name, else `key`), more files get one
    /// key each (a drum kit). Give the number of new zones.
    ///
    /// # Errors
    ///
    /// Gives a message if a file is not a WAV file, the map is full or the
    /// plugin cannot load the zones.
    pub fn add_zone_files(
        &mut self,
        owner: ModOwner,
        files: &[PathBuf],
        key: u8,
    ) -> Result<usize, String> {
        let mut map = self.zones(owner)?;
        if map.zones.len() + files.len() > MAX_ZONES {
            return Err(format!("A Workstation has at most {MAX_ZONES} zones."));
        }
        for (n, file) in files.iter().enumerate() {
            check_wav(file)?;
            let name = file
                .file_stem()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
            let file_name = file.file_name().map(|n| n.to_string_lossy());
            let root = match files {
                [_] => file_name.and_then(|n| key_from_name(&n)).unwrap_or(key),
                _ => key.saturating_add(n as u8).min(127),
            };
            let keys = match files {
                [_] => (
                    root.saturating_sub(ONE_FILE_SPAN),
                    root.saturating_add(ONE_FILE_SPAN).min(127),
                ),
                _ => (root, root),
            };
            map.zones.push(ZoneDef {
                name,
                file: Some(
                    std::path::absolute(file)
                        .unwrap_or_else(|_| file.clone())
                        .to_string_lossy()
                        .into_owned(),
                ),
                root,
                keys,
                ..ZoneDef::default()
            });
        }
        self.set_zones(owner, map)?;
        Ok(files.len())
    }

    /// Add a zone with the audio of clip `clip` (at most
    /// [`MAX_EMBED_SECONDS`], embedded in the state) on `key` to the
    /// Workstation of `owner`.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip, its audio cannot be
    /// read, or the plugin cannot load the zones.
    pub fn add_zone_clip(&mut self, owner: ModOwner, clip: ClipId, key: u8) -> Result<(), String> {
        let (_, timeline) = self
            .project
            .clip(clip)
            .ok_or_else(|| format!("No clip {clip}."))?;
        let TimelineContent::Audio(audio) = &timeline.content else {
            return Err(format!("Clip {clip} is not an audio clip."));
        };
        let rate = audio.clip.sample_rate as f32;
        let params = &audio.clip.params;
        let longest = (MAX_EMBED_SECONDS * rate) as u64;
        let end = params.source_end.min(params.source_start + longest);
        let samples = super::waves::mono_samples(&audio.clip.source, params.source_start, end)?;
        let mut map = self.zones(owner)?;
        if map.zones.len() >= MAX_ZONES {
            return Err(format!("A Workstation has at most {MAX_ZONES} zones."));
        }
        map.zones.push(ZoneDef {
            name: timeline.name.clone(),
            data: Some(EmbeddedSample {
                rate,
                frames: samples
                    .iter()
                    .map(|s| sounder_workstation::samples::to_i16(*s))
                    .collect(),
            }),
            root: key,
            keys: (key, key),
            ..ZoneDef::default()
        });
        self.set_zones(owner, map)
    }
}

/// Check that `file` is a WAV file that the plugin can read.
fn check_wav(file: &Path) -> Result<(), String> {
    sounder_workstation::samples::read_wav(file)
        .map(drop)
        .map_err(|e| format!("Workstation cannot read the file: {e}."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    #[test]
    fn files_become_zones_in_one_undo_step_and_the_oscillator_plays_them() {
        crate::controller::register_builtin_synths();
        let mut c = offline_controller();
        c.set_plugin_catalog(sounder_plugin::catalog::scan(
            &[],
            &sounder_plugin::catalog::Scanner::InProcess,
            None,
            false,
        ));
        let track = c
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Plugin(
                    sounder_workstation::ID.into(),
                ))),
                None,
            )
            .unwrap();
        let owner = ModOwner::Track(track);
        let drums = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums");
        let files = [drums.join("kick.wav"), drums.join("snare.wav")];
        let depth = c.history_depth();
        assert_eq!(c.add_zone_files(owner, &files, 36).unwrap(), 2);
        assert_eq!(c.history_depth(), depth + 1);
        let map = c.zones(owner).unwrap();
        assert_eq!(map.zones.len(), 2);
        assert_eq!((map.zones[1].root, map.zones[1].keys), (37, (37, 37)));
        assert!(map.zones[0].file.as_deref().unwrap().ends_with("kick.wav"));
        let params = c.plugin_params_mut(Owner::Instrument(track)).unwrap();
        assert_eq!(
            params[sounder_workstation::index::OSC1_SAMPLE],
            USER_SAMPLE as f32
        );
        // One file spans an octave around its root.
        c.add_zone_files(owner, &[drums.join("clap.wav")], 60)
            .unwrap();
        assert_eq!(c.zones(owner).unwrap().zones[2].keys, (48, 72));
        assert!(
            c.add_zone_files(owner, &[drums.join("missing.wav")], 60)
                .is_err()
        );
        c.undo().unwrap();
        assert_eq!(c.zones(owner).unwrap().zones.len(), 2);
        // Another synth has no zones.
        let other = c
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Plugin(sounder_mono::ID.into()))),
                None,
            )
            .unwrap();
        assert!(c.zones(ModOwner::Track(other)).is_err());
    }
}
