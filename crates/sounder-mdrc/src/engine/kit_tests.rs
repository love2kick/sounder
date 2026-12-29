//! Tests of the Mod kit: one set of modulators for each chip.

use sounder_modkit::{EnvDef, LfoDef, LfoSettings, ModPatch, Route, Source};
use sounder_synths::SynthEngine;

use super::frame_tests::set_tables;
use super::tests::{MONO, POLY, THREE_NOTES, UNISON, engine, osc, play, play_phrase};
use super::*;
use crate::MOD_TARGETS;
use crate::frame_tables::decode_frame_tables;

/// Make an engine with routes: a source, a target and an amount.
fn with_routes(changes: &[(usize, f64)], routes: &[(Source, usize, f32)]) -> MdrcEngine {
    let mut engine = engine(changes);
    engine.swap_kit(&mut kit(routes));
    engine
}

fn kit(routes: &[(Source, usize, f32)]) -> Kit {
    Kit::new(&ModPatch {
        routes: routes
            .iter()
            .map(|(source, target, amount)| Route::new(*source, *target as u16, *amount))
            .collect(),
        lfos: vec![LfoDef {
            settings: LfoSettings {
                rate: 5.0,
                ..LfoSettings::default()
            },
            ..LfoDef::default()
        }],
        envelopes: vec![EnvDef {
            attack: 0.0,
            decay: 0.1,
            sustain: 0.0,
            ..EnvDef::default()
        }],
        ..ModPatch::default()
    })
}

#[test]
fn a_route_acts_from_the_first_frame_and_for_each_chip() {
    let cutoff = |engine: &MdrcEngine, chip: usize| engine.common_of_cutoff(chip);
    let mut engine = with_routes(
        &[(index::CUTOFF, 0.0)],
        &[(Source::Velocity, index::CUTOFF, 1.0)],
    );
    engine.note_on(60, 1.0);
    engine.note_on(64, 0.5);
    assert_eq!([cutoff(&engine, 0), cutoff(&engine, 1)], [2_047, 1_024]);
    engine.set_param(index::CUTOFF, 0.25);
    play(&mut engine, 2_000);
    assert_eq!(cutoff(&engine, 1), 1_535);
    // Without the routes, the knob plays again.
    engine.swap_kit(&mut Kit::default());
    play(&mut engine, 64);
    assert_eq!(cutoff(&engine, 1), 512);
}

#[test]
fn the_three_envelopes_and_the_controllers_are_sources() {
    let mut engine = with_routes(
        &[
            (index::CUTOFF, 0.0),
            (osc(2, index::WAVE), 1.0),
            (osc(2, index::ATTACK), 10.0),
        ],
        &[(Source::Env(1), index::CUTOFF, 1.0)],
    );
    engine.note_on(60, 1.0);
    assert_eq!(engine.common_of_cutoff(0), 0);
    play(&mut engine, 12_000);
    // Half of the attack of 500 ms.
    let half = engine.common_of_cutoff(0);
    assert!((900..1_150).contains(&half), "{half}");

    let mut engine = with_routes(&[], &[(Source::ModWheel, osc(1, index::PULSE_WIDTH), -0.5)]);
    engine.note_on(60, 1.0);
    engine.set_expression(&Expression {
        modulation: 1.0,
        ..Expression::default()
    });
    play(&mut engine, 64);
    let voice = engine.bank.chips()[0].voice_registers(0);
    assert_eq!(voice.pulse_width, 0);
}

#[test]
fn a_kit_envelope_starts_and_ends_with_the_note() {
    for mode in [POLY, THREE_NOTES, MONO, UNISON] {
        let mut engine = with_routes(
            &[(index::CUTOFF, 0.0), (index::VOICE_MODE, mode)],
            &[(Source::Env(3), index::CUTOFF, 1.0)],
        );
        engine.note_on(60, 1.0);
        play(&mut engine, 200);
        assert!(engine.common_of_cutoff(0) > 1_000, "mode {mode}");
        play(&mut engine, 9_600);
        assert_eq!(engine.common_of_cutoff(0), 0, "mode {mode}");
        engine.note_off(60);
        play(&mut engine, 9_600);
        engine.note_on(60, 1.0);
        play(&mut engine, 200);
        assert!(engine.common_of_cutoff(0) > 1_000, "mode {mode}: again");
    }
}

