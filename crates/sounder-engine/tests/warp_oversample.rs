//! Real-time safety of the oversampled warps of the synth: a note start, a
//! move of the switch, a steal and a glide must not allocate or free memory.
//!
//! The check runs only in debug builds, as in `realtime_safety.rs`.
#![cfg(debug_assertions)]

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_core::route::{Link, Node, RoutePatch};
use sounder_dsp::device::Device;
use sounder_dsp::instrument::Instrument;
use sounder_dsp::param::defaults;
use sounder_dsp::synth2::*;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

/// Play notes with moves of the switch and give the highest sample.
fn play(synth: &mut Synth2) -> f32 {
    let mut out = [(0.0, 0.0); 64];
    let mut highest = 0.0_f32;
    for step in 0..60_u8 {
        assert_no_alloc(|| {
            if step % 10 == 5 {
                synth.set_param(WARP_OVERSAMPLE, f32::from(step / 10 % 2));
            }
            if step == 30 {
                synth.set_param(VOICE_MODE, 2.0);
            }
            synth.note_on(40 + step, 100);
            synth.next_frames(&mut out);
            synth.note_off(38 + step);
            synth.next_frames(&mut out);
        });
        for (left, right) in out {
            assert!(left.is_finite() && right.is_finite());
            highest = highest.max(left.abs());
        }
    }
    highest
}

#[test]
fn the_oversampled_warps_do_not_allocate() {
    let mut values = defaults(&PARAMS);
    values[WARP_OVERSAMPLE] = 1.0;
    values[POLYPHONY] = 4.0;
    values[UNISON_VOICES] = 15.0;
    values[HARD_SYNC] = 1.0;
    values[FM] = 0.3;
    values[SUB_LEVEL] = 0.5;
    values[GLIDE] = 1.0;
    values[osc_param(2, LEVEL)] = 0.5;
    // PWM, Mirror and Phase dist with an FM, an AM and an RM of the oscillators and the noise.
    for (osc, corner, other, source) in [
        (0, 4.0, 11.0, 1.0),
        (1, 8.0, 12.0, 0.0),
        (2, 14.0, 13.0, 3.0),
    ] {
        values[warp_param(osc, WARP1_MODE)] = corner;
        values[warp_param(osc, WARP1_AMOUNT)] = 0.5;
        values[warp_param(osc, WARP2_MODE)] = other;
        values[warp_param(osc, WARP2_AMOUNT)] = 0.3;
        values[warp_param(osc, WARP_SOURCE)] = source;
    }
    let (mods, waves) = (Default::default(), Default::default());
    let mut fixed = Synth2::with_patch(48_000.0, &values, &mods, &waves);
    assert!(play(&mut fixed) > 0.01);
    // A drawn route with phase links from an oscillator, the sub and a filter.
    let link = |from, to| Link {
        level: 0.5,
        ..Link::new(from, to)
    };
    let route = RoutePatch {
        links: vec![
            link(Node::Osc(0), Node::Osc(1)),
            link(Node::Sub, Node::Osc(2)),
            link(Node::Filter(0), Node::Osc(0)),
            link(Node::Osc(1), Node::Filter(0)),
            link(Node::Osc(2), Node::Filter(0)),
            link(Node::Filter(0), Node::Out),
        ],
        ..RoutePatch::default()
    };
    let mut routed = Synth2::with_route(48_000.0, &values, &mods, &waves, &route);
    assert!(play(&mut routed) > 0.01);
}
