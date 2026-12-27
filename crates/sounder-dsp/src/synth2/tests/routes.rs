//! The mod kit, the wavetables and the routes between the blocks.

use super::*;

/// Give the pitches in Hz of the chunks of `out`, for chunks of `size` frames.
fn chunk_pitches(out: &[f32], size: usize) -> Vec<f32> {
    out.chunks(size)
        .filter_map(|chunk| zero_crossing_pitch(chunk, RATE))
        .collect()
}

#[test]
fn a_slot_and_the_same_route_of_the_kit_sound_the_same() {
    let vibrato = [
        (osc_param(0, WAVE), 3.0),
        (LFO1 + LFO_RATE, 3.0),
        (FILTER1 + FILTER_TYPE, 1.0),
        (FILTER1 + CUTOFF, 800.0),
    ];
    let mut with_slot = vibrato.to_vec();
    with_slot.extend([
        (slot_param(0, SOURCE), SRC_LFO1 as f32),
        (slot_param(0, TARGET), 23.0),
        (slot_param(0, AMOUNT), 0.3),
    ]);
    let mut slot = synth(&with_slot);
    let route = Route::new(Source::Lfo(0), (FILTER1 + CUTOFF) as u16, 0.3);
    let mods = ModPatch {
        routes: vec![route],
        ..ModPatch::default()
    };
    let mut kit = Synth2::with_mods(RATE, &plain(&vibrato), &mods);
    for s in [&mut slot, &mut kit] {
        s.note_on(57, 100);
    }
    assert_eq!(left(&mut slot, 24_000), left(&mut kit, 24_000));
}

#[test]
fn a_drawn_lfo_of_the_kit_moves_the_pitch() {
    use sounder_modkit::{LfoDef, LfoSettings};
    // LFO 3: a square at 4 Hz on the fine tune (200 cents: 50 % is 100 cents).
    let mods = ModPatch {
        routes: vec![Route::new(Source::Lfo(2), osc_param(0, FINE) as u16, 0.5)],
        lfos: vec![LfoDef {
            settings: LfoSettings {
                rate: 4.0,
                ..LfoSettings::default()
            },
            points: LfoDef::square(),
        }],
        ..ModPatch::default()
    };
    let mut synth = Synth2::with_mods(RATE, &plain(&[(osc_param(0, WAVE), 3.0)]), &mods);
    synth.note_on(69, 100);
    let pitches = chunk_pitches(&left(&mut synth, 24_000), 1_000);
    // Half a cycle is 6000 frames: the first chunks are up, the next ones down.
    assert!((pitches[1] - 466.2).abs() < 4.0, "{pitches:?}");
    assert!((pitches[8] - 415.3).abs() < 4.0, "{pitches:?}");
}

#[test]
fn an_envelope_and_a_lane_of_the_kit_play() {
    use sounder_modkit::{EnvDef, LaneDef, LaneSettings, Step};
    // A lane of 4 steps on the semitones (24: 50 % is 12 semitones), 8 steps a second.
    let lane = LaneDef {
        settings: LaneSettings {
            length: 4,
            sync: 0.0,
            rate: 8.0,
            retrigger: true,
            ..LaneSettings::default()
        },
        steps: vec![
            Step::new(0.0),
            Step::new(1.0),
            Step::new(0.0),
            Step::new(-1.0),
        ],
    };
    // Env 4 with a long delay on the level: the note starts at the base level.
    let envelope = EnvDef {
        delay: 0.2,
        attack: 0.0,
        decay: 0.0,
        sustain: 1.0,
        ..EnvDef::default()
    };
    let mods = ModPatch {
        routes: vec![
            Route::new(Source::Lane(0), osc_param(0, SEMI) as u16, 0.5),
            Route::new(Source::Env(3), osc_param(0, LEVEL) as u16, -1.0),
        ],
        envelopes: vec![envelope],
        lanes: vec![lane],
        ..ModPatch::default()
    };
    let mut synth = Synth2::with_mods(RATE, &plain(&[(osc_param(0, WAVE), 3.0)]), &mods);
    synth.note_on(69, 100);
    let out = left(&mut synth, 14_400);
    let steps = chunk_pitches(&out[..9_600], 6_000);
    assert!((steps[0] - 440.0).abs() < 3.0, "{steps:?}");
    assert!((steps[1] - 880.0).abs() < 6.0, "{steps:?}");
    // After the delay of Env 4 the level is 0.
    assert!(rms(&out[..4_800]) > 0.05);
    assert!(rms(&out[10_000..]) < 1e-3);
}

