use super::*;

const MIX: ParamInfo = ParamInfo::linear("Mix", 0.0, 1.0, 0.5, Unit::Percent);
const PAN: ParamInfo = ParamInfo::linear("Pan", -1.0, 1.0, 0.0, Unit::Percent);
const GAIN: ParamInfo = ParamInfo::linear("Gain", -36.0, 24.0, 0.0, Unit::Decibels);
const CUTOFF: ParamInfo = ParamInfo::log("Cutoff", 20.0, 20_000.0, 1_200.0, Unit::Hertz);
const RATE: ParamInfo = ParamInfo::log("Rate", 0.01, 40.0, 5.0, Unit::Hertz);
const ATTACK: ParamInfo = ParamInfo::log("Attack", 0.0001, 10.0, 0.005, Unit::Seconds);
const Q: ParamInfo = ParamInfo::log("Q", 0.3, 8.0, 0.707, Unit::None).snapping(Snap::Q);

/// The first step from a value between two steps goes in the way of the hand.
#[test]
fn a_value_between_two_steps_goes_to_the_next_one() {
    let step = |wanted| MIX.step_toward(0.3337, wanted, false);
    assert_eq!(step(0.3337), 0.3337);
    assert_eq!(step(0.339), 0.3337, "before the next step");
    assert_eq!(step(0.341), 0.34);
    assert_eq!(step(0.331), 0.3337);
    assert_eq!(step(0.329), 0.33);
    assert_eq!(MIX.step_toward(0.34, 0.335, false), 0.34, "no way back");
    assert_eq!(MIX.step_toward(0.34, 0.3295, false), 0.33);
    assert_eq!(MIX.step_toward(0.3337, 0.3352, true), 0.335);
}

#[test]
fn the_steps_follow_the_table() {
    let up = |info: &ParamInfo, value: f32, fine| {
        let wanted = info.from_normalized(info.to_normalized(value) + 0.1);
        let first = |n: i32| value + (wanted - value) * n as f32 / 20_000.0;
        let steps = (1..=20_000).map(|n| info.step_toward(value, first(n), fine));
        steps.into_iter().find(|new| *new != value).unwrap()
    };
    for (info, value, step, fine) in [
        (&MIX, 0.3, 0.31, 0.301),
        (&GAIN, 1.0, 1.5, 1.1),
        (&CUTOFF, 440.0, 441.0, 440.1),
        (&CUTOFF, 1_250.0, 1_260.0, 1_251.0),
        (&CUTOFF, 12_300.0, 12_400.0, 12_310.0),
        (&RATE, 0.5, 0.51, 0.501),
        (&RATE, 1.4, 1.5, 1.41),
        (&RATE, 12.0, 13.0, 12.1),
        (&ATTACK, 0.0004, 0.0005, 0.00041),
        (&ATTACK, 0.25, 0.251, 0.2501),
        (&ATTACK, 1.2, 1.21, 1.201),
        (&Q, 1.0, 1.05, 1.01),
    ] {
        assert_eq!(up(info, value, false), step, "{} {value}", info.name);
        assert_eq!(up(info, value, true), fine, "{} {value} fine", info.name);
    }
    let tune = ParamInfo::linear("Tune", -24.0, 24.0, 0.0, Unit::Semitones);
    assert_eq!(up(&tune, 3.0, false), 4.0);
    assert_eq!(up(&tune, 3.0, true), 4.0);
}

#[test]
fn both_ends_can_be_reached() {
    let gate = ParamInfo::linear("Gate", -80.3, 0.0, -80.3, Unit::Decibels);
    assert_eq!(gate.step_toward(-80.0, -90.0, false), -80.3);
    assert_eq!(Q.step_toward(7.9, 9.0, false), 8.0);
}

/// Each line of the grid is the value that people type.
#[test]
fn a_step_is_the_typed_value() {
    for n in 1..100 {
        let from = (n as f32 - 0.5) / 100.0;
        let to = (n as f32 + 0.2) / 100.0;
        let typed = MIX.parse(&format!("{n} %")).unwrap();
        assert_eq!(MIX.step_toward(from, to, false), typed);
    }
}

#[test]
fn a_turn_moves_at_least_one_step_and_stops_at_a_mark() {
    assert_eq!(MIX.turn_toward(0.3337, 0.3437, false, true), 0.34);
    assert_eq!(MIX.turn_toward(0.34, 0.35, false, true), 0.35);
    assert_eq!(MIX.turn_toward(0.34, 0.33, false, true), 0.33);
    let wide = ParamInfo::linear("Tune", -24.0, 24.0, 0.0, Unit::Semitones);
    assert_eq!(wide.turn_toward(3.0, 3.1, false, true), 4.0, "one step");
    assert_eq!(CUTOFF.turn_toward(980.0, 1_050.0, false, true), 1_000.0);
    assert_eq!(CUTOFF.turn_toward(980.0, 1_050.0, false, false), 1_050.0);
    assert_eq!(CUTOFF.turn_toward(1_000.0, 1_070.0, false, true), 1_070.0);
    assert_eq!(CUTOFF.turn_toward(1_010.0, 940.0, false, true), 1_000.0);
}

