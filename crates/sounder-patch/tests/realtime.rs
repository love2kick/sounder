//! Real-time safety: the Core interpreter, the patch engine and the swap
//! of a new program must not allocate or free memory.
//!
//! The check runs only in debug builds: the feature `disable_release` of
//! `assert_no_alloc` removes it from release builds.
#![cfg(debug_assertions)]

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_dsp::{Device, Instrument};
use sounder_patch::BLOCK;
use sounder_patch::core::{CoreProgram, CoreState, CoreVm};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn the_interpreter_runs_without_allocation() {
    let program = CoreProgram::compile(
        "in x; param fb = 0.5; out y; state s; delay d[0.1];
         s = s + (x - s) * 0.2;
         y = tanh(s + d.read(480.5) * fb) + noise() * 0.01;
         d.write(y);",
    )
    .unwrap();
    let mut state = CoreState::new(&program, 48_000.0);
    let mut vm = CoreVm::new(&program, 48_000.0);
    let input = [0.25; BLOCK];
    let mut out = [0.0; BLOCK];
    assert_no_alloc(|| {
        for n in [BLOCK, 1, 17, BLOCK] {
            vm.run(&program, &mut state, &[&input], &[0.7], &mut out, n);
        }
        state.reset();
    });
    assert!(out.iter().all(|v| v.is_finite()));
}

/// Play notes and controllers through an instrument with `render_block`.
fn play(synth: &mut sounder_patch::PatchSynth, out: &mut [(f32, f32)]) {
    for (frame, value) in (0..out.len()).zip(0_u16..) {
        if frame % 97 == 0 {
            synth.note_on(40 + (frame % 24) as u8, 100);
        }
        if frame % 131 == 0 {
            synth.note_off(40 + ((frame + 5) % 24) as u8);
            synth.control(sounder_core::midi::ControlKind::Cc(1), value % 128);
        }
        synth.next_frame();
    }
    synth.render_block(out);
}

#[test]
fn the_patch_engine_and_the_swap_run_without_allocation() {
    use sounder_patch::{PatchEffect, PatchSynth, factory, library::KNOBS};
    let patch = factory::subtractive();
    let mut synth = PatchSynth::new(&patch, 48_000.0, &[0.5; KNOBS]);
    let mut values = patch.clone();
    values.graph.modules[5].params[1] = 7.0;
    let mut same = PatchSynth::new(&values, 48_000.0, &[0.5; KNOBS]);
    let mut other = patch.clone();
    other.graph.cables.pop();
    let mut new = PatchSynth::new(&other, 48_000.0, &[0.5; KNOBS]);
    let mut effect = PatchEffect::new(&factory::dub_delay(), 48_000.0, &[0.5; KNOBS]);
    let mut fresh_effect = PatchEffect::new(&factory::dub_delay(), 48_000.0, &[0.7; KNOBS]);
    let mut out = vec![(0.0, 0.0); 512];
    let mut frames = vec![(0.25, -0.25); 512];
    assert_no_alloc(|| {
        for round in 0..20 {
            play(&mut synth, &mut out);
            synth.set_param(round % KNOBS, 0.3);
            match round {
                5 => synth.take_from(&mut same),
                9 => synth.take_from(&mut new),
                _ => {}
            }
            effect.process_frames(&mut frames);
            if round == 3 {
                effect.take_from(&mut fresh_effect);
            }
        }
        synth.release_all();
        play(&mut synth, &mut out);
    });
    assert!(out.iter().all(|f| f.0.is_finite()));
}

#[test]
fn the_new_factory_patches_and_the_probes_run_without_allocation() {
    use sounder_patch::runtime::Extras;
    use sounder_patch::{PatchEffect, PatchSynth, factory, library::KNOBS};
    use std::sync::Arc;
    let tone: Vec<f32> = (0..24_000).map(|i| (i as f32 * 0.03).sin()).collect();
    let mut extras = Extras {
        probes: Some(Arc::new(sounder_patch::probe::Probes::default())),
        ..Extras::default()
    };
    extras.samples[0] = Some(Arc::new(sounder_core::buffer::AudioBuffer::new(
        48_000,
        vec![tone],
    )));
    let mut synths: Vec<PatchSynth> = [
        factory::fm_keys(),
        factory::granular(),
        factory::step_drums(),
    ]
    .iter()
    .map(|patch| PatchSynth::with_extras(patch, 48_000.0, &[0.5; KNOBS], &extras))
    .collect();
    let mut effect =
        PatchEffect::with_extras(&factory::spectral(), 48_000.0, &[0.5; KNOBS], &extras);
    let mut out = vec![(0.0, 0.0); 512];
    let mut frames: Vec<(f32, f32)> = (0..512).map(|i| ((i as f32 * 0.1).sin(), 0.0)).collect();
    assert_no_alloc(|| {
        for _ in 0..12 {
            for synth in &mut synths {
                play(synth, &mut out);
            }
            effect.process_frames(&mut frames);
        }
    });
    assert!(out.iter().all(|f| f.0.is_finite()));
    assert!(frames.iter().all(|f| f.0.is_finite()));
    assert!(extras.probes.unwrap().value(0).is_some());
}
