//! Tests of the notes: the voice modes, the pitch, the hard restart and the same result each time.

use sounder_dsp::TransportInfo;
use sounder_dsp::analysis::{peak, zero_crossing_pitch};
use sounder_synths::note_frequency;
use sounder_synths::testing::{engine_with, render};

use super::*;
use crate::Mdrc;

pub(super) const RATE: f32 = 48_000.0;

/// The step of each voice mode.
pub(super) const POLY: f64 = 0.0;
pub(super) const THREE_NOTES: f64 = 1.0;
pub(super) const MONO: f64 = 2.0;
pub(super) const UNISON: f64 = 3.0;

/// Give the index of a place of oscillator `number`, 1 to 3.
pub(super) const fn osc(number: usize, place: usize) -> usize {
    index::OSC[number - 1] + place
}

/// Make an engine with one triangle that holds, past the filter and with full velocity, and with
/// `changes` (index, value) on top.
pub(super) fn engine(changes: &[(usize, f64)]) -> MdrcEngine {
    let mut values: Vec<f64> = PARAMS.iter().map(|p| p.default).collect();
    let base = [
        (osc(1, index::WAVE), 1.0),
        (osc(1, index::TO_FILTER), 0.0),
        (osc(1, index::SUSTAIN), 15.0),
        (osc(1, index::RELEASE), 0.0),
        (index::VOICE_MODE, POLY),
    ];
    for (at, value) in base.iter().chain(changes) {
        values[*at] = *value;
    }
    engine_with::<Mdrc>(RATE, &values)
}

/// Render the left side.
pub(super) fn play(engine: &mut MdrcEngine, frames: usize) -> Vec<f32> {
    render(engine, frames).0
}

/// Render `frames` frames with a transport.
pub(super) fn render_in(engine: &mut MdrcEngine, frames: usize, transport: &TransportInfo) {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    engine.render(&mut left, &mut right, transport);
}

/// Give the pitch of the next 0.2 s in Hz, after 20 ms for the ramps.
fn pitch(engine: &mut MdrcEngine) -> f32 {
    play(engine, 960);
    zero_crossing_pitch(&play(engine, 9_600), RATE).unwrap_or(0.0)
}

pub(super) fn assert_pitch(engine: &mut MdrcEngine, key: f32, what: &str) {
    let (found, expected) = (pitch(engine), note_frequency(key));
    let cents = 1_200.0 * (found / expected).log2();
    assert!(cents.abs() < 6.0, "{what}: {found} Hz for {expected} Hz");
}

/// Give the first frame with sound.
fn first_sound(samples: &[f32]) -> usize {
    let first = samples.iter().position(|x| x.abs() > 1e-3);
    first.expect("a sound")
}

#[test]
fn poly_gives_each_note_a_chip_and_ends_them() {
    let mut engine = engine(&[]);
    assert!(engine.is_resting());
    for (count, key) in [60, 64, 67].into_iter().enumerate() {
        engine.note_on(key, 1.0);
        play(&mut engine, 960);
        assert_eq!(engine.sounding_chips(), count + 1);
    }
    engine.note_off(64);
    play(&mut engine, 2_400);
    assert_eq!(engine.sounding_chips(), 2);
    engine.note_off(60);
    engine.note_off(67);
    play(&mut engine, 48_000);
    assert!(engine.is_resting());
    assert!(play(&mut engine, 512).iter().all(|x| *x == 0.0));
}

#[test]
fn a_stolen_voice_leaves_no_note_behind() {
    for restart in [0.0, 1.0] {
        let mut engine = engine(&[(index::VOICES, 1.0), (index::HARD_RESTART, restart)]);
        for key in [50, 57, 64, 71] {
            engine.note_on(key, 1.0);
            play(&mut engine, 700);
        }
        play(&mut engine, 2_400);
        assert_eq!(engine.sounding_chips(), 2, "two chips only");
        // The stolen notes end without an effect, the last two end their chips.
        engine.note_off(50);
        engine.note_off(57);
        play(&mut engine, 4_800);
        assert_eq!(engine.sounding_chips(), 2);
        engine.note_off(64);
        play(&mut engine, 4_800);
        assert_eq!(engine.sounding_chips(), 1);
        assert_pitch(&mut engine, 71.0, "the newest note");
        engine.note_off(71);
        play(&mut engine, 48_000);
        assert!(engine.is_resting(), "restart {restart}");
    }
}

