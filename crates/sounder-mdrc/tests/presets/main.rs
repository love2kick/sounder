//! Measurements of the factory presets: nobody listens to them before a release, so the numbers
//! must be right.

mod measure;

use std::ops::RangeInclusive;
use std::time::Instant;

use measure::*;
use sounder_dsp::analysis::magnitude;
use sounder_mdrc::{PARAMS, PRESETS, Preset, Table, index};
use sounder_modkit::Source;
use sounder_synths::SynthEngine;
use sounder_synths::params::preset_values;
use sounder_synths::testing::has_bad_samples;

/// The loudness of a melodic preset: the loudest 400 ms of the usual key, in LUFS.
const LOUDNESS: RangeInclusive<f64> = -20.5..=-14.0;

/// The loudness of the first presets. They are older than the measurements and keep their sound.
const FIRST_LOUDNESS: RangeInclusive<f64> = -23.0..=-11.0;

/// The number of the first presets.
const FIRST: usize = 12;

/// The lowest loudness of a hit and of a key at the end of the range.
const AUDIBLE: f64 = -36.0;

/// The most distance in cents of the pitch from the key.
const MAX_CENTS: f32 = 25.0;

/// The smallest distance between two presets (see [`distance`]).
const MIN_DISTANCE: f32 = 4.8;

fn is_melodic(preset: &Preset) -> bool {
    !HITS.contains(&preset.category)
}

/// Give the cents from the key to the strongest partial within half an octave around it.
///
/// So the octave of a sound is free, and the other partials of a bell are too. The steps of a pitch
/// table are whole semitones, and a wave table can cut the sound into pieces: both tables are off
/// here. So is an oscillator with noise or with another tone of a chord.
fn cents(preset: &Preset, key: u8) -> f32 {
    let mut values = preset_values(&PARAMS, preset.changes);
    for osc in &index::OSC[1..] {
        let is_noise = values[osc + index::WAVE] >= 8.0;
        if is_noise || values[osc + index::SEMITONES] % 12.0 != 0.0 {
            for place in [index::ATTACK, index::DECAY, index::SUSTAIN] {
                values[osc + place] = 0.0;
            }
        }
    }
    let mut tables = preset.frame_tables();
    tables.pitch = Table::default();
    tables.wave = Table::default();
    let mut engine = engine_of(preset, &values, tables);
    let mut sound = Sound::default();
    engine.note_on(key, 0.8);
    sound.play(&mut engine, SECOND);
    let part = &sound.left[SECOND / 4..SECOND * 3 / 4];
    let partial = |cents: f32| {
        let pitch = 440.0 * ((f32::from(key) - 69.0) / 12.0 + cents / 1_200.0).exp2();
        magnitude(part, pitch, RATE)
    };
    let places = (-120..=120).map(|step| 5.0 * step as f32);
    let levels = places.map(|cents| (cents, partial(cents)));
    let strongest = levels.max_by(|a, b| a.1.total_cmp(&b.1));
    strongest.map_or(f32::NAN, |(cents, _)| cents)
}

/// Print the numbers of all presets, for the work on their sounds.
///
/// `cargo test -p sounder-mdrc --test presets -- --ignored --nocapture the_table`
#[test]
#[ignore = "prints the numbers of the presets"]
fn the_table_of_the_presets() {
    let prints: Vec<_> = PRESETS.iter().map(print).collect();
    for (at, preset) in PRESETS.iter().enumerate() {
        let [low, usual, high] = keys(preset.category);
        let at_key = |key| note(preset, key, 0.8, 0.0, (SECOND, SECOND / 2)).loudness();
        let hard = [low, usual, high].map(|key| {
            let calm = note(preset, key, 1.0, 0.0, (SECOND, 0)).true_peak();
            calm.max(note(preset, key, 1.0, 1.0, (SECOND, 0)).true_peak())
        });
        let peak = hard.into_iter().fold(f32::MIN, f32::max);
        let near = (0..PRESETS.len())
            .filter(|other| *other != at)
            .min_by(|a, b| {
                distance(&prints[at], &prints[*a]).total_cmp(&distance(&prints[at], &prints[*b]))
            })
            .unwrap();
        println!(
            "{:17} {:7} {:6.1} {:6.1} {:6.1} LUFS  peak {:5.1}  constant {:7.4}  end {:4.1} s  \
             cents {:5.0} {:5.0}  near {:4.1} {}",
            preset.name,
            preset.category,
            at_key(low),
            at_key(usual),
            at_key(high),
            peak,
            note(preset, usual, 0.8, 0.0, (SECOND, 0)).constant(),
            end_of(preset),
            cents(preset, usual),
            cents(preset, high),
            distance(&prints[at], &prints[near]),
            PRESETS[near].name,
        );
    }
}

/// Give the print of `preset` at C4 (see [`print_of`]).
fn print(preset: &Preset) -> Vec<f32> {
    print_of(&note(preset, 60, 0.8, 0.0, (SECOND * 13 / 10, SECOND / 2)))
}

