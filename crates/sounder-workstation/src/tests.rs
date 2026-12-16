//! Tests of Workstation with the synth test harness and the samples of the source tree.

use std::path::PathBuf;
use std::time::Instant;

use sounder_dsp::analysis::{peak, zero_crossing_pitch};
use sounder_model::{PRESET_EXTENSION, PluginPreset};
use sounder_synths::testing::{engine_with, has_bad_samples, render, render_note};

use super::*;
use crate::programs::{COMBIS, PROGRAMS, factory_presets};
use crate::samples::{Sample, SampleBank, sample_folder};

const RATE: f32 = 48_000.0;

/// Give the engine with the values of a factory preset.
fn preset_engine(changes: &[(u32, f64)]) -> Engine {
    engine_with::<Workstation>(RATE, &preset_parameter_values(changes))
}

/// Give the engine with the default values and `changes` (index, value) on top.
fn engine(changes: &[(usize, f64)]) -> Engine {
    let mut values: Vec<f64> = PARAMS.iter().map(|p| p.default).collect();
    for (index, value) in changes {
        values[*index] = *value;
    }
    engine_with::<Workstation>(RATE, &values)
}

fn program(name: &str) -> &'static [(u32, f64)] {
    PROGRAMS
        .iter()
        .chain(COMBIS.iter())
        .find(|(n, _)| *n == name)
        .map(|(_, changes)| *changes)
        .expect("a factory preset")
}

#[test]
fn parameter_ids_are_the_index_plus_one_and_names_are_unique() {
    assert_eq!(PARAMS.len(), PARAM_COUNT);
    for (i, spec) in PARAMS.iter().enumerate() {
        assert_eq!(spec.id as usize, i + 1, "{}", spec.name);
        assert_eq!(
            PARAMS.iter().filter(|s| s.name == spec.name).count(),
            1,
            "{}",
            spec.name
        );
    }
    assert_eq!(PARAMS[index::timbre(7, index::T_PAN)].name, "T8 pan");
    assert_eq!(TIMBRE_STEPS[2], PROGRAMS[0].0);
    assert_eq!(TIMBRE_STEPS.len(), PROGRAMS.len() + 2);
}

#[test]
fn preset_changes_are_in_range_and_names_are_unique() {
    let presets = factory_presets();
    assert!(PROGRAMS.len() >= 30 && COMBIS.len() >= 10);
    for (name, changes) in &presets {
        for (id, value) in *changes {
            let spec = &PARAMS[*id as usize - 1];
            assert_eq!(spec.clamp(*value), *value, "{name}: {}", spec.name);
        }
        assert_eq!(
            presets.iter().filter(|(n, _)| n == name).count(),
            1,
            "{name}"
        );
    }
}

#[test]
fn all_presets_play_clean_and_end() {
    let mut wrong = Vec::new();
    for (name, changes) in factory_presets() {
        let mut engine = preset_engine(changes);
        let keys = [48, 55, 60, 64];
        for key in keys {
            engine.note_on(key, 0.9);
        }
        let (held, held_right) = render(&mut engine, 48_000);
        for key in keys {
            engine.note_off(key);
        }
        let (tail, _) = render(&mut engine, 12 * 48_000);
        assert!(!has_bad_samples(&held) && !has_bad_samples(&tail), "{name}");
        let level = peak(&held).max(peak(&held_right));
        println!("{name}: chord peak {:.1} dBFS", 20.0 * level.log10());
        if !(0.02..1.0).contains(&level) {
            wrong.push((name, level));
        }
        assert_eq!(engine.active_voices(), 0, "{name}");
        // The effect tails end too: no sound after 12 s.
        assert!(peak(&tail[11 * 48_000..]) < 1e-3, "{name}");
    }
    assert!(wrong.is_empty(), "peaks out of range: {wrong:?}");
}

#[test]
fn pitch_follows_the_key_between_the_roots_and_the_tune_of_the_files() {
    let sine = 17.0;
    for key in [57_u8, 66, 69, 75, 90] {
        let mut engine = engine(&[(index::OSC1_SAMPLE, sine)]);
        let out = render_note(&mut engine, key, 1.0, 48_000, 0);
        let found = zero_crossing_pitch(&out[4_800..], RATE).expect("a pitch");
        let wanted = sounder_synths::note_frequency(f32::from(key));
        assert!(
            (found / wanted - 1.0).abs() < 0.002,
            "{key}: {found} {wanted}"
        );
    }
}