#[test]
fn three_notes_share_one_chip_and_the_settings_of_oscillator_1() {
    let mut engine = engine(&[
        (index::VOICE_MODE, THREE_NOTES),
        // Oscillators 2 and 3 have other settings that nobody hears.
        (osc(2, index::WAVE), 8.0),
        (osc(2, index::SEMITONES), 7.0),
    ]);
    engine.note_on(60, 1.0);
    play(&mut engine, 960);
    engine.note_on(72, 1.0);
    engine.note_on(79, 1.0);
    play(&mut engine, 960);
    assert_eq!(engine.sounding_chips(), 1);
    engine.note_off(60);
    engine.note_off(79);
    play(&mut engine, 2_400);
    assert_pitch(&mut engine, 72.0, "the second oscillator");
    // A fourth note takes the place of the oldest one.
    for key in [50, 55, 59] {
        engine.note_on(key, 1.0);
    }
    engine.note_off(50);
    engine.note_off(55);
    play(&mut engine, 2_400);
    assert_pitch(&mut engine, 59.0, "the newest note");
    engine.note_off(59);
    engine.note_off(72);
    play(&mut engine, 48_000);
    assert!(engine.is_resting());
}

#[test]
fn mono_is_legato_and_returns_to_the_held_key() {
    // The level falls to 0: only a new start of the envelope gives sound again.
    let mut engine = engine(&[
        (index::VOICE_MODE, MONO),
        (osc(1, index::DECAY), 4.0),
        (osc(1, index::SUSTAIN), 0.0),
    ]);
    engine.note_on(60, 1.0);
    assert!(peak(&play(&mut engine, 4_800)) > 0.05);
    play(&mut engine, 48_000);
    engine.note_on(67, 1.0);
    assert!(
        peak(&play(&mut engine, 4_800)) < 1e-4,
        "a held key: no new envelope"
    );
    engine.note_off(67);
    engine.note_off(60);
    engine.note_on(67, 1.0);
    assert!(
        peak(&play(&mut engine, 4_800)) > 0.05,
        "no held key: a new envelope"
    );

    engine.set_param(osc(1, index::SUSTAIN), 15.0);
    engine.note_off(67);
    engine.note_on(60, 1.0);
    engine.note_on(67, 1.0);
    assert_pitch(&mut engine, 67.0, "the newest key");
    engine.note_off(67);
    assert_pitch(&mut engine, 60.0, "back to the held key");
    assert_eq!(engine.sounding_chips(), 1);
}

#[test]
fn unison_plays_one_note_on_all_chips_with_detune_and_width() {
    let mut wide = engine(&[
        (index::VOICE_MODE, UNISON),
        (index::VOICES, 4.0),
        (index::UNISON_DETUNE, 20.0),
        (index::WIDTH, 1.0),
    ]);
    wide.note_on(60, 1.0);
    let (left, right) = render(&mut wide, 24_000);
    assert_eq!(wide.sounding_chips(), 5);
    assert!(left.iter().zip(&right).any(|(l, r)| (l - r).abs() > 0.05));
    // The chips have the places 0, -0.5, 0.5, -1 and 1: the first one is in tune.
    let places: Vec<f32> = (0..5)
        .map(|chip| wide.players[chip].lead_start().spread)
        .collect();
    assert_eq!(places, [0.0, -0.5, 0.5, -1.0, 1.0]);
    // One key for all: the second key takes all chips.
    wide.note_on(67, 1.0);
    play(&mut wide, 4_800);
    assert_eq!(wide.sounding_chips(), 5);
    assert!(wide.players[..5].iter().all(|p| p.notes[0].pitch() == 67.0));

    let mut narrow = engine(&[(index::VOICE_MODE, UNISON), (index::WIDTH, 0.0)]);
    narrow.note_on(60, 1.0);
    let (left, right) = render(&mut narrow, 4_800);
    assert!(left.iter().zip(&right).all(|(l, r)| (l - r).abs() < 1e-6));
}

