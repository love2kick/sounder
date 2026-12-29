//! Tests of the frame tables in the engine: the exact frame of each step and its registers.

use sounder_synths::SynthEngine;
use sounder_synths::testing::engine_with;

use super::tests::{MONO, POLY, RATE, THREE_NOTES, UNISON, assert_pitch, engine, osc, play};
use super::tests::{play_phrase, render_in};
use super::*;
use crate::frame_tables::decode_frame_tables;
use crate::{Mdrc, Waves};

impl MdrcEngine {
    /// Give the cutoff register of a chip.
    pub(super) fn common_of_cutoff(&self, chip: usize) -> u16 {
        let common = self.common_of(chip);
        self.players[chip].output(&common, false, false).cutoff
    }
}

/// Give the engine the tables of a state line without its first two words.
pub(super) fn set_tables(engine: &mut MdrcEngine, line: &str) {
    let tables = decode_frame_tables(&format!("frametables 1 {line}"));
    assert!(line.is_empty() || !tables.is_empty(), "{line}");
    engine.swap_data(&mut (Box::new(tables) as Box<dyn Any + Send>));
}

/// Make an engine with tables. The filter follows the cutoff.
fn with_tables(changes: &[(usize, f64)], line: &str) -> MdrcEngine {
    let mut engine = engine(changes);
    set_tables(&mut engine, line);
    engine
}

/// Give the registers of the first chip that a table can change.
fn registers(engine: &MdrcEngine) -> (Waves, u16, u16, u16) {
    let chip = &engine.bank.chips()[0];
    let voice = chip.voice_registers(0);
    (
        voice.waves,
        voice.frequency,
        voice.pulse_width,
        engine.common_of_cutoff(0),
    )
}

/// Play `frames` frames one by one. Give each frame number at which `value` changes, with the new value.
fn changes<T: PartialEq + Copy>(
    engine: &mut MdrcEngine,
    frames: usize,
    value: impl Fn(&MdrcEngine) -> T,
) -> Vec<(usize, T)> {
    let mut last = value(engine);
    let mut list = vec![(0, last)];
    for frame in 1..=frames {
        play(engine, 1);
        let now = value(engine);
        if now != last {
            list.push((frame, now));
            last = now;
        }
    }
    list
}

/// Give the pitch of the first oscillator as a key number, from its register.
fn key(engine: &MdrcEngine) -> f64 {
    let register = engine.bank.chips()[0].voice_registers(0).frequency;
    let hz = f64::from(register) / f64::from(engine.clock.register(1_000.0)) * 1_000.0;
    (69.0 + 12.0 * (hz / 440.0).log2()).round()
}

fn width(engine: &MdrcEngine) -> u16 {
    engine.bank.chips()[0].voice_registers(0).pulse_width
}

fn waves(engine: &MdrcEngine) -> Waves {
    engine.bank.chips()[0].voice_registers(0).waves
}

/// Give the frames of the changes without their values.
fn frames_of<T>(list: &[(usize, T)]) -> Vec<usize> {
    list.iter().map(|(frame, _)| *frame).collect()
}

/// Give the values of the changes.
fn values_of<T: Copy>(list: &[(usize, T)]) -> Vec<T> {
    list.iter().map(|(_, value)| *value).collect()
}

