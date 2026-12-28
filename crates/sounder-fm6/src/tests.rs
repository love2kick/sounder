//! Tests of FM6 with the synth test harness.

use std::path::{Path, PathBuf};

use sounder_dsp::analysis::{magnitude, peak, zero_crossing_pitch};
use sounder_model::{PRESET_EXTENSION, PluginPreset};
use sounder_synths::params::encode_state;
use sounder_synths::testing::{engine_with, has_bad_samples, render, render_note};
use sounder_synths::{Expression, SynthEngine};

use super::*;
use crate::algorithms::{ALGORITHMS, MODULATION_INDEX, NAMES, Operators, sine_table};
use crate::designs::{design_presets, design_state};
use crate::patches::{INIT, PATCHES, Patch};
use crate::sysex::{BANK_VOICES, Voice, decode, encode_bank};

const RATE: f32 = 48_000.0;

/// Give the values of the init voice with `changes` (index, value) on top.
fn values(changes: &[(usize, f64)]) -> Vec<f64> {
    let mut values = voice_values(&INIT.voice());
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

/// Give the pitch of the steady part (from 0.1 s) of a held note.
fn pitch_of(engine: &mut Fm6Engine, key: u8) -> f32 {
    let out = render_note(engine, key, 1.0, 48_000, 0);
    zero_crossing_pitch(&out[4_800..], RATE).unwrap_or(0.0)
}

#[test]
fn the_parameters_are_the_saved_table() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/params.txt");
    sounder_synths::testing::assert_param_table::<Fm6>(&path);
}

#[test]
fn parameter_ids_are_the_index_plus_one() {
    for (index, spec) in PARAMS.iter().enumerate() {
        assert_eq!(spec.id as usize, index + 1, "{}", spec.name);
        assert!(!spec.name.is_empty());
    }
    assert_eq!(PARAMS[index::op(1, index::LEVEL)].name, "Op 1 output level");
    assert_eq!(PARAMS[index::op(6, index::DETUNE)].name, "Op 6 detune");
    assert_eq!(PARAMS[index::ALGORITHM].steps.len(), 32);
    assert_eq!(PARAMS[index::TRANSPOSE].name, "Transpose");
    assert_eq!(PARAMS[index::VOLUME].name, "Volume");
    assert_eq!(PARAMS[index::op(2, index::BREAK_POINT)].steps[39], "C3");
}

#[test]
fn defaults_are_the_init_voice() {
    let defaults: Vec<f64> = PARAMS.iter().map(|p| p.default).collect();
    assert_eq!(voice_values(&INIT.voice()), defaults);
}

/// The routing of an algorithm with operators 0 to 5.
struct Routing {
    /// The (modulator, target) pairs.
    pairs: Vec<(usize, usize)>,
    carriers: Vec<usize>,
    /// The feedback (source, target).
    feedback: (usize, usize),
}

/// Give the routing of an algorithm from its name. The name is a second,
/// separate description of the routing.
fn routing_from_name(name: &str) -> Routing {
    let mut pairs = Vec::new();
    let mut feedback = (5, 5);
    let mut ops = Vec::new();
    for token in name.split_whitespace().skip(1) {
        if let Some(fb) = token.strip_prefix("fb") {
            let parts: Vec<usize> = fb
                .split('>')
                .map(|n| n.parse::<usize>().unwrap() - 1)
                .collect();
            feedback = (parts[0], *parts.last().unwrap());
            continue;
        }
        let chain: Vec<usize> = token
            .split('>')
            .map(|n| n.parse::<usize>().unwrap() - 1)
            .collect();
        for window in chain.windows(2) {
            pairs.push((window[0], window[1]));
        }
        ops.extend(chain);
    }
    ops.sort_unstable();
    ops.dedup();
    let carriers = ops
        .into_iter()
        .filter(|op| !pairs.iter().any(|(m, _)| m == op))
        .collect();
    Routing {
        pairs,
        carriers,
        feedback,
    }
}