#[test]
fn a_change_of_the_mode_ends_the_notes() {
    let mut engine = engine(&[(index::UNISON_DETUNE, 0.0)]);
    for (from, to) in [(0.0, 1.0), (1.0, 2.0), (2.0, 3.0), (3.0, 1.0), (1.0, 0.0)] {
        engine.set_param(index::VOICE_MODE, from);
        for key in [60, 64, 67, 71] {
            engine.note_on(key, 1.0);
        }
        play(&mut engine, 700);
        engine.set_param(index::VOICE_MODE, to);
        // The new mode plays while the old notes end.
        engine.note_on(72, 1.0);
        play(&mut engine, 9_600);
        assert_pitch(&mut engine, 72.0, &format!("{from} to {to}"));
        engine.note_off(72);
        play(&mut engine, 48_000);
        assert!(engine.is_resting(), "{from} to {to}");
        // The old keys come up later: nothing happens.
        for key in [60, 64, 67, 71] {
            engine.note_off(key);
        }
    }
    // All eight chips play in the unison, also right after a mode with one chip.
    engine.set_param(index::VOICE_MODE, 1.0);
    engine.set_param(index::VOICES, 7.0);
    engine.set_param(index::VOICE_MODE, 3.0);
    engine.note_on(60, 1.0);
    play(&mut engine, 960);
    assert_eq!(engine.sounding_chips(), 8);
}

#[test]
fn glide_moves_the_pitch_in_its_time() {
    let mut engine = engine(&[(index::VOICE_MODE, MONO), (index::GLIDE, 0.5)]);
    engine.note_on(60, 1.0);
    assert_pitch(&mut engine, 60.0, "the first note does not glide");
    engine.note_on(72, 1.0);
    play(&mut engine, 12_000);
    let middle = engine.players[0].notes[0].pitch();
    assert!((middle - 66.0).abs() < 0.2, "{middle}");
    play(&mut engine, 12_100);
    assert_pitch(&mut engine, 72.0, "after the glide");
}

#[test]
fn pitch_settings_bend_and_key_follow() {
    let mut moved = engine(&[
        (osc(1, index::SEMITONES), 7.0),
        (osc(1, index::FINE), 50.0),
        (index::BEND_RANGE, 12.0),
    ]);
    moved.note_on(60, 1.0);
    assert_pitch(&mut moved, 67.5, "semitones and cents");
    moved.set_expression(&Expression {
        bend: -1.0,
        ..Expression::default()
    });
    assert_pitch(&mut moved, 55.5, "the bend");

    let mut fixed = engine(&[(osc(1, index::KEY_FOLLOW), 0.0)]);
    fixed.note_on(90, 1.0);
    assert_pitch(&mut fixed, 48.0, "the fixed key C3");
}

#[test]
fn a_note_above_the_chip_plays_octaves_lower() {
    // The highest register of PAL is 3848 Hz: B7 (107) is 3951 Hz, A#7 is 3729 Hz.
    for (key, plays) in [(106, 106.0), (107, 95.0), (127, 103.0)] {
        let mut engine = engine(&[]);
        engine.note_on(key, 1.0);
        assert_pitch(&mut engine, plays, &format!("key {key}"));
    }
    // NTSC goes up to 3995 Hz.
    let mut engine = engine(&[(index::CLOCK, 1.0)]);
    engine.note_on(107, 1.0);
    assert_pitch(&mut engine, 107.0, "key 107 with NTSC");
}