#[test]
fn an_audio_rate_route_makes_a_smooth_tremolo() {
    use sounder_modkit::{LfoDef, LfoSettings};
    let mods = ModPatch {
        routes: vec![Route::new(Source::Lfo(2), AMP_LEVEL as u16, -0.5)],
        lfos: vec![LfoDef {
            settings: LfoSettings {
                rate: 8.0,
                ..LfoSettings::default()
            },
            points: LfoDef::square(),
        }],
        ..ModPatch::default()
    };
    // A constant input: a sine at a low pitch shows the gain of each frame.
    let mut synth = Synth2::with_mods(RATE, &plain(&[(osc_param(0, WAVE), 3.0)]), &mods);
    synth.note_on(69, 100);
    let out = left(&mut synth, 12_000);
    let levels: Vec<f32> = out.chunks(600).map(rms).collect();
    let (low, high) = levels[1..]
        .iter()
        .fold((f32::MAX, 0.0_f32), |(l, h), v| (l.min(*v), h.max(*v)));
    assert!(high > 1.8 * low, "{levels:?}");
    // The gain moves in a line inside a control block: no step of a whole block.
    let largest_step = out
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(largest_step < 0.05, "{largest_step}");
}

#[test]
fn edits_change_the_routes_while_a_note_plays() {
    let base = plain(&[(osc_param(0, WAVE), 3.0)]);
    let mut synth = Synth2::new(RATE, &base);
    synth.note_on(69, 100);
    left(&mut synth, 4_800);
    let mods = ModPatch {
        routes: vec![Route::new(Source::Velocity, osc_param(0, FINE) as u16, 0.5)],
        ..ModPatch::default()
    };
    for edit in mods.diff(&ModPatch::default()) {
        synth.edit_mods(&edit);
    }
    // Velocity 100 is 0.82 of the range: 0.82 × 100 cents up.
    let pitch = pitch_of(&mut synth);
    assert!(
        (pitch - 440.0 * 2.0_f32.powf(0.82 * 100.0 / 1_200.0)).abs() < 3.0,
        "{pitch}"
    );
}

#[test]
fn release_velocity_moves_the_release() {
    // Release velocity on the level: a soft release plays on, a hard release is silent.
    let mods = ModPatch {
        routes: vec![Route::new(
            Source::ReleaseVelocity,
            osc_param(0, LEVEL) as u16,
            -1.0,
        )],
        ..ModPatch::default()
    };
    let values = plain(&[(osc_param(0, WAVE), 3.0), (AMP_ENV + RELEASE, 1.0)]);
    let tail = |velocity: u8| {
        let mut synth = Synth2::with_mods(RATE, &values, &mods);
        synth.note_on(69, 100);
        left(&mut synth, 4_800);
        synth.note_off_velocity(69, velocity);
        rms(&left(&mut synth, 4_800)[2_400..])
    };
    let (soft, hard) = (tail(10), tail(127));
    assert!(soft > 0.02, "{soft}");
    assert!(hard < 1e-3, "{hard}");
}

#[test]
fn the_kit_sources_have_their_synth_names() {
    assert_eq!(source_name(Source::Env(0)), "Amp env");
    assert_eq!(source_name(Source::Env(3)), "Env 4");
    assert_eq!(kit_source(SRC_MACRO1 + 7), Source::Macro(7));
    assert_eq!(kit_source(99), Source::Off);
}

