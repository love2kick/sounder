//! Tests of the synth version 2.

use sounder_core::midi::BEND_MAX;

use super::*;
use crate::analysis::{magnitude, peak, rms, zero_crossing_pitch};
use crate::param::defaults;

const RATE: f32 = 48_000.0;

/// Give the values of an open, plain patch: oscillator 1 only, filter wide open,
/// no envelope on the filter, no matrix, full sustain.
fn plain(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = defaults(&PARAMS);
    for slot in 0..SLOTS {
        values[slot_param(slot, SOURCE)] = 0.0;
    }
    values[osc_param(1, LEVEL)] = 0.0;
    values[FILTER1 + FILTER_TYPE] = 0.0;
    values[FILTER1 + CUTOFF] = 20_000.0;
    values[FILTER1 + KEY_TRACK] = 0.0;
    values[FILTER1 + ENV_AMOUNT] = 0.0;
    values[FILTER1 + RESONANCE] = 0.0;
    values[AMP_ENV + SUSTAIN] = 1.0;
    values[AMP_ENV + VELOCITY] = 0.0;
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

fn synth(changes: &[(usize, f32)]) -> Synth2 {
    Synth2::new(RATE, &plain(changes))
}

fn render(synth: &mut Synth2, frames: usize) -> (Vec<f32>, Vec<f32>) {
    (0..frames).map(|_| synth.next_frame()).unzip()
}

fn left(synth: &mut Synth2, frames: usize) -> Vec<f32> {
    render(synth, frames).0
}

/// Give the pitch in Hz of 0.5 s after 0.1 s of a note.
fn pitch_of(synth: &mut Synth2) -> f32 {
    left(synth, 4_800);
    zero_crossing_pitch(&left(synth, 24_000), RATE).unwrap()
}

#[test]
fn parameter_names_are_unique_and_targets_match() {
    let mut names: Vec<&str> = PARAMS.iter().map(|p| p.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), PARAM_COUNT);
    assert_eq!(TARGET_NAMES.len(), TARGETS.len() + 1);
    for (target, name) in TARGETS.iter().zip(&TARGET_NAMES[1..]) {
        assert_eq!(PARAMS[*target].name, *name);
        assert!(PARAMS[*target].steps.is_empty(), "{name} is continuous");
    }
    // Each step of a slot source but "Off" is a source of the kit.
    for (step, name) in SOURCE_NAMES.iter().enumerate().skip(1) {
        let source = kit_source(step);
        assert_ne!(source, Source::Off, "{name}");
        assert_eq!(source_name(source), *name);
    }
    assert_eq!(PARAMS[VOLUME].name, "Volume");
    assert_eq!(PARAMS[MACRO1 + 7].name, "Macro 8");
    assert_eq!(PARAMS[slot_param(15, AMOUNT)].name, "Mod 16 amount");
    assert_eq!(PARAMS[AMP_LEVEL].name, "Amp level");
    assert_eq!(PARAMS[LFO2 + LFO_MODE].name, "LFO 2 mode");
}

#[test]
fn silent_without_notes_and_release_ends_the_note() {
    let mut synth = Synth2::new(RATE, &defaults(&PARAMS));
    assert!(left(&mut synth, 1_000).iter().all(|&s| s == 0.0));
    synth.note_on(57, 100);
    assert!(peak(&left(&mut synth, 4_800)) > 0.02);
    synth.note_off(57);
    left(&mut synth, 96_000);
    assert_eq!(synth.active_voices(), 0);
    assert!(peak(&left(&mut synth, 100)) < 1e-6);
}

#[test]
fn notes_play_at_their_pitch_with_bend_and_transpose() {
    let mut synth = synth(&[(osc_param(0, WAVE), 3.0)]);
    synth.note_on(69, 100);
    assert!((pitch_of(&mut synth) - 440.0).abs() < 1.0);
    synth.control(ControlKind::PitchBend, BEND_MAX);
    assert!((pitch_of(&mut synth) - 493.9).abs() < 1.5);
    synth.set_param(BEND_RANGE, 12.0);
    synth.control(ControlKind::PitchBend, BEND_MAX);
    assert!((pitch_of(&mut synth) - 880.0).abs() < 2.0);
    synth.set_param(TRANSPOSE, -12.0);
    assert!((pitch_of(&mut synth) - 440.0).abs() < 1.0);
}