#[test]
fn each_step_comes_at_its_exact_frame_with_each_clock_and_sample_rate() {
    let seconds = |clock: usize| match clock {
        0 => 1.0 / 50.0,
        1 => 1.0 / 60.0,
        2 => 1.0 / 100.0,
        3 => 1.0 / 200.0,
        // 120 BPM: a quarter note has half a second.
        4 => 0.5 / 4.0,
        5 => 0.5 / 8.0,
        6 => 0.5 / 16.0,
        7 => 0.5 / 6.0,
        _ => 0.5 / 12.0,
    };
    for rate in [44_100.0_f32, 48_000.0, 96_000.0] {
        for clock in 0..9 {
            let mut values: Vec<f64> = PARAMS.iter().map(|p| p.default).collect();
            values[index::FRAME_CLOCK] = clock as f64;
            let mut engine = engine_with::<Mdrc>(rate, &values);
            set_tables(&mut engine, "pitch:o7,s1,l0,r-:+0,+12");
            // The note does not start with a control block.
            play(&mut engine, 100);
            engine.note_on(60, 1.0);
            let period = seconds(clock) * f64::from(rate);
            let count = (30_000.0 / period).min(20.0) as usize;
            let list = changes(&mut engine, (period * count as f64) as usize + 1, key);
            for (at, frame) in frames_of(&list).into_iter().enumerate() {
                let expected = at as f64 * period;
                // One frame is the limit of the rounding, and the error does not add up.
                assert!(
                    (frame as f64 - expected).abs() <= 0.5 + 1e-6,
                    "{rate} Hz, clock {clock}, step {at}: {frame} for {expected}"
                );
            }
            assert!(list.len() >= count, "{rate} Hz, clock {clock}");
        }
    }
}

#[test]
fn the_drum_of_the_design_plays_its_registers() {
    let mut engine = with_tables(
        &[],
        "wave:o7,s1,l-,r-:N,TP,P,P,N pitch:o7,s1,l-,r-:=90,=50,=42,=36,=80",
    );
    engine.note_on(60, 1.0);
    let list = changes(&mut engine, 9_600, |engine| (waves(engine), key(engine)));
    assert_eq!(frames_of(&list), [0, 960, 1_920, 2_880, 3_840]);
    let (noise, both, pulse) = (Waves::NOISE, Waves::TRIANGLE | Waves::PULSE, Waves::PULSE);
    assert_eq!(
        values_of(&list),
        [
            (noise, 90.0),
            (both, 50.0),
            (pulse, 42.0),
            (pulse, 36.0),
            (noise, 80.0)
        ]
    );
    // The last step holds, and the next note starts the tables again.
    engine.note_off(60);
    engine.note_on(60, 1.0);
    assert_eq!((waves(&engine), key(&engine)), (noise, 90.0));
}

#[test]
fn speed_and_moves_make_a_step_longer() {
    let mut engine = with_tables(&[], "pitch:o7,s3,l1,r-:+0,+1,+2");
    engine.note_on(60, 1.0);
    let list = changes(&mut engine, 5 * 2_880 + 10, key);
    assert_eq!(frames_of(&list), [0, 2_880, 5_760, 8_640, 11_520, 14_400]);
    assert_eq!(values_of(&list), [60.0, 61.0, 62.0, 61.0, 62.0, 61.0]);

    // Three moves up, two moves down with two frames each, then the value holds.
    let mut engine = with_tables(&[], "pulse:o7,s2,l-,r-:=1000,+100*3,-50*2");
    engine.note_on(60, 1.0);
    let list = changes(&mut engine, 24_000, width);
    assert_eq!(values_of(&list), [1_000, 1_100, 1_200, 1_300, 1_250, 1_200]);
    assert_eq!(frames_of(&list), [0, 1_920, 3_840, 5_760, 7_680, 9_600]);
}

#[test]
fn a_ramp_starts_at_its_knob_and_stops_at_its_end() {
    let mut engine = with_tables(
        &[(osc(1, index::PULSE_WIDTH), 0.5), (index::CUTOFF, 1.0)],
        "pulse:o7,s1,l0,r-:+1000 cutoff:s1,l-,r-:-500*4",
    );
    engine.note_on(60, 1.0);
    let list = changes(&mut engine, 9_600, width);
    assert_eq!(values_of(&list), [3_048, 4_048, 4_095]);
    engine.note_off(60);
    engine.note_on(60, 1.0);
    let list = changes(&mut engine, 9_600, |engine| registers(engine).3);
    assert_eq!(values_of(&list), [1_547, 1_047, 547, 47]);
}