/// Give a user table of a sine frame and a square frame (odd harmonics up to 31).
fn sine_square() -> WavePatch {
    use sounder_core::wave::{FRAME_SIZE, TableData};
    use std::f32::consts::TAU;
    let mut samples: Vec<f32> = (0..FRAME_SIZE)
        .map(|n| (TAU * n as f32 / FRAME_SIZE as f32).sin())
        .collect();
    samples.extend((0..FRAME_SIZE).map(|n| {
        let x = n as f32 / FRAME_SIZE as f32;
        (1..32)
            .step_by(2)
            .map(|h| (TAU * h as f32 * x).sin() / h as f32)
            .sum::<f32>()
    }));
    WavePatch {
        tables: [
            Some(Arc::new(TableData::new("Sine square", samples).unwrap())),
            None,
            None,
        ],
        ..WavePatch::default()
    }
}

/// The values of a plain patch with the user table on oscillator 1 at `position`.
fn user_table(position: f32, changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = plain(&[
        (osc_param(0, WAVE), 4.0),
        (osc_param(0, TABLE), USER_TABLE as f32),
        (osc_param(0, SHAPE), position),
    ]);
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

/// Give 0.5 s of note 57 (220 Hz) after 0.1 s.
fn note_57(synth: &mut Synth2) -> Vec<f32> {
    synth.note_on(57, 100);
    left(synth, 4_800);
    left(synth, 24_000)
}

#[test]
fn a_user_table_plays_and_its_position_morphs() {
    let waves = sine_square();
    let mods = ModPatch::default();
    let sine = note_57(&mut Synth2::with_patch(
        RATE,
        &user_table(0.0, &[]),
        &mods,
        &waves,
    ));
    let square = note_57(&mut Synth2::with_patch(
        RATE,
        &user_table(1.0, &[]),
        &mods,
        &waves,
    ));
    assert!((zero_crossing_pitch(&sine, RATE).unwrap() - 220.0).abs() < 1.0);
    let third = |out: &[f32]| magnitude(out, 660.0, RATE) / magnitude(out, 220.0, RATE);
    assert!(third(&sine) < 0.01, "{}", third(&sine));
    assert!(
        (third(&square) - 1.0 / 3.0).abs() < 0.03,
        "{}",
        third(&square)
    );
    // Without a user table the step reads the basic table (a sine at position 0).
    let basic = note_57(&mut Synth2::new(RATE, &user_table(0.0, &[])));
    assert!(third(&basic) < 0.01);
}

#[test]
fn a_route_sweeps_the_position_and_a_warp_amount() {
    let waves = sine_square();
    let values = user_table(0.0, &[(warp_param(0, WARP1_MODE), 2.0)]);
    let plain_out = note_57(&mut Synth2::with_patch(
        RATE,
        &values,
        &ModPatch::default(),
        &waves,
    ));
    for target in [osc_param(0, SHAPE), warp_param(0, WARP1_AMOUNT)] {
        assert!(is_mod_target(target), "{}", PARAMS[target].name);
        let mods = ModPatch {
            routes: vec![Route::new(Source::Velocity, target as u16, 1.0)],
            ..ModPatch::default()
        };
        let routed = note_57(&mut Synth2::with_patch(RATE, &values, &mods, &waves));
        let third = |out: &[f32]| magnitude(out, 660.0, RATE) / magnitude(out, 220.0, RATE);
        assert!(
            third(&routed) > third(&plain_out) + 0.05,
            "{}",
            PARAMS[target].name
        );
    }
    assert!(!is_mod_target(warp_param(0, WARP1_MODE)));
}

#[test]
fn each_warp_changes_the_sound_and_stays_finite() {
    let waves = sine_square();
    let mods = ModPatch::default();
    let reference = note_57(&mut Synth2::with_patch(
        RATE,
        &user_table(0.5, &[]),
        &mods,
        &waves,
    ));
    for (step, name) in WARP_NAMES.iter().enumerate().skip(1) {
        let values = user_table(
            0.5,
            &[
                (warp_param(0, WARP1_MODE), step as f32),
                (warp_param(0, WARP1_AMOUNT), 0.6),
                (warp_param(0, WARP_SOURCE), 3.0),
                (UNISON_VOICES, 15.0),
                (UNISON_WARP_SPREAD, 1.0),
            ],
        );
        let out = note_57(&mut Synth2::with_patch(RATE, &values, &mods, &waves));
        assert!(out.iter().all(|s| s.is_finite()), "{}", name);
        assert!(peak(&out) < 2.0, "{}", name);
        let difference: Vec<f32> = out.iter().zip(&reference).map(|(a, b)| a - b).collect();
        assert!(rms(&difference) > 0.01 * rms(&reference), "{}", name);
    }
}

#[test]
fn a_warp_source_plays_even_at_level_zero() {
    // FM of oscillator 1 from oscillator 2, whose level is 0.
    let fm = [
        (warp_param(0, WARP1_MODE), 11.0),
        (warp_param(0, WARP1_AMOUNT), 0.5),
        (warp_param(0, WARP_SOURCE), 1.0),
        (osc_param(1, WAVE), 3.0),
        (osc_param(1, OCTAVE), 4.0),
    ];
    let with = note_57(&mut synth(&fm));
    let without = note_57(&mut synth(&fm[3..]));
    let third = |out: &[f32]| magnitude(out, 660.0, RATE) / magnitude(out, 220.0, RATE);
    assert!((third(&with) - third(&without)).abs() > 0.05);
}

#[test]
fn sixteen_unison_copies_keep_the_level() {
    let one = note_57(&mut synth(&[]));
    let many = note_57(&mut synth(&[(UNISON_VOICES, 15.0), (UNISON_PHASE, 1.0)]));
    let ratio = rms(&many) / rms(&one);
    assert!((0.5..2.0).contains(&ratio), "{ratio}");
    // The detune curve moves the copies but keeps the outer ones.
    let v = |curve: f32| {
        let mut values = plain(&[(UNISON_VOICES, 15.0), (UNISON_CURVE, curve)]);
        values.resize(PARAM_COUNT, 0.0);
        let base: [f32; PARAM_COUNT] = values.try_into().unwrap();
        let spans = [1.0; PARAM_COUNT];
        let mods = [0.0; PARAM_COUNT];
        let v = Values {
            base: &base,
            spans: &spans,
            matrix: &QUIET,
            mods: &mods,
        };
        Copies::new(0, &v)
    };
    let (flat, inner, outer) = (v(0.0), v(1.0), v(-1.0));
    assert_eq!(flat.count, 16);
    assert_eq!(inner.ratio[0], flat.ratio[0]);
    assert!(inner.ratio[5] > flat.ratio[5] && flat.ratio[5] > outer.ratio[5]);
}

#[test]
fn phase_random_starts_each_note_at_another_phase() {
    let start = |random: f32| {
        let mut synth = synth(&[(UNISON_PHASE, random), (AMP_ENV + ATTACK, 0.001)]);
        let mut firsts = Vec::new();
        for _ in 0..2 {
            synth.note_on(57, 100);
            firsts.push(left(&mut synth, 200));
            synth.note_off(57);
            left(&mut synth, 48_000);
        }
        firsts
    };
    // The DC filter keeps a tiny rest of the first note.
    let difference = |notes: &[Vec<f32>]| {
        notes[0]
            .iter()
            .zip(&notes[1])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max)
    };
    assert!(difference(&start(0.0)) < 1e-6);
    assert!(difference(&start(1.0)) > 0.01);
}