#[test]
fn the_marks_follow_the_table() {
    let marks = |info: &ParamInfo| -> Vec<(f32, bool)> {
        let marks = info.marks().into_iter();
        marks.map(|mark| (mark.value, mark.strong)).collect()
    };
    assert_eq!(marks(&MIX), [(0.25, false), (0.5, true), (0.75, false)]);
    assert_eq!(marks(&PAN), [(-0.5, false), (0.0, true), (0.5, false)]);
    let gain = [-12.0, -6.0, 0.0, 6.0, 12.0].map(|db| (db, db == 0.0));
    assert_eq!(marks(&GAIN), gain);
    // 0.7 is too near to the default.
    assert_eq!(marks(&Q), [(0.707, true), (1.0, false), (2.0, false)]);
    // The default at an end is no mark.
    let full = ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent);
    assert_eq!(marks(&full).len(), 3);
    assert!(marks(&full).iter().all(|(_, strong)| !strong));
    let list = ParamInfo::stepped("Wave", &["Saw", "Sine"], 0);
    assert!(marks(&list).is_empty());
}

#[test]
fn a_percent_that_is_stored_as_percent_has_the_same_steps() {
    let swing = ParamInfo::linear("Swing", 50.0, 75.0, 50.0, Unit::Suffix("%"));
    assert_eq!(swing.step_toward(54.3, 56.2, false), 56.0);
    assert_eq!(swing.short_text(54.3, true), "54.3 %");
    assert!(swing.marks().is_empty(), "both ends are no marks");
}

#[test]
fn an_unknown_unit_has_no_steps_and_one_mark() {
    let free = ParamInfo::linear("Drive", 0.0, 10.0, 3.3, Unit::Hertz).snapping(Snap::Free);
    assert_eq!(free.step_toward(1.0, 1.234_5, false), 1.234_5);
    assert_eq!(free.turn_toward(1.0, 1.1, false, true), 1.1);
    let marks = free.marks();
    assert_eq!(
        (marks.len(), marks[0].value, marks[0].strong),
        (1, 3.3, true)
    );
    assert_eq!(free.short_text(1.234, false), free.format(1.234));
}

#[test]
fn a_short_text_has_the_digits_of_the_step() {
    for (info, value, text, fine) in [
        (&MIX, 0.3337, "33 %", "33.4 %"),
        (&PAN, -0.001, "0 %", "-0.1 %"),
        (&GAIN, -6.0, "-6.0 dB", "-6.0 dB"),
        (&CUTOFF, 440.4, "440 Hz", "440.4 Hz"),
        (&CUTOFF, 999.7, "1.00 kHz", "999.7 Hz"),
        (&CUTOFF, 1_254.0, "1.25 kHz", "1.254 kHz"),
        (&CUTOFF, 12_345.0, "12.3 kHz", "12.35 kHz"),
        (&RATE, 0.014, "0.01 Hz", "0.014 Hz"),
        (&RATE, 1.44, "1.4 Hz", "1.44 Hz"),
        (&RATE, 12.4, "12 Hz", "12.4 Hz"),
        (&ATTACK, 0.0004, "0.4 ms", "0.40 ms"),
        (&ATTACK, 0.25, "250 ms", "250.0 ms"),
        (&ATTACK, 1.234, "1.23 s", "1.234 s"),
        (&Q, 0.707, "0.71", "0.71"),
    ] {
        assert_eq!(info.short_text(value, false), text, "{}", info.name);
        assert_eq!(info.short_text(value, true), fine, "{} fine", info.name);
    }
    let slow = ParamInfo::log("Rate", 0.001, 40.0, 5.0, Unit::Hertz);
    assert_eq!(slow.short_text(0.002, false), "0.002 Hz", "never 0");
}

/// The found fault of phase 219: an attack of 0.4 ms showed `0 ms`.
#[test]
fn a_time_under_10_ms_has_a_tenth_and_reads_back() {
    for (seconds, text) in [
        (0.0001, "0.1 ms"),
        (0.0004, "0.4 ms"),
        (0.0015, "1.5 ms"),
        (0.005, "5 ms"),
        (0.0125, "12 ms"),
        (0.25, "250 ms"),
    ] {
        assert_eq!(ATTACK.format(seconds), text);
        assert!((ATTACK.parse(text).unwrap() - seconds).abs() < 0.000_51);
    }
    let late = ParamInfo::linear("Late", 0.0, 0.1, 0.0, Unit::Seconds);
    assert_eq!(late.format(0.0), "0 ms");
    assert_eq!(late.format(0.000_02), "0.020 ms");
}