#[test]
fn octave_transpose_detune_and_bend_move_the_pitch() {
    let sine = 17.0;
    let pitch = |changes: &[(usize, f64)], bend: f32| {
        let mut engine = engine(&[&[(index::OSC1_SAMPLE, sine)], changes].concat());
        engine.set_expression(&Expression {
            bend,
            ..Expression::default()
        });
        let out = render_note(&mut engine, 60, 1.0, 48_000, 0);
        zero_crossing_pitch(&out[4_800..], RATE).expect("a pitch")
    };
    let base = pitch(&[], 0.0);
    assert!((pitch(&[(index::OSC1_OCTAVE, 3.0)], 0.0) / base - 2.0).abs() < 0.005);
    assert!((pitch(&[(index::OSC1_TUNE, 7.0)], 0.0) / base - 1.4983).abs() < 0.005);
    assert!((pitch(&[], 1.0) / base - 1.1225).abs() < 0.005);
}

#[test]
fn velocity_selects_the_piano_layer() {
    let bank = shared_bank();
    let file = |velocity| {
        let zone = bank.zone(0, 60, velocity).expect("a piano zone");
        (zone.root, zone.velocities)
    };
    assert_eq!(file(64), (61, (1, 100)));
    assert_eq!(file(120), (61, (101, 127)));
}