/// Render `frames` samples of a routing with a direct calculation in `f64`.
fn reference_render(
    routing: &Routing,
    increments: &[f32; 6],
    gains: &[f32; 6],
    feedback: f32,
    frames: usize,
) -> Vec<f32> {
    let Routing {
        pairs,
        carriers,
        feedback: (fb_from, fb_to),
    } = routing;
    let mut phases = [0.0_f32; 6];
    let mut history = [0.0_f64; 2];
    let mut out = Vec::with_capacity(frames);
    for _ in 0..frames {
        for (phase, increment) in phases.iter_mut().zip(increments) {
            let next = *phase + increment;
            *phase = next - next.floor();
        }
        let mut outputs: [Option<f64>; 6] = [None; 6];
        // Operator `op` needs its modulators first: calculate by recursion.
        fn output(
            op: usize,
            pairs: &[(usize, usize)],
            phases: &[f32; 6],
            gains: &[f32; 6],
            fb: (usize, f64),
            outputs: &mut [Option<f64>; 6],
        ) -> f64 {
            if let Some(value) = outputs[op] {
                return value;
            }
            let mut modulation = 0.0;
            for (m, _) in pairs.iter().filter(|(_, t)| *t == op) {
                modulation += output(*m, pairs, phases, gains, fb, outputs);
            }
            modulation *= f64::from(MODULATION_INDEX);
            if op == fb.0 {
                modulation += fb.1;
            }
            let phase = f64::from(phases[op]) + modulation;
            let value = f64::from(gains[op]) * (phase * std::f64::consts::TAU).sin();
            outputs[op] = Some(value);
            value
        }
        let fb = (
            *fb_to,
            f64::from(feedback) * 0.5 * (history[0] + history[1]),
        );
        let mut sum = 0.0;
        for carrier in carriers {
            sum += output(*carrier, pairs, &phases, gains, fb, &mut outputs);
        }
        for op in 0..6 {
            output(op, pairs, &phases, gains, fb, &mut outputs);
        }
        history[1] = history[0];
        history[0] = outputs[*fb_from].unwrap_or(0.0);
        out.push(sum as f32);
    }
    out
}

#[test]
fn each_algorithm_matches_a_reference_calculation() {
    let increments = [0.011, 0.023, 0.0071, 0.017, 0.0031, 0.013];
    // Small modulator gains and feedback: in the loops of algorithms 4 and 6
    // larger ones make chaos, and the small errors of the sine table grow.
    let gains = [0.9, 0.2, 0.15, 0.1, 0.12, 0.1];
    let feedback = 0.15;
    for (number, algorithm) in ALGORITHMS.iter().enumerate() {
        let routing = routing_from_name(NAMES[number]);
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for (target, mask) in algorithm.modulators.iter().enumerate() {
            for source in 0..6 {
                if mask & (1 << source) != 0 {
                    pairs.push((source, target));
                }
            }
        }
        let mut expected_pairs = routing.pairs.clone();
        expected_pairs.sort_unstable();
        pairs.sort_unstable();
        assert_eq!(pairs, expected_pairs, "algorithm {}", number + 1);
        assert_eq!(
            algorithm.feedback,
            routing.feedback,
            "algorithm {}",
            number + 1
        );
        let carriers: Vec<usize> = (0..6)
            .filter(|op| algorithm.carriers & (1 << op) != 0)
            .collect();
        assert_eq!(carriers, routing.carriers, "algorithm {}", number + 1);

        let reference = reference_render(&routing, &increments, &gains, feedback, 2_000);
        let mut operators = Operators::default();
        let table = sine_table();
        for (frame, expected) in reference.iter().enumerate() {
            let value = operators.next(table, algorithm, &increments, &gains, feedback);
            assert!(
                (value - expected).abs() < 2e-3,
                "algorithm {} frame {frame}: {value} against {expected}",
                number + 1
            );
        }
    }
}