#[test]
fn the_note_end_goes_to_the_release_step_at_once() {
    for restart in [0, 1] {
        let mut engine = with_tables(
            &[
                (osc(1, index::RELEASE), 11.0),
                (index::HARD_RESTART, f64::from(restart)),
            ],
            "pitch:o7,s1,l1,r3:+0,+1,+2,+12,+13",
        );
        engine.note_on(60, 1.0);
        // The hard restart moves the start and the end by one frame of the clock.
        play(&mut engine, 960 * restart as usize);
        let held = changes(&mut engine, 5_000, key);
        assert_eq!(values_of(&held), [60.0, 61.0, 62.0, 61.0, 62.0, 61.0]);
        engine.note_off(60);
        play(&mut engine, 960 * restart as usize);
        let list = changes(&mut engine, 5_000, key);
        assert_eq!(values_of(&list), [72.0, 73.0]);
        assert_eq!(frames_of(&list), [0, 960]);
    }
}

#[test]
fn only_the_oscillators_of_the_mask_follow() {
    let mut engine = with_tables(
        &[
            (osc(2, index::WAVE), 2.0),
            (osc(3, index::WAVE), 0.0),
            (osc(3, index::RING), 1.0),
        ],
        "wave:o6,s1,l-,r-:N pitch:o2,s1,l-,r-:+7 pulse:o4,s1,l-,r-:=7",
    );
    engine.note_on(60, 1.0);
    let voices = [0, 1, 2].map(|osc| engine.bank.chips()[0].voice_registers(osc));
    let [first, second, third] = voices;
    assert_eq!(
        voices.map(|voice| voice.waves),
        [Waves::TRIANGLE, Waves::NOISE, Waves::NOISE]
    );
    assert_eq!(first.frequency, third.frequency);
    assert!(second.frequency > first.frequency);
    assert_eq!((first.pulse_width, third.pulse_width), (2_048, 7));
    // The table gives a wave to an oscillator that is off: its envelope opens. The step has its
    // own ring switch.
    assert!(third.gate && !third.ring);
}

#[test]
fn a_wave_step_sets_the_switches_and_the_knob_step_keeps_them() {
    let mut engine = with_tables(
        &[(osc(1, index::RING), 1.0)],
        "wave:o1,s1,l-,r-:Py,.,.y,-t,P",
    );
    engine.note_on(60, 1.0);
    let list = changes(&mut engine, 4_800, |engine| {
        let voice = engine.bank.chips()[0].voice_registers(0);
        (voice.waves, voice.ring, voice.sync, voice.test, voice.gate)
    });
    let (pulse, triangle) = (Waves::PULSE, Waves::TRIANGLE);
    assert_eq!(
        values_of(&list),
        [
            (pulse, false, true, false, true),
            (triangle, true, false, false, true),
            (triangle, true, true, false, true),
            (Waves::OFF, false, false, true, true),
            (pulse, false, false, false, true),
        ]
    );
}

#[test]
fn the_held_keys_play_as_an_arpeggio_in_mono_only() {
    let mut engine = with_tables(
        &[(index::VOICE_MODE, MONO), (index::TABLE_START, 1.0)],
        "pitch:o7,s1,l0,r-:k1,k2,k3",
    );
    for key in [67, 60, 64] {
        engine.note_on(key, 1.0);
    }
    let list = changes(&mut engine, 2_900, key);
    assert_eq!(values_of(&list), [60.0, 64.0, 67.0, 60.0]);
    assert_eq!(frames_of(&list), [0, 960, 1_920, 2_880]);
    // Two keys: the count starts again. The tables go on with their frames.
    engine.note_off(64);
    let list = changes(&mut engine, 2_900, key);
    assert_eq!(values_of(&list)[..3], [60.0, 67.0, 60.0]);
    engine.note_off(67);
    engine.note_off(60);
    play(&mut engine, 48_000);
    assert!(engine.is_resting());

    for mode in [POLY, THREE_NOTES, UNISON] {
        engine.set_param(index::VOICE_MODE, mode as f32);
        engine.note_on(72, 1.0);
        let list = changes(&mut engine, 2_900, key);
        assert_eq!(values_of(&list), [72.0], "mode {mode}");
        engine.note_off(72);
        play(&mut engine, 9_600);
    }
}