#[test]
fn oscillators_have_low_aliasing_at_5_khz() {
    // Note 111 is 4978 Hz. The harmonics 5 to 8 fold back below 24 kHz.
    let fundamental = 440.0 * 2.0_f32.powf(42.0 / 12.0);
    let aliases: Vec<f32> = (5..=8).map(|h| RATE - h as f32 * fundamental).collect();
    for (wave, shape, limit) in [
        (0.0, 0.0, 0.04),
        (1.0, 0.0, 0.04),
        (1.0, 0.6, 0.05),
        (2.0, 0.0, 0.01),
        (3.0, 0.0, 0.001),
        (4.0, 0.66, 0.001),
    ] {
        let mut synth = synth(&[(osc_param(0, WAVE), wave), (osc_param(0, SHAPE), shape)]);
        synth.note_on(111, 100);
        left(&mut synth, 4_800);
        let out = left(&mut synth, 48_000);
        let level = magnitude(&out, fundamental, RATE);
        assert!(level > 0.01, "wave {wave}");
        for alias in &aliases {
            let ratio = magnitude(&out, *alias, RATE) / level;
            assert!(
                ratio < limit,
                "wave {wave} shape {shape}: {alias} Hz at {ratio}"
            );
        }
    }
}

#[test]
fn filters_pass_and_stop_the_right_bands() {
    // Pink noise through each filter type at 1 kHz: compare 250 Hz and 4 kHz.
    let band = |kind: f32, low: f32, high: f32| {
        let mut synth = synth(&[
            (osc_param(0, LEVEL), 0.0),
            (NOISE_LEVEL, 1.0),
            (FILTER1 + FILTER_TYPE, kind),
            (FILTER1 + CUTOFF, 1_000.0),
        ]);
        synth.note_on(60, 100);
        let out = left(&mut synth, 96_000);
        let level = |hz: f32| {
            // The noise spectrum varies: use the mean of nine bins around the frequency.
            (-4..=4)
                .map(|i| magnitude(&out, hz * (1.0 + i as f32 * 0.01), RATE))
                .sum::<f32>()
        };
        (level(low), level(high))
    };
    for kind in [0.0, 1.0, 7.0] {
        let (low, high) = band(kind, 250.0, 4_000.0);
        assert!(low > high * 4.0, "low pass {kind}: {low} {high}");
    }
    for kind in [2.0, 3.0] {
        let (low, high) = band(kind, 250.0, 4_000.0);
        assert!(high > low * 4.0, "high pass {kind}: {low} {high}");
    }
    let (low, center) = band(5.0, 150.0, 1_000.0);
    assert!(center > low * 4.0, "band pass: {low} {center}");
    let (center, high) = band(6.0, 1_000.0, 4_000.0);
    assert!(high > center * 2.0, "notch: {center} {high}");
}

#[test]
fn steeper_filter_cuts_more() {
    let level = |kind: f32| {
        let mut synth = synth(&[
            (FILTER1 + FILTER_TYPE, kind),
            (FILTER1 + CUTOFF, 500.0),
            (osc_param(0, WAVE), 0.0),
        ]);
        synth.note_on(45, 100);
        let out = left(&mut synth, 48_000);
        // Harmonic 16 of 110 Hz: 1760 Hz, 1.8 octaves above the cutoff.
        magnitude(&out, 1_760.0, RATE)
    };
    assert!(level(1.0) < level(0.0) * 0.2);
}

