//! Tests of the engine of Supernova that read its private state.

use sounder_dsp::analysis::peak;
use sounder_dsp::lfo::LfoShape;
use sounder_dsp::synth2::INSERT_TYPE;
use sounder_modkit::Source;
use sounder_synths::testing::{engine_with, render};

use super::*;
use crate::Supernova;
use crate::tests::{playing, values};

/// The sample rate of the tests.
const RATE: f32 = 48_000.0;

/// Render 40 blocks of 512 frames with three notes, the third one ends in
/// block 20. `slice_frames` is the slice of the voice loop.
fn render_slices(
    settings: &[f64],
    kit: &sounder_modkit::ModPatch,
    slice_frames: usize,
) -> Vec<f32> {
    let mut engine = engine_with::<Supernova>(RATE, settings);
    engine.slice_frames = slice_frames;
    engine.swap_kit(&mut sounder_modkit::Kit::new(kit));
    for (key, velocity) in [(48, 1.0), (55, 0.7), (64, 0.4)] {
        engine.note_on(key, velocity);
    }
    let (mut l, mut r) = (vec![0.0; 512], vec![0.0; 512]);
    let mut out = Vec::new();
    for block in 0..40 {
        if block == 20 {
            engine.note_off(64);
        }
        engine.render(&mut l, &mut r, &playing(0.0).advanced(block * 512));
        out.extend_from_slice(&l);
        out.extend_from_slice(&r);
    }
    out
}

#[test]
fn the_voice_loop_gives_the_samples_of_a_frame_loop() {
    use sounder_modkit::{LfoDef, ModPatch, Route};

    let kit = ModPatch {
        routes: vec![Route::new(Source::Lfo(2), index::CUTOFF as u16, 0.3)],
        lfos: vec![LfoDef::default()],
        ..ModPatch::default()
    };
    let shared = [
        (index::UNISON, 3.0),
        (index::LFO1_PITCH, 0.3),
        (index::PITCH_ENV_DEPTH, 2.0),
        (index::BALANCE, 0.3),
        (index::CROSS_MOD, 0.2),
        (index::TABLE_MIX, 0.5),
        (index::insert(0, INSERT_TYPE), 4.0),
        (index::CHORUS_MIX, 0.5),
    ];
    let arp = [(index::ARP_MODE, 1.0), (index::ARP_RATE, 3.0)];
    let noise = [(index::OSC1_WAVE, 3.0), (index::OSC1_CTRL1, 0.4)];
    let saw = [(index::OSC1_WAVE, 5.0), (index::OSC1_CTRL1, 0.4)];
    for (name, changes) in [
        ("poly", &[][..]),
        ("arpeggiator", &arp[..]),
        ("noise", &noise[..]),
        ("saw", &saw[..]),
    ] {
        let mut list = shared.to_vec();
        list.extend_from_slice(changes);
        let settings = values(&list);
        let slices = render_slices(&settings, &kit, CONTROL_FRAMES);
        let frames = render_slices(&settings, &kit, 1);
        assert!(peak(&slices) > 0.05, "{name}");
        // Exact: each frame adds the voices in the same order.
        assert!(slices == frames, "{name}");
    }
}

#[test]
fn the_lfo_runs_on_without_a_voice() {
    let mut engine = engine_with::<Supernova>(RATE, &[]);
    let mut lfo = engine.lfo1;
    let (out, _) = render(&mut engine, 30_000);
    assert!(out.iter().all(|x| *x == 0.0));
    for _ in 0..30_000 {
        lfo.next_value(
            LfoShape::Sine,
            engine.values[index::LFO1_RATE],
            None,
            &TransportInfo::default(),
            RATE,
        );
    }
    // The phase and the random state are the same to the bit.
    assert_eq!(format!("{:?}", engine.lfo1), format!("{lfo:?}"));
}