/// Give the largest step between two neighbour frames.
fn largest_step(signal: &[f32]) -> f32 {
    signal
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn loops_have_no_click_at_the_loop_point() {
    let bank = shared_bank();
    let mut looped = 0;
    for sample in bank.samples.iter().filter(|s| s.looped.is_some()) {
        let (start, end) = sample.looped.expect("a loop");
        let mut player = SamplePlayer::default();
        player.start();
        // Play two loop passes at the pitch of the file.
        let out: Vec<f32> = (0..end + 2 * (end - start))
            .map(|_| player.next(sample, 1.0))
            .collect();
        let body = largest_step(&out[start + 64..end - 64]);
        let seam = largest_step(&out[end - 64..end + 64]);
        assert!(seam <= 1.5 * body + 1e-4, "seam {seam} body {body}");
        looped += 1;
    }
    assert!(looped > 50, "{looped}");
}

#[test]
fn sustained_notes_play_longer_than_their_files() {
    let mut engine = preset_engine(program("Ensemble Strings"));
    let out = render_note(&mut engine, 62, 0.8, 5 * 48_000, 0);
    // The longest string file is below 2 s: the loop holds the note.
    assert!(peak(&out[4 * 48_000..]) > 0.05);
}

#[test]
fn voice_count_limits_the_playing_voices() {
    for (step, limit) in VOICE_COUNTS.iter().enumerate() {
        let mut engine = engine(&[(index::VOICES, step as f64), (index::AMP_RELEASE, 5.0)]);
        for key in 20..100 {
            engine.note_on(key, 0.8);
            render(&mut engine, 256);
        }
        // The stolen voices fade out in 3 ms.
        render(&mut engine, 480);
        assert_eq!(engine.active_voices(), *limit);
    }
}

#[test]
fn combi_splits_layers_and_velocity_zones() {
    let voices_after = |name: &str, key: u8, velocity: f32| {
        let mut engine = preset_engine(program(name));
        engine.note_on(key, velocity);
        engine.active_voices()
    };
    assert_eq!(voices_after("Combi Bass and Piano", 40, 0.8), 1);
    assert_eq!(voices_after("Combi Bass and Piano", 70, 0.8), 1);
    assert_eq!(voices_after("Combi Mallets", 60, 0.8), 3);
    assert_eq!(voices_after("Combi Velocity Piano", 60, 0.5), 1);
    assert_eq!(voices_after("Combi Velocity Piano", 60, 1.0), 1);
    // The orchestra has the brass only for a loud note, and the cello only on low keys.
    assert_eq!(voices_after("Combi Orchestra", 50, 0.5), 2);
    assert_eq!(voices_after("Combi Orchestra", 50, 1.0), 3);
    assert_eq!(voices_after("Combi Orchestra", 70, 1.0), 2);
}

#[test]
fn combi_timbres_listen_to_their_channel() {
    let mut engine = engine(&[
        (index::MODE, 1.0),
        (index::timbre(0, index::T_CHANNEL), 2.0),
        (index::timbre(1, index::T_PROGRAM), 2.0),
        (index::timbre(1, index::T_CHANNEL), 0.0),
    ]);
    // Channel 0 is MIDI channel 1: only timbre 2 (any channel) plays.
    engine.note_on_channel(0, 60, 0.8);
    assert_eq!(engine.active_voices(), 1);
    // MIDI channel 2: both timbres play.
    engine.note_on_channel(1, 62, 0.8);
    assert_eq!(engine.active_voices(), 3);
    engine.note_off_channel(1, 62);
    engine.note_off_channel(0, 60);
    render(&mut engine, 4 * 48_000);
    assert_eq!(engine.active_voices(), 0);
}

#[test]
fn combi_transpose_moves_the_timbre() {
    let sine = 17.0;
    let mut engine = engine(&[
        (index::OSC1_SAMPLE, sine),
        (index::MODE, 1.0),
        (index::timbre(0, index::T_TRANSPOSE), 12.0),
    ]);
    let out = render_note(&mut engine, 57, 1.0, 48_000, 0);
    let found = zero_crossing_pitch(&out[4_800..], RATE).expect("a pitch");
    assert!((found / 440.0 - 1.0).abs() < 0.003, "{found}");
}

#[test]
fn double_mode_adds_the_second_oscillator() {
    let level = |double: f64| {
        let mut engine = engine(&[
            (index::OSC_MODE, double),
            (index::OSC1_SAMPLE, 17.0),
            (index::OSC2_SAMPLE, 17.0),
        ]);
        peak(&render_note(&mut engine, 60, 1.0, 9_600, 0)[4_800..])
    };
    // Two sines in phase: twice the level.
    assert!((level(1.0) / level(0.0) - 2.0).abs() < 0.05);
}

#[test]
fn filter_envelope_opens_and_closes_the_filter() {
    let saw = 14.0;
    let brightness = |changes: &[(usize, f64)]| {
        let mut engine = engine(
            &[
                &[(index::OSC1_SAMPLE, saw), (index::CUTOFF, 200.0)],
                changes,
            ]
            .concat(),
        );
        let out = render_note(&mut engine, 48, 1.0, 24_000, 0);
        largest_step(&out[12_000..])
    };
    let closed = brightness(&[]);
    let open = brightness(&[(index::FILTER_ENV, 6.0)]);
    assert!(open > 3.0 * closed, "{open} {closed}");
}

#[test]
fn one_shot_drums_end_without_a_note_off() {
    let mut engine = preset_engine(program("Drum Kit"));
    engine.note_on(36, 1.0);
    let (out, _) = render(&mut engine, 3 * 48_000);
    assert!(peak(&out) > 0.1);
    assert_eq!(engine.active_voices(), 0);
}

#[test]
fn missing_samples_play_silence() {
    let mut engine = Engine::new(RATE, Arc::new(SampleBank::default()));
    engine.note_on(60, 1.0);
    let (out, _) = render(&mut engine, 4_800);
    assert_eq!(peak(&out), 0.0);
    assert_eq!(engine.active_voices(), 0);
}

#[test]
fn sample_folder_size_memory_and_load_time() {
    let dir = sample_folder().expect("the source tree has the samples");
    let start = Instant::now();
    let bank = SampleBank::load(&dir);
    let seconds = start.elapsed().as_secs_f64();
    let memory = bank.memory_bytes();
    println!(
        "{} samples, {:.1} MB in memory, load {:.0} ms",
        bank.samples.len(),
        memory as f64 / 1e6,
        seconds * 1e3
    );
    assert!(memory < 64_000_000, "{memory}");
    let files: u64 = std::fs::read_dir(&dir)
        .expect("the sample folder")
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum();
    assert!(files < 30_000_000, "{files}");
    assert!(bank.samples.iter().all(|s: &Sample| s.rate == 44_100.0));
}

/// The folder of the factory preset files of Workstation in the source tree.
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
    let presets = factory_presets();
    for (name, changes) in &presets {
        let preset = PluginPreset {
            plugin_id: ID.to_owned(),
            name: (*name).to_owned(),
            state: Some(preset_state(changes).into_bytes()),
            rack: None,
            tags: Vec::new(),
        };
        let path = folder.join(format!("{name}.{PRESET_EXTENSION}"));
        if write {
            std::fs::create_dir_all(&folder).expect("the preset folder");
            std::fs::write(&path, preset.to_ron().expect("RON")).expect("the preset file");
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let saved = PluginPreset::from_ron(&text).ok();
        assert_eq!(saved.as_ref(), Some(&preset), "{}", path.display());
    }
    let files = std::fs::read_dir(&folder).map(Iterator::count).unwrap_or(0);
    assert_eq!(files, presets.len());
}

#[test]
fn parameter_sections_cover_the_list() {
    sounder_synths::testing::assert_groups::<Workstation>();
}