#[test]
fn amp_envelope_follows_its_times() {
    let mut synth = synth(&[
        (osc_param(0, WAVE), 3.0),
        (AMP_ENV + ATTACK, 0.1),
        (AMP_ENV + RELEASE, 0.05),
    ]);
    synth.note_on(69, 127);
    let out = left(&mut synth, 9_600);
    let at = |ms: usize| peak(&out[ms * 48 - 240..ms * 48 + 240]);
    assert!(at(50) > 0.4 * at(195) && at(50) < 0.6 * at(195), "half way");
    assert!(at(25) < at(50));
    synth.note_off(69);
    left(&mut synth, 4_800);
    assert!(peak(&left(&mut synth, 480)) < 0.01 * at(195));
}

#[test]
fn every_source_reaches_a_target() {
    // A sine at A3 and one slot on the transpose: a source value of 1 with an
    // amount of 25 % moves the pitch up one octave.
    let octave_up = |source: usize, changes: &[(usize, f32)], prepare: &dyn Fn(&mut Synth2)| {
        let mut list = vec![
            (osc_param(0, WAVE), 3.0),
            (slot_param(0, SOURCE), source as f32),
            (slot_param(0, TARGET), 47.0),
            (slot_param(0, AMOUNT), 0.25),
            (BEND_RANGE, 0.0),
        ];
        list.extend_from_slice(changes);
        let mut synth = synth(&list);
        prepare(&mut synth);
        synth.note_on(57, 127);
        let pitch = pitch_of(&mut synth);
        assert!(
            (pitch - 440.0).abs() < 4.0,
            "{}: {pitch} Hz",
            SOURCE_NAMES[source]
        );
    };
    assert_eq!(TARGET_NAMES[47], "Transpose");
    let none: &dyn Fn(&mut Synth2) = &|_| {};
    let sustained = [
        (AMP_ENV + SUSTAIN, 1.0),
        (FILTER_ENV + SUSTAIN, 1.0),
        (FILTER_ENV + VELOCITY, 0.0),
        (MOD_ENV + SUSTAIN, 1.0),
    ];
    octave_up(SRC_AMP_ENV, &sustained, none);
    octave_up(SRC_FILTER_ENV, &sustained, none);
    octave_up(SRC_MOD_ENV, &sustained, none);
    octave_up(SRC_VELOCITY, &[], none);
    octave_up(SRC_MOD_WHEEL, &[], &|s| s.control(ControlKind::Cc(1), 127));
    octave_up(SRC_PITCH_BEND, &[], &|s| {
        s.control(ControlKind::PitchBend, BEND_MAX)
    });
    octave_up(SRC_AFTERTOUCH, &[], &|s| {
        s.control(ControlKind::ChannelPressure, 127)
    });
    octave_up(SRC_NOTE_PRESSURE, &[], &|s| {
        s.control(ControlKind::PolyPressure(57), 127)
    });
    octave_up(SRC_NOTE_SLIDE, &[], &|s| {
        s.control(ControlKind::NoteSlide(57), 127)
    });
    for m in 0..MACROS {
        octave_up(SRC_MACRO1 + m, &[(MACRO1 + m, 1.0)], none);
    }
    // Half of the note bend moves the note up 24 semitones (source 0.5): an
    // amount of -50 % on the transpose (-12 semitones) leaves one octave.
    octave_up(SRC_NOTE_BEND, &[(slot_param(0, AMOUNT), -0.5)], &|s| {
        s.control(ControlKind::NoteBend(57), 12_288)
    });
    // A square LFO with a free rate of 0.01 Hz stays at 1 for 50 s.
    for (i, first) in [LFO1, LFO2].into_iter().enumerate() {
        octave_up(
            SRC_LFO1 + i,
            &[
                (first + LFO_SHAPE, 4.0),
                (first + LFO_RATE, 0.01),
                (first + LFO_MODE, 0.0),
            ],
            none,
        );
    }
}

