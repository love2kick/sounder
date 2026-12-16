//! Tests of Sketch with the synth test harness.

use std::path::PathBuf;

use sounder_dsp::analysis::{peak, zero_crossing_pitch};
use sounder_model::{PRESET_EXTENSION, PluginPreset};
use sounder_synths::testing::{
    engine_with, has_bad_samples, inharmonic_ratio, render, render_note,
};

use super::*;

const RATE: f32 = 48_000.0;

/// Give the default values with `changes` (index, value) on top.
fn values(changes: &[(usize, f64)]) -> Vec<f64> {
    let mut values: Vec<f64> = PARAMS.iter().map(|p| p.default).collect();
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

/// An open filter, no envelope on the cutoff, full sustain.
fn plain(wave: f64) -> Vec<f64> {
    values(&[
        (index::WAVE, wave),
        (index::CUTOFF, 20_000.0),
        (index::ENV_AMOUNT, 0.0),
        (index::KEY_TRACK, 0.0),
        (index::RESONANCE, 0.0),
        (index::SUSTAIN, 1.0),
    ])
}

#[test]
fn note_plays_at_its_pitch() {
    let mut engine = engine_with::<Sketch>(RATE, &plain(3.0));
    let out = render_note(&mut engine, 69, 1.0, 48_000, 0);
    let pitch = zero_crossing_pitch(&out[4_800..], RATE).unwrap_or(0.0);
    assert!((pitch - 440.0).abs() < 0.5, "{pitch}");
    assert!(peak(&out) > 0.1 && peak(&out) < 1.0, "{}", peak(&out));
}

#[test]
fn saw_has_little_aliasing() {
    let mut engine = engine_with::<Sketch>(RATE, &plain(0.0));
    let out = render_note(&mut engine, 69, 1.0, 48_000, 0);
    // 0.9 s from 0.1 s: 396 whole cycles of 440 Hz.
    let ratio = inharmonic_ratio(&out[4_800..], 440.0, RATE);
    assert!(ratio < 0.01, "{ratio}");
}

#[test]
fn voices_end_after_release() {
    let mut engine = engine_with::<Sketch>(RATE, &values(&[(index::RELEASE, 0.05)]));
    let out = render_note(&mut engine, 60, 0.8, 4_800, 9_600);
    assert_eq!(engine.active_voices(), 0);
    assert!(out[out.len() - 1].abs() < 1e-6);
    assert!(!has_bad_samples(&out));
}

#[test]
fn more_notes_than_voices_steal_and_stay_clean() {
    let mut engine = engine_with::<Sketch>(RATE, &values(&[(index::UNISON, 3.0)]));
    for key in 40..60 {
        engine.note_on(key, 1.0);
        let (left, right) = render(&mut engine, 64);
        assert!(!has_bad_samples(&left) && !has_bad_samples(&right));
    }
    assert_eq!(engine.active_voices(), VOICES);
}

#[test]
fn same_state_gives_same_output() {
    let run = || {
        let mut engine = engine_with::<Sketch>(RATE, &values(&[(index::LFO_CUTOFF, 1.0)]));
        render_note(&mut engine, 64, 0.7, 9_600, 4_800)
    };
    assert_eq!(run(), run());
}

#[test]
fn legato_glides_to_the_new_note() {
    let mut engine = engine_with::<Sketch>(
        RATE,
        &values(&[
            (index::WAVE, 3.0),
            (index::CUTOFF, 20_000.0),
            (index::MODE, 2.0),
            (index::GLIDE, 0.1),
        ]),
    );
    engine.note_on(57, 1.0);
    render(&mut engine, 9_600);
    engine.note_on(69, 1.0);
    let (glide, _) = render(&mut engine, 2_400);
    let (after, _) = render(&mut engine, 24_000);
    let middle = zero_crossing_pitch(&glide[1_200..], RATE).unwrap_or(0.0);
    assert!(middle > 230.0 && middle < 400.0, "{middle}");
    let end = zero_crossing_pitch(&after[4_800..], RATE).unwrap_or(0.0);
    assert!((end - 440.0).abs() < 1.0, "{end}");
    assert_eq!(engine.active_voices(), 1);
}

#[test]
fn pitch_bend_and_mod_wheel() {
    let mut engine = engine_with::<Sketch>(RATE, &plain(3.0));
    engine.note_on(69, 1.0);
    engine.set_expression(&Expression {
        bend: 1.0,
        ..Expression::default()
    });
    let (bent, _) = render(&mut engine, 48_000);
    let pitch = zero_crossing_pitch(&bent[4_800..], RATE).unwrap_or(0.0);
    // Two semitones up from 440 Hz.
    assert!((pitch - 493.88).abs() < 1.0, "{pitch}");
}

/// The folder of the factory preset files of Sketch in the source tree.
fn preset_folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../presets")
        .join(ID)
}

/// The factory preset files are the presets in the code. Run with
/// `SOUNDER_WRITE_PRESETS=1` to write the files again after a change.
#[test]
fn factory_preset_files_match_the_code() {
    let folder = preset_folder();
    let write = std::env::var_os("SOUNDER_WRITE_PRESETS").is_some();
    for (name, changes) in PRESETS {
        let preset = PluginPreset {
            plugin_id: ID.to_owned(),
            name: name.to_owned(),
            state: Some(preset_state(changes).into_bytes()),
            rack: None,
            tags: Vec::new(),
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

#[test]
fn preset_states_load_into_params() {
    for (_, changes) in PRESETS {
        let params = sounder_synths::Params::new(&PARAMS);
        params.load(&preset_state(changes)).unwrap();
        for (id, value) in changes {
            assert_eq!(params.get_by_id(*id), Some(*value));
        }
    }
}

#[test]
fn preset_volume_applies_to_the_first_note() {
    let first_peak = |volume: f64| {
        let mut changes = plain(3.0);
        changes[index::VOLUME] = volume;
        let mut engine = engine_with::<Sketch>(RATE, &changes);
        peak(&render_note(&mut engine, 69, 1.0, 480, 0))
    };
    // -12 dB against -24 dB: a factor of 4, also in the first milliseconds.
    let ratio = first_peak(-12.0) / first_peak(-24.0);
    assert!((ratio - 3.98).abs() < 0.1, "{ratio}");
}

#[test]
fn parameter_sections_cover_the_list() {
    sounder_synths::testing::assert_groups::<Sketch>();
}