#[test]
fn notes_play_at_their_pitch_in_ratio_and_fixed_mode() {
    let mut init = engine_with::<Fm6>(RATE, &values(&[]));
    let pitch = pitch_of(&mut init, 69);
    assert!((pitch - 440.0).abs() < 0.5, "{pitch}");
    let mut half = engine_with::<Fm6>(RATE, &values(&[(index::op(1, index::COARSE), 0.0)]));
    let pitch = pitch_of(&mut half, 69);
    assert!((pitch - 220.0).abs() < 0.5, "{pitch}");
    let mut fixed = engine_with::<Fm6>(
        RATE,
        &values(&[
            (index::op(1, index::MODE), 1.0),
            (index::op(1, index::COARSE), 2.0),
        ]),
    );
    for key in [40, 90] {
        let pitch = pitch_of(&mut fixed, key);
        assert!((pitch - 100.0).abs() < 0.5, "{pitch}");
    }
    let mut up = engine_with::<Fm6>(
        RATE,
        &values(&[(index::TRANSPOSE, 12.0), (index::op(1, index::DETUNE), 7.0)]),
    );
    let pitch = pitch_of(&mut up, 69);
    // 7 detune steps of about one cent each.
    let expected = 880.0 * (7.0 * tables::DETUNE_STEP).exp2();
    assert!((pitch - expected).abs() < 0.5, "{pitch} {expected}");
}

#[test]
fn pitch_envelope_and_bend_move_the_pitch() {
    let octave_up: Vec<(usize, f64)> = (0..4).map(|i| (index::PITCH_LEVEL1 + i, 82.0)).collect();
    let mut engine = engine_with::<Fm6>(RATE, &values(&octave_up));
    let pitch = pitch_of(&mut engine, 69);
    assert!((pitch - 880.0).abs() < 1.0, "{pitch}");
    let mut bent = engine_with::<Fm6>(RATE, &values(&[]));
    bent.set_expression(&Expression {
        bend: 1.0,
        ..Expression::default()
    });
    let pitch = pitch_of(&mut bent, 69);
    assert!((pitch - 493.88).abs() < 0.5, "{pitch}");
}

/// Give the peak of a held note from 0.1 s to 0.2 s.
fn steady_peak(changes: &[(usize, f64)], key: u8, velocity: f32) -> f32 {
    let mut engine = engine_with::<Fm6>(RATE, &values(changes));
    let out = render_note(&mut engine, key, velocity, 9_600, 0);
    peak(&out[4_800..])
}

#[test]
fn output_level_velocity_and_key_scaling() {
    // 8 output level steps are 6 dB.
    let full = steady_peak(&[], 60, 1.0);
    let lower = steady_peak(&[(index::op(1, index::LEVEL), 91.0)], 60, 1.0);
    assert!((full / lower - 2.0).abs() < 0.02, "{full} {lower}");
    // The init voice at full level and -12 dB: 0.5 * 0.25.
    assert!((full - 0.125).abs() < 0.002, "{full}");
    let sensitive = [(index::op(1, index::VELOCITY_SENS), 7.0)];
    assert!(steady_peak(&sensitive, 60, 0.3) < 0.3 * steady_peak(&sensitive, 60, 1.0));
    assert_eq!(steady_peak(&[], 60, 0.3), full);
    let scaled = [(index::op(1, index::RIGHT_DEPTH), 99.0)];
    assert!(steady_peak(&scaled, 96, 1.0) < 0.1 * steady_peak(&scaled, 60, 1.0));
    assert_eq!(steady_peak(&scaled, 48, 1.0), steady_peak(&[], 48, 1.0));
}

/// Give the time in seconds from the start of a note until the level is 60 dB below its peak.
fn decay_time(rate: f64, sample_rate: f32) -> f32 {
    let mut engine = engine_with::<Fm6>(
        sample_rate,
        &values(&[
            (index::op(1, index::RATE1 + 1), rate),
            (index::op(1, index::LEVEL1 + 1), 0.0),
            (index::op(1, index::LEVEL1 + 2), 0.0),
        ]),
    );
    let frames = (sample_rate * 4.0) as usize;
    let out = render_note(&mut engine, 69, 1.0, frames, 0);
    let top = peak(&out);
    let window = (sample_rate / 220.0) as usize;
    let index = out
        .chunks(window)
        .position(|chunk| peak(chunk) < top * 1e-3)
        .expect("the note decays");
    (index * window) as f32 / sample_rate
}

