//! The descriptions of the factory presets (`presets/descriptions.json`).
//!
//! An instrument preset gets its words from an offline preview of one note
//! ([`super::checks::describe`]). An effect preset, a sampler or a drum
//! machine preset (no samples of its own) gets the parameters that differ
//! from the defaults. The tags add words for the search: the kind of sound
//! and the words of the description.
//!
//! Write the file again after a change of the factory presets:
//! `SOUNDER_WRITE_DESCRIPTIONS=1 cargo test --release write_preset_descriptions -- --ignored`.

use std::path::Path;

use sounder_dsp::param::ParamInfo;

use super::checks::Descriptors;
use crate::presets::Described;

/// The most changed parameters in an effect description.
const MAX_PARAMS: usize = 6;

/// Give the description of a preset with parameters: the device name and
/// the values that differ from the defaults.
pub fn of_params(device: &str, params: &[ParamInfo], values: &[f32]) -> Described {
    let changed: Vec<String> = params
        .iter()
        .zip(values)
        .filter(|(info, v)| info.format(**v) != info.format(info.default))
        .map(|(info, v)| format!("{} {}", info.name, info.format(*v)))
        .collect();
    let description = if changed.is_empty() {
        format!("{device} with the default values.")
    } else {
        let more = changed.len().saturating_sub(MAX_PARAMS);
        let list = changed
            .into_iter()
            .take(MAX_PARAMS)
            .collect::<Vec<_>>()
            .join(", ");
        if more > 0 {
            format!("{device}: {list} and {more} more.")
        } else {
            format!("{device}: {list}.")
        }
    };
    Described {
        description,
        tags: vec![device.to_lowercase()],
    }
}

/// Give the description of an instrument preset from the sound of its preview.
pub fn of_sound(device: &str, name: &str, sound: &Descriptors) -> Described {
    let mut tags: Vec<String> = Vec::new();
    let mut tag = |t: &str| {
        if !tags.iter().any(|x| x == t) {
            tags.push(t.to_owned());
        }
    };
    let lower = name.to_lowercase();
    for (word, t) in [
        ("bass", "bass"),
        ("sub", "bass"),
        ("lead", "lead"),
        ("pad", "pad"),
        ("pluck", "pluck"),
        ("keys", "keys"),
        ("piano", "keys"),
        ("organ", "keys"),
        ("string", "strings"),
        ("brass", "brass"),
        ("arp", "arp"),
        ("kick", "drums"),
        ("snare", "drums"),
        ("clap", "drums"),
        ("hat", "drums"),
        ("tom", "drums"),
        ("bell", "bell"),
        ("drone", "drone"),
        ("riser", "fx"),
        ("laser", "fx"),
        ("zap", "fx"),
    ] {
        if lower.contains(word) {
            tag(t);
        }
    }
    tag(match sound.centroid_hz {
        c if c < 1_000.0 => "dark",
        c if c < 2_000.0 => "warm",
        _ => "bright",
    });
    tag(match sound.flatness {
        f if f < 0.08 => "tonal",
        f if f < 0.3 => "rich",
        _ => "noisy",
    });
    if sound.sustain_db > -6.0 {
        tag("sustained");
    } else if sound.sustain_db <= -24.0 {
        tag("short");
    }
    if sound.width_percent >= 15.0 {
        tag("wide");
    }
    tag(&device.to_lowercase());
    Described {
        description: format!("{device}. {}", sound.words),
        tags,
    }
}

/// Give the description of a Sounder Patch preset without a sound preview
/// (an effect): the kind, the name, the size and the knobs of its patch.
/// The tags are the tags of the patch and the device label.
pub fn of_patch(label: &str, patch: &sounder_patch::Patch) -> Described {
    let knobs: Vec<String> = (0..patch.knobs.len())
        .map(|index| patch.knob_name(index))
        .collect();
    let mut description = format!(
        "Sounder Patch {} \"{}\": {} modules",
        patch.kind.label(),
        patch.name,
        patch.graph.module_count()
    );
    if !knobs.is_empty() {
        description.push_str(&format!(", knobs {}", knobs.join(", ")));
    }
    description.push('.');
    let mut tags = patch.tags.clone();
    tags.push(label.to_owned());
    Described { description, tags }
}