#[test]
fn key_and_random_sources_change_with_the_note() {
    let changes = [
        (osc_param(0, WAVE), 3.0),
        (slot_param(0, SOURCE), SRC_KEY as f32),
        (slot_param(0, TARGET), 47.0),
        (slot_param(0, AMOUNT), 0.25),
    ];
    let mut keyed = synth(&changes);
    // Key 64 is the center: no change.
    keyed.note_on(64, 100);
    assert!((pitch_of(&mut keyed) - 329.6).abs() < 2.0);

    let mut values = changes.to_vec();
    values[1] = (slot_param(0, SOURCE), SRC_RANDOM as f32);
    let mut random = synth(&values);
    let mut pitches = Vec::new();
    for _ in 0..3 {
        random.note_on(57, 100);
        pitches.push(pitch_of(&mut random));
        random.note_off(57);
        left(&mut random, 48_000);
    }
    assert!(
        pitches.windows(2).any(|w| (w[0] - w[1]).abs() > 5.0),
        "{pitches:?}"
    );
    for pitch in pitches {
        assert!((110.0..=440.0).contains(&pitch), "{pitch}");
    }
}

#[test]
fn lfo_vibrato_moves_the_pitch_up_and_down() {
    let mut synth = synth(&[
        (osc_param(0, WAVE), 3.0),
        (slot_param(0, SOURCE), SRC_LFO1 as f32),
        (slot_param(0, TARGET), 3.0),
        (slot_param(0, AMOUNT), 0.5),
        (LFO1 + LFO_RATE, 2.0),
    ]);
    synth.note_on(69, 100);
    let out = left(&mut synth, 48_000);
    let pitches: Vec<f32> = out
        .chunks(2_400)
        .filter_map(|chunk| zero_crossing_pitch(chunk, RATE))
        .collect();
    let (low, high) = pitches
        .iter()
        .fold((f32::MAX, 0.0_f32), |(l, h), p| (l.min(*p), h.max(*p)));
    // Fine has a range of 200 cents: 50 % is up to 100 cents to each side.
    assert!(low < 425.0 && high > 455.0, "{low} {high}");
}

#[test]
fn a_slot_that_is_off_does_nothing() {
    let vibrato = [
        (osc_param(0, WAVE), 3.0),
        (slot_param(0, SOURCE), SRC_LFO1 as f32),
        (slot_param(0, TARGET), 3.0),
        (slot_param(0, AMOUNT), 0.5),
        (LFO1 + LFO_RATE, 2.0),
    ];
    let mut off = vibrato.to_vec();
    off.push((SLOT_ON1, 0.0));
    let mut synth_off = synth(&off);
    let mut plain = synth(&[(osc_param(0, WAVE), 3.0)]);
    let mut synth_on = synth(&vibrato);
    for s in [&mut synth_off, &mut plain, &mut synth_on] {
        s.note_on(69, 100);
    }
    let off = left(&mut synth_off, 24_000);
    assert_eq!(off, left(&mut plain, 24_000));
    assert_ne!(off, left(&mut synth_on, 24_000));
}

#[test]
fn mpe_note_bend_moves_only_its_note() {
    let mut synth = synth(&[(osc_param(0, WAVE), 3.0)]);
    synth.note_on(57, 100);
    synth.note_on(69, 100);
    // +12 semitones of the MPE range of 48: a quarter of the way up.
    let up = (f32::from(BEND_MAX) * (0.5 + 12.0 / 96.0)).round() as u16;
    synth.control(ControlKind::NoteBend(57), up);
    left(&mut synth, 4_800);
    let out = left(&mut synth, 48_000);
    assert!(magnitude(&out, 440.0, RATE) > 0.1, "both notes at 440 Hz");
    assert!(magnitude(&out, 220.0, RATE) < 0.01, "no note at 220 Hz");
}

#[test]
fn mpe_slide_opens_the_filter_with_the_default_matrix() {
    let brightness = |slide: u16| {
        let mut values = defaults(&PARAMS);
        values[FILTER1 + ENV_AMOUNT] = 0.0;
        values[FILTER1 + CUTOFF] = 300.0;
        let mut synth = Synth2::new(RATE, &values);
        synth.control(ControlKind::NoteSlide(45), slide);
        synth.note_on(45, 100);
        left(&mut synth, 4_800);
        magnitude(&left(&mut synth, 24_000), 1_760.0, RATE)
    };
    assert!(brightness(127) > brightness(0) * 4.0);
}

