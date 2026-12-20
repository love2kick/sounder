//! Offline previews of instrument presets for agents.
//!
//! [`Controller::preset_project`] makes a small project that plays one
//! preset: one MIDI track with the instrument and the preset values, and
//! one clip with the notes. The project of the person does not change.

use std::path::Path;
use std::sync::Arc;

use sounder_engine::{EngineSettings, instrument_model_params};
use sounder_model::{
    InstrumentKind, MidiArrangementClip, MidiClip, Note, Project, TimelineContent,
};

use super::Controller;
use super::tracks::InstrumentChoice;
use crate::presets;

/// The facts of a preset that a preview plays.
#[derive(Debug, Clone)]
pub struct PresetFacts {
    /// The preset name.
    pub name: String,
    /// The plugin ID, or `builtin.<label>` for a built-in instrument.
    pub plugin_id: String,
    /// The tags of the preset file.
    pub tags: Vec<String>,
    /// Tells if the instrument plays drum pads (a drum machine).
    pub drums: bool,
    /// Why the preview is silent (an instrument without samples), or `None`.
    pub silent: Option<String>,
}

/// The tempo of a preview project.
pub const PREVIEW_TEMPO: f64 = 120.0;

impl Controller {
    /// Make a project that plays the instrument preset `path` with `notes`
    /// (times in ticks) in a clip of `length` ticks at the start, and the
    /// transport settings for its render (120 BPM, no loop).
    ///
    /// # Errors
    ///
    /// Gives a message if the file is not a preset of an instrument or the
    /// plugin of the preset does not run.
    pub fn preset_project(
        &mut self,
        path: &Path,
        notes: Vec<Note>,
        length: f64,
    ) -> Result<(Project, EngineSettings, PresetFacts), String> {
        let preset = presets::read(path)?;
        let state = preset.state.clone().ok_or("The preset has no state.")?;
        let choice = match presets::builtin_label(&preset.plugin_id) {
            Some(label) => {
                let kind = InstrumentKind::parse(label)
                    .filter(|k| *k != InstrumentKind::External && *k != InstrumentKind::Plugin)
                    .ok_or_else(|| {
                        format!(
                            "{} is an effect preset. Use preset_info for effects.",
                            preset.name
                        )
                    })?;
                InstrumentChoice::Builtin(kind)
            }
            None => {
                let is_instrument = self
                    .plugins
                    .catalog()
                    .find(&preset.plugin_id)
                    .map(sounder_plugin::PluginInfo::is_instrument)
                    .ok_or_else(|| format!("The plugin {} is not installed.", preset.plugin_id))?;
                if !is_instrument {
                    return Err(format!(
                        "{} is an effect preset. Use preset_info for effects.",
                        preset.name
                    ));
                }
                InstrumentChoice::Plugin(preset.plugin_id.clone())
            }
        };
        let mut model = self.instrument_model(&choice)?;
        if model.plugin.is_some() {
            // A temporary instance loads the preset: its values and its state
            // go into the model, as if the preset was loaded on a track.
            let (plugin, values) = self
                .plugins
                .describe_state(&preset.plugin_id, &state)
                .map_err(|e| format!("Cannot load the preset: {e}."))?;
            model.plugin = Some(plugin);
            model.params = values;
        } else {
            model.params = presets::decode_values(instrument_model_params(&model), &state)?;
            if model.kind == InstrumentKind::Synth2 {
                let text = String::from_utf8_lossy(&state);
                model.mods = sounder_synths::kit::decode_kit(&text);
                model.waves = presets::decode_waves(&text);
                model.route = presets::decode_route(&text);
            }
            if model.kind == InstrumentKind::Patch
                && let Some(patch) = presets::decode_patch(&String::from_utf8_lossy(&state))
            {
                model.patch = Some(Box::new(patch));
            }
        }
        if let Some(rack) = preset.rack {
            model.rack = Some(Box::new(rack));
        }
        let drums = model.kind == InstrumentKind::Drums;
        let silent = match model.kind {
            InstrumentKind::Drums | InstrumentKind::Sampler => Some(format!(
                "The {} preset has no samples. Load a kit or a sample.",
                model.kind.label()
            )),
            _ => None,
        };
        let mut project = Project::new();
        let track = project.add_midi_track("Preview", Some(model));
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip: Arc::new(MidiClip::new(notes, length, false)),
            start: 0.0,
            length,
            offset: 0.0,
        });
        project.add_clip(track, "Preview", None, content);
        let mut settings = self.settings;
        settings.tempo = PREVIEW_TEMPO;
        settings.loop_enabled = false;
        settings.time_signature = sounder_core::time::TimeSignature::default();
        Ok((
            project,
            settings,
            PresetFacts {
                name: preset.name,
                plugin_id: preset.plugin_id,
                tags: preset.tags,
                drums,
                silent,
            },
        ))
    }
}

#[cfg(test)]
impl Controller {
    /// Use `catalog` as the plugin catalog (the tests have no plugin scan).
    pub(crate) fn set_plugin_catalog(&mut self, catalog: sounder_plugin::Catalog) {
        self.plugins.set_catalog(catalog);
    }
}