#[test]
fn the_modulation_adds_to_the_tables() {
    let mut engine = with_routes(
        &[],
        &[
            (Source::Velocity, index::CUTOFF, 0.25),
            (Source::Velocity, osc(1, index::PULSE_WIDTH), -0.25),
            (Source::Velocity, osc(1, index::SEMITONES), 0.125),
        ],
    );
    set_tables(
        &mut engine,
        "cutoff:s1,l-,r-:=1000 pulse:o7,s1,l-,r-:=3000 pitch:o7,s1,l-,r-:-12",
    );
    engine.note_on(60, 1.0);
    let voice = engine.bank.chips()[0].voice_registers(0);
    assert_eq!(engine.common_of_cutoff(0), 1_512);
    assert_eq!(voice.pulse_width, 1_976);
    // 12 semitones up and 12 down.
    let mut plain = super::tests::engine(&[]);
    plain.note_on(60, 1.0);
    let plain = plain.bank.chips()[0].voice_registers(0);
    assert_eq!(voice.frequency, plain.frequency);
}

#[test]
fn the_level_of_a_chip_moves_without_the_other_chips() {
    let level = |routes: &[(Source, usize, f32)]| {
        let mut engine = with_routes(&[(index::VELOCITY_LEVEL, 0.0)], routes);
        engine.note_on(60, 0.5);
        play(&mut engine, 4_800);
        sounder_dsp::analysis::peak(&play(&mut engine, 4_800))
    };
    // Half of the velocity and a quarter of 48 dB: 6 dB.
    let ratio = level(&[(Source::Velocity, index::LEVEL, -0.25)]) / level(&[]);
    assert!((ratio - db_to_gain(-6.0)).abs() < 0.01, "{ratio}");
}

#[test]
fn a_chip_at_rest_loses_its_modulation() {
    // The noise floor of a route must not play after the note.
    let mut engine = with_routes(&[], &[(Source::Velocity, index::NOISE_FLOOR, 1.0)]);
    engine.note_on(60, 1.0);
    play(&mut engine, 4_800);
    assert!(engine.common_of(0).settings.noise_floor > 0.9);
    engine.note_off(60);
    play(&mut engine, 48_000);
    assert!(engine.is_resting());
}

#[test]
fn all_targets_change_the_values_and_nothing_else_does() {
    let mut engine = engine(&[]);
    for target in MOD_TARGETS {
        let amount = if PARAMS[target].default < PARAMS[target].max {
            1.0
        } else {
            -1.0
        };
        engine.swap_kit(&mut kit(&[(Source::Velocity, target, amount)]));
        engine.note_on(60, 1.0);
        let (plain, moved) = (engine.common(), engine.common_of(0));
        let text = |common: &Common| format!("{common:?}");
        assert_ne!(text(&plain), text(&moved), "{}", PARAMS[target].name);
        engine.note_off(60);
        play(&mut engine, 9_600);
    }
    let steps = PARAMS.iter().filter(|spec| spec.is_stepped()).count();
    // All continuous parameters but the bend range.
    assert_eq!(MOD_TARGETS.len(), PARAM_COUNT - steps - 1);
    assert!(MOD_TARGETS.iter().all(|at| !PARAMS[*at].is_stepped()));
}

#[test]
fn the_block_size_does_not_change_a_bit_with_routes() {
    let routes = [
        (Source::Lfo(0), index::CUTOFF, 0.3),
        (Source::Env(0), osc(1, index::PULSE_WIDTH), 0.4),
        (Source::Random, osc(2, index::FINE), 0.2),
        (Source::NoteOn, index::RESONANCE, 0.5),
        (Source::Key, index::GLIDE, 0.1),
    ];
    let tables = decode_frame_tables("frametables 1 cutoff:s1,l0,r-:=900,-60*8");
    for (mode, restart) in [(POLY, 0.0), (THREE_NOTES, 1.0), (MONO, 0.0), (UNISON, 0.0)] {
        let run = |block| {
            let changes = [
                (index::VOICE_MODE, mode),
                (index::HARD_RESTART, restart),
                (osc(1, index::TO_FILTER), 1.0),
                (osc(2, index::WAVE), 4.0),
            ];
            let mut engine = with_routes(&changes, &routes);
            engine.swap_data(&mut (Box::new(tables) as Box<dyn Any + Send>));
            play_phrase(engine, block)
        };
        let whole = run(512);
        for block in [1, 7, 64] {
            assert!(run(block) == whole, "mode {mode}, block {block}");
        }
    }
}
