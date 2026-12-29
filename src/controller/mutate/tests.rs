//! Tests of "Mutate".

use sounder_dsp::analysis::max_momentary_loudness;
use sounder_dsp::{Instrument, Synth2};
use sounder_engine::InstrumentKind;
use sounder_synths::SynthDef;
use sounder_synths::params::preset_values;
use sounder_synths::testing::render_values;

use super::super::save_drift_tests::controller;
use super::super::{InstrumentChoice, NewTrack};
use super::*;
use crate::value_texts::synth_params;

const RATE: f32 = 48_000.0;

/// The clicks in a row of the loudness tests.
const CLICKS: usize = 50;

/// The amount of "Mutate" at the start of the program (see `gui::synth_header`).
const AMOUNT: f32 = 0.2;

/// The most that the loudness moves from the loaded sound, in LU.
const LOUDNESS_RANGE: f64 = 9.0;

fn infos() -> Vec<ParamInfo> {
    vec![
        ParamInfo::linear("Shape", 0.0, 100.0, 50.0, Unit::None),
        ParamInfo::linear("Level", -48.0, 6.0, 0.0, Unit::Decibels).kept(),
        ParamInfo::stepped("Wave", &["Saw", "Square"], 0),
        ParamInfo::linear("Cutoff", 0.0, 100.0, 50.0, Unit::None).gentle(),
    ]
}

#[test]
fn a_click_moves_each_value_as_far_as_its_mark_tells() {
    let infos = infos();
    let values = [50.0, 0.0, 1.0, 50.0];
    let click = |amount, seed| mutation(&infos, &values, &[], (amount, seed));
    for seed in 1..50 {
        for (index, value) in click(0.1, seed) {
            let most = match index {
                0 => 10.0,
                3 => 2.5,
                _ => panic!("{index} moved"),
            };
            assert!((value - 50.0_f32).abs() <= most + 1e-4, "{index}: {value}");
        }
    }
    // The same seed gives the same steps, another seed other steps.
    assert_eq!(click(0.5, 7), click(0.5, 7));
    assert_ne!(click(0.5, 7), click(0.5, 8));
    assert!(click(0.0, 3).is_empty());
}

#[test]
fn a_step_over_an_end_turns_around() {
    assert_eq!(turned(-0.2), 0.2);
    assert!((turned(1.2) - 0.8).abs() < 1e-6);
    assert_eq!(turned(0.4), 0.4);
}

/// Each time from 0 has room for short times: a step does not make a fast attack slow.
#[test]
fn a_short_time_stays_short() {
    let attack = ParamInfo::linear("Attack", 0.0, 10.0, 0.0, Unit::Seconds).gentle();
    for seed in 1..200 {
        for (_, value) in mutation(&[attack], &[0.0], &[], (AMOUNT, seed)) {
            assert!(value < 0.002, "{value}");
        }
    }
    let there_and_back = value_at(&attack, position(&attack, 0.3));
    assert!((there_and_back - 0.3).abs() < 1e-4);
}

/// Do [`CLICKS`] clicks and give the values after each one.
fn clicks(infos: &[ParamInfo], values: Vec<f32>) -> Vec<Vec<f32>> {
    let (start, mut now) = (positions(infos, &values), values);
    (0..CLICKS)
        .map(|click| {
            for (index, value) in mutation(infos, &now, &start, (AMOUNT, click as u64 + 1)) {
                now[index] = value;
            }
            now.clone()
        })
        .collect()
}

/// Check that the sound of `render` stays audible and near its start.
fn assert_loudness(
    name: &str,
    infos: &[ParamInfo],
    start: Vec<f32>,
    render: impl Fn(&[f32]) -> f64,
) {
    let first = render(&start);
    // Each fifth sound: the values of the clicks between them are as far from the start.
    let sounds = clicks(infos, start);
    let sounds = sounds.iter().skip(4).step_by(5);
    let all: Vec<f64> = sounds.map(|v| render(v) - first).collect();
    let low = all.iter().copied().fold(f64::MAX, f64::min);
    let high = all.iter().copied().fold(f64::MIN, f64::max);
    println!("{name}: {first:.1} LUFS, {low:+.1} to {high:+.1} LU");
    assert!(first > -60.0, "{name}: the start is silent");
    let fits = low >= -LOUDNESS_RANGE && high <= LOUDNESS_RANGE;
    assert!(fits, "{name}: {low:+.1} to {high:+.1} LU");
}

