//! The descriptions of the factory presets (`presets/descriptions.json`).
//!
//! An instrument preset gets its words from an offline preview of one note
//! ([`super::checks::describe`]). An effect preset, a sampler or a drum
//! machine preset (no samples of its own) gets the parameters that differ
//! from the defaults. The tags add words for the search: the kind of sound
//! and the words of the description.
//!
//! Add the descriptions of new factory presets to the file:
//! `SOUNDER_WRITE_DESCRIPTIONS=1 cargo test --release write_preset_descriptions -- --ignored`.
//! A text that is there stays, because people write texts too. To make one again, remove its entry
//! first.

use std::path::Path;

use sounder_dsp::param::ParamInfo;

use super::checks::describe_sound::Descriptors;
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
    if let Some(category) = name_category(name) {
        tag(category);
    }
    let lower = name.to_lowercase();
    for (word, t) in [
        ("bass", "bass"),
        ("lead", "lead"),
        ("pad", "pad"),
        ("string", "strings"),
        ("brass", "brass"),
        ("bell", "bell"),
        ("drone", "drone"),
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

/// The category words of preset names, in the order of the test: the
/// first word that a name has gives the category (`Bell Pad` is a pad,
/// `Split Bass Lead` a bass).
const NAME_WORDS: [(&str, &str); 51] = [
    ("kick", "drums"),
    ("snare", "drums"),
    ("clap", "drums"),
    ("hat", "drums"),
    ("hi-hat", "drums"),
    ("tom", "drums"),
    ("drums", "drums"),
    ("drum", "drums"),
    ("drone", "drone"),
    ("pad", "pad"),
    ("choir", "pad"),
    ("bass", "bass"),
    ("sub", "bass"),
    ("reese", "bass"),
    ("lead", "lead"),
    ("flute", "lead"),
    ("whistle", "lead"),
    ("screamer", "lead"),
    ("arp", "arp"),
    ("pluck", "pluck"),
    ("harp", "pluck"),
    ("kalimba", "pluck"),
    ("keys", "keys"),
    ("piano", "keys"),
    ("organ", "keys"),
    ("ep", "keys"),
    ("clav", "keys"),
    ("mallet", "keys"),
    ("mallets", "keys"),
    ("marimba", "keys"),
    ("vibraphone", "keys"),
    ("strings", "strings"),
    ("cello", "strings"),
    ("orchestra", "strings"),
    ("brass", "brass"),
    ("horn", "brass"),
    ("trumpet", "brass"),
    ("bell", "bell"),
    ("bells", "bell"),
    ("glockenspiel", "bell"),
    ("gong", "bell"),
    ("riser", "fx"),
    ("laser", "fx"),
    ("zap", "fx"),
    ("sweep", "fx"),
    ("siren", "fx"),
    ("downer", "fx"),
    ("wind", "fx"),
    ("metal", "fx"),
    ("stab", "keys"),
    ("init", "init"),
];

/// The categories of factory preset names without a category word.
const NAME_CATEGORIES: [(&str, &str); 19] = [
    ("Classic subtractive", "lead"),
    ("Granular cloud", "pad"),
    ("Acid Saw", "bass"),
    ("Feedback Growl", "bass"),
    ("Wobble", "bass"),
    ("Squelch Line", "bass"),
    ("High Pass Shimmer", "pad"),
    ("Hollow Pulse", "lead"),
    ("Rave Stack", "lead"),
    ("High Pass Pulse", "lead"),
    ("Clarinet", "lead"),
    ("Oboe", "lead"),
    ("Soft Sine", "lead"),
    ("Cembalo", "keys"),
    ("FM6 Factory.syx", "keys"),
    ("Steel Drum", "pluck"),
    ("Combi Wide Stack", "pad"),
    ("Combi Organ and Bass", "keys"),
    ("Cross Mod Metal", "fx"),
];

/// Give the category of a preset from its name (see [`NAME_WORDS`] and
/// [`NAME_CATEGORIES`]), or `None`.
fn name_category(name: &str) -> Option<&'static str> {
    if let Some((_, category)) = NAME_CATEGORIES.iter().find(|(n, _)| *n == name) {
        return Some(category);
    }
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .collect();
    NAME_WORDS
        .iter()
        .find(|(word, _)| words.contains(word))
        .map(|(_, category)| *category)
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
            // The ID of MDRC has no name of the synth.
            Some("chip") => "MDRC".to_owned(),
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
mod tests;
