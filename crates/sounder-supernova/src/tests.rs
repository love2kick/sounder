//! Tests of Supernova with the synth test harness.

use std::path::PathBuf;

use sounder_dsp::analysis::{magnitude, peak, zero_crossing_pitch};
use sounder_model::{PRESET_EXTENSION, PluginPreset};
use sounder_synths::kit::replace_kit;
use sounder_synths::testing::{
    engine_with, has_bad_samples, inharmonic_ratio, render, render_note,
};
use sounder_synths::waves::{WaveBanks, WavePatch, replace_waves};

use super::*;
use crate::osc::{SUPERSAW_OFFSETS, supersaw_detune};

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
        (index::FILTER_ENV_AMOUNT, 0.0),
        (index::KEY_TRACK, 0.0),
        (index::VELOCITY_CUTOFF, 0.0),
        (index::FILTER_SLOPE, 0.0),
    ];
    list.extend_from_slice(changes);
    values(&list)
}

/// A plain saw on oscillator 1 (no second saw).
const SAW: [(usize, f64); 2] = [(index::OSC1_WAVE, 5.0), (index::OSC1_CTRL2, 0.0)];

/// Give the pitch of the steady part (from 0.1 s) of a held note.
fn pitch_of(engine: &mut SupernovaEngine, key: u8) -> f32 {
    let out = render_note(engine, key, 1.0, 48_000, 0);
    zero_crossing_pitch(&out[4_800..], RATE).unwrap_or(0.0)
}

#[test]
fn parameter_ids_are_the_index_plus_one() {
    for (index, spec) in PARAMS.iter().enumerate() {
        assert_eq!(spec.id as usize, index + 1, "{}", spec.name);
    }
    assert_eq!(PARAMS[index::VOLUME].name, "Volume");
    assert_eq!(PARAMS[index::MOTION2_LENGTH].name, "Motion 2 length");
    assert_eq!(PARAMS[index::DELAY_SYNC].steps[3], "1/8 dotted");
}

#[test]
fn notes_play_at_their_pitch() {
    let mut saw = engine_with::<Supernova>(RATE, &open(&SAW));
    let pitch = pitch_of(&mut saw, 69);
    assert!((pitch - 440.0).abs() < 0.5, "{pitch}");
    // Oscillator 2 alone, a fifth up.
    let mut fifth = engine_with::<Supernova>(
        RATE,
        &open(&[
            (index::OSC2_WAVE, 2.0),
            (index::OSC2_COARSE, 7.0),
            (index::BALANCE, 1.0),
        ]),
    );
    let pitch = pitch_of(&mut fifth, 57);
    assert!((pitch - 329.63).abs() < 0.5, "{pitch}");
}

#[test]
fn saw_and_supersaw_without_detune_have_little_aliasing() {
    let mut saw = engine_with::<Supernova>(RATE, &open(&SAW));
    let out = render_note(&mut saw, 69, 1.0, 48_000, 0);
    // 0.9 s from 0.1 s: 396 whole cycles of 440 Hz.
    let ratio = inharmonic_ratio(&out[4_800..], 440.0, RATE);
    assert!(ratio < 0.01, "saw: {ratio}");
    // With the mix at 0 the side saws have 1.2 % of the power. They are detuned (the
    // smallest detune of the curve is 0.3 %), so only that power is off the harmonics.
    let mut supersaw = engine_with::<Supernova>(
        RATE,
        &open(&[(index::OSC1_CTRL1, 0.0), (index::OSC1_CTRL2, 0.0)]),
    );
    let out = render_note(&mut supersaw, 69, 1.0, 48_000, 0);
    let ratio = inharmonic_ratio(&out[4_800..], 440.0, RATE);
    assert!(ratio < 0.02, "supersaw: {ratio}");
    assert!(!has_bad_samples(&out) && peak(&out) < 1.0);
}