#[test]
fn the_sub_plays_one_or_two_octaves_down_with_four_waves() {
    let sub_only = |changes: &[(usize, f32)]| {
        let mut values = plain(&[(SUB_LEVEL, 1.0), (osc_param(0, LEVEL), 0.0)]);
        for (index, value) in changes {
            values[*index] = *value;
        }
        Synth2::new(RATE, &values)
    };
    assert!((pitch_of_57(&mut sub_only(&[])) - 110.0).abs() < 1.0);
    assert!((pitch_of_57(&mut sub_only(&[(SUB_OCTAVE, 1.0)])) - 55.0).abs() < 1.0);
    for (wave, name) in SUB_WAVES.iter().enumerate().skip(1) {
        let out = note_57(&mut sub_only(&[(SUB_WAVE, wave as f32)]));
        let third = magnitude(&out, 330.0, RATE) / magnitude(&out, 110.0, RATE);
        assert!(third > 0.05, "{}", name);
    }
}

/// Give the pitch of note 57 after 0.1 s.
fn pitch_of_57(synth: &mut Synth2) -> f32 {
    zero_crossing_pitch(&note_57(synth), RATE).unwrap()
}

#[test]
fn noise_loops_play_and_follow_the_key() {
    let crossings = |out: &[f32]| out.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    for (kind, name) in NOISE_TYPES.iter().enumerate().skip(noise::GENERATED) {
        let mut values = plain(&[
            (NOISE_LEVEL, 1.0),
            (NOISE_TYPE, kind as f32),
            (osc_param(0, LEVEL), 0.0),
            (NOISE_KEY_TRACK, 1.0),
        ]);
        let low = note_57(&mut Synth2::new(RATE, &values));
        assert!(rms(&low) > 1e-3, "{}", name);
        values[NOISE_PITCH] = 12.0;
        let high = note_57(&mut Synth2::new(RATE, &values));
        if *name == "Wind" {
            // An octave up doubles the rate of the loop.
            let ratio = crossings(&high) as f32 / crossings(&low) as f32;
            assert!((1.6..2.4).contains(&ratio), "{ratio}");
        }
    }
}

