//! Tests of the frame tables: the texts, the ranges and the order of the steps.

use super::*;
use crate::Waves;

/// Give a table with a step of each kind in each table.
fn full() -> FrameTables {
    FrameTables {
        wave: Table::new(
            &["N", "TP", "P", "Pr", ".", "-", ".y", "TSPNryt", "-t"].map(|s| s.parse().unwrap()),
            TableSettings {
                loop_step: Some(2),
                ..TableSettings::default()
            },
        ),
        pitch: Table::new(
            &[
                PitchStep::Offset(0),
                PitchStep::Offset(-12),
                PitchStep::Key(36),
                PitchStep::Held(1),
            ],
            TableSettings {
                speed: 16,
                loop_step: Some(0),
                release: Some(3),
                oscillators: 5,
            },
        ),
        pulse: Table::new(
            &["=2048", "+24*40", "-2047*255"].map(|s| s.parse().unwrap()),
            TableSettings {
                oscillators: 1,
                ..TableSettings::default()
            },
        ),
        cutoff: Table::new(
            &["=900*3", "-60*8"].map(|s| s.parse().unwrap()),
            TableSettings {
                speed: 2,
                ..TableSettings::default()
            },
        ),
    }
}

#[test]
fn the_state_line_reads_back() {
    let tables = full();
    let line = encode_frame_tables(&tables);
    assert_eq!(
        line,
        "frametables 1 wave:o7,s1,l2,r-:N,TP,P,Pr,.,-,.y,TSPNryt,-t \
         pitch:o5,s16,l0,r3:+0,-12,=36,k2 pulse:o1,s1,l-,r-:=2048,+24*40,-2047*255 \
         cutoff:s2,l-,r-:=900*3,-60*8\n"
    );
    assert_eq!(decode_frame_tables(&line), tables);
    // The line of the design.
    let design = decode_frame_tables(
        "frametables 1 wave:o7,s1,l2,r-:N,TP,P,Pr pitch:o7,s1,l0,r-:k1,k2,k3 \
         pulse:o1,s1,l1,r-:=2048,+24*40,-24*40 cutoff:s1,l-,r-:=900,-60*8",
    );
    assert_eq!(design.wave.steps().len(), 4);
    assert_eq!(design.pitch.steps()[2], PitchStep::Held(2));
    assert_eq!(design.pulse.settings().loop_step, Some(1));
    assert_eq!(design.cutoff.steps()[1].change, RampChange::Add(-60));
}

#[test]
fn the_longest_line_stays_short() {
    let settings = TableSettings::default();
    let step = RampStep {
        change: RampChange::Add(-2_047),
        moves: 255,
    };
    let tables = FrameTables {
        pulse: Table::new(&[step; MAX_STEPS], settings),
        wave: Table::new(&["TSPNryt".parse().unwrap(); MAX_STEPS], settings),
        pitch: Table::new(&[PitchStep::Key(127); MAX_STEPS], settings),
        cutoff: Table::new(
            &[RampStep {
                change: RampChange::Add(-1_023),
                moves: 255,
            }; MAX_STEPS],
            settings,
        ),
    };
    let line = encode_frame_tables(&tables);
    assert!(line.len() < 3_072, "{}", line.len());
    assert_eq!(decode_frame_tables(&line), tables);
}

#[test]
fn a_state_keeps_its_other_lines() {
    let state = "sounder-synth 1\n1 4\nkit 1 ()\n";
    let with = replace_frame_tables(state, &full());
    assert_eq!(with, format!("{state}{}", encode_frame_tables(&full())));
    assert_eq!(replace_frame_tables(&with, &full()), with);
    assert_eq!(
        replace_frame_tables(&with, &FrameTables::default()),
        state,
        "no line without tables"
    );
    assert!(decode_frame_tables(state).is_empty());
}