#[test]
fn supersaw_detune_spreads_the_saws_on_the_curve() {
    // At full detune the highest saw is 10.7 % above the center saw.
    let measure = |control: f64| {
        let mut engine = engine_with::<Supernova>(
            RATE,
            &open(&[(index::OSC1_CTRL1, control), (index::OSC1_CTRL2, 1.0)]),
        );
        render_note(&mut engine, 57, 1.0, 96_000, 0)[48_000..].to_vec()
    };
    let wide = measure(1.0);
    let top = 220.0 * (1.0 + SUPERSAW_OFFSETS[6] * supersaw_detune(1.0));
    let gap = 220.0 * (1.0 + 0.085 * supersaw_detune(1.0));
    let (at_top, at_gap) = (magnitude(&wide, top, RATE), magnitude(&wide, gap, RATE));
    assert!(at_top > 4.0 * at_gap, "{at_top} {at_gap}");
    // At half detune the saws stay close: the top saw is less than 1.1 % above the center.
    let narrow = measure(0.5);
    let near = 220.0 * (1.0 + SUPERSAW_OFFSETS[6] * supersaw_detune(0.5));
    assert!(near < 222.5, "{near}");
    assert!(magnitude(&narrow, top, RATE) < 0.25 * at_top);
}

#[test]
fn sync_ring_and_cross_mod_change_the_sound_and_stay_bounded() {
    let base = open(&SAW);
    let plain = render_note(
        &mut engine_with::<Supernova>(RATE, &base),
        57,
        1.0,
        24_000,
        0,
    );
    for change in [
        [(index::OSC2_SYNC, 1.0), (index::BALANCE, 1.0)],
        [(index::RING, 1.0), (index::OSC2_COARSE, 7.0)],
        [(index::CROSS_MOD, 1.0), (index::OSC2_COARSE, 5.0)],
    ] {
        let mut list = SAW.to_vec();
        list.extend_from_slice(&[(index::OSC2_COARSE, 12.0)]);
        list.extend_from_slice(&change);
        let out = render_note(
            &mut engine_with::<Supernova>(RATE, &open(&list)),
            57,
            1.0,
            24_000,
            0,
        );
        assert!(!has_bad_samples(&out) && peak(&out) < 1.0, "{change:?}");
        assert!(
            plain.iter().zip(&out).any(|(a, b)| (a - b).abs() > 0.05),
            "{change:?}"
        );
    }
    // The hard sync keeps the pitch of oscillator 1.
    let mut synced = engine_with::<Supernova>(
        RATE,
        &open(&[
            (index::OSC1_WAVE, 5.0),
            (index::OSC2_WAVE, 1.0),
            (index::OSC2_COARSE, 7.0),
            (index::OSC2_SYNC, 1.0),
            (index::BALANCE, 1.0),
        ]),
    );
    let out = render_note(&mut synced, 57, 1.0, 48_000, 0);
    assert!(magnitude(&out[4_800..], 220.0, RATE) > 0.05);
    assert!(magnitude(&out[4_800..], 329.63, RATE) < 0.02);
}

#[test]
fn unison_dual_and_split_use_the_right_voices() {
    let mut unison = engine_with::<Supernova>(RATE, &values(&[(index::UNISON, 3.0)]));
    unison.note_on(60, 1.0);
    render(&mut unison, 256);
    assert_eq!(unison.active_layers(), [4, 0]);

    let mut dual = engine_with::<Supernova>(RATE, &values(&[(index::TONE_MODE, 1.0)]));
    dual.note_on(60, 1.0);
    dual.note_on(64, 1.0);
    render(&mut dual, 256);
    assert_eq!(dual.active_layers(), [2, 2]);

    let mut split = engine_with::<Supernova>(
        RATE,
        &values(&[(index::TONE_MODE, 2.0), (index::SPLIT_KEY, 60.0)]),
    );
    split.note_on(48, 1.0);
    split.note_on(59, 1.0);
    split.note_on(72, 1.0);
    render(&mut split, 256);
    assert_eq!(split.active_layers(), [1, 2]);
    split.note_off(48);
    split.note_off(59);
    split.note_off(72);
    render(&mut split, 48_000);
    assert_eq!(split.active_voices(), 0);
}

#[test]
fn layer_b_transposes() {
    let mut split = engine_with::<Supernova>(
        RATE,
        &open(&[
            (index::OSC1_WAVE, 2.0),
            (index::OSC1_CTRL1, 0.0),
            (index::TONE_MODE, 2.0),
            (index::B_OSC1_WAVE, 2.0),
            (index::B_TRANSPOSE, 12.0),
            (index::B_DETUNE, 0.0),
        ]),
    );
    let pitch = pitch_of(&mut split, 57);
    assert!((pitch - 440.0).abs() < 0.5, "{pitch}");
}