/// Give the description of a rack preset: its chains with their devices.
pub fn of_rack(device: &str, rack: &sounder_model::RackModel) -> Described {
    let chains: Vec<String> = rack
        .chains
        .iter()
        .map(|chain| {
            let mut parts: Vec<String> = chain
                .instrument
                .iter()
                .map(|i| device_name(&format!("builtin.{}", i.kind.label())))
                .collect();
            parts.extend(
                chain
                    .devices
                    .iter()
                    .map(|d| device_name(&format!("builtin.{}", d.kind.label()))),
            );
            if parts.is_empty() {
                chain.name.clone()
            } else {
                format!("{} ({})", chain.name, parts.join(", "))
            }
        })
        .collect();
    Described {
        description: format!(
            "{device} with {} chain{}: {}.",
            chains.len(),
            if chains.len() == 1 { "" } else { "s" },
            chains.join("; ")
        ),
        tags: vec![device.to_lowercase(), "rack".to_owned()],
    }
}

/// Give the device name for people of a preset folder ID.
pub fn device_name(plugin_id: &str) -> String {
    match plugin_id.strip_prefix("builtin.") {
        Some("synth2") => "Synth".to_owned(),
        Some("synth") => "Synth (classic)".to_owned(),
        Some("instrumentrack") => "Instrument rack".to_owned(),
        Some("audiorack") => "Audio effect rack".to_owned(),
        Some("midirack") => "MIDI effect rack".to_owned(),
        Some(label) => {
            let mut name = label.to_owned();
            if let Some(first) = name.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            name
        }
        None => match plugin_id.rsplit('.').next() {
            Some("fm6") => "FM6".to_owned(),
            Some(other) => {
                let mut name = other.to_owned();
                if let Some(first) = name.get_mut(..1) {
                    first.make_ascii_uppercase();
                }
                name
            }
            None => plugin_id.to_owned(),
        },
    }
}