#[test]
fn the_tables_make_a_new_instance_key() {
    let values = defaults(&PARAMS);
    let mods = ModPatch::default();
    assert_eq!(Synth2::new(RATE, &values).instance_key(), 0);
    let with = Synth2::with_patch(RATE, &values, &mods, &sine_square());
    assert_ne!(with.instance_key(), 0);
    let again = Synth2::with_patch(RATE, &values, &mods, &sine_square());
    assert_eq!(with.instance_key(), again.instance_key());
}

/// Give the synth with the plain values `values` and the route `links`.
fn routed(values: &[f32], links: Vec<sounder_core::route::Link>) -> Synth2 {
    let route = RoutePatch {
        links,
        ..RoutePatch::default()
    };
    Synth2::with_route(
        RATE,
        values,
        &ModPatch::default(),
        &WavePatch::default(),
        &route,
    )
}

/// Give the peak of the difference of two renders in dB.
fn difference_db(a: &[f32], b: &[f32]) -> f32 {
    let diff = a
        .iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0_f32, f32::max);
    20.0 * diff.max(1e-12).log10()
}

/// The values of a full sound for the route tests: three oscillators, the
/// sub, the noise, the ring, two resonant filters.
fn full_values() -> Vec<f32> {
    let mut values = defaults(&PARAMS);
    values[osc_param(2, LEVEL)] = 0.4;
    values[SUB_LEVEL] = 0.3;
    values[NOISE_LEVEL] = 0.1;
    values[RING] = 0.2;
    values[FILTER2 + FILTER_TYPE] = 3.0;
    values[FILTER2 + CUTOFF] = 300.0;
    values[FILTER2 + RESONANCE] = 0.5;
    values
}