#[test]
fn voice_limit_steals_voices() {
    let mut engine = engine_with::<Supernova>(RATE, &values(&[(index::VOICES, 0.0)]));
    for key in 60..70 {
        engine.note_on(key, 1.0);
    }
    render(&mut engine, 256);
    assert_eq!(engine.active_voices(), 4);
}

#[test]
fn filter_slope_and_resonance() {
    let level = |changes: &[(usize, f64)]| {
        let mut list = vec![
            (index::CUTOFF, 400.0),
            (index::FILTER_ENV_AMOUNT, 0.0),
            (index::KEY_TRACK, 0.0),
            (index::VELOCITY_CUTOFF, 0.0),
            (index::RESONANCE, 0.0),
        ];
        list.extend_from_slice(&SAW);
        list.extend_from_slice(changes);
        let mut engine = engine_with::<Supernova>(RATE, &values(&list));
        let out = render_note(&mut engine, 45, 1.0, 48_000, 0);
        magnitude(&out[4_800..], 3_520.0, RATE)
    };
    let soft = level(&[(index::FILTER_SLOPE, 0.0)]);
    let steep = level(&[(index::FILTER_SLOPE, 1.0)]);
    assert!(steep < 0.2 * soft, "{soft} {steep}");
}

/// A playing transport at 120 BPM from `beats`.
fn playing(beats: f64) -> TransportInfo {
    TransportInfo {
        playing: true,
        tempo: 120.0,
        beats,
        beats_per_frame: 2.0 / f64::from(RATE),
        ..TransportInfo::default()
    }
}

#[test]
fn arpeggiator_plays_the_held_keys_on_the_grid() {
    let mut engine = engine_with::<Supernova>(
        RATE,
        &values(&[(index::ARP_MODE, 1.0), (index::ARP_RATE, 3.0)]),
    );
    engine.note_on(67, 1.0);
    engine.note_on(60, 1.0);
    let (mut l, mut r) = ([0.0], [0.0]);
    let mut starts = Vec::new();
    let mut last = None;
    // 1/16 at 120 BPM: 6000 frames.
    for frame in 0..24_000 {
        engine.render(&mut l, &mut r, &playing(0.0).advanced(frame));
        if engine.arp_key() != last && engine.arp_key().is_some() {
            starts.push((frame, engine.arp_key().unwrap_or(0)));
        }
        last = engine.arp_key();
    }
    assert_eq!(starts, [(0, 60), (6_000, 67), (12_000, 60), (18_000, 67)]);
    // The arpeggiator plays one note at a time.
    assert!(engine.active_voices() <= 2);
}

#[test]
fn motion_control_records_and_plays_a_loop_on_the_transport() {
    let mut engine = engine_with::<Supernova>(
        RATE,
        &values(&[
            (index::MOTION1_TARGET, 0.0),
            (index::MOTION1_MODE, 2.0),
            (index::MOTION1_LENGTH, 0.0),
        ]),
    );
    let beat = 24_000;
    let mut left = vec![0.0; 256];
    let mut right = vec![0.0; 256];
    // Record one bar: the cutoff is 1000, 2000, 3000 and 4000 Hz in the four beats.
    let mut frame = 0;
    while frame < 4 * beat {
        let cutoff = 1_000.0 * (1 + frame / beat) as f32;
        engine.set_param(index::CUTOFF, cutoff);
        engine.render(&mut left, &mut right, &playing(0.0).advanced(frame as u32));
        frame += 256;
    }
    assert!(engine.take_extra_state_change());
    // Play: the knob is at 500 Hz, the recording sets the cutoff.
    engine.set_param(index::MOTION1_MODE, 1.0);
    engine.set_param(index::CUTOFF, 500.0);
    let at = |engine: &mut SupernovaEngine, beats: f64| {
        let (mut l, mut r) = ([0.0; 32], [0.0; 32]);
        engine.render(&mut l, &mut r, &playing(beats));
        engine.effective(index::CUTOFF)
    };
    // The second bar plays the recording again: beat 5.5 is beat 1.5 of the loop.
    assert_eq!(at(&mut engine, 5.5), 2_000.0);
    assert_eq!(at(&mut engine, 7.25), 4_000.0);
    // Half way from the last point of beat 1 to the first point of beat 2.
    let between = at(&mut engine, 2.0 - 0.5 / motion::POINTS_PER_BEAT);
    assert!((between - 2_500.0).abs() < 1.0, "{between}");
    // Off: the knob value again.
    engine.set_param(index::MOTION1_MODE, 0.0);
    assert_eq!(at(&mut engine, 5.5), 500.0);

    // The recording is the extra state: a new engine plays it after a load.
    let saved = engine.extra_state().to_vec();
    let mut other = engine_with::<Supernova>(RATE, &values(&[(index::MOTION1_MODE, 1.0)]));
    other.load_extra_state(&saved);
    assert_eq!(at(&mut other, 3.5), 4_000.0);
}