#[test]
fn mono_and_legato_use_one_voice_and_glide() {
    let mut synth = synth(&[
        (osc_param(0, WAVE), 3.0),
        (VOICE_MODE, 2.0),
        (GLIDE, 2.0),
        (GLIDE_TIME, 0.08),
    ]);
    synth.note_on(57, 100);
    left(&mut synth, 4_800);
    synth.note_on(69, 100);
    assert_eq!(synth.active_voices(), 1);
    // In the glide: between the notes.
    let middle = zero_crossing_pitch(&left(&mut synth, 2_400)[600..1_800], RATE).unwrap();
    assert!(middle > 230.0 && middle < 420.0, "{middle}");
    assert!((pitch_of(&mut synth) - 440.0).abs() < 1.0);
    // The release of the newer key goes back to the older key.
    synth.note_off(69);
    assert!((pitch_of(&mut synth) - 220.0).abs() < 1.0);
    synth.note_off(57);
    left(&mut synth, 48_000);
    assert_eq!(synth.active_voices(), 0);
}

#[test]
fn legato_keeps_the_envelope_and_mono_starts_it_again() {
    let level_after_second_note = |mode: f32| {
        let mut synth = synth(&[
            (osc_param(0, WAVE), 3.0),
            (VOICE_MODE, mode),
            (AMP_ENV + ATTACK, 0.2),
        ]);
        synth.note_on(57, 100);
        left(&mut synth, 24_000);
        synth.note_on(60, 100);
        peak(&left(&mut synth, 480))
    };
    let legato = level_after_second_note(2.0);
    let mono = level_after_second_note(1.0);
    assert!(legato > 0.1, "{legato}");
    // The attack starts again from the current level: the level stays, then rises.
    assert!(mono <= legato + 1e-3, "{mono} {legato}");
}

#[test]
fn polyphony_limits_the_voices() {
    let mut four = synth(&[(POLYPHONY, 2.0)]);
    for pitch in 50..60 {
        four.note_on(pitch, 100);
    }
    left(&mut four, 480);
    assert_eq!(four.active_voices(), 4);
    let mut all = synth(&[(POLYPHONY, 8.0)]);
    for pitch in 30..70 {
        all.note_on(pitch, 100);
    }
    left(&mut all, 480);
    assert_eq!(all.active_voices(), VOICES);
}

#[test]
fn unison_spreads_in_stereo_and_keeps_the_level() {
    let render_with = |voices: f32| {
        let mut synth = synth(&[
            (UNISON_VOICES, voices),
            (UNISON_SPREAD, 1.0),
            (UNISON_DETUNE, 30.0),
        ]);
        synth.note_on(57, 100);
        render(&mut synth, 48_000)
    };
    let (l1, r1) = render_with(0.0);
    let (l4, r4) = render_with(3.0);
    assert_eq!(l1, r1, "one copy is in the center");
    assert!(l4.iter().zip(&r4).any(|(l, r)| (l - r).abs() > 0.01));
    let ratio = rms(&l4) / rms(&l1);
    assert!(ratio > 0.6 && ratio < 1.5, "{ratio}");
}