#[test]
fn envelope_times_follow_the_rate_and_not_the_sample_rate() {
    for rate in [50.0, 60.0, 70.0] {
        // 60 dB are 2560 level steps. The attack at rate 99 takes about 2 ms.
        let expected = 2560.0 / tables::envelope_speed(rate as f32, 0.0);
        for sample_rate in [44_100.0, 96_000.0] {
            let time = decay_time(rate, sample_rate);
            assert!(
                (time - expected).abs() < 0.05 * expected + 0.006,
                "rate {rate} at {sample_rate} Hz: {time} s, expected {expected} s"
            );
        }
    }
    // Anchors of the reference: rate 99 is a few milliseconds, rate 50 about one second.
    assert!(decay_time(99.0, RATE) < 0.012);
    let middle = decay_time(50.0, RATE);
    assert!((0.6..1.5).contains(&middle), "{middle}");
}

#[test]
fn release_ends_the_voice() {
    let mut engine = engine_with::<Fm6>(RATE, &values(&[(index::op(1, index::RATE1 + 3), 70.0)]));
    let out = render_note(&mut engine, 60, 1.0, 4_800, 24_000);
    assert_eq!(engine.active_voices(), 0);
    assert!(peak(&out[out.len() - 480..]) == 0.0);
    // A level 4 above 0 holds the voice after the release, as in the reference.
    let mut held = engine_with::<Fm6>(RATE, &values(&[(index::op(1, index::LEVEL1 + 3), 80.0)]));
    render_note(&mut held, 60, 1.0, 4_800, 24_000);
    assert_eq!(held.active_voices(), 1);
}

#[test]
fn feedback_adds_harmonics() {
    // Algorithm 32: operator 6 alone with its feedback.
    let alone = |feedback: f64| {
        let mut changes = vec![
            (index::ALGORITHM, 31.0),
            (index::FEEDBACK, feedback),
            (index::op(1, index::LEVEL), 0.0),
            (index::op(6, index::LEVEL), 99.0),
        ];
        changes.push((index::op(6, index::COARSE), 1.0));
        let mut engine = engine_with::<Fm6>(RATE, &values(&changes));
        let out = render_note(&mut engine, 57, 1.0, 48_000, 0);
        let steady = &out[4_800..48_000];
        magnitude(steady, 440.0, RATE) / magnitude(steady, 220.0, RATE)
    };
    assert!(alone(0.0) < 0.01);
    assert!(alone(7.0) > 0.2);
}

#[test]
fn lfo_vibrato_tremolo_delay_and_mod_wheel() {
    let pitch_range = |engine: &mut Fm6Engine| {
        engine.note_on(69, 1.0);
        let (out, _) = render(engine, 48_000);
        let pitches: Vec<f32> = out[4_800..]
            .chunks(2_400)
            .filter_map(|chunk| zero_crossing_pitch(chunk, RATE))
            .collect();
        let low = pitches.iter().copied().fold(f32::MAX, f32::min);
        let high = pitches.iter().copied().fold(0.0, f32::max);
        high - low
    };
    let vibrato = [
        (index::LFO_PITCH, 99.0),
        (index::LFO_SPEED, 20.0),
        (index::PITCH_MOD_SENS, 7.0),
        (index::LFO_WAVE, 4.0),
    ];
    assert!(pitch_range(&mut engine_with::<Fm6>(RATE, &values(&vibrato))) > 100.0);
    assert!(pitch_range(&mut engine_with::<Fm6>(RATE, &values(&[]))) < 1.0);
    // The mod wheel adds the pitch depth.
    let mut wheel = engine_with::<Fm6>(
        RATE,
        &values(&[(index::LFO_SPEED, 20.0), (index::PITCH_MOD_SENS, 7.0)]),
    );
    wheel.set_expression(&Expression {
        modulation: 1.0,
        ..Expression::default()
    });
    assert!(pitch_range(&mut wheel) > 30.0);
    // The delay keeps the vibrato away at the start.
    let mut delayed = vibrato.to_vec();
    delayed.push((index::LFO_DELAY, 99.0));
    let mut engine = engine_with::<Fm6>(RATE, &values(&delayed));
    engine.note_on(69, 1.0);
    let (out, _) = render(&mut engine, 24_000);
    let pitch = zero_crossing_pitch(&out[4_800..24_000], RATE).unwrap_or(0.0);
    assert!((pitch - 440.0).abs() < 1.0, "{pitch}");

    // Tremolo: the level moves with an amplitude modulation sensitivity.
    let tremolo = [
        (index::LFO_AMP, 99.0),
        (index::LFO_SPEED, 30.0),
        (index::op(1, index::AMP_MOD_SENS), 3.0),
    ];
    let mut engine = engine_with::<Fm6>(RATE, &values(&tremolo));
    engine.note_on(69, 1.0);
    let (out, _) = render(&mut engine, 48_000);
    let peaks: Vec<f32> = out[4_800..].chunks(480).map(peak).collect();
    let low = peaks.iter().copied().fold(f32::MAX, f32::min);
    let high = peaks.iter().copied().fold(0.0, f32::max);
    assert!(high > 10.0 * low, "{high} {low}");
}

