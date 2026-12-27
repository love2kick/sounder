//! Tests of the detector: the filter, the RMS level, the listening and the points.

use super::*;
use crate::effects::testing::sine;

const RATE: f32 = 48_000.0;

const PLAIN: Settings = Settings {
    is_rms: false,
    cuts: [LOW_OFF, HIGH_OFF],
};

/// Give the highest level of the last quarter of a sine of 0 dB and one second.
fn level_of(hz: f32, settings: Settings) -> f32 {
    let mut detector = Detector::new(RATE);
    let levels = sine(hz, 1.0, 48_000)
        .into_iter()
        .map(|frame| detector.level(frame, settings));
    levels.skip(36_000).fold(FLOOR_DB, f32::max)
}

#[test]
fn the_plain_detector_gives_the_peak_of_the_louder_side() {
    let mut detector = Detector::new(RATE);
    assert_eq!(detector.level((0.1, -0.5), PLAIN), level_db(0.5));
    assert_eq!(detector.level((0.0, 0.0), PLAIN), FLOOR_DB);
    assert!(PLAIN.is_plain());
}

#[test]
fn the_cuts_take_the_sound_outside_their_band_from_the_level() {
    let cuts = |low, high| Settings {
        cuts: [low, high],
        ..PLAIN
    };
    // 12 dB for each octave, and 3 dB at the frequency of the cut.
    for (hz, settings, wanted) in [
        (50.0, cuts(200.0, HIGH_OFF), -24.1),
        (200.0, cuts(200.0, HIGH_OFF), -3.0),
        (2_000.0, cuts(200.0, HIGH_OFF), 0.0),
        (4_000.0, cuts(LOW_OFF, 1_000.0), -24.6),
        (1_000.0, cuts(LOW_OFF, 1_000.0), -3.0),
        (100.0, cuts(LOW_OFF, 1_000.0), 0.0),
        (500.0, cuts(200.0, 1_000.0), -0.4),
    ] {
        let level = level_of(hz, settings);
        assert!(
            (level - wanted).abs() < 0.2,
            "{hz} Hz: {level} dB, {wanted} dB"
        );
    }
}

#[test]
fn the_rms_level_of_a_sine_is_three_db_under_its_peak() {
    let rms = Settings {
        is_rms: true,
        ..PLAIN
    };
    let level = level_of(1_000.0, rms);
    assert!((level + 3.01).abs() < 0.1, "{level}");
    // Only the louder side counts: a sound on one side is not quieter.
    let mut detector = Detector::new(RATE);
    let mut one = FLOOR_DB;
    for (left, _) in sine(1_000.0, 1.0, 48_000) {
        one = detector.level((left, 0.0), rms);
    }
    assert!((one + 3.01).abs() < 0.2, "{one}");
}

/// After a sound the detector is quiet when silence gives the level of silence.
#[test]
fn the_detector_gets_quiet_after_a_sound() {
    let settings = Settings {
        is_rms: true,
        cuts: [100.0, 5_000.0],
    };
    let mut detector = Detector::new(RATE);
    for frame in sine(500.0, 1.0, 4_800) {
        detector.level(frame, settings);
    }
    assert!(!detector.is_quiet());
    let mut frames = 0;
    while !detector.is_quiet() {
        detector.level((0.0, 0.0), settings);
        frames += 1;
        assert!(frames < 96_000, "the detector does not get quiet");
    }
    assert_eq!(detector.level((0.0, 0.0), settings), FLOOR_DB);
    // The end of the range turns a cut off, and the next start has no old sound.
    detector.level((1.0, 1.0), settings);
    detector.level((1.0, 1.0), PLAIN);
    assert!(detector.is_quiet());
}

#[test]
fn a_point_has_the_extremes_since_the_last_one() {
    let mut detector = Detector::new(RATE);
    detector.finish((0.0, 0.0), -10.0, -3.0);
    assert_eq!(detector.take_trace(0.1, 0.0), None);
    detector.set_traced(true);
    assert!(detector.is_needed());
    for (level, reduction) in [(-20.0, -1.0), (-6.0, -4.0), (-30.0, -2.0)] {
        detector.finish((0.0, 0.0), level, reduction);
    }
    let point = |level, reduction| {
        Some(TracePoint {
            seconds: 0.1,
            level,
            reduction,
            ..TracePoint::SILENCE
        })
    };
    assert_eq!(detector.take_trace(0.1, -2.0), point(-6.0, -4.0));
    // The frames of a skip are silence, and the reduction goes on.
    assert_eq!(detector.take_trace(0.1, -1.5), point(FLOOR_DB, -1.5));
}