#[test]
fn the_classic_links_sound_like_the_fixed_flow() {
    use sounder_core::route::RoutePatch as Patch;
    for parallel in [false, true] {
        let mut values = full_values();
        values[FILTER_ROUTING] = f32::from(u8::from(parallel));
        let fixed = note_57(&mut Synth2::new(RATE, &values));
        let links = note_57(&mut routed(&values, Patch::classic_links(parallel)));
        let db = difference_db(&fixed, &links);
        // Only the order of the sums differs.
        assert!(db < -100.0, "parallel {parallel}: {db} dB");
        assert!(peak(&fixed) > 0.05);
    }
}

#[test]
fn a_drawn_route_plays_filters_and_inserts_in_series_and_in_parallel() {
    use sounder_core::route::{Link, Node};
    // Oscillator 1 into filter 1, a fold and filter 2, next to oscillator 2 into a comb.
    let mut values = full_values();
    values[insert_param(0, INSERT_TYPE)] = 4.0;
    values[insert_param(0, INSERT_AMOUNT)] = 0.8;
    values[insert_param(1, INSERT_TYPE)] = 6.0;
    values[insert_param(1, INSERT_FEEDBACK)] = 0.9;
    let links = vec![
        Link::new(Node::Osc(0), Node::Filter(0)),
        Link::new(Node::Filter(0), Node::Insert(0)),
        Link::new(Node::Insert(0), Node::Filter(1)),
        Link::new(Node::Filter(1), Node::Out),
        Link::new(Node::Osc(1), Node::Insert(1)),
        Link::new(Node::Insert(1), Node::Out),
    ];
    let mut synth = routed(&values, links.clone());
    assert!(synth.route().schedule().is_graph());
    let out = note_57(&mut synth);
    assert!(out.iter().all(|s| s.is_finite()));
    assert!(peak(&out) > 0.05);
    let fixed = note_57(&mut Synth2::new(RATE, &values));
    assert!(difference_db(&fixed, &out) > -20.0);
    // Without the fold the sound has fewer high harmonics.
    values[insert_param(0, INSERT_TYPE)] = 0.0;
    let plain = note_57(&mut routed(&values, links));
    assert!(difference_db(&plain, &out) > -20.0);
}

#[test]
fn a_loud_feedback_loop_and_phase_links_stay_finite() {
    use sounder_core::route::{Link, Node};
    let mut values = full_values();
    values[FILTER1 + RESONANCE] = 1.0;
    values[insert_param(0, INSERT_TYPE)] = 1.0;
    values[insert_param(0, INSERT_AMOUNT)] = 1.0;
    let links = vec![
        Link::new(Node::Osc(0), Node::Filter(0)),
        Link::new(Node::Filter(0), Node::Insert(0)),
        Link {
            level: 2.0,
            ..Link::new(Node::Insert(0), Node::Filter(0))
        },
        Link {
            level: 2.0,
            ..Link::new(Node::Insert(0), Node::Osc(0))
        },
        Link {
            level: 2.0,
            ..Link::new(Node::Filter(0), Node::Osc(1))
        },
        Link::new(Node::Osc(1), Node::Out),
        Link::new(Node::Insert(0), Node::Out),
    ];
    let mut synth = routed(&values, links);
    for note in [33, 57, 96] {
        synth.note_on(note, 127);
    }
    let out = left(&mut synth, 48_000);
    assert!(out.iter().all(|s| s.is_finite() && s.abs() < 4.0));
    assert!(peak(&out) > 0.05);
}

#[test]
fn each_new_filter_type_plays_and_stays_finite() {
    for (step, name) in FILTER_TYPES.iter().enumerate().skip(9) {
        for oversample in [0.0, 1.0] {
            let mut values = full_values();
            values[FILTER1 + FILTER_TYPE] = step as f32;
            values[FILTER1 + RESONANCE] = 0.9;
            values[FILTER1_MORPH] = 0.4;
            values[FILTER2 + FILTER_TYPE] = step as f32 + 1.0;
            values[FILTER2_MORPH] = 0.7;
            values[OVERSAMPLE] = oversample;
            let out = note_57(&mut Synth2::new(RATE, &values));
            assert!(out.iter().all(|s| s.is_finite()), "{name}");
            assert!(
                peak(&out) > 0.005 && peak(&out) < 2.0,
                "{name}: {}",
                peak(&out)
            );
        }
    }
}