/// Give the peak of the first 10 ms of a note.
fn first_peak(mut engine: SupernovaEngine) -> f32 {
    peak(&render_note(&mut engine, 69, 1.0, 480, 0))
}

#[test]
fn preset_volume_applies_to_the_first_note() {
    let loud = first_peak(engine_with::<Supernova>(RATE, &open(&SAW)));
    let quiet = first_peak(engine_with::<Supernova>(
        RATE,
        &open(&[SAW[0], SAW[1], (index::VOLUME, -24.0)]),
    ));
    // -12 dB against -24 dB: a factor of 4, also in the first milliseconds.
    assert!((loud / quiet - 3.98).abs() < 0.1, "{loud} {quiet}");
}

#[test]
fn all_presets_play_clean() {
    let mut wrong = Vec::new();
    for (name, changes) in PRESETS {
        let values: Vec<f64> = sounder_synths::params::preset_values(&PARAMS, changes);
        let mut engine = engine_with::<Supernova>(RATE, &values);
        for key in [48, 55, 60, 64] {
            engine.note_on(key, 0.9);
        }
        let (held, held_r) = render(&mut engine, 48_000);
        for key in [48, 55, 60, 64] {
            engine.note_off(key);
        }
        let (tail, _) = render(&mut engine, 6 * 48_000);
        assert!(!has_bad_samples(&held) && !has_bad_samples(&tail), "{name}");
        let level = peak(&held).max(peak(&held_r));
        if !(0.01..1.0).contains(&level) {
            wrong.push((name, level));
        }
        assert_eq!(engine.active_voices(), 0, "{name}");
    }
    assert!(wrong.is_empty(), "peaks out of range: {wrong:?}");
}

/// The folder of the factory preset files of Supernova in the source tree.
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
        state: Some(
            replace_waves(
                &replace_kit(&preset_state(&preset.changes), &preset.kit),
                &preset.waves,
            )
            .into_bytes(),
        ),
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
fn preset_changes_are_in_range_and_names_are_unique() {
    for (name, changes) in PRESETS {
        for (id, value) in changes {
            let spec = &PARAMS[*id as usize - 1];
            assert_eq!(spec.clamp(*value), *value, "{name}: {}", spec.name);
        }
        assert_eq!(PRESETS.iter().filter(|(n, _)| n == &name).count(), 1);
    }
}

#[test]
fn parameter_sections_cover_the_list() {
    sounder_synths::testing::assert_groups::<Supernova>();
}