#[test]
fn the_table_start_is_each_note_or_the_first_note() {
    let second_key = |start: f64, mode: f64| {
        let mut engine = with_tables(
            &[(index::VOICE_MODE, mode), (index::TABLE_START, start)],
            "pulse:o7,s1,l-,r-:=100,=200,=300,=400,=500,=600",
        );
        engine.note_on(60, 1.0);
        play(&mut engine, 2_000);
        assert_eq!(width(&engine), 300);
        engine.note_on(67, 1.0);
        let at_key = width(&engine);
        play(&mut engine, 1_000);
        // The way back to the held key is not a new note.
        engine.note_off(67);
        play(&mut engine, 64);
        (at_key, width(&engine))
    };
    for mode in [MONO, UNISON, THREE_NOTES] {
        assert_eq!(second_key(0.0, mode), (100, 200), "each note, {mode}");
        assert_eq!(second_key(1.0, mode), (300, 400), "first note, {mode}");
    }
    // In poly, each note has its own chip and its own place.
    for start in [0.0, 1.0] {
        let line = "pulse:o7,s1,l-,r-:=100,=200,=300,=400";
        let mut engine = with_tables(&[(index::TABLE_START, start)], line);
        engine.note_on(60, 1.0);
        play(&mut engine, 2_000);
        engine.note_on(67, 1.0);
        let places = [0, 1].map(|chip: usize| {
            let chip = &engine.bank.chips()[chip];
            chip.voice_registers(0).pulse_width
        });
        assert_eq!(places, [300, 100]);
    }
}

#[test]
fn a_table_adds_to_the_pitch_and_the_cutoff_of_the_note() {
    let mut engine = with_tables(&[(osc(1, index::SEMITONES), 5.0)], "pitch:o7,s16,l-,r-:-12");
    engine.note_on(60, 1.0);
    engine.set_expression(&Expression {
        bend: 1.0,
        ..Expression::default()
    });
    assert_pitch(&mut engine, 55.0, "semitones, table and bend");

    let mut engine = with_tables(
        &[
            (index::KEY_TRACK, 1.0),
            (index::VELOCITY_CUTOFF, 0.1),
            (index::CUTOFF, 0.0),
        ],
        "cutoff:s1,l-,r-:=500",
    );
    engine.note_on(72, 1.0);
    assert_eq!(registers(&engine).3, 1_205);
}

#[test]
fn a_changed_table_goes_on_in_the_note() {
    let mut engine = with_tables(&[], "pulse:o7,s1,l-,r-:=100,=200,=300");
    engine.note_on(60, 1.0);
    play(&mut engine, 1_000);
    set_tables(&mut engine, "pulse:o7,s1,l-,r-:=100,=250,=350");
    play(&mut engine, 64);
    assert_eq!(width(&engine), 250, "the same place with its new value");
    let list = changes(&mut engine, 960, width);
    assert_eq!(values_of(&list), [250, 350]);
    // The last step held: a new loop lets the table run again.
    play(&mut engine, 5_000);
    set_tables(&mut engine, "pulse:o7,s1,l0,r-:=100,=250,=350");
    let list = changes(&mut engine, 2_000, width);
    assert_eq!(values_of(&list), [350, 100, 250]);
    // A shorter table starts again, and without a table the knob plays.
    set_tables(&mut engine, "pulse:o7,s1,l-,r-:=9");
    play(&mut engine, 64);
    assert_eq!(width(&engine), 9);
    set_tables(&mut engine, "");
    play(&mut engine, 64);
    assert_eq!(width(&engine), 2_048);
    // A table that comes in a note starts there.
    set_tables(&mut engine, "pitch:o7,s1,l-,r-:+0,+12");
    let list = changes(&mut engine, 1_100, key);
    assert_eq!(values_of(&list), [60.0, 72.0]);
}

