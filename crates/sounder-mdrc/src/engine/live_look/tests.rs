//! Tests of the live values of the engine.

use sounder_dsp::TransportInfo;
use sounder_synths::SynthEngine;
use sounder_synths::testing::render;

use super::super::tests::{MONO, engine, osc};
use super::*;
use crate::{LiveSound, decode_frame_tables, index};

/// Render `frames` and give the live values after them.
fn look(engine: &mut MdrcEngine, frames: usize) -> LiveSound {
    render(engine, frames);
    let mut values = vec![0.0; LiveSound::VALUES];
    engine.live_values(&mut values);
    LiveSound::from_values(&values).unwrap()
}

#[test]
fn a_note_gives_its_waves_its_levels_and_its_chip() {
    let mut engine = engine(&[(osc(2, index::WAVE), 2.0), (index::CUTOFF, 0.5)]);
    engine.watch(true);
    assert!(!look(&mut engine, 480).is_sounding());
    engine.note_on(57, 1.0);
    let live = look(&mut engine, 4_800);
    assert_eq!(live.sounding, [true, true, false, true]);
    let peak = live.scopes[0].iter().fold(0.0_f32, |p, x| p.max(x.abs()));
    assert!(peak > 0.8, "{peak}");
    assert!(live.envelopes[0] > 0.9 && live.envelopes[2] == 0.0);
    assert_eq!(live.chips.iter().filter(|level| **level > 0.0).count(), 1);
    let hz = crate::Version::Mos6581.cutoff_hz(1_024, 0.0) as f32;
    assert!(
        (live.cutoff / hz - 1.0).abs() < 0.01,
        "{} {hz}",
        live.cutoff
    );
    assert_eq!(live.steps, [None; 4]);
    engine.note_on(64, 1.0);
    engine.note_on(69, 1.0);
    let live = look(&mut engine, 4_800);
    assert_eq!(live.chips.iter().filter(|level| **level > 0.0).count(), 3);
    // The newest note ends: the window shows a chip that still sounds.
    engine.note_off(69);
    let live = look(&mut engine, 48_000);
    assert!(live.sounding[0] && live.envelopes[0] > 0.5);
    engine.note_off(57);
    engine.note_off(64);
    let live = look(&mut engine, 96_000);
    assert!(!live.is_sounding());
    assert_eq!(live.sounding, [false; SCOPES]);
}

#[test]
fn the_steps_and_the_cutoff_follow_the_tables() {
    let mut engine = engine(&[(index::VOICE_MODE, MONO)]);
    let line = "frametables 1 pitch:o7,s1,l0,r-:+0,+4,+7 cutoff:s1,l-,r-:=2000,=100";
    engine.swap_data(&mut (Box::new(decode_frame_tables(line)) as Box<dyn std::any::Any + Send>));
    engine.watch(true);
    engine.note_on(60, 1.0);
    // A frame of 50 Hz has 960 frames.
    let live = look(&mut engine, 480);
    assert_eq!(live.steps, [None, Some(0), None, Some(0)]);
    let high = live.cutoff;
    let live = look(&mut engine, 960);
    assert_eq!(live.steps, [None, Some(1), None, Some(1)]);
    assert!(live.cutoff < high / 4.0);
    let live = look(&mut engine, 1_920);
    assert_eq!(live.steps, [None, Some(0), None, Some(1)]);
}

/// The window reads only: each sample keeps its bits.
#[test]
fn the_sound_with_a_window_has_the_same_bits() {
    let changes = [
        (osc(2, index::WAVE), 8.0),
        (osc(3, index::WAVE), 5.0),
        (osc(3, index::RING), 1.0),
        (osc(1, index::SYNC), 1.0),
        (osc(2, index::TO_FILTER), 1.0),
        (index::NOISE_FLOOR, 0.3),
    ];
    let play = |watched: bool| {
        let mut engine = engine(&changes);
        let line = "frametables 1 wave:o1,s1,l0,r-:N,TP,S pulse:o7,s1,l0,r-:=100,+90*20";
        let mut tables = Box::new(decode_frame_tables(line)) as Box<dyn std::any::Any + Send>;
        engine.swap_data(&mut tables);
        let mut values = vec![0.0; LiveSound::VALUES];
        let mut all = Vec::new();
        for block in 0..300_usize {
            if block % 40 == 0 {
                engine.watch(watched);
            }
            if block % 20 == 0 {
                engine.note_on(30 + (block / 5) as u8, 0.9);
            }
            if block % 20 == 15 {
                engine.note_off(30 + (block / 20 * 4) as u8);
            }
            let mut sides = [[0.0; 100]; 2];
            let [left, right] = &mut sides;
            engine.render(left, right, &TransportInfo::default());
            if watched {
                engine.live_values(&mut values);
            }
            all.extend(sides.as_flattened().iter().map(|x| x.to_bits()));
        }
        all
    };
    let plain = play(false);
    assert!(plain.iter().any(|bits| *bits != 0));
    assert!(plain == play(true));
}