#[test]
fn the_vibrato_starts_after_its_delay_and_the_wheel_adds_depth() {
    /// Give the lowest and the highest register from `from` to `to` seconds.
    fn span(engine: &mut MdrcEngine, frames: usize) -> (u16, u16) {
        let mut span = (u16::MAX, 0);
        for _ in 0..frames / 64 {
            play(engine, 64);
            let common = engine.common();
            let register = engine.players[0].voice(0, &common).frequency;
            span = (span.0.min(register), span.1.max(register));
        }
        span
    }
    let cents = |(low, high): (u16, u16)| 1_200.0 * (f64::from(high) / f64::from(low)).log2();
    let mut engine = engine(&[
        (index::VIBRATO_DEPTH, 50.0),
        (index::VIBRATO_DELAY, 0.25),
        (index::VIBRATO_RATE, 5.0),
        (index::WHEEL_VIBRATO, 100.0),
    ]);
    engine.note_on(60, 1.0);
    assert_eq!(cents(span(&mut engine, 11_904)), 0.0, "before the delay");
    let deep = cents(span(&mut engine, 24_000));
    assert!((deep - 100.0).abs() < 4.0, "50 cents up and down: {deep}");
    engine.set_expression(&Expression {
        modulation: 1.0,
        ..Expression::default()
    });
    let deeper = cents(span(&mut engine, 24_000));
    assert!((deeper - 300.0).abs() < 8.0, "150 cents: {deeper}");
}

#[test]
fn velocity_moves_the_level_and_the_cutoff() {
    let level = |velocity: f32, amount: f64| {
        let mut engine = engine(&[(index::VELOCITY_LEVEL, amount)]);
        engine.note_on(60, velocity);
        play(&mut engine, 4_800);
        peak(&play(&mut engine, 4_800))
    };
    assert!((level(0.5, 1.0) / level(1.0, 1.0) - 0.5).abs() < 0.01);
    assert!((level(0.5, 0.0) / level(1.0, 0.0) - 1.0).abs() < 0.01);
    assert!((level(0.5, 0.5) / level(1.0, 0.5) - 0.75).abs() < 0.01);

    let cutoff = |key: u8, velocity: f32, changes: &[(usize, f64)]| {
        let mut engine = engine(changes);
        engine.note_on(key, velocity);
        let common = engine.common();
        engine.players[0].output(&common, true, true).cutoff
    };
    let half = (index::CUTOFF, 0.5);
    let velocity = (index::VELOCITY_CUTOFF, -0.5);
    assert_eq!(cutoff(60, 1.0, &[half]), 1_024);
    assert_eq!(cutoff(60, 0.5, &[half, velocity]), 512);
    assert_eq!(cutoff(60, 1.0, &[half, velocity]), 0);
    let track = (index::KEY_TRACK, 1.0);
    assert_eq!(cutoff(48, 1.0, &[half, track]), 512);
    assert_eq!(cutoff(72, 1.0, &[half, track]), 2_047);
}

#[test]
fn the_hard_restart_delays_a_note_by_whole_frames() {
    // The fractions of the rate converter differ, so one frame of difference is allowed.
    let start = |changes: &[(usize, f64)]| {
        let mut engine = engine(changes);
        play(&mut engine, 1_000);
        engine.note_on(60, 1.0);
        first_sound(&play(&mut engine, 12_000))
    };
    let plain = start(&[]);
    assert!(plain < 60, "no delay without the restart: {plain}");
    for (clock, restart, delay) in [
        (0.0, 1.0, 960),
        (0.0, 2.0, 1_920),
        (1.0, 1.0, 800),
        (3.0, 1.0, 240),
        // A 1/16 note at 120 BPM.
        (4.0, 1.0, 6_000),
    ] {
        let late = start(&[(index::FRAME_CLOCK, clock), (index::HARD_RESTART, restart)]);
        assert!(late.abs_diff(plain + delay) <= 1, "{late} for {delay}");
    }
}