#[test]
fn a_note_with_tables_ends_and_the_chip_rests() {
    for mode in [POLY, THREE_NOTES, MONO, UNISON] {
        for restart in [0.0, 2.0] {
            let mut engine = with_tables(
                &[(index::VOICE_MODE, mode), (index::HARD_RESTART, restart)],
                "wave:o7,s1,l0,r-:N,-,TP pulse:o7,s1,l0,r-:+9 cutoff:s1,l0,r-:-9",
            );
            engine.note_on(60, 1.0);
            engine.note_on(64, 1.0);
            play(&mut engine, 9_600);
            engine.note_off(60);
            engine.note_off(64);
            play(&mut engine, 48_000);
            assert!(engine.is_resting(), "mode {mode}, restart {restart}");
            assert!(engine.runs.iter().all(|run| !run.is_on()));
            assert!(play(&mut engine, 512).iter().all(|x| *x == 0.0));
        }
    }
}

#[test]
fn the_block_size_does_not_change_a_bit_with_tables() {
    let line = "wave:o5,s1,l1,r3:N,TP,P,.r pitch:o3,s2,l0,r-:k1,k2,+12,=50 \
                pulse:o7,s1,l1,r-:=2048,+24*40,-24*40 cutoff:s1,l-,r2:=1900,-60*8,+90*9";
    // 60 Hz, and 1/64 of the project.
    for (mode, restart, clock) in [
        (POLY, 0.0, 1.0),
        (THREE_NOTES, 1.0, 1.0),
        (MONO, 0.0, 6.0),
        (UNISON, 2.0, 6.0),
    ] {
        let run = |block| {
            let changes = [
                (index::VOICE_MODE, mode),
                (index::HARD_RESTART, restart),
                (index::FRAME_CLOCK, clock),
                (osc(1, index::TO_FILTER), 1.0),
            ];
            play_phrase(with_tables(&changes, line), block)
        };
        let whole = run(512);
        for block in [1, 7, 64] {
            assert!(run(block) == whole, "mode {mode}, block {block}");
        }
    }
}

#[test]
fn no_routes_and_no_tables_do_not_change_a_bit() {
    // A state of the first version has no line for them: the plugin gives empty ones.
    for mode in [POLY, THREE_NOTES, MONO, UNISON] {
        let changes = [(index::VOICE_MODE, mode), (osc(2, index::WAVE), 6.0)];
        let plain = play_phrase(engine(&changes), 512);
        let mut empty = engine(&changes);
        empty.swap_kit(&mut Kit::default());
        set_tables(&mut empty, "");
        assert!(play_phrase(empty, 512) == plain, "mode {mode}");
        // Tables and routes that went away leave nothing behind.
        let mut cleared = with_tables(&changes, "wave:o7,s1,l-,r-:N");
        set_tables(&mut cleared, "");
        assert!(play_phrase(cleared, 512) == plain, "mode {mode}");
    }
}

#[test]
fn a_reset_ends_the_tables() {
    let line = "pitch:o7,s1,l0,r-:k1,+12 pulse:o7,s1,l0,r-:+30";
    let changes = [(index::VOICE_MODE, MONO)];
    let mut used = with_tables(&changes, line);
    used.note_on(40, 1.0);
    play(&mut used, 5_000);
    used.reset();
    let mut new = with_tables(&changes, line);
    for engine in [&mut used, &mut new] {
        play(engine, 640);
        engine.note_on(50, 0.7);
    }
    assert_eq!(play(&mut used, 9_600), play(&mut new, 9_600));
}

#[test]
fn project_time_follows_the_tempo_and_runs_without_the_song() {
    let mut engine = with_tables(
        // 1/16 of the project.
        &[(index::FRAME_CLOCK, 4.0)],
        "pitch:o7,s1,l0,r-:+0,+12",
    );
    let transport = TransportInfo {
        tempo: 90.0,
        playing: false,
        ..TransportInfo::default()
    };
    render_in(&mut engine, 64, &transport);
    engine.note_on(60, 1.0);
    // A sixteenth at 90 BPM has 8,000 frames.
    render_in(&mut engine, 7_999, &transport);
    assert_eq!(key(&engine), 60.0);
    render_in(&mut engine, 1, &transport);
    assert_eq!(key(&engine), 72.0);
    assert_eq!(RATE, 48_000.0);
}
