//! Tests of Mono with the synth test harness.

use std::path::PathBuf;

use sounder_dsp::analysis::{peak, zero_crossing_pitch};
use sounder_model::{PRESET_EXTENSION, PluginPreset};
use sounder_synths::kit::replace_kit;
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

/// An open filter that does not move, full velocity gain, and `changes` on top.
fn open(changes: &[(usize, f64)]) -> Vec<f64> {
    let mut list = vec![
        (index::CUTOFF, 20_000.0),
        (index::RESONANCE, 0.0),
        (index::ENV_AMOUNT, 0.0),
        (index::KEY_TRACK, 0.0),
        (index::VELOCITY_CUTOFF, 0.0),
    ];
    list.extend_from_slice(changes);
    values(&list)
}

/// Give the pitch of the steady part (from 0.1 s) of a held note.
fn pitch_of(engine: &mut MonoEngine, key: u8) -> f32 {
    let out = render_note(engine, key, 1.0, 48_000, 0);
    zero_crossing_pitch(&out[4_800..], RATE).unwrap_or(0.0)
}

#[test]
fn parameter_ids_are_the_index_plus_one() {
    for (index, spec) in PARAMS.iter().enumerate() {
        assert_eq!(spec.id as usize, index + 1, "{}", spec.name);
    }
    assert_eq!(PARAMS[index::VOLUME].name, "Volume");
    assert_eq!(PARAMS[index::ARP_GATE].name, "Arp gate");
}

#[test]
fn note_plays_at_its_pitch() {
    let mut engine = engine_with::<Mono>(RATE, &open(&[(index::SAW, 0.0), (index::TRIANGLE, 1.0)]));
    let pitch = pitch_of(&mut engine, 69);
    assert!((pitch - 440.0).abs() < 0.5, "{pitch}");
}

#[test]
fn saw_has_little_aliasing() {
    let mut engine = engine_with::<Mono>(RATE, &open(&[]));
    let out = render_note(&mut engine, 69, 1.0, 48_000, 0);
    // 0.9 s from 0.1 s: 396 whole cycles of 440 Hz.
    let ratio = inharmonic_ratio(&out[4_800..], 440.0, RATE);
    assert!(ratio < 0.01, "{ratio}");
}

#[test]
fn ultrasaw_spreads_the_partials() {
    // The ultrasaw copies move in phase, so the partials leave the exact
    // harmonics. This is the effect, not aliasing: its own saws are the PolyBLEP saw.
    let mut engine = engine_with::<Mono>(
        RATE,
        &open(&[(index::ULTRA, 1.0), (index::ULTRA_RATE, 2.0)]),
    );
    let out = render_note(&mut engine, 69, 1.0, 48_000, 0);
    assert!(inharmonic_ratio(&out[4_800..], 440.0, RATE) > 0.1);
    assert!(!has_bad_samples(&out) && peak(&out) < 1.0);
}

#[test]
fn metalizer_folds_with_little_aliasing() {
    let mut engine = engine_with::<Mono>(
        RATE,
        &open(&[
            (index::SAW, 0.0),
            (index::TRIANGLE, 1.0),
            (index::METAL, 1.0),
        ]),
    );
    let out = render_note(&mut engine, 69, 1.0, 48_000, 0);
    let ratio = inharmonic_ratio(&out[4_800..], 440.0, RATE);
    assert!(ratio < 0.02, "{ratio}");
    // The folds add harmonics: the sound is not a plain triangle.
    let mut plain = engine_with::<Mono>(RATE, &open(&[(index::SAW, 0.0), (index::TRIANGLE, 1.0)]));
    let plain_out = render_note(&mut plain, 69, 1.0, 48_000, 0);
    let fifth = |s: &[f32]| sounder_dsp::analysis::magnitude(s, 2_200.0, RATE);
    assert!(fifth(&out[4_800..]) > 2.0 * fifth(&plain_out[4_800..]));
}