#[test]
fn hard_sync_fm_ring_sub_and_tables_change_the_sound_and_stay_finite() {
    let base = {
        let mut synth = synth(&[(osc_param(1, LEVEL), 1.0)]);
        synth.note_on(45, 100);
        left(&mut synth, 9_600)
    };
    for changes in [
        &[(HARD_SYNC, 1.0), (osc_param(1, SEMI), 7.0)][..],
        &[
            (FM, 0.8),
            (osc_param(0, WAVE), 3.0),
            (osc_param(1, WAVE), 3.0),
        ],
        &[(RING, 1.0)],
        &[(SUB_LEVEL, 1.0), (SUB_WAVE, 1.0)],
        &[(NOISE_LEVEL, 0.5), (NOISE_TYPE, 1.0)],
        &[
            (osc_param(1, WAVE), 4.0),
            (osc_param(1, TABLE), 2.0),
            (osc_param(1, SHAPE), 0.5),
        ],
        &[(FILTER1 + FILTER_TYPE, 8.0), (FILTER1 + CUTOFF, 500.0)],
        &[
            (FILTER1 + FILTER_TYPE, 7.0),
            (FILTER1 + RESONANCE, 1.0),
            (FILTER1 + DRIVE, 1.0),
        ],
        &[
            (FILTER2 + FILTER_TYPE, 3.0),
            (FILTER_ROUTING, 1.0),
            (OVERSAMPLE, 1.0),
        ],
    ] {
        let mut list = vec![(osc_param(1, LEVEL), 1.0)];
        list.extend_from_slice(changes);
        let mut synth = synth(&list);
        synth.note_on(45, 100);
        let out = left(&mut synth, 9_600);
        assert!(out.iter().all(|s| s.is_finite()), "{changes:?}");
        assert!(peak(&out) < 2.0, "{changes:?}");
        let difference = out
            .iter()
            .zip(&base)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(difference > 0.01, "{changes:?} changes nothing");
    }
}

#[test]
fn effects_add_their_sound() {
    for on in [DRIVE_ON, CHORUS_ON, DELAY_ON, REVERB_ON] {
        let mut dry = synth(&[]);
        let mut wet = synth(&[(on, 1.0)]);
        for synth in [&mut dry, &mut wet] {
            synth.note_on(57, 100);
            left(synth, 4_800);
            synth.note_off(57);
        }
        // After the release: only the delay and the reverb have a tail.
        let dry_out = left(&mut dry, 48_000);
        let wet_out = left(&mut wet, 48_000);
        assert!(wet_out.iter().all(|s| s.is_finite()));
        let changed = dry_out
            .iter()
            .zip(&wet_out)
            .any(|(a, b)| (a - b).abs() > 1e-4);
        assert!(changed || on == DRIVE_ON, "{}", PARAMS[on].name);
        if on == DELAY_ON || on == REVERB_ON {
            assert!(rms(&wet_out[24_000..]) > rms(&dry_out[24_000..]) * 2.0);
        }
    }
}

#[test]
fn classic_values_give_the_same_sound() {
    use crate::synth as old;
    let mut classic_values = defaults(&old::PARAMS);
    classic_values[old::WAVEFORM] = 1.0;
    classic_values[old::CUTOFF] = 900.0;
    classic_values[old::RESONANCE] = 0.5;
    let mut classic = old::Synth::new(RATE, &classic_values);
    let mut new = Synth2::new(RATE, &from_classic(&classic_values));
    for pitch in [48, 55, 64] {
        classic.note_on(pitch, 90);
        new.note_on(pitch, 90);
    }
    let a: Vec<f32> = (0..48_000).map(|_| classic.next_frame().0).collect();
    let (b, b_right) = render(&mut new, 48_000);
    assert_eq!(b, b_right);
    let ratio = rms(&b) / rms(&a);
    assert!((ratio - 1.0).abs() < 0.05, "level ratio {ratio}");
    let difference: Vec<f32> = a.iter().zip(&b).map(|(x, y)| x - y).collect();
    assert!(rms(&difference) < 0.05 * rms(&a), "the waves are close");
    for index in 0..old::PARAMS.len() {
        let mapped = classic_param_map(index).unwrap();
        let info = &PARAMS[mapped];
        assert!(info.min <= old::PARAMS[index].min && info.max >= old::PARAMS[index].max);
    }
}

#[test]
fn output_stays_finite_with_extreme_settings() {
    let mut values = defaults(&PARAMS);
    for (index, info) in PARAMS.iter().enumerate() {
        if index != VOLUME && !(MATRIX..VOICE_MODE).contains(&index) {
            values[index] = info.max;
        }
    }
    for slot in 0..SLOTS {
        values[slot_param(slot, SOURCE)] = (1 + slot % (SOURCE_NAMES.len() - 1)) as f32;
        values[slot_param(slot, TARGET)] = (1 + slot * 3 % TARGETS.len()) as f32;
        values[slot_param(slot, AMOUNT)] = 1.0;
    }
    let mut synth = Synth2::new(RATE, &values);
    for pitch in [0, 64, 127] {
        synth.note_on(pitch, 127);
    }
    synth.control(ControlKind::PitchBend, BEND_MAX);
    let (l, r) = render(&mut synth, 48_000);
    assert!(l.iter().chain(&r).all(|s| s.is_finite()));
}