#[test]
fn the_morph_moves_the_svf_from_low_pass_to_high_pass() {
    let brightness = |morph: f32| {
        let values = plain(&[
            (FILTER1 + FILTER_TYPE, 9.0),
            (FILTER1 + CUTOFF, 500.0),
            (FILTER1_MORPH, morph),
        ]);
        let out = note_57(&mut Synth2::new(RATE, &values));
        magnitude(&out[4_800..], 3_520.0, RATE) / magnitude(&out[4_800..], 220.0, RATE)
    };
    assert!(brightness(0.66) > 10.0 * brightness(0.0));
}

#[test]
fn a_comb_filter_starts_each_note_with_empty_lines() {
    let values = plain(&[
        (FILTER1 + FILTER_TYPE, 12.0),
        (FILTER1 + RESONANCE, 1.0),
        (AMP_ENV + RELEASE, 0.001),
    ]);
    let mut synth = Synth2::new(RATE, &values);
    synth.note_on(57, 100);
    left(&mut synth, 4_800);
    synth.note_off(57);
    left(&mut synth, 4_800);
    synth.note_on(60, 100);
    let mut again = Synth2::new(RATE, &values);
    again.note_on(60, 100);
    // Voice 1 plays the second note with fresh lines: the start matches a new synth.
    let (a, b) = (left(&mut synth, 200), left(&mut again, 200));
    assert!(difference_db(&a, &b) < -60.0, "{}", difference_db(&a, &b));
}

#[test]
fn routes_can_move_the_inserts_and_the_morph() {
    for index in [
        FILTER1_MORPH,
        FILTER2_MORPH,
        insert_param(0, INSERT_AMOUNT),
        insert_param(3, INSERT_FREQ),
        insert_param(2, INSERT_FEEDBACK),
        insert_param(1, INSERT_MIX),
    ] {
        assert!(is_mod_target(index), "{}", PARAMS[index].name);
    }
    assert!(!is_mod_target(insert_param(0, INSERT_TYPE)));
    assert!(!is_mod_target(insert_param(0, INSERT_KEY)));
    assert_eq!(PARAMS[insert_param(3, INSERT_MIX)].name, "FX 4 mix");
    assert_eq!(PARAMS[FILTER2_MORPH].name, "Filter 2 morph");
}

#[test]
fn a_swap_to_a_new_route_has_no_click() {
    use sounder_core::route::{Link, Node};
    let values = full_values();
    let mut synth = routed(&values, RoutePatch::classic_links(false));
    synth.note_on(45, 100);
    let before = left(&mut synth, 9_600);
    let mut fresh = routed(
        &values,
        vec![
            Link::new(Node::Osc(0), Node::Filter(1)),
            Link::new(Node::Filter(1), Node::Out),
        ],
    );
    synth
        .voice_route()
        .unwrap()
        .take_from(fresh.voice_route().unwrap());
    let after = left(&mut synth, 4_800);
    // The largest step between two samples in the fade stays as in the old and the new sound.
    let step = |s: &[f32]| {
        s.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    };
    let steady = step(&before[4_800..]).max(step(&after[2_400..]));
    assert!(
        step(&after[..960]) < 1.2 * steady,
        "{} {steady}",
        step(&after[..960])
    );
    assert_eq!(
        synth.route().schedule().order(),
        vec![Node::Filter(1), Node::Out]
    );
}