#[test]
fn twelve_bit_output_has_steps() {
    let mut engine = engine_with::<Fm6>(RATE, &values(&[(index::OUTPUT, 1.0)]));
    let out = render_note(&mut engine, 69, 1.0, 4_800, 0);
    assert!(out.iter().any(|x| *x != 0.0));
    for sample in out {
        let steps = sample * 2048.0;
        assert!((steps - steps.round()).abs() < 1e-3, "{sample}");
    }
}

#[test]
fn sixteen_voices_and_mono_mode() {
    let mut engine = engine_with::<Fm6>(RATE, &values(&[]));
    for key in 40..60 {
        engine.note_on(key, 1.0);
    }
    render(&mut engine, 480);
    assert_eq!(engine.active_voices(), VOICES);
    let mut mono = engine_with::<Fm6>(RATE, &values(&[(index::VOICE_MODE, 1.0)]));
    for key in [60, 64, 67] {
        mono.note_on(key, 1.0);
    }
    let out = render(&mut mono, 48_000).0;
    assert_eq!(mono.active_voices(), 1);
    let pitch = zero_crossing_pitch(&out[4_800..], RATE).unwrap_or(0.0);
    assert!((pitch - 392.0).abs() < 0.5, "{pitch}");
}

#[test]
fn preset_volume_applies_to_the_first_note() {
    let first_peak = |volume: f64| {
        let mut engine = engine_with::<Fm6>(RATE, &values(&[(index::VOLUME, volume)]));
        peak(&render_note(&mut engine, 69, 1.0, 480, 0))
    };
    let ratio = first_peak(-12.0) / first_peak(-24.0);
    assert!((ratio - 3.98).abs() < 0.1, "{ratio}");
}

#[test]
fn voices_and_states_round_trip() {
    for patch in PATCHES.iter().chain([&INIT]) {
        let voice = patch.voice();
        assert_eq!(voice.name(), patch.name);
        assert_eq!(values_voice(&voice_values(&voice), &voice.name()), voice);
        let state = patch_state(patch);
        assert_eq!(state_voice(&state), Ok(voice), "{}", patch.name);
    }
    // A state without a name gives a voice without a name.
    let plain = encode_state(&PARAMS, &voice_values(&INIT.voice()));
    assert_eq!(state_voice(&plain).unwrap().name(), "");
}

#[test]
fn all_patches_play_clean() {
    let mut wrong = Vec::new();
    for patch in PATCHES.iter().chain([&INIT]) {
        let mut engine = engine_with::<Fm6>(RATE, &voice_values(&patch.voice()));
        for key in [48, 55, 60, 64] {
            engine.note_on(key, 0.9);
        }
        let (held, _) = render(&mut engine, 48_000);
        for key in [48, 55, 60, 64] {
            engine.note_off(key);
        }
        let (tail, _) = render(&mut engine, 10 * 48_000);
        assert!(
            !has_bad_samples(&held) && !has_bad_samples(&tail),
            "{}",
            patch.name
        );
        let level = peak(&held);
        if !(0.02..1.0).contains(&level) {
            wrong.push((patch.name, level));
        }
        assert_eq!(engine.active_voices(), 0, "{}", patch.name);
    }
    assert!(wrong.is_empty(), "peaks out of range: {wrong:?}");
}