fn assert_synth<D: SynthDef>(sounds: &[(&str, &[(u32, f64)])]) {
    let mut infos = synth_params(D::ID, D::PARAMS).to_vec();
    for (info, spec) in infos.iter_mut().zip(D::PARAMS) {
        info.mutation = spec.mutation;
    }
    for (name, changes) in sounds {
        let start = preset_values(D::PARAMS, changes);
        let start = start.into_iter().map(|value| value as f32).collect();
        assert_loudness(&format!("{} {name}", D::NAME), &infos, start, |values| {
            let values: Vec<f64> = values.iter().map(|value| f64::from(*value)).collect();
            let both = render_values::<D>(RATE, &values, &Default::default(), &Default::default());
            let side = |n: usize| {
                both.iter()
                    .skip(n)
                    .step_by(2)
                    .copied()
                    .collect::<Vec<f32>>()
            };
            max_momentary_loudness(&[&side(0), &side(1)], RATE)
        });
    }
}

#[test]
fn many_clicks_keep_the_sounds_of_the_synths_audible() {
    let mdrc: Vec<_> = sounder_mdrc::PRESETS
        .iter()
        .map(|p| (p.name, p.changes))
        .collect();
    assert_synth::<sounder_mdrc::Mdrc>(&mdrc[..6]);
    assert_synth::<sounder_sketch::Sketch>(&sounder_sketch::PRESETS);
    assert_synth::<sounder_mono::Mono>(&sounder_mono::PRESETS[..6]);
    assert_synth::<sounder_supernova::Supernova>(&sounder_supernova::PRESETS[..6]);
    let modulated = [(sounder_fm6::index::op(2, 16) as u32 + 1, 80.0)];
    assert_synth::<sounder_fm6::Fm6>(&[("Init", &[]), ("Two operators", &modulated)]);
    assert_synth::<sounder_workstation::Workstation>(&[("Init", &[])]);
}

#[test]
fn many_clicks_keep_the_sounds_of_synth_v2_audible() {
    let infos = instrument_params(InstrumentKind::Synth2);
    let render = |values: &[f32]| {
        let mut synth = Synth2::new(RATE, values);
        let mut sides = [Vec::new(), Vec::new()];
        for note in [48, 55, 64] {
            synth.note_on(note, 100);
        }
        for _ in 0..RATE as usize {
            let (left, right) = synth.next_frame();
            sides[0].push(left);
            sides[1].push(right);
        }
        max_momentary_loudness(&[&sides[0], &sides[1]], RATE)
    };
    let sounds = crate::factory_presets::synth2_starts();
    for (name, start) in sounds {
        assert_loudness(&format!("Synth v2 {name}"), infos, start, render);
    }
}

/// The marks of all instruments: the output level and the fine pitch stay.
#[test]
fn the_output_level_and_the_pitch_have_their_marks() {
    let kept = |name: &str| {
        let name = name.to_lowercase();
        ["volume", "level", "bend range", "transpose"].contains(&&*name)
            || ["fine", "semi", "semitones", "coarse"]
                .iter()
                .any(|end| name.ends_with(end))
    };
    for kind in InstrumentKind::ALL {
        for info in instrument_params(kind) {
            let is_free = info.steps.is_empty() && info.mutation != Mutation::Kept;
            assert!(!(is_free && kept(info.name)), "{kind:?}: {}", info.name);
        }
    }
    for id in ["sketch", "mono", "chip", "supernova", "fm6", "workstation"] {
        for spec in synth_specs(&format!("org.sounder.{id}")).unwrap() {
            let is_free = !spec.is_stepped() && spec.mutation != Mutation::Kept;
            assert!(!(is_free && kept(spec.name)), "{id}: {}", spec.name);
        }
    }
}

/// The user reported it: "Mutate" made MDRC quiet, because its "Level" moved.
#[test]
fn clicks_stay_near_the_sound_before_the_first_one() {
    let mut c = controller();
    let choice = InstrumentChoice::Plugin(sounder_mdrc::ID.to_owned());
    let track = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
    let owner = Owner::Instrument(track);
    let value = |c: &Controller, index: usize| {
        let track = c.project().track(track).unwrap();
        track.instrument.as_ref().unwrap().params[index]
    };
    use sounder_mdrc::index;
    let (level, cutoff) = (value(&c, index::LEVEL), value(&c, index::CUTOFF));
    for seed in 0..CLICKS as u64 {
        assert!(c.mutate(owner, AMOUNT, seed).unwrap() > 5);
        assert_eq!(value(&c, index::LEVEL), level);
        let far = (value(&c, index::CUTOFF) - cutoff).abs();
        assert!(far <= AMOUNT * 0.25 / PULL + 1e-3, "{far}");
    }
    // A knob that the user turns makes a new start.
    c.set_instrument_param(track, index::CUTOFF, 0.3).unwrap();
    c.mutate(owner, AMOUNT, 1).unwrap();
    assert!((value(&c, index::CUTOFF) - 0.3).abs() <= AMOUNT * 0.25 + 1e-3);
}