#[test]
fn a_wrong_table_is_off_and_the_others_stay() {
    let good = "pitch:o7,s1,l-,r-:+7";
    for wrong in [
        "wave:o7,s1,l-,r-:N,X",
        "wave:o7,s1,l-,r-:TT",
        "wave:o7,s1,l-,r-:r",
        "wave:o7,s1,l-,r-:PrT",
        "wave:o7,s1,l-,r-:N,",
        "wave:o7,s1,l-,r-:",
        "wave:o0,s1,l-,r-:N",
        "wave:o8,s1,l-,r-:N",
        "wave:o7,s0,l-,r-:N",
        "wave:o7,s17,l-,r-:N",
        "wave:o7,s1,l1,r-:N",
        "wave:o7,s1,l-,r9:N",
        "wave:o7,s1,l-,x1:N",
        "wave:,:N",
        "wave:é:N",
        "wave:N",
        "wave",
        "lamp:o7,s1,l-,r-:N",
        "pulse:o7,s1,l-,r-:2048",
        "pulse:o7,s1,l-,r-:=4096",
        "pulse:o7,s1,l-,r-:+2048",
        "pulse:o7,s1,l-,r-:+24*0",
        "pulse:o7,s1,l-,r-:+24*256",
        "pulse:o7,s1,l-,r-:+24*",
        "pulse:o7,s1,l-,r-:=99999999999999",
        "cutoff:s1,l-,r-:=2048",
        "cutoff:s1,l-,r-:-1024",
    ] {
        let tables = decode_frame_tables(&format!("frametables 1 {wrong} {good}\n"));
        assert_eq!(tables.pitch.steps(), [PitchStep::Offset(7)], "{wrong}");
        let rest = FrameTables {
            pitch: Table::default(),
            ..tables
        };
        assert!(rest.is_empty(), "{wrong}");
    }
    for wrong in ["k0", "k9", "=128", "+49", "-49", "7", "+-7", "k", "", "+"] {
        let line = format!("frametables 1 pitch:o7,s1,l-,r-:{wrong}");
        assert!(decode_frame_tables(&line).is_empty(), "{wrong}");
        assert!(wrong.parse::<PitchStep>().is_err(), "{wrong}");
    }
    // Too many steps, and lines that are not ours.
    let long = vec!["N"; MAX_STEPS + 1].join(",");
    for line in [
        format!("frametables 1 wave:o7,s1,l-,r-:{long}"),
        format!("frametables 2 {good}"),
        format!("frametables {good}"),
        format!("frametables1 {good}"),
        "frametables".to_owned(),
        "frametables 1".to_owned(),
        String::new(),
    ] {
        assert!(decode_frame_tables(&line).is_empty(), "{line}");
    }
}

#[test]
fn a_table_keeps_its_values_in_range() {
    let settings = TableSettings {
        speed: 99,
        loop_step: Some(2),
        release: Some(1),
        oscillators: 0,
    };
    let table = Table::new(&[PitchStep::Offset(100), PitchStep::Key(200)], settings);
    assert_eq!(table.steps(), [PitchStep::Offset(48), PitchStep::Key(127)]);
    let kept = table.settings();
    assert_eq!((kept.speed, kept.oscillators), (16, ALL_OSCILLATORS));
    assert_eq!((kept.loop_step, kept.release), (None, Some(1)));
    let long = Table::new(&[WaveStep::default(); 100], settings);
    assert_eq!(long.steps().len(), MAX_STEPS);
    let step = CutoffStep {
        change: RampChange::Add(9_999),
        moves: 0,
    };
    let table = Table::new(&[step], settings);
    assert_eq!(table.steps()[0].to_string(), "+1023");
    // The cutoff has no oscillators, and a table without steps has the default settings.
    let one = TableSettings {
        oscillators: 1,
        ..TableSettings::default()
    };
    assert_eq!(Table::new(&[step], one).settings().oscillators, 7);
    assert_eq!(Table::<WaveStep>::new(&[], one), Table::default());
}

#[test]
fn the_steps_follow_the_loop_and_the_release() {
    let order = |loop_step, release, released: bool, from: u8| {
        let settings = TableSettings {
            loop_step,
            release,
            ..TableSettings::default()
        };
        let table = Table::new(&[PitchStep::default(); 5], settings);
        let mut order = vec![from];
        while let Some(step) = table.after(order[order.len() - 1], released) {
            order.push(step);
            if order.len() == 7 {
                break;
            }
        }
        order
    };
    assert_eq!(order(None, None, false, 0), [0, 1, 2, 3, 4]);
    assert_eq!(order(Some(3), None, false, 0), [0, 1, 2, 3, 4, 3, 4]);
    assert_eq!(order(Some(3), None, true, 3), [3, 4, 3, 4, 3, 4, 3]);
    // The held note does not play the steps of the release.
    assert_eq!(order(None, Some(3), false, 0), [0, 1, 2]);
    assert_eq!(order(Some(1), Some(3), false, 0), [0, 1, 2, 1, 2, 1, 2]);
    assert_eq!(order(Some(1), Some(3), true, 3), [3, 4]);
    assert_eq!(order(Some(3), Some(3), false, 0), [0, 1, 2]);
    assert_eq!(order(Some(3), Some(3), true, 3), [3, 4, 3, 4, 3, 4, 3]);
    // A release at the first step plays the table again.
    assert_eq!(order(None, Some(0), false, 0), [0, 1, 2, 3, 4]);
}

#[test]
fn a_ramp_stops_at_its_ends() {
    let step = |text: &str| text.parse::<PulseStep>().unwrap();
    assert_eq!(step("=4095").moved(7), 4_095);
    assert_eq!(step("+2047").moved(4_000), 4_095);
    assert_eq!(step("-24").moved(20), 0);
    assert_eq!("+500".parse::<CutoffStep>().unwrap().moved(2_000), 2_047);
    let waves: WaveStep = "PT".parse().unwrap();
    assert_eq!(waves.waves, Some(Waves::PULSE | Waves::TRIANGLE));
    assert_eq!(waves.to_string(), "TP");
}