#[test]
fn self_oscillation_follows_the_key() {
    let whistle = values(&[
        (index::SAW, 0.0),
        (index::FILTER_MODE, 1.0),
        (index::CUTOFF, 261.63),
        (index::RESONANCE, 1.0),
        (index::KEY_TRACK, 1.0),
        (index::ENV_AMOUNT, 0.0),
        (index::VELOCITY_CUTOFF, 0.0),
    ]);
    for (key, expected) in [(69, 440.0), (81, 880.0), (57, 220.0)] {
        let mut engine = engine_with::<Mono>(RATE, &whistle);
        let pitch = pitch_of(&mut engine, key);
        assert!((pitch - expected).abs() < expected * 0.01, "{key}: {pitch}");
    }
}

#[test]
fn all_presets_play_clean() {
    for (name, changes) in PRESETS {
        let values: Vec<f64> = sounder_synths::params::preset_values(&PARAMS, changes);
        let mut engine = engine_with::<Mono>(RATE, &values);
        engine.note_on(48, 0.9);
        engine.note_on(55, 0.9);
        let (held, _) = render(&mut engine, 48_000);
        engine.note_off(48);
        engine.note_off(55);
        let (tail, _) = render(&mut engine, 5 * 48_000);
        assert!(!has_bad_samples(&held) && !has_bad_samples(&tail), "{name}");
        assert!(peak(&held) > 0.01, "{name}: {}", peak(&held));
        assert!(peak(&held) < 1.0, "{name}: {}", peak(&held));
        assert_eq!(engine.playing_key(), None, "{name}");
    }
}

#[test]
fn drive_and_brute_factor_change_the_sound_and_stay_bounded() {
    let render_with = |changes: &[(usize, f64)]| {
        let mut engine = engine_with::<Mono>(RATE, &values(changes));
        render_note(&mut engine, 45, 1.0, 24_000, 0)
    };
    let clean = render_with(&[]);
    let dirty = render_with(&[
        (index::DRIVE, 1.0),
        (index::BRUTE, 1.0),
        (index::RESONANCE, 0.9),
    ]);
    assert!(!has_bad_samples(&dirty));
    assert!(peak(&dirty) < 1.0);
    assert!(clean.iter().zip(&dirty).any(|(a, b)| (a - b).abs() > 0.05));
}

#[test]
fn low_priority_and_return_to_held_key() {
    let mut engine = engine_with::<Mono>(RATE, &values(&[(index::PRIORITY, 1.0)]));
    engine.note_on(60, 1.0);
    engine.note_on(72, 1.0);
    render(&mut engine, 256);
    assert_eq!(engine.playing_key(), Some(60));
    engine.note_off(60);
    render(&mut engine, 256);
    assert_eq!(engine.playing_key(), Some(72));
    engine.note_off(72);
    assert!(!engine.is_gated());
}