#[test]
fn the_hard_restart_fires_at_the_exact_frame() {
    let mut engine = engine(&[(index::HARD_RESTART, 1.0), (index::VOICES, 0.0)]);
    engine.note_on(60, 1.0);
    play(&mut engine, 2_000);
    // A second note on the same chip: the old one closes fast, the new one waits 960 frames.
    engine.note_on(72, 1.0);
    let gate = |engine: &MdrcEngine| engine.players[0].notes[0].gate();
    play(&mut engine, 959);
    assert!(!gate(&engine));
    assert_eq!(engine.sounding_chips(), 0, "the envelope closed in time");
    play(&mut engine, 1);
    assert!(gate(&engine));
    // The end has the same delay, so the note keeps its length.
    engine.note_off(72);
    play(&mut engine, 959);
    assert!(gate(&engine));
    play(&mut engine, 1);
    assert!(!gate(&engine));
}

#[test]
fn a_note_shorter_than_the_hard_restart_still_plays_and_ends() {
    for length in [0, 1, 300, 960] {
        for mode in [POLY, THREE_NOTES, MONO, UNISON] {
            let mut engine = engine(&[(index::HARD_RESTART, 1.0), (index::VOICE_MODE, mode)]);
            engine.note_on(60, 1.0);
            let mut sound = play(&mut engine, length);
            engine.note_off(60);
            sound.extend(play(&mut engine, 48_000));
            assert!(peak(&sound) > 1e-4, "{length} frames, mode {mode}");
            assert!(engine.is_resting(), "{length} frames, mode {mode}");
        }
    }
}

#[test]
fn a_legato_key_changes_a_note_that_waits() {
    let mut engine = engine(&[(index::HARD_RESTART, 2.0), (index::VOICE_MODE, MONO)]);
    engine.note_on(60, 1.0);
    play(&mut engine, 500);
    engine.note_on(67, 1.0);
    play(&mut engine, 2_000);
    assert_pitch(&mut engine, 67.0, "the newer key");
    engine.note_off(67);
    assert_pitch(&mut engine, 60.0, "the held key");
    engine.note_off(60);
    play(&mut engine, 48_000);
    assert!(engine.is_resting());
}

#[test]
fn the_envelope_fault_makes_a_fast_note_late() {
    // A long release leaves the rate counter high: the next short attack waits for its end.
    let start = |fault: f64| {
        let mut engine = engine(&[
            (index::ENVELOPE_FAULT, fault),
            (index::VOICES, 0.0),
            (osc(1, index::RELEASE), 15.0),
            (osc(1, index::SUSTAIN), 0.0),
            (osc(1, index::DECAY), 0.0),
        ]);
        engine.note_on(60, 1.0);
        play(&mut engine, 2_400);
        engine.note_off(60);
        play(&mut engine, 1_200);
        engine.note_on(60, 1.0);
        first_sound(&play(&mut engine, 4_800))
    };
    let (plain, late) = (start(0.0), start(1.0));
    assert!(plain < 60, "{plain}");
    assert!(late > 200 && late < 1_700, "{late}");
}

/// Play a phrase that uses all parts and give both sides. The blocks have `block` frames.
fn phrase(mode: f64, restart: f64, block: usize) -> Vec<u32> {
    let engine = engine(&[
        (index::VOICE_MODE, mode),
        (index::HARD_RESTART, restart),
        (index::GLIDE, 0.03),
        (index::VIBRATO_DEPTH, 30.0),
        (index::VIBRATO_DELAY, 0.02),
        (osc(1, index::TO_FILTER), 1.0),
        (osc(2, index::WAVE), 6.0),
        (osc(2, index::SYNC), 1.0),
        (osc(3, index::WAVE), 8.0),
        (osc(3, index::RELEASE), 3.0),
        (index::NOISE_FLOOR, 0.2),
    ]);
    play_phrase(engine, block)
}