/// Give all factory preset files under `root`, sorted.
pub fn factory_files(root: &Path) -> Vec<std::path::PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|d| d.path().is_dir())
        .flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten())
        .map(|f| f.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e == sounder_model::PRESET_EXTENSION)
        })
        .collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_io::export::{FileType, WavFormat};

    use super::super::{analysis, checks};
    use super::*;
    use crate::controller::{PREVIEW_TEMPO, offline_controller, register_builtin_synths};
    use crate::presets::{self, Descriptions};
    use crate::project_io::{ExportContent, ExportRange, ExportRequest};

    #[test]
    fn every_factory_preset_has_a_description_and_tags() {
        let root = presets::factory_root().unwrap();
        let descriptions = presets::descriptions();
        let mut missing = Vec::new();
        for file in factory_files(&root) {
            let key = presets::description_key(&file).unwrap();
            let tags = presets::all_tags(&file, presets::read(&file).unwrap().tags);
            match descriptions.get(&key) {
                Some(d) if !d.description.is_empty() && !tags.is_empty() => {}
                _ => missing.push(key),
            }
        }
        assert!(
            missing.is_empty(),
            "{} presets have no description (write the file again, see the module doc): {:?}",
            missing.len(),
            &missing[..missing.len().min(10)]
        );
    }

    #[test]
    fn a_patch_effect_preset_names_its_knobs() {
        let d = of_patch("patchfx", &sounder_patch::factory::dub_delay());
        assert_eq!(
            d.description,
            "Sounder Patch effect \"Dub delay\": 14 modules, knobs Time, Feedback, Tone, Wet."
        );
        assert_eq!(d.tags, ["delay", "dub", "echo", "patchfx"]);
    }

    #[test]
    fn an_effect_preset_names_its_changed_values() {
        let params = sounder_dsp::effects::reverb::PARAMS;
        let mut values: Vec<f32> = params.iter().map(|p| p.default).collect();
        values[0] = 0.25;
        let d = of_params("Reverb", &params, &values);
        assert!(
            d.description.starts_with("Reverb: Size"),
            "{}",
            d.description
        );
        assert_eq!(d.tags, ["reverb"]);
    }

    /// Write `presets/descriptions.json` from previews of all factory presets.
    #[test]
    #[ignore = "writes the description file; run it after a change of the factory presets"]
    fn write_preset_descriptions() {
        if std::env::var_os("SOUNDER_WRITE_DESCRIPTIONS").is_none() {
            return;
        }
        register_builtin_synths();
        let mut c = offline_controller();
        let empty =
            std::env::temp_dir().join(format!("sounder-describe-none-{}", std::process::id()));
        c.set_plugin_catalog(sounder_plugin::catalog::scan(
            &[empty],
            &sounder_plugin::Scanner::InProcess,
            None,
            false,
        ));
        let root = presets::factory_root().unwrap();
        let out = std::env::temp_dir().join(format!("sounder-describe-{}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        let options = c.import_options(48_000);
        let mut all = Descriptions::new();
        for (i, file) in factory_files(&root).into_iter().enumerate() {
            let key = presets::description_key(&file).unwrap();
            let preset = presets::read(&file).unwrap();
            let device = device_name(&preset.plugin_id);
            let note = checks::preview_note(&preset.name, &preset.tags, false);
            let (notes, length) = checks::preview_notes(note, false, 1.0);
            let sound = c.preset_project(&file, notes, length).ok().and_then(
                |(project, settings, facts)| {
                    if facts.silent.is_some() {
                        return None;
                    }
                    let note = checks::preview_note(&facts.name, &facts.tags, facts.drums);
                    let request = ExportRequest {
                        path: out.join(format!("{i}.wav")),
                        file_type: FileType::Wav,
                        format: WavFormat::Float32,
                        dither: false,
                        range: ExportRange::Bars(1, 2),
                        tail_seconds: 1.0,
                        content: ExportContent::Mix,
                        mp3: Default::default(),
                    };
                    let summary =
                        c.export_task_of(project, settings, request, Arc::default())().ok()?;
                    let buffer = analysis::read_file(summary.files.first()?, &options).ok()?;
                    checks::describe(&buffer, note, 60.0 / PREVIEW_TEMPO)
                },
            );
            let patch = preset
                .state
                .as_deref()
                .and_then(|state| presets::decode_patch(&String::from_utf8_lossy(state)));
            let described = match (sound, &preset.rack, patch) {
                (Some(sound), _, _) => of_sound(&device, &preset.name, &sound),
                (None, Some(rack), _) => of_rack(&device, rack),
                (None, None, Some(patch)) => {
                    let label = presets::builtin_label(&preset.plugin_id).unwrap_or_default();
                    of_patch(label, &patch)
                }
                (None, None, None) => {
                    let label = presets::builtin_label(&preset.plugin_id).unwrap_or_default();
                    let params = sounder_model::InstrumentKind::parse(label)
                        .map(sounder_engine::instrument_params)
                        .or_else(|| {
                            sounder_model::DeviceKind::parse(label)
                                .map(sounder_engine::device_params)
                        });
                    match (params, &preset.state) {
                        (Some(params), Some(state)) => of_params(
                            &device,
                            params,
                            &presets::decode_values(params, state).unwrap(),
                        ),
                        _ => Described {
                            description: format!("{device} preset {}.", preset.name),
                            tags: vec![device.to_lowercase()],
                        },
                    }
                }
            };
            all.insert(key, described);
        }
        let text = serde_json::to_string_pretty(&all).unwrap() + "\n";
        std::fs::write(root.join(presets::DESCRIPTIONS_FILE), text).unwrap();
        let _ = std::fs::remove_dir_all(&out);
    }
}
