use super::*;

fn note(start: f64, velocity: u8) -> Note {
    Note {
        start,
        length: 100.0,
        pitch: 60,
        velocity,
        chance: crate::FULL_CHANCE,
        ..Default::default()
    }
}

const BAR: f64 = 3840.0;

fn change(bar: f64, numerator: u8, denominator: u8) -> SignatureChange {
    SignatureChange {
        tick: bar * BAR,
        numerator,
        denominator,
    }
}

#[test]
fn a_cut_keeps_the_signature_of_the_music_after_it() {
    // 4/4, then 3/4 from bar 5 (tick 15360) and 6/8 from bar 9. Delete
    // bars 4 to 5: the music after the cut stays in 3/4, and the 6/8
    // change moves back with the time.
    let mut song = SongModel {
        signatures: vec![change(4.0, 3, 4), change(8.0, 6, 8)],
        ..SongModel::default()
    };
    let four = TimeSignature::default();
    let without = |start: f64, end: f64| [(0.0, start * BAR), (end * BAR, f64::INFINITY)];
    song.arrange(&without(3.0, 4.5), 120.0, four);
    assert_eq!(song.signatures, [change(3.0, 3, 4), change(6.5, 6, 8)]);
    // A change at the cut wins over the change of the range.
    let mut song = SongModel {
        signatures: vec![change(2.0, 7, 8), change(3.0, 5, 4)],
        ..SongModel::default()
    };
    song.arrange(&without(2.0, 3.0), 120.0, four);
    assert_eq!(song.signatures, [change(2.0, 5, 4)]);
}

#[test]
fn a_range_gets_its_time_and_the_song_around_it_keeps_its_own() {
    let four = TimeSignature::default();
    let three = TimeSignature::new(3, 4).unwrap();
    let point = |bar: f64, tempo: f64, ramp: bool| TempoPoint {
        tick: bar * BAR,
        tempo,
        ramp,
    };
    let locator = |bar: f64| Locator {
        tick: bar * BAR,
        name: format!("bar {bar}"),
    };
    // A ramp from 100 to 200 BPM in bars 0 to 10, then 6/8 from bar 5.
    let song = SongModel {
        locators: vec![locator(0.0), locator(4.0), locator(6.0)],
        tempo: vec![point(0.0, 100.0, true), point(10.0, 200.0, false)],
        signatures: vec![change(5.0, 6, 8)],
        ..SongModel::default()
    };
    let mut cut = song.clone();
    cut.set_range((2.0 * BAR, 6.0 * BAR), (90.0, three), (120.0, four), true);
    assert_eq!(cut.locators, [locator(0.0), locator(6.0)]);
    let end = cut.tempo[1];
    assert_eq!((end.tick, end.ramp), (2.0 * BAR - 1.0, false));
    assert!((end.tempo - 120.0).abs() < 0.01, "{end:?}");
    let rest = [
        point(2.0, 90.0, false),
        point(6.0, 160.0, true),
        point(10.0, 200.0, false),
    ];
    assert_eq!(cut.tempo[2..], rest);
    assert_eq!(cut.signatures, [change(2.0, 3, 4), change(6.0, 6, 8)]);

    // At the end of the song, nothing after the range needs a point.
    let mut end = song.clone();
    end.set_range(
        (12.0 * BAR, 14.0 * BAR),
        (120.0, four),
        (120.0, four),
        false,
    );
    assert_eq!(end.tempo[2..], [point(12.0, 120.0, false)]);
    assert_eq!(end.signatures[1..], [change(12.0, 4, 4)]);

    // The values of the song need no point, also from tick 0.
    let mut plain = SongModel::default();
    plain.set_range((0.0, BAR), (120.0, four), (120.0, four), true);
    plain.set_range((BAR, 2.0 * BAR), (90.0, four), (120.0, four), true);
    plain.set_range((2.0 * BAR, 3.0 * BAR), (120.0, four), (120.0, four), false);
    assert_eq!(
        plain.tempo,
        [point(1.0, 90.0, false), point(2.0, 120.0, false)]
    );
    assert!(plain.signatures.is_empty() && plain.locators.is_empty());
}