/// Play 40 notes and changes with `engine` in blocks of `block` frames. Give the bits of both sides.
pub(super) fn play_phrase(mut engine: MdrcEngine, block: usize) -> Vec<u32> {
    let mut out = Vec::new();
    // The song plays: the transport moves.
    let mut transport = TransportInfo {
        playing: true,
        beats_per_frame: 120.0 / 60.0 / f64::from(RATE),
        ..TransportInfo::default()
    };
    for event in 0..40_usize {
        match event % 5 {
            0 | 1 => engine.note_on(40 + (event * 7 % 40) as u8, 0.4 + 0.01 * event as f32),
            2 => engine.set_param(index::CUTOFF, 0.02 * event as f32),
            3 => engine.note_off(40 + ((event - 3) * 7 % 40) as u8),
            _ => engine.set_expression(&Expression {
                bend: 0.04 * event as f32 - 1.0,
                modulation: 0.5,
                ..Expression::default()
            }),
        }
        match event {
            9 => engine.set_param(index::LEVEL, -9.0),
            14 => engine.set_param(osc(1, index::PULSE_WIDTH), 0.2),
            21 => engine.set_param(index::VOLUME, 9.0),
            27 => engine.set_param(index::CHIP, 1.0),
            33 => engine.set_param(index::CLOCK, 1.0),
            _ => {}
        }
        let frames = 333 + 97 * event;
        let mut left = vec![0.0; frames];
        let mut right = vec![0.0; frames];
        for (left, right) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
            engine.render(left, right, &transport);
            transport = transport.advanced(left.len() as u32);
        }
        out.extend(left.into_iter().chain(right).map(f32::to_bits));
    }
    out
}

#[test]
fn the_block_size_and_the_run_do_not_change_a_bit() {
    for (mode, restart) in [
        (POLY, 0.0),
        (POLY, 2.0),
        (THREE_NOTES, 0.0),
        (MONO, 1.0),
        (UNISON, 0.0),
    ] {
        let whole = phrase(mode, restart, 512);
        assert!(whole.iter().any(|x| *x != 0));
        assert!(phrase(mode, restart, 512) == whole, "mode {mode}: two runs");
        for block in [1, 7, 64] {
            let same = phrase(mode, restart, block) == whole;
            assert!(same, "mode {mode}, restart {restart}, block {block}");
        }
    }
}

#[test]
fn each_note_on_a_silent_chip_is_the_same() {
    // Ring modulation and noise depend on the start of the phases and of the noise.
    let mut engine = engine(&[
        (osc(1, index::RING), 1.0),
        (osc(3, index::SEMITONES), 5.0),
        (osc(2, index::WAVE), 8.0),
        (index::VOICE_MODE, MONO),
    ]);
    // The rate converter and the control blocks start at the same place each 24,000 frames.
    let notes = [(); 2].map(|()| {
        engine.note_on(60, 1.0);
        let mut sound = play(&mut engine, 6_000);
        engine.note_off(60);
        sound.extend(play(&mut engine, 48_000 - 6_000));
        assert!(engine.is_resting());
        sound
    });
    let largest = notes[1]
        .iter()
        .zip(&notes[0])
        .fold(0.0_f32, |largest, (b, a)| largest.max((b - a).abs()));
    assert!(largest < 0.03, "{largest}");
}

