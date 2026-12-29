//! The instrument on the audio thread: no allocation, and its time for a block.

use std::any::Any;
use std::time::Instant;

use assert_no_alloc::assert_no_alloc;
use sounder_core::denormal::flush_denormals;
use sounder_dsp::TransportInfo;
use sounder_mdrc::{LiveSound, MOD_TARGETS, Mdrc, PARAM_COUNT, PARAMS, decode_frame_tables, index};
use sounder_modkit::{EnvDef, Kit, LfoDef, ModPatch, Route, Source};
use sounder_synths::testing::engine_with;
use sounder_synths::{Expression, SynthEngine};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const RATE: f32 = 48_000.0;
const FRAMES: usize = 512;

/// Tables that move at each frame.
const TABLES: &str = "frametables 1 wave:o5,s1,l1,r3:N,TP,P,.r pitch:o7,s1,l0,r-:k1,+4,+7,=60 \
                      pulse:o7,s1,l1,r-:=2048,+24*40,-24*40 cutoff:s1,l0,r-:=1900,-60*8,+90*9";

/// The tables as the main thread gives them to the audio thread.
fn tables(line: &str) -> Box<dyn Any + Send> {
    Box::new(decode_frame_tables(line))
}

/// A kit with a route to each of the first `count` targets.
fn kit(count: usize) -> Kit {
    let sources = [
        Source::Lfo(0),
        Source::Env(3),
        Source::Env(0),
        Source::Velocity,
        Source::Lfo(1),
        Source::Random,
        Source::NoteOff,
    ];
    let routes = MOD_TARGETS.iter().zip(sources.iter().cycle()).take(count);
    Kit::new(&ModPatch {
        routes: routes
            .map(|(target, source)| Route::new(*source, *target as u16, 0.2))
            .collect(),
        lfos: vec![LfoDef::default(); 2],
        envelopes: vec![EnvDef::default()],
        ..ModPatch::default()
    })
}

#[test]
fn notes_and_all_parameters_run_without_allocation() {
    let mut engine = engine_with::<Mdrc>(RATE, &[]);
    let mut left = [0.0; FRAMES];
    let mut right = [0.0; FRAMES];
    let transport = TransportInfo::default();
    let mut peak = 0.0_f32;
    let mut live = [0.0; LiveSound::VALUES];
    let mut lines = [TABLES, "", "frametables 1 pulse:o7,s1,l-,r-:=9"].map(tables);
    let mut kits = [kit(MOD_TARGETS.len()), Kit::default(), kit(3)];
    assert_no_alloc(|| {
        for event in 0..600_usize {
            if event % 7 == 3 {
                engine.swap_data(&mut lines[event % 3]);
            }
            if event % 50 == 10 {
                engine.watch(event % 100 == 10);
            }
            if event % 11 == 5 {
                engine.swap_kit(&mut kits[event % 3]);
            }
            engine.note_on(30 + (event * 11 % 90) as u8, 0.8);
            engine.note_on(30 + (event * 7 % 90) as u8, 0.5);
            // Each parameter goes to both ends and to the middle.
            let at = event % PARAM_COUNT;
            let spec = &PARAMS[at];
            let part = [0.0, 1.0, 0.5][event / PARAM_COUNT % 3];
            engine.set_param(
                at,
                spec.clamp(spec.min + part * (spec.max - spec.min)) as f32,
            );
            engine.set_expression(&Expression {
                bend: (event % 3) as f32 - 1.0,
                modulation: 0.5,
                ..Expression::default()
            });
            engine.render(&mut left, &mut right, &transport);
            engine.live_values(&mut live);
            peak = left.iter().fold(peak, |peak, x| peak.max(x.abs()));
            engine.note_off(30 + (event * 11 % 90) as u8);
            if event % 100 == 99 {
                engine.reset();
            }
        }
    });
    assert!(peak > 0.05 && peak.is_finite());
}

/// Measure the time of each block of 512 frames with a chord of 1, 6 and 8 notes: first without the
/// frame tables, then with all four tables, then with eight routes of the Mod kit too, and then
/// also with a window that looks at the live values.
///
/// `cargo test --release -p sounder-mdrc --test instrument -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, only useful in a release build"]
fn block_times() {
    flush_denormals();
    for (name, line, routes, watched) in [
        ("plain", "", 0, false),
        ("tables", TABLES, 0, false),
        ("tables and routes", TABLES, 8, false),
        ("tables, routes and a window", TABLES, 8, true),
    ] {
        println!("{name}:");
        measure(line, routes, watched);
    }
}

/// Print the times with the tables of `line` and the first `routes` routes. `watched` writes the
/// live values after each block.
fn measure(line: &str, routes: usize, watched: bool) {
    let block = FRAMES as f64 / f64::from(RATE) * 1e6;
    for chip in [0.0, 1.0] {
        for notes in [0, 1, 6, 8] {
            let mut values: Vec<f64> = PARAMS.iter().map(|p| p.default).collect();
            for (osc, wave) in index::OSC.into_iter().zip([4.0, 6.0, 8.0]) {
                values[osc + index::WAVE] = wave;
            }
            values[index::CHIP] = chip;
            values[index::VOICES] = 7.0;
            values[index::VIBRATO_DEPTH] = 20.0;
            let mut engine = engine_with::<Mdrc>(RATE, &values);
            engine.swap_data(&mut tables(line));
            engine.swap_kit(&mut kit(routes));
            engine.watch(watched);
            let mut live = [0.0; LiveSound::VALUES];
            let mut left = [0.0; FRAMES];
            let mut right = [0.0; FRAMES];
            let transport = TransportInfo::default();
            let mut times = vec![f64::MAX; 1_000];
            // The computer does other work too, so each block counts with the best of five times.
            for _ in 0..5 {
                for (step, best) in times.iter_mut().enumerate() {
                    let start = Instant::now();
                    if step % 48 == 0 {
                        (0..notes).for_each(|note| engine.note_on(40 + 5 * note, 0.8));
                    }
                    if step % 48 == 40 {
                        (0..notes).for_each(|note| engine.note_off(40 + 5 * note));
                    }
                    engine.set_param(index::CUTOFF, 0.3 + (step % 100) as f32 / 200.0);
                    engine.render(&mut left, &mut right, &transport);
                    if watched {
                        engine.live_values(&mut live);
                    }
                    *best = best.min(start.elapsed().as_secs_f64() * 1e6);
                }
            }
            times.sort_by(f64::total_cmp);
            let average = times.iter().sum::<f64>() / times.len() as f64;
            let highest = times[times.len() - 1];
            println!(
                "{} with {notes} notes: average {average:.0} µs ({:.2} %), highest {highest:.0} µs \
                 ({:.2} %)",
                ["6581", "8580"][chip as usize],
                100.0 * average / block,
                100.0 * highest / block,
            );
        }
    }
}