#[test]
fn a_kit_route_moves_a_knob_of_the_effect_chain() {
    // A saw through the filter effect at 200 Hz: the velocity opens it.
    let fx = [
        (FX_FILTER_ON, 1.0),
        (FX_FILTER_CUTOFF, 200.0),
        (FX_FILTER_RESONANCE, 0.0),
    ];
    let mods = ModPatch {
        routes: vec![Route::new(Source::Velocity, FX_FILTER_CUTOFF as u16, 0.6)],
        ..ModPatch::default()
    };
    let level = |velocity: u8, mods: &ModPatch| {
        let mut synth = Synth2::with_mods(RATE, &plain(&fx), mods);
        synth.note_on(45, velocity);
        let (l, _) = render(&mut synth, 9_600);
        rms(&l[4_800..])
    };
    let plain_level = level(127, &ModPatch::default());
    let soft = level(1, &mods);
    let loud = level(127, &mods);
    assert!(
        (soft - plain_level).abs() < 0.05 * plain_level,
        "{soft} {plain_level}"
    );
    assert!(loud > 1.5 * soft, "{loud} {soft}");
}

#[test]
fn the_old_effects_keep_their_order_and_sound_in_the_chain() {
    // Drive, chorus, delay and reverb on: the chain runs them in the old order.
    let on = [
        (DRIVE_ON, 1.0),
        (CHORUS_ON, 1.0),
        (DELAY_ON, 1.0),
        (REVERB_ON, 1.0),
    ];
    let mut old = synth(&on);
    old.note_on(57, 100);
    let (l, r) = render(&mut old, 4_800);
    assert!(l.iter().chain(&r).all(|s| s.is_finite()));
    assert_eq!(
        chain_order(&old.params()),
        Fx::ALL,
        "the default order keeps drive, chorus, delay and reverb in that order"
    );
    assert!(
        Fx::ALL.iter().position(|f| *f == Fx::Distortion)
            < Fx::ALL.iter().position(|f| *f == Fx::Chorus)
    );
    // The reverb in front of the drive gives another sound.
    let mut moved = on.to_vec();
    moved.extend([(FX_SLOT1, 7.0), (FX_SLOT1 + 1, 1.0)]);
    let mut other = synth(&moved);
    other.note_on(57, 100);
    let (l2, _) = render(&mut other, 4_800);
    assert_ne!(l, l2);
}

#[test]
fn a_ramp_refreshes_only_its_parts_with_the_same_sound() {
    use sounder_modkit::{ModPatch, Route};
    // Modulated copies keep the modulation of the last voice: the second kit has them.
    let kits = [
        ModPatch::default(),
        ModPatch {
            routes: vec![Route::new(Source::Random, osc_param(0, PAN) as u16, 0.4)],
            ..ModPatch::default()
        },
    ];
    let changes = [
        (osc_param(0, LEVEL), 0.3),
        (osc_param(1, FINE), 20.0),
        (osc_param(2, SHAPE), 0.9),
        (UNISON_DETUNE, 60.0),
        (UNISON_CURVE, 0.5),
        (FILTER1 + CUTOFF, 700.0),
        (FILTER2 + RESONANCE, 0.8),
        (VOLUME, -20.0),
        (AMP_LEVEL, 0.5),
        (osc_param(1, PAN), -0.7),
    ];
    for kit in &kits {
        let values = plain(&[
            (UNISON_VOICES, 4.0),
            (osc_param(1, LEVEL), 0.8),
            (osc_param(2, LEVEL), 0.5),
            (FILTER2 + FILTER_TYPE, 3.0),
        ]);
        let mut parts = Synth2::with_mods(RATE, &values, kit);
        let mut all = Synth2::with_mods(RATE, &values, kit);
        for synth in [&mut parts, &mut all] {
            synth.note_on(50, 100);
            synth.note_on(57, 90);
        }
        for (index, value) in changes {
            parts.set_param(index, value);
            all.set_param(index, value);
            for frame in 0..1_200 {
                // The reference makes all values again while a ramp runs (960 frames).
                all.dirty |= frame < 960;
                assert_eq!(parts.next_frame(), all.next_frame(), "{index} {frame}");
            }
        }
    }
}
