//! Tests of the parameters, the state and the factory presets.

use std::any::Any;
use std::path::{Path, PathBuf};

use sounder_core::denormal::flush_denormals;
use sounder_dsp::analysis::peak;
use sounder_model::{PRESET_EXTENSION, PluginPreset};
use sounder_modkit::Kit;
use sounder_synths::SynthEngine;
use sounder_synths::params::Params;
use sounder_synths::testing::render;
use sounder_synths::testing::{assert_groups, assert_param_table, engine_with, has_bad_samples};

use super::*;

#[test]
fn the_parameters_are_the_saved_table() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/params.txt");
    assert_param_table::<Mdrc>(&path);
    assert_groups::<Mdrc>();
}

#[test]
fn parameter_ids_are_the_index_plus_one() {
    for (at, spec) in PARAMS.iter().enumerate() {
        assert_eq!(spec.id as usize, at + 1, "{}", spec.name);
    }
    for (at, name) in [
        (index::OSC[0] + index::WAVE, "Osc 1 wave"),
        (index::OSC[1] + index::TO_FILTER, "Osc 2 to filter"),
        (index::OSC[2] + index::RELEASE, "Osc 3 release"),
        (index::CUTOFF, "Cutoff"),
        (index::CHIP, "Chip"),
        (index::VOICE_MODE, "Voice mode"),
        (index::HARD_RESTART, "Hard restart"),
        (index::FRAME_CLOCK, "Frame clock"),
        (index::LEVEL, "Level"),
    ] {
        assert_eq!(PARAMS[at].name, name);
    }
}

#[test]
fn the_wave_names_follow_the_bits_of_the_chip() {
    for (bits, name) in (0..16).zip(WAVE_NAMES).skip(1).take(14) {
        let waves = Waves::from_bits(bits);
        for (wave, short) in [
            (Waves::TRIANGLE, "Tri"),
            (Waves::SAW, "Saw"),
            (Waves::PULSE, "Pulse"),
            (Waves::NOISE, "Noise"),
        ] {
            assert_eq!(waves.has(wave), name.contains(short), "{name}");
        }
    }
}

#[test]
fn a_state_reads_back_and_ignores_what_it_does_not_know() {
    let params = Params::new(&PARAMS);
    for (at, spec) in PARAMS.iter().enumerate() {
        params.set(at, spec.min + 0.75 * (spec.max - spec.min));
    }
    let text = params.save();
    let other = Params::new(&PARAMS);
    // A later version can add lines: tables, the Mod kit and new parameters.
    let later = format!("{text}67 1\nkit 1 ()\nframetables 1 wave:o1,s1,l-,r-:N,TP\nbroken\n");
    assert_eq!(other.load(&later), Ok(()));
    assert_eq!(other.save(), text);

    // A value out of its range stops at the end. A line without a number changes nothing.
    let id = index::VOICES + 1;
    let broken = format!("sounder-synth 1\n{id} 900\n40 -3\n41 loud\n1\n");
    assert_eq!(other.load(&broken), Ok(()));
    assert_eq!(other.get(index::VOICES), 7.0);
    assert_eq!(other.get(index::CUTOFF), 0.0);
    assert_eq!(other.get(index::RESONANCE), params.get(index::RESONANCE));
    assert!(other.load("another file").is_err());
}

#[test]
fn preset_changes_are_in_range_and_are_changes() {
    for preset in PRESETS {
        let Preset {
            name,
            category,
            changes,
            ..
        } = preset;
        assert!(!category.is_empty());
        let tables = preset.frame_tables();
        assert_eq!(decode_frame_tables(&preset_state(&preset)), tables);
        for (id, value) in changes {
            let spec = &PARAMS[*id as usize - 1];
            assert_eq!(spec.clamp(*value), *value, "{name}: {}", spec.name);
            let default_off = spec.name == "Osc 3 wave";
            assert!(
                *value != spec.default || default_off,
                "{name}: {}",
                spec.name
            );
        }
    }
}

#[test]
fn all_presets_play_clean_and_end_in_rest() {
    // As on the audio thread: the output filter falls to tiny numbers after a rest in a table.
    flush_denormals();
    for preset in PRESETS {
        let name = preset.name;
        let values = preset_values(&PARAMS, preset.changes);
        let mut engine = engine_with::<Mdrc>(48_000.0, &values);
        let mut tables: Box<dyn Any + Send> = Box::new(preset.frame_tables());
        engine.swap_data(&mut tables);
        engine.swap_kit(&mut Kit::new(&preset.mod_patch()));
        engine.note_on(48, 0.9);
        engine.note_on(55, 0.9);
        let (held, right) = render(&mut engine, 48_000);
        engine.note_off(48);
        engine.note_off(55);
        let (tail, _) = render(&mut engine, 6 * 48_000);
        assert!(
            !has_bad_samples(&held) && !has_bad_samples(&right),
            "{name}"
        );
        assert!(!has_bad_samples(&tail), "{name}");
        let peak = peak(&held);
        println!("{name}: peak {peak:.3}");
        assert!((0.05..1.0).contains(&peak), "{name}: {peak}");
        assert!(engine.is_resting(), "{name}");
        assert!(tail[tail.len() - 1_000..].iter().all(|x| *x == 0.0));
    }
}

/// The factory preset files are the presets in the code. Run with
/// `SOUNDER_WRITE_PRESETS=1` to write the files again after a change.
#[test]
fn factory_preset_files_match_the_code() {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../presets")
        .join(ID);
    let write = std::env::var_os("SOUNDER_WRITE_PRESETS").is_some();
    for source in PRESETS {
        let name = source.name;
        let preset = PluginPreset {
            plugin_id: ID.to_owned(),
            name: name.to_owned(),
            state: Some(preset_state(&source).into_bytes()),
            rack: None,
            tags: [&[source.category], source.tags]
                .concat()
                .into_iter()
                .map(str::to_owned)
                .collect(),
        };
        let path = folder.join(format!("{name}.{PRESET_EXTENSION}"));
        if write {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(&path, preset.to_ron().unwrap()).unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let saved = PluginPreset::from_ron(&text).ok();
        assert_eq!(saved.as_ref(), Some(&preset), "{}", path.display());
    }
}