/// Give the seconds from the note end until the synth rests, at most 20.
fn end_of(preset: &Preset) -> f32 {
    let mut engine = engine(preset);
    let mut sound = Sound::default();
    let key = keys(preset.category)[1];
    engine.note_on(key, 0.8);
    sound.play(&mut engine, SECOND / 2);
    engine.note_off(key);
    for tenth in 0..200 {
        if engine.is_resting() {
            return tenth as f32 / 10.0;
        }
        sound.play(&mut engine, SECOND / 10);
    }
    f32::INFINITY
}

#[test]
fn each_preset_is_audible_in_its_range_and_does_not_clip() {
    let mut problems = Vec::new();
    for preset in &PRESETS {
        for key in keys(preset.category) {
            for wheel in [0.0, 1.0] {
                let sound = note(preset, key, 1.0, wheel, (SECOND, SECOND / 4));
                assert!(!has_bad_samples(&sound.left), "{}", preset.name);
                let (loudness, peak) = (sound.loudness(), sound.true_peak());
                if loudness < AUDIBLE || peak > 0.0 {
                    let name = preset.name;
                    problems.push(format!(
                        "{name}, key {key}: {loudness:.1} LUFS, {peak:.1} dBTP"
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn the_melodic_presets_have_nearly_the_same_loudness() {
    for (at, preset) in (PRESETS.iter().enumerate()).filter(|(_, preset)| is_melodic(preset)) {
        let range = if at < FIRST { FIRST_LOUDNESS } else { LOUDNESS };
        let key = keys(preset.category)[1];
        let sound = note(preset, key, 0.8, 0.0, (SECOND * 3 / 2, 0));
        let loudness = sound.loudness();
        assert!(range.contains(&loudness), "{}: {loudness}", preset.name);
        let constant = sound.constant();
        assert!(constant.abs() < 0.003, "{}: {constant}", preset.name);
    }
}

#[test]
fn a_tuned_preset_plays_the_key() {
    for preset in PRESETS.iter().filter(|preset| is_melodic(preset)) {
        let [low, usual, high] = keys(preset.category);
        // The measurement of half a second is less exact for a low key: it finds a wrong semitone.
        for (key, limit) in [
            (low, 2.0 * MAX_CENTS),
            (usual, MAX_CENTS),
            (high, MAX_CENTS),
        ] {
            let cents = cents(preset, key);
            assert!(cents.abs() < limit, "{}, key {key}: {cents}", preset.name);
        }
    }
}

#[test]
fn each_note_ends() {
    for preset in &PRESETS {
        let end = end_of(preset);
        assert!(end < 6.0, "{}: {end} s", preset.name);
    }
}

#[test]
fn no_two_presets_are_nearly_the_same() {
    let prints: Vec<_> = PRESETS.iter().map(print).collect();
    for (at, print) in prints.iter().enumerate() {
        for (other, other_print) in prints.iter().enumerate().skip(at + 1) {
            let distance = distance(print, other_print);
            let names = (PRESETS[at].name, PRESETS[other].name);
            assert!(distance > MIN_DISTANCE, "{names:?}: {distance}");
        }
    }
}

#[test]
fn the_presets_use_what_the_synth_has() {
    let count = |test: &dyn Fn(&Preset) -> bool| PRESETS.iter().filter(|p| test(p)).count();
    let tables = count(&|preset| !preset.frame_tables().is_empty());
    let kits = count(&|preset| !preset.mod_patch().is_empty());
    let wheel = count(&|preset| {
        let routes = preset.mod_patch().routes;
        (routes.iter()).any(|route| [route.source, route.aux].contains(&Source::ModWheel))
    });
    println!(
        "{} presets: {tables} tables, {kits} kits, {wheel} wheel",
        PRESETS.len()
    );
    assert!(2 * tables >= PRESETS.len(), "{tables} with tables");
    assert!(3 * kits >= PRESETS.len(), "{kits} with the Mod kit");
    assert!(wheel >= 10, "{wheel} with the mod wheel");
}

/// Measure the CPU time of eight notes with each preset.
///
/// `cargo test --release -p sounder-mdrc --test presets -- --ignored --nocapture cpu`
#[test]
#[ignore = "a measurement, only useful in a release build"]
fn cpu_of_eight_notes() {
    let mut times: Vec<_> = PRESETS
        .iter()
        .map(|preset| {
            let mut engine = engine(preset);
            engine.set_param(index::VOICES, 7.0);
            let part = (0..5).map(|_| {
                engine.reset();
                (0..8).for_each(|n| engine.note_on(40 + 5 * n, 0.8));
                let start = Instant::now();
                Sound::default().play(&mut engine, SECOND);
                start.elapsed().as_secs_f64()
            });
            (100.0 * part.fold(f64::MAX, f64::min), preset.name)
        })
        .collect();
    times.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (percent, name) in &times {
        println!("{percent:5.2} % {name}");
    }
    assert!(times[0].0 <= 10.0, "{:?}", times[0]);
}