#[test]
fn glide_moves_the_pitch_in_the_set_time() {
    let mut engine = engine_with::<Mono>(
        RATE,
        &open(&[
            (index::SAW, 0.0),
            (index::TRIANGLE, 1.0),
            (index::LEGATO, 1.0),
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
}

#[test]
fn pitch_bend_moves_the_pitch() {
    let mut engine = engine_with::<Mono>(RATE, &open(&[(index::SAW, 0.0), (index::TRIANGLE, 1.0)]));
    engine.set_expression(&Expression {
        bend: 1.0,
        ..Expression::default()
    });
    let pitch = pitch_of(&mut engine, 69);
    assert!((pitch - 493.88).abs() < 1.0, "{pitch}");
}

/// Give the frames where a note starts, with its key, for a playing transport at 120 BPM from `start` beats.
fn arp_starts(changes: &[(usize, f64)], start: f64, frames: usize) -> Vec<(usize, u8)> {
    let mut list = vec![(index::ARP_MODE, 1.0), (index::ARP_RATE, 3.0)];
    list.extend_from_slice(changes);
    let mut engine = engine_with::<Mono>(RATE, &values(&list));
    engine.note_on(64, 1.0);
    engine.note_on(60, 1.0);
    let transport = TransportInfo {
        playing: true,
        tempo: 120.0,
        beats: start,
        beats_per_frame: 2.0 / f64::from(RATE),
        ..TransportInfo::default()
    };
    let (mut l, mut r) = ([0.0], [0.0]);
    let mut starts = Vec::new();
    let mut was_gated = false;
    for frame in 0..frames {
        engine.render(&mut l, &mut r, &transport.advanced(frame as u32));
        if engine.is_gated() && !was_gated {
            starts.push((frame, engine.playing_key().unwrap_or(0)));
        }
        was_gated = engine.is_gated();
    }
    starts
}

#[test]
fn arpeggiator_follows_the_transport_grid() {
    // 1/16 at 120 BPM: 0.25 beats = 6000 frames.
    assert_eq!(
        arp_starts(&[], 0.0, 24_000),
        [(0, 60), (6_000, 64), (12_000, 60), (18_000, 64)]
    );
    // Swing 75 %: each second step starts 3000 frames late.
    assert_eq!(
        arp_starts(&[(index::ARP_SWING, 75.0)], 0.0, 24_000),
        [(0, 60), (9_000, 64), (12_000, 60), (21_000, 64)]
    );
    // A start between two steps plays at once, then on the grid.
    assert_eq!(
        arp_starts(&[(index::ARP_OCTAVES, 1.0)], 0.1, 20_000),
        [(0, 60), (3_600, 64), (9_600, 72), (15_600, 76)]
    );
}

/// The folder of the factory preset files of Mono in the source tree.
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
    let plain = PRESETS.iter().map(|(name, changes)| PluginPreset {
        plugin_id: ID.to_owned(),
        name: (*name).to_owned(),
        state: Some(preset_state(changes).into_bytes()),
        rack: None,
        tags: Vec::new(),
    });
    let with_kit = kit_presets().into_iter().map(|preset| PluginPreset {
        plugin_id: ID.to_owned(),
        name: preset.name.to_owned(),
        state: Some(replace_kit(&preset_state(&preset.changes), &preset.kit).into_bytes()),
        rack: None,
        tags: preset.tags.iter().map(|t| (*t).to_owned()).collect(),
    });
    for preset in plain.chain(with_kit) {
        let name = preset.name.clone();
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
fn kit_presets_are_in_range_and_route_to_targets() {
    for preset in kit_presets() {
        for (id, value) in &preset.changes {
            let spec = &PARAMS[*id as usize - 1];
            assert_eq!(spec.clamp(*value), *value, "{}: {}", preset.name, spec.name);
        }
        for route in &preset.kit.routes {
            let sounder_modkit::Target::Param(index) = route.target else {
                panic!("{}: a route on a route", preset.name);
            };
            assert!(MOD_TARGETS.contains(&usize::from(index)), "{}", preset.name);
        }
        assert!(PRESETS.iter().all(|(name, _)| *name != preset.name));
    }
}

#[test]
fn preset_changes_are_in_range() {
    for (name, changes) in PRESETS {
        for (id, value) in changes {
            let spec = &PARAMS[*id as usize - 1];
            assert_eq!(spec.clamp(*value), *value, "{name}: {}", spec.name);
        }
    }
}

#[test]
fn preset_volume_applies_to_the_first_note() {
    let first_peak = |volume: f64| {
        let mut engine = engine_with::<Mono>(RATE, &open(&[(index::VOLUME, volume)]));
        peak(&render_note(&mut engine, 69, 1.0, 480, 0))
    };
    // -12 dB against -24 dB: a factor of 4, also in the first milliseconds.
    let ratio = first_peak(-12.0) / first_peak(-24.0);
    assert!((ratio - 3.98).abs() < 0.1, "{ratio}");
}

#[test]
fn parameter_sections_cover_the_list() {
    sounder_synths::testing::assert_groups::<Mono>();
}

/// The null test of the factory presets against reference renders of an
/// older build. Set `SOUNDER_PRESET_REF` to a folder: a preset with no file
/// there gets its render written, a preset with a file gets compared.
#[test]
#[ignore = "needs the reference folder in SOUNDER_PRESET_REF"]
fn presets_null_against_reference() {
    let Ok(folder) = std::env::var("SOUNDER_PRESET_REF") else {
        return;
    };
    let folder = std::path::Path::new(&folder);
    let plain = sounder_synths::testing::null_against_reference::<Mono>(folder, &PRESETS);
    let kits = kit_presets().into_iter().map(|preset| {
        let values = sounder_synths::params::preset_values(&PARAMS, &preset.changes);
        let render = sounder_synths::testing::render_values::<Mono>(
            48_000.0,
            &values,
            &preset.kit,
            &preset.waves,
        );
        (preset.name.to_owned(), render)
    });
    let worst = plain.max(sounder_synths::testing::null_renders(folder, kits));
    println!("worst difference peak {worst:.1} dBFS");
    assert!(worst < -80.0, "difference peak {worst:.1} dBFS");
}

#[test]
fn a_kit_lfo_on_the_cutoff_moves_the_brightness() {
    use sounder_modkit::{Kit, LfoDef, ModPatch, Route};
    use sounder_synths::testing::brightness_spread;

    let patch = ModPatch {
        routes: vec![Route::new(Source::Lfo(2), index::CUTOFF as u16, 0.3)],
        lfos: vec![LfoDef::default()],
        ..ModPatch::default()
    };
    let base = values(&[(index::CUTOFF, 600.0), (index::RESONANCE, 0.0)]);
    let mut plain = engine_with::<Mono>(RATE, &base);
    let mut moved = engine_with::<Mono>(RATE, &base);
    moved.swap_kit(&mut Kit::new(&patch));
    // The default kit LFO is a 2 Hz triangle: windows of 1/16 s see it move.
    let plain = render_note(&mut plain, 48, 1.0, 24_000, 0);
    let moved = render_note(&mut moved, 48, 1.0, 24_000, 0);
    let (plain, moved) = (
        brightness_spread(&plain[6_000..], 3_000),
        brightness_spread(&moved[6_000..], 3_000),
    );
    assert!(moved > 2.0 * plain, "{moved} {plain}");
}

#[test]
fn the_release_velocity_reaches_the_kit() {
    use sounder_modkit::{Kit, ModPatch, Route};

    // The release velocity closes the filter after the note end.
    let patch = ModPatch {
        routes: vec![Route::new(
            Source::ReleaseVelocity,
            index::CUTOFF as u16,
            -0.5,
        )],
        ..ModPatch::default()
    };
    let tail = |velocity: f32| {
        let mut engine = engine_with::<Mono>(RATE, &values(&[(index::CUTOFF, 4_000.0)]));
        engine.swap_kit(&mut Kit::new(&patch));
        engine.note_on(48, 1.0);
        render(&mut engine, 4_800);
        engine.set_release_velocity(48, velocity);
        engine.note_off(48);
        render(&mut engine, 2_400).0
    };
    assert_ne!(tail(0.0), tail(1.0));
}

/// A Mod kit with a note lane of `steps` (note, gate) in 16th notes that
/// starts at step 1 with the first key.
fn note_kit(steps: &[(i8, f32)]) -> sounder_modkit::Kit {
    use sounder_modkit::{LaneDef, LaneMode, LaneSettings, ModPatch, Step};
    sounder_modkit::Kit::new(&ModPatch {
        lanes: vec![LaneDef {
            settings: LaneSettings {
                length: steps.len() as u8,
                mode: LaneMode::Notes,
                ..LaneSettings::default()
            },
            steps: steps
                .iter()
                .map(|&(note, gate)| Step::note(note, gate, false, false))
                .collect(),
        }],
        ..ModPatch::default()
    })
}

#[test]
fn the_sequencer_plays_the_notes_of_its_lane_on_the_held_key() {
    let triangle = open(&[
        (index::SAW, 0.0),
        (index::TRIANGLE, 1.0),
        (index::SEQUENCER, 1.0),
    ]);
    let mut engine = engine_with::<Mono>(RATE, &triangle);
    engine.swap_kit(&mut note_kit(&[(0, 1.0), (12, 1.0), (7, 1.0), (0, 0.0)]));
    // 16th notes at 120 BPM: 6000 frames a step.
    engine.note_on(57, 1.0);
    let (out, _) = render(&mut engine, 24_000);
    let pitch = |from: usize| zero_crossing_pitch(&out[from + 1_200..from + 5_800], RATE);
    let pitches = [pitch(0), pitch(6_000), pitch(12_000)].map(Option::unwrap_or_default);
    for (pitch, expected) in pitches.iter().zip([220.0, 440.0, 329.6]) {
        assert!((pitch - expected).abs() < 2.0, "{pitches:?}");
    }
    // Step 4 is a rest: the release ends the note.
    assert!(peak(&out[23_000..]) < 0.05 * peak(&out[..6_000]));
    // Without a key and without hold the sequence stops.
    engine.note_off(57);
    let (quiet, _) = render(&mut engine, 24_000);
    assert!(peak(&quiet[12_000..]) < 1e-4);
}

#[test]
fn hold_plays_the_sequence_while_the_transport_plays() {
    let mut values = open(&[(index::SEQUENCER, 1.0), (index::SEQ_HOLD, 1.0)]);
    let mut engine = engine_with::<Mono>(RATE, &values);
    engine.swap_kit(&mut note_kit(&[(0, 0.5), (3, 0.5)]));
    let playing = sounder_dsp::TransportInfo {
        playing: true,
        beats_per_frame: 2.0 / f64::from(RATE),
        ..sounder_dsp::TransportInfo::default()
    };
    let (mut left, mut right) = (vec![0.0; 12_000], vec![0.0; 12_000]);
    engine.render(&mut left, &mut right, &playing);
    assert!(peak(&left) > 0.05);
    // The transport stops: the sequence stops too, after the release.
    let (quiet, _) = render(&mut engine, 24_000);
    assert!(peak(&quiet[12_000..]) < 1e-4);
    // The sequencer off: a held key plays as before.
    values[index::SEQUENCER] = 0.0;
    let mut engine = engine_with::<Mono>(RATE, &values);
    engine.swap_kit(&mut note_kit(&[(0, 0.0)]));
    assert!(peak(&render_note(&mut engine, 57, 1.0, 4_800, 0)) > 0.05);
}

#[test]
fn filter_2_in_series_and_parallel() {
    let note = |changes: &[(usize, f64)]| {
        let mut engine = engine_with::<Mono>(RATE, &open(changes));
        render_note(&mut engine, 48, 1.0, 24_000, 0)
    };
    let plain = note(&[]);
    // Parallel with the balance at filter 1 is the sound without filter 2.
    let parallel_first = note(&[
        (index::FILTER2_TYPE, 1.0),
        (index::FILTER_ROUTING, 1.0),
        (index::FILTER_BALANCE, 0.0),
    ]);
    assert_eq!(plain, parallel_first);
    // A low pass at 200 Hz in series takes the highs away.
    let dark = note(&[
        (index::FILTER2_TYPE, 1.0),
        (index::FILTER2_CUTOFF, 200.0),
        (index::FILTER2_KEY_TRACK, 0.0),
    ]);
    // The brightness: the energy of the slope over the energy of the signal.
    let bright = |x: &[f32]| {
        x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f32>()
            / x.iter().map(|v| v * v).sum::<f32>()
    };
    assert!(bright(&dark) < 0.1 * bright(&plain));
    // Each type plays clean.
    for (step, name) in FILTER2_TYPES.iter().enumerate().skip(1) {
        let out = note(&[(index::FILTER2_TYPE, step as f64)]);
        assert!(!has_bad_samples(&out), "{name}");
        assert!(peak(&out) > 0.01, "{name}");
    }
}

#[test]
fn the_lfo_runs_on_without_a_voice() {
    let mut engine = engine_with::<Mono>(RATE, &values(&[]));
    let mut lfo = engine.lfo1;
    let (out, _) = render(&mut engine, 30_000);
    assert!(out.iter().all(|x| *x == 0.0));
    for _ in 0..30_000 {
        lfo.next_value(
            LfoShape::Sine,
            engine.values[index::LFO1_RATE],
            None,
            &TransportInfo::default(),
            RATE,
        );
    }
    // The phase and the random state are the same to the bit.
    assert_eq!(format!("{:?}", engine.lfo1), format!("{lfo:?}"));
}