#[test]
fn a_held_note_plays_on_after_a_voice_mode_change() {
    // The host sends the values in parts: the mode can come after the note.
    for mode in [1.0, 2.0] {
        let mut synth = engine_with::<Supernova>(RATE, &open(&SAW));
        synth.note_on(57, 1.0);
        render(&mut synth, 4_800);
        synth.set_param(index::VOICE_MODE, mode);
        let (out, _) = render(&mut synth, 24_000);
        assert!(
            peak(&out[19_200..]) > 0.1,
            "mode {mode}: {}",
            peak(&out[19_200..])
        );
    }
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
    let plain = sounder_synths::testing::null_against_reference::<Supernova>(folder, &PRESETS);
    let kits = kit_presets().into_iter().map(|preset| {
        let values = sounder_synths::params::preset_values(&PARAMS, &preset.changes);
        let render = sounder_synths::testing::render_values::<Supernova>(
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
    let mut plain = engine_with::<Supernova>(RATE, &base);
    let mut moved = engine_with::<Supernova>(RATE, &base);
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
        let mut engine = engine_with::<Supernova>(RATE, &values(&[(index::CUTOFF, 4_000.0)]));
        engine.swap_kit(&mut Kit::new(&patch));
        engine.note_on(48, 1.0);
        render(&mut engine, 4_800);
        engine.set_release_velocity(48, velocity);
        engine.note_off(48);
        render(&mut engine, 2_400).0
    };
    assert_ne!(tail(0.0), tail(1.0));
}

/// Only the wavetable oscillator with `changes` on top, an open filter.
fn table_only(changes: &[(usize, f64)]) -> Vec<f64> {
    let mut list = vec![(index::TABLE_MIX, 1.0)];
    list.extend_from_slice(changes);
    open(&list)
}

#[test]
fn the_table_oscillator_plays_at_its_pitch_with_16_copies() {
    // Basic table at position 0: a sine.
    let mut one = engine_with::<Supernova>(RATE, &table_only(&[(index::TABLE_COARSE, 12.0)]));
    let pitch = pitch_of(&mut one, 57);
    assert!((pitch - 440.0).abs() < 0.5, "{pitch}");
    let mut wide = engine_with::<Supernova>(
        RATE,
        &table_only(&[(index::TABLE_UNISON, 15.0), (index::TABLE_DETUNE, 10.0)]),
    );
    let out = render_note(&mut wide, 57, 1.0, 48_000, 0);
    let single = render_note(&mut one, 45, 1.0, 48_000, 0);
    // The power of the copies stays near the power of one copy.
    let power = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32;
    let ratio = power(&out[4_800..]) / power(&single[4_800..]);
    assert!((0.3..3.0).contains(&ratio), "{ratio}");
    assert!(!has_bad_samples(&out) && peak(&out) < 1.0);
}

#[test]
fn the_user_table_plays_after_a_state_load() {
    let values = table_only(&[(index::TABLE, table::USER_TABLE as f64)]);
    let mut engine = engine_with::<Supernova>(RATE, &values);
    // Without a user table the oscillator is silent.
    let silent = render_note(&mut engine, 57, 1.0, 4_800, 0);
    assert!(peak(&silent) < 1e-6, "{}", peak(&silent));
    let mut waves = WavePatch::default();
    waves.tables[0] = sounder_dsp::wavefactory::table("PWM").map(std::sync::Arc::new);
    engine.swap_waves(&mut WaveBanks::new(&waves));
    let pitch = pitch_of(&mut engine, 57);
    assert!((pitch - 220.0).abs() < 0.5, "{pitch}");
}

#[test]
fn a_kit_route_moves_the_table_position_and_the_mix_is_a_crossfade() {
    use sounder_modkit::{Kit, LfoDef, ModPatch, Route};
    use sounder_synths::testing::brightness_spread;

    let values = table_only(&[(index::TABLE, 1.0)]);
    let mut plain = engine_with::<Supernova>(RATE, &values);
    let mut moved = engine_with::<Supernova>(RATE, &values);
    moved.swap_kit(&mut Kit::new(&ModPatch {
        routes: vec![Route::new(
            Source::Lfo(2),
            index::TABLE_POSITION as u16,
            1.0,
        )],
        lfos: vec![LfoDef::default()],
        ..ModPatch::default()
    }));
    let plain = render_note(&mut plain, 48, 1.0, 24_000, 0);
    let moved = render_note(&mut moved, 48, 1.0, 24_000, 0);
    let (plain, moved) = (
        brightness_spread(&plain[6_000..], 3_000),
        brightness_spread(&moved[6_000..], 3_000),
    );
    assert!(moved > 2.0 * plain, "{moved} {plain}");
    // Mix 0 is the sound of the oscillators 1 and 2 alone.
    let mut va = engine_with::<Supernova>(RATE, &open(&SAW));
    let mut off =
        engine_with::<Supernova>(RATE, &open(&[SAW[0], SAW[1], (index::TABLE_UNISON, 7.0)]));
    assert_eq!(
        render_note(&mut va, 50, 1.0, 4_800, 2_400),
        render_note(&mut off, 50, 1.0, 4_800, 2_400)
    );
}

#[test]
fn inserts_shape_the_voice_after_the_filter() {
    let sine = table_only(&[]);
    let third = |changes: &[(usize, f64)]| {
        let mut values = sine.clone();
        for (index, value) in changes {
            values[*index] = *value;
        }
        let mut engine = engine_with::<Supernova>(RATE, &values);
        let out = render_note(&mut engine, 57, 1.0, 24_000, 0);
        assert!(!has_bad_samples(&out) && peak(&out) < 1.0);
        magnitude(&out[4_800..], 660.0, RATE) / magnitude(&out[4_800..], 220.0, RATE)
    };
    let clean = third(&[]);
    let insert = |offset| index::insert(0, offset);
    let folded = third(&[
        (insert(sounder_dsp::synth2::INSERT_TYPE), 4.0),
        (insert(sounder_dsp::synth2::INSERT_AMOUNT), 0.6),
    ]);
    assert!(folded > 0.1 && clean < 0.01, "{folded} {clean}");
    // A comb with its delay line and a formant in the second slot stay bounded.
    third(&[
        (insert(sounder_dsp::synth2::INSERT_TYPE), 6.0),
        (index::insert(1, sounder_dsp::synth2::INSERT_TYPE), 10.0),
        (insert(sounder_dsp::synth2::INSERT_FEEDBACK), 0.9),
    ]);
}

/// Render 40 blocks of 512 frames with three notes, the third one ends in
/// block 20. `slice_frames` is the slice of the voice loop.
fn render_slices(
    settings: &[f64],
    kit: &sounder_modkit::ModPatch,
    slice_frames: usize,
) -> Vec<f32> {
    let mut engine = engine_with::<Supernova>(RATE, settings);
    engine.slice_frames = slice_frames;
    engine.swap_kit(&mut sounder_modkit::Kit::new(kit));
    for (key, velocity) in [(48, 1.0), (55, 0.7), (64, 0.4)] {
        engine.note_on(key, velocity);
    }
    let (mut l, mut r) = (vec![0.0; 512], vec![0.0; 512]);
    let mut out = Vec::new();
    for block in 0..40 {
        if block == 20 {
            engine.note_off(64);
        }
        engine.render(&mut l, &mut r, &playing(0.0).advanced(block * 512));
        out.extend_from_slice(&l);
        out.extend_from_slice(&r);
    }
    out
}

#[test]
fn the_voice_loop_gives_the_samples_of_a_frame_loop() {
    use sounder_modkit::{LfoDef, ModPatch, Route};

    let kit = ModPatch {
        routes: vec![Route::new(Source::Lfo(2), index::CUTOFF as u16, 0.3)],
        lfos: vec![LfoDef::default()],
        ..ModPatch::default()
    };
    let shared = [
        (index::UNISON, 3.0),
        (index::LFO1_PITCH, 0.3),
        (index::PITCH_ENV_DEPTH, 2.0),
        (index::BALANCE, 0.3),
        (index::CROSS_MOD, 0.2),
        (index::TABLE_MIX, 0.5),
        (index::insert(0, INSERT_TYPE), 4.0),
        (index::CHORUS_MIX, 0.5),
    ];
    let arp = [(index::ARP_MODE, 1.0), (index::ARP_RATE, 3.0)];
    let noise = [(index::OSC1_WAVE, 3.0), (index::OSC1_CTRL1, 0.4)];
    let saw = [(index::OSC1_WAVE, 5.0), (index::OSC1_CTRL1, 0.4)];
    for (name, changes) in [
        ("poly", &[][..]),
        ("arpeggiator", &arp[..]),
        ("noise", &noise[..]),
        ("saw", &saw[..]),
    ] {
        let mut list = shared.to_vec();
        list.extend_from_slice(changes);
        let settings = values(&list);
        let slices = render_slices(&settings, &kit, CONTROL_FRAMES);
        let frames = render_slices(&settings, &kit, 1);
        assert!(peak(&slices) > 0.05, "{name}");
        // Exact: each frame adds the voices in the same order.
        assert!(slices == frames, "{name}");
    }
}

#[test]
fn the_lfo_runs_on_without_a_voice() {
    let mut engine = engine_with::<Supernova>(RATE, &values(&[]));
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