#[test]
fn patch_names_fit_and_are_unique() {
    assert_eq!(PATCHES.len(), BANK_VOICES);
    for patch in &PATCHES {
        assert!(patch.name.len() <= sysex::NAME_LENGTH, "{}", patch.name);
        assert_eq!(PATCHES.iter().filter(|p| p.name == patch.name).count(), 1);
        assert_eq!(patch.voice().clamped(), patch.voice(), "{}", patch.name);
    }
}

/// The folder of the factory files of FM6 in the source tree.
fn preset_folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../presets")
        .join(ID)
}

/// The name of the factory bank file.
const FACTORY_BANK: &str = "FM6 Factory.syx";

/// The factory preset files and the factory bank are the patches in the code.
/// Run with `SOUNDER_WRITE_PRESETS=1` to write the files again after a change.
#[test]
fn factory_files_match_the_code() {
    let folder = preset_folder();
    let write = std::env::var_os("SOUNDER_WRITE_PRESETS").is_some();
    let patches = PATCHES.iter().chain([&INIT]).map(|patch| PluginPreset {
        plugin_id: ID.to_owned(),
        name: patch.name.to_owned(),
        state: Some(patch_state(patch).into_bytes()),
        rack: None,
        tags: Vec::new(),
    });
    let designs = design_presets().into_iter().map(|preset| PluginPreset {
        plugin_id: ID.to_owned(),
        name: preset.name.to_owned(),
        state: Some(design_state(&preset).into_bytes()),
        rack: None,
        tags: preset.tags.iter().map(|t| (*t).to_owned()).collect(),
    });
    for preset in patches.chain(designs) {
        let path = folder.join(format!("{}.{PRESET_EXTENSION}", preset.name));
        if write {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(&path, preset.to_ron().unwrap()).unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let saved = PluginPreset::from_ron(&text).ok();
        assert_eq!(saved.as_ref(), Some(&preset), "{}", path.display());
    }
    let voices: [Voice; BANK_VOICES] = std::array::from_fn(|i| PATCHES[i].voice());
    let bank = encode_bank(&voices);
    let path = folder.join(FACTORY_BANK);
    if write {
        std::fs::write(&path, &bank).unwrap();
    }
    assert_eq!(
        std::fs::read(&path).ok(),
        Some(bank.clone()),
        "{}",
        path.display()
    );
    let decoded = decode(&bank).unwrap();
    assert_eq!(decoded.voices, voices.to_vec());
}

#[test]
fn parameter_sections_cover_the_list() {
    sounder_synths::testing::assert_groups::<Fm6>();
}

/// The null test of the factory patches and of the voices of the factory
/// `.syx` bank against reference renders of an older build. Set
/// `SOUNDER_PRESET_REF` to a folder: a patch with no file there gets its
/// render written, a patch with a file gets compared.
#[test]
#[ignore = "needs the reference folder in SOUNDER_PRESET_REF"]
fn presets_null_against_reference() {
    use sounder_synths::testing::{null_renders, render_values};

    let Ok(folder) = std::env::var("SOUNDER_PRESET_REF") else {
        return;
    };
    let bank: [_; BANK_VOICES] = std::array::from_fn(|n| PATCHES[n].voice());
    let decoded = decode(&encode_bank(&bank)).unwrap();
    let patches = std::iter::once(&INIT)
        .chain(&PATCHES)
        .map(|patch| (patch.name.to_owned(), patch.voice()));
    let syx = decoded
        .voices
        .iter()
        .enumerate()
        .map(|(n, voice)| (format!("syx {n}"), *voice));
    let renders = patches.chain(syx).map(|(name, voice)| {
        let render = render_values::<Fm6>(
            48_000.0,
            &voice_values(&voice),
            &Default::default(),
            &Default::default(),
        );
        (name, render)
    });
    let worst = null_renders(std::path::Path::new(&folder), renders);
    println!("worst difference peak {worst:.1} dBFS");
    assert!(worst < -80.0, "difference peak {worst:.1} dBFS");
}

/// Give the values of `patch` with `changes` (index, value) on top.
fn patch_with(patch: &Patch, changes: &[(usize, f32)]) -> Vec<f64> {
    let mut values = voice_values(&patch.voice());
    for (index, value) in changes {
        values[*index] = f64::from(*value);
    }
    values
}

#[test]
fn the_matrix_plays_each_algorithm_like_the_algorithm() {
    for patch in PATCHES.iter().step_by(3) {
        let algorithm = f32::from(patch.algorithm - 1);
        let changes = matrix_values(algorithm, f32::from(patch.feedback));
        let mut fixed = engine_with::<Fm6>(RATE, &voice_values(&patch.voice()));
        let mut free = engine_with::<Fm6>(RATE, &patch_with(patch, &changes));
        let a = render_note(&mut fixed, 60, 0.8, 12_000, 4_800);
        let b = render_note(&mut free, 60, 0.8, 12_000, 4_800);
        let diff = a
            .iter()
            .zip(&b)
            .fold(0.0_f32, |m, (x, y)| m.max((x - y).abs()));
        assert!(diff < 1e-3 * peak(&a).max(1e-3), "{}: {diff}", patch.name);
    }
}

#[test]
fn operators_7_and_8_sound_in_the_matrix() {
    // Operator 8 alone at the ratio 2: an octave up.
    let mut changes = vec![
        (index::ROUTING, 1.0),
        (index::OUT1, 0.0),
        (index::OUT1 + 7, 1.0),
        (index::op(8, index::LEVEL), 99.0),
        (index::op(8, index::COARSE), 2.0),
    ];
    let mut engine = engine_with::<Fm6>(RATE, &values(&changes));
    let pitch = pitch_of(&mut engine, 57);
    assert!((pitch - 440.0).abs() < 1.0, "{pitch}");
    // In the routing "Algorithm" operators 7 and 8 do not sound.
    changes[0].1 = 0.0;
    let mut engine = engine_with::<Fm6>(RATE, &values(&changes));
    let pitch = pitch_of(&mut engine, 57);
    assert!((pitch - 220.0).abs() < 1.0, "{pitch}");
}

#[test]
fn feedback_and_table_waves_add_harmonics() {
    let third = |changes: &[(usize, f64)]| {
        let mut engine = engine_with::<Fm6>(RATE, &values(changes));
        let out = render_note(&mut engine, 57, 1.0, 24_000, 0);
        assert!(!has_bad_samples(&out) && peak(&out) < 1.0);
        magnitude(&out[4_800..], 440.0, RATE) / magnitude(&out[4_800..], 220.0, RATE)
    };
    let sine = third(&[(index::ROUTING, 1.0)]);
    let feedback = third(&[(index::ROUTING, 1.0), (index::fm(1, 1), 0.4)]);
    let table = third(&[(index::WAVE1, 4.0), (index::SHAPE1, 0.5)]);
    assert!(sine < 0.01, "{sine}");
    assert!(feedback > 0.1, "{feedback}");
    assert!(table > 0.05, "{table}");
}

#[test]
fn a_kit_route_on_a_matrix_level_moves_the_brightness() {
    use sounder_modkit::{Kit, LfoDef, ModPatch, Route, Source};
    use sounder_synths::testing::brightness_spread;

    let base = values(&[
        (index::ROUTING, 1.0),
        (index::fm(2, 1), 0.3),
        (index::op(2, index::LEVEL), 90.0),
    ]);
    let mut plain = engine_with::<Fm6>(RATE, &base);
    let mut moved = engine_with::<Fm6>(RATE, &base);
    moved.swap_kit(&mut Kit::new(&ModPatch {
        routes: vec![Route::new(Source::Lfo(1), index::fm(2, 1) as u16, 0.5)],
        lfos: vec![LfoDef::default()],
        ..ModPatch::default()
    }));
    let plain = render_note(&mut plain, 48, 1.0, 24_000, 0);
    let moved = render_note(&mut moved, 48, 1.0, 24_000, 0);
    let (plain, moved) = (
        brightness_spread(&plain[6_000..], 3_000),
        brightness_spread(&moved[6_000..], 3_000),
    );
    assert!(moved > 1.5 * plain, "{moved} {plain}");
}

#[test]
fn design_presets_are_in_range_and_route_to_targets() {
    for preset in design_presets() {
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
        assert!(PATCHES.iter().all(|patch| patch.name != preset.name));
    }
}