#[test]
fn the_same_value_again_does_not_start_a_ramp_again() {
    // A new graph sets all values again, also in the middle of a ramp.
    let run = |again: bool| {
        let mut engine = engine(&[]);
        engine.note_on(60, 1.0);
        play(&mut engine, 2_000);
        engine.set_param(index::LEVEL, -20.0);
        engine.set_param(index::CUTOFF, 0.1);
        let mut out = play(&mut engine, 300);
        if again {
            for at in 0..PARAM_COUNT {
                let value = engine.values[at];
                engine.set_param(at, value);
            }
        }
        out.extend(play(&mut engine, 3_000));
        out
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn a_volume_change_clicks_like_one_chip() {
    // Give the highest sample after a volume change without a note, and with `notes` notes before.
    let click = |notes: u8, clicks: f64| {
        let mut engine = engine(&[(index::VOLUME_CLICKS, clicks)]);
        for key in 0..notes {
            engine.note_on(60 + key, 1.0);
        }
        play(&mut engine, 2_400);
        for key in 0..notes {
            engine.note_off(60 + key);
        }
        play(&mut engine, 48_000);
        assert!(engine.is_resting());
        engine.set_param(index::VOLUME, 0.0);
        peak(&play(&mut engine, 4_800))
    };
    let one = click(0, 1.0);
    assert!((0.05..0.3).contains(&one), "{one}");
    assert!((click(6, 1.0) - one).abs() < 1e-3);
    assert_eq!(click(6, 0.0), 0.0);
}

#[test]
fn a_first_volume_makes_no_click() {
    let mut engine = engine(&[(index::VOLUME, 3.0)]);
    assert_eq!(peak(&play(&mut engine, 4_800)), 0.0);
}

#[test]
fn a_clock_change_in_a_note_keeps_the_pitch_and_does_not_click() {
    let mut engine = engine(&[]);
    engine.note_on(60, 1.0);
    let before = play(&mut engine, 9_600);
    let steepest = |samples: &[f32]| {
        let steps = samples.windows(2).map(|x| (x[1] - x[0]).abs());
        steps.fold(0.0_f32, f32::max)
    };
    let usual = steepest(&before[4_800..]);
    engine.set_param(index::CLOCK, 1.0);
    let after = steepest(&play(&mut engine, 960));
    assert!(after < 1.5 * usual, "{after} for {usual}");
    assert_pitch(&mut engine, 60.0, "NTSC");
}

#[test]
fn the_noise_floor_sounds_like_one_chip_and_stops_with_its_knob() {
    let mut engine = engine(&[(index::NOISE_FLOOR, 1.0)]);
    let noise = peak(&play(&mut engine, 9_600));
    assert!((1e-4..0.01).contains(&noise), "{noise}");
    let resting = engine.bank.chips().iter().filter(|c| c.is_resting());
    assert_eq!(resting.count(), CHIPS - 1);
    engine.set_param(index::NOISE_FLOOR, 0.0);
    play(&mut engine, 48_000);
    assert!(engine.is_resting());
}

#[test]
fn the_highest_resonance_stays_below_full_scale_at_the_default_level() {
    for chip in [0.0, 1.0] {
        let mut engine = engine(&[
            (index::CHIP, chip),
            (index::RESONANCE, 1.0),
            (index::LOW_PASS, 0.0),
            (index::HIGH_PASS, 1.0),
            (osc(1, index::WAVE), 4.0),
            (osc(1, index::TO_FILTER), 1.0),
            (osc(2, index::WAVE), 4.0),
            (osc(3, index::WAVE), 4.0),
        ]);
        engine.note_on(60, 1.0);
        let mut highest = 0.0_f32;
        for step in 0..200 {
            engine.set_param(index::CUTOFF, step as f32 / 200.0);
            highest = highest.max(peak(&play(&mut engine, 480)));
        }
        assert!(highest > 0.3 && highest < 1.1, "{highest}");
    }
}

#[test]
fn a_reset_is_silent_and_starts_as_a_new_engine() {
    let changes = [(index::ENVELOPE_FAULT, 1.0), (index::CHIP, 1.0)];
    let mut used = engine(&changes);
    used.note_on(60, 1.0);
    used.note_on(64, 1.0);
    play(&mut used, 5_000);
    used.reset();
    assert!(used.is_resting());
    let mut new = engine(&changes);
    for engine in [&mut used, &mut new] {
        play(engine, 640);
        engine.note_on(50, 0.7);
    }
    assert_eq!(play(&mut used, 9_600), play(&mut new, 9_600));
}