#[test]
fn swapped_parts_keep_their_tempo_meter_and_locators() {
    let point = |bar: f64, tempo: f64, ramp: bool| TempoPoint {
        tick: bar * BAR,
        tempo,
        ramp,
    };
    let locator = |bar: f64, name: &str| Locator {
        tick: bar * BAR,
        name: name.into(),
    };
    // A in bars 2 and 3 at 120 with a ramp over its end, B from bar 4 in 3/4.
    let mut song = SongModel {
        locators: vec![locator(1.0, "A"), locator(3.0, "B")],
        tempo: vec![point(2.0, 100.0, true), point(4.0, 140.0, false)],
        signatures: vec![change(3.0, 3, 4)],
        ..SongModel::default()
    };
    let parts = [(0.0, BAR), (3.0 * BAR, 5.25 * BAR), (BAR, 3.0 * BAR)];
    song.arrange(&parts, 120.0, TimeSignature::default());
    assert_eq!(song.locators, [locator(1.0, "B"), locator(3.25, "A")]);
    // B starts in the middle of the ramp, at 120 BPM. A starts at 120, its
    // ramp ends one tick before the song end with the tempo of there.
    let last = song.tempo.pop().unwrap();
    assert_eq!(
        song.tempo,
        [
            point(1.0, 120.0, true),
            point(2.0, 140.0, false),
            point(3.25, 120.0, false),
            point(4.25, 100.0, true),
        ]
    );
    assert_eq!((last.tick, last.ramp), (5.25 * BAR - 1.0, false));
    assert!((last.tempo - 120.0).abs() < 0.01, "{last:?}");
    assert_eq!(song.signatures, [change(1.0, 3, 4), change(3.25, 4, 4)]);
}

#[test]
fn ramp_becomes_steps_with_middle_values() {
    let song = SongModel {
        tempo: vec![
            TempoPoint {
                tick: 0.0,
                tempo: 100.0,
                ramp: true,
            },
            TempoPoint {
                tick: 480.0,
                tempo: 140.0,
                ramp: false,
            },
        ],
        ..SongModel::default()
    };
    let steps = song.tempo_steps();
    assert_eq!(steps.len(), 5);
    assert_eq!(steps[0], (0.0, 105.0));
    assert_eq!(steps[3], (360.0, 135.0));
    assert_eq!(steps[4], (480.0, 140.0));
}

#[test]
fn swing_moves_every_second_step() {
    let groove = Groove::swing("s", 240.0, 0.66);
    let mut notes = vec![note(0.0, 100), note(240.0, 100), note(480.0, 100)];
    groove.apply(&mut notes, GrooveAmounts::default());
    assert_eq!(notes[0].start, 0.0);
    assert!((notes[1].start - (240.0 + 0.16 * 240.0)).abs() < 1e-3);
    assert_eq!(notes[2].start, 480.0);
    assert_eq!(notes[1].velocity, 90);
}

#[test]
fn extract_finds_the_shift_of_late_notes() {
    let notes = vec![
        note(0.0, 110),
        note(260.0, 90),
        note(480.0, 110),
        note(740.0, 90),
    ];
    let groove = Groove::extract("x", &notes, 240.0, 2).unwrap();
    assert_eq!(groove.timing[0], 0.0);
    assert!((groove.timing[1] - 20.0 / 240.0).abs() < 1e-6);
    assert_eq!(groove.velocity, [10.0, -10.0]);
    // Applying the groove to straight notes gives the played notes back.
    let mut straight = vec![note(0.0, 100), note(240.0, 100)];
    groove.apply(&mut straight, GrooveAmounts::default());
    assert!((straight[1].start - 260.0).abs() < 1e-3);
    assert!(Groove::extract("y", &[], 240.0, 2).is_none());
}

#[test]
fn quantize_amount_moves_to_grid_first() {
    let groove = Groove {
        name: "none".to_owned(),
        base: 240.0,
        timing: vec![0.0],
        velocity: vec![0.0],
    };
    let mut notes = vec![note(250.0, 100)];
    groove.apply(
        &mut notes,
        GrooveAmounts {
            quantize: 0.5,
            ..GrooveAmounts::default()
        },
    );
    assert_eq!(notes[0].start, 245.0);
}

#[test]
fn locators_next_and_previous() {
    let song = SongModel {
        locators: vec![
            Locator {
                tick: 0.0,
                name: "A".into(),
            },
            Locator {
                tick: 3840.0,
                name: "B".into(),
            },
        ],
        ..SongModel::default()
    };
    assert_eq!(song.next_locator(0.0).unwrap().name, "B");
    assert_eq!(song.previous_locator(3840.0).unwrap().name, "A");
    assert!(song.next_locator(3840.0).is_none());
}