#[test]
fn parameters_are_clamped() {
    let mut synth = synth(&[]);
    synth.set_param(FILTER1 + CUTOFF, 1.0e9);
    synth.set_param(osc_param(0, WAVE), 7.6);
    synth.set_param(999, 1.0);
    assert_eq!(synth.params()[FILTER1 + CUTOFF], 20_000.0);
    assert_eq!(synth.params()[osc_param(0, WAVE)], 4.0);
}

#[test]
fn control_blocks_keep_the_sound() {
    // The default sound (two oscillators, unison, a filter with its envelope),
    // and the same with an LFO on the cutoff and a glide.
    let mut modulated = defaults(&PARAMS);
    modulated[UNISON_VOICES] = 3.0;
    modulated[slot_param(3, SOURCE)] = SRC_LFO1 as f32;
    modulated[slot_param(3, TARGET)] = f32::from(TARGET_FILTER1_CUTOFF);
    modulated[slot_param(3, AMOUNT)] = 0.3;
    modulated[GLIDE] = 2.0;
    for values in [defaults(&PARAMS), modulated] {
        let play = |control_frames: u32| {
            let mut synth = Synth2::new(RATE, &values);
            synth.control_frames = control_frames;
            synth.note_on(48, 100);
            synth.note_on(55, 90);
            let mut out = left(&mut synth, 9_600);
            synth.note_off(48);
            synth.note_off(55);
            out.extend(left(&mut synth, 24_000));
            out
        };
        let exact = play(1);
        let blocks = play(CONTROL_FRAMES);
        let difference: Vec<f32> = exact.iter().zip(&blocks).map(|(a, b)| a - b).collect();
        let ratio = rms(&difference) / rms(&exact);
        assert!(rms(&exact) > 0.01);
        // The default sound differs by less than -40 dB. The LFO on the cutoff
        // moves in steps of one block: less than -26 dB.
        assert!(ratio < 0.05, "difference {ratio}");
    }
}

#[test]
fn the_reverb_sleeps_after_its_tail_and_wakes_for_a_note() {
    let mut synth = synth(&[(REVERB_ON, 1.0), (AMP_ENV + RELEASE, 0.05)]);
    synth.note_on(60, 100);
    for _ in 0..4_800 {
        synth.next_frame();
    }
    synth.note_off(60);
    // The tail rings out: it has sound for a while after the release.
    let tail: Vec<f32> = (0..48_000).map(|_| synth.next_frame().0).collect();
    assert!(peak(&tail[4_800..9_600]) > 1e-4);
    assert!(!synth.can_sleep());
    // Long after the tail (under -140 dBFS) the effects sleep: exact silence,
    // and the track can sleep.
    for _ in 0..20 * 48_000 {
        synth.next_frame();
    }
    assert!(synth.can_sleep());
    assert_eq!(synth.next_frame(), (0.0, 0.0));
    synth.note_on(64, 100);
    assert!(!synth.can_sleep());
    let woke: Vec<f32> = (0..2_400).map(|_| synth.next_frame().0).collect();
    assert!(peak(&woke) > 0.05);
}

#[test]
fn voices_after_a_steal_play_in_order_with_the_live_mask() {
    // More notes than voices: the stolen voices start after their fast
    // release, and each note plays.
    let mut synth = synth(&[(POLYPHONY, 1.0)]);
    for note in 0..6 {
        synth.note_on(60 + note, 100);
        let out: Vec<f32> = (0..2_400).map(|_| synth.next_frame().0).collect();
        assert!(peak(&out[1_200..]) > 0.05, "note {note}");
    }
    assert!(synth.active_voices() <= 2);
}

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
