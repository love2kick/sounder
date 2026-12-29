//! The instrument on the audio thread: no allocation, and its time for a block.

use std::time::Instant;

use assert_no_alloc::assert_no_alloc;
use sounder_core::denormal::flush_denormals;
use sounder_dsp::TransportInfo;
use sounder_mdrc::{Mdrc, PARAM_COUNT, PARAMS, index};
use sounder_synths::testing::engine_with;
use sounder_synths::{Expression, SynthEngine};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const RATE: f32 = 48_000.0;
const FRAMES: usize = 512;

#[test]
fn notes_and_all_parameters_run_without_allocation() {
    let mut engine = engine_with::<Mdrc>(RATE, &[]);
    let mut left = [0.0; FRAMES];
    let mut right = [0.0; FRAMES];
    let transport = TransportInfo::default();
    let mut peak = 0.0_f32;
    assert_no_alloc(|| {
        for event in 0..600_usize {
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
            peak = left.iter().fold(peak, |peak, x| peak.max(x.abs()));
            engine.note_off(30 + (event * 11 % 90) as u8);
            if event % 100 == 99 {
                engine.reset();
            }
        }
    });
    assert!(peak > 0.05 && peak.is_finite());
}

/// Measure the time of each block of 512 frames with a chord of 1, 6 and 8 notes.
///
/// `cargo test --release -p sounder-mdrc --test instrument -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, only useful in a release build"]
fn block_times() {
    flush_denormals();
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
