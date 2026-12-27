//! Tests of the analyzer with sines of a known level.

use std::f32::consts::TAU;

use super::*;
use crate::spectrum::Spectrum;

/// Give frames of a sine at `hz` with the gains of the left and of the right side.
fn sine(hz: f32, sides: [f32; 2], frames: usize, rate: f32) -> Vec<[f32; 2]> {
    (0..frames)
        .map(|n| (f64::from(hz) * n as f64 / f64::from(rate)).fract() as f32)
        .map(|phase| sides.map(|gain| gain * (TAU * phase).sin()))
        .collect()
}

fn with(signals: Signals, average: Option<f32>) -> Setup {
    Setup {
        signals,
        average,
        ..Setup::default()
    }
}

#[test]
fn each_signal_has_its_level_at_its_frequency() {
    for (signals, sides, wanted) in [
        (Signals::Sum, [1.0, 1.0], [0.0, FLOOR_DB]),
        (Signals::Sum, [1.0, -1.0], [FLOOR_DB, FLOOR_DB]),
        (Signals::Sides, [1.0, 0.1], [0.0, -20.0]),
        (Signals::Sides, [0.0, 1.0], [FLOOR_DB, 0.0]),
        (Signals::MidSide, [1.0, 1.0], [0.0, FLOOR_DB]),
        (Signals::MidSide, [1.0, 0.0], [-6.02, -6.02]),
        (Signals::MidSide, [1.0, -1.0], [FLOOR_DB, 0.0]),
    ] {
        let mut analyzer = Analyzer::new(with(signals, None));
        // The middle of band 128. The start of the sine has all frequencies: it falls away.
        analyzer.push(&sine(3_000.0, sides, 96_000, 48_000.0));
        for (curve, wanted) in analyzer.curves().iter().zip(wanted) {
            let level = curve.level_at(3_000.0, 1.0);
            let is_near = (level - wanted).abs() < 0.1 || level.max(wanted) < -100.0;
            assert!(is_near, "{signals:?} {sides:?}: {level} {wanted}");
            assert!(curve.level_at(300.0, 1.02) < -60.0);
        }
    }
}

/// The curve "Peaks" of the sum is the spectrum that the device had before.
#[test]
fn the_peaks_of_the_sum_are_the_old_spectrum() {
    let mut frames = sine(440.0, [0.5, 0.2], 8_192, 48_000.0);
    for (frame, high) in frames
        .iter_mut()
        .zip(sine(6_100.0, [0.0, 0.1], 8_192, 48_000.0))
    {
        frame[1] += high[1];
    }
    let mut analyzer = Analyzer::default();
    analyzer.push(&frames);
    let mut old = Spectrum::default();
    for hop in frames.chunks(1_024) {
        let mono: Vec<f32> = hop.iter().map(|[l, r]| 0.5 * (l + r)).collect();
        old.push(&mono);
        old.update(HOP_SECONDS);
    }
    let band = 48_000.0 / 2_048.0;
    for n in 1..1_000 {
        let hz = n as f32 * band;
        let (new, old) = (
            analyzer.curves()[0].level_at(hz, 1.0),
            old.level_at(hz, 1.0, 48_000.0),
        );
        // The old one stops at -96 dB. Under -85 dB the rounding of the FFT counts.
        assert!(
            (new - old).abs() < 0.3 || new.max(old) < -85.0,
            "{hz}: {new} {old}"
        );
    }
}

#[test]
fn the_peak_has_its_frequency_and_its_level() {
    for (size, hz) in [(2_048, 1_003.0), (8_192, 41.2), (4_096, 440.0)] {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let mut analyzer = Analyzer::new(Setup {
                rate,
                size,
                ..Setup::default()
            });
            assert_eq!(analyzer.curves()[0].peak(), None);
            analyzer.push(&sine(hz, [0.5; 2], 40_000, rate));
            let (found, db) = analyzer.curves()[0].peak().unwrap();
            assert!((found - hz).abs() < 1.0, "{size}, {rate}: {found}");
            assert!((db + 6.0).abs() < 0.3, "{size}, {rate}: {db}");
        }
    }
}

/// A slow average needs its time, and the peaks go up at once.
#[test]
fn an_average_goes_to_the_level_in_its_time() {
    let level = |average| {
        let mut analyzer = Analyzer::new(with(Signals::Sum, average));
        analyzer.push(&sine(3_000.0, [1.0; 2], 48_000, 48_000.0));
        analyzer.curves()[0].level_at(3_000.0, 1.0)
    };
    assert!(level(None).abs() < 0.1);
    // One second: the part 1 - exp(-1 / average) of the power.
    for (average, wanted) in [(0.3, -0.16), (1.0, -2.0), (4.0, -6.55)] {
        let found = level(Some(average));
        assert!((found - wanted).abs() < 0.25, "{average}: {found}");
    }
}

#[test]
fn the_held_levels_stay_until_the_user_clears_them() {
    let mut analyzer = Analyzer::default();
    analyzer.push(&sine(3_000.0, [1.0; 2], 8_192, 48_000.0));
    analyzer.push(&vec![[0.0; 2]; 96_000]);
    let level = |curve: &Curve| curve.level_at(3_000.0, 1.0);
    assert!(level(&analyzer.curves()[0]) < -80.0);
    assert!(level(&analyzer.held()[0]).abs() < 0.1);
    analyzer.clear_held();
    assert!(level(&analyzer.held()[0]) < -80.0);
}

#[test]
fn a_line_has_the_sound_at_its_place_and_the_memory_has_a_limit() {
    let mut analyzer = Analyzer::default();
    let place = |hz: f32| ((hz / 20.0).ln() / 1_000.0_f32.ln() * LINE_PLACES as f32) as usize;
    analyzer.push(&sine(1_000.0, [1.0; 2], 1_024 * 4, 48_000.0));
    assert_eq!(analyzer.line_count(), 4);
    let line = analyzer.line(3);
    let highest = (0..LINE_PLACES).max_by_key(|n| line[*n]).unwrap();
    assert!(highest.abs_diff(place(1_000.0)) <= 1, "{highest}");
    assert!(line[place(8_000.0)].db() < -60.0);
    let memory = analyzer.lines.len();
    analyzer.push(&vec![[0.0; 2]; 1_024 * (LINES + 5)]);
    assert_eq!(analyzer.line_count(), LINES as u64 + 9);
    assert_eq!(
        (analyzer.lines.len(), analyzer.lines.capacity()),
        (memory, memory)
    );
    // The loud lines are gone.
    assert!(analyzer.lines.iter().all(|level| level.db() < -100.0));
}

#[test]
fn a_frozen_analyzer_stands_still_and_silence_stops_the_picture() {
    let mut analyzer = Analyzer::default();
    assert!(!analyzer.moves(true));
    analyzer.push(&sine(1_000.0, [0.5; 2], 4_096, 48_000.0));
    assert!(analyzer.moves(false));
    analyzer.is_frozen = true;
    let count = analyzer.line_count();
    analyzer.push(&vec![[0.0; 2]; 48_000]);
    assert_eq!(analyzer.line_count(), count);
    assert!(!analyzer.moves(true));
    analyzer.is_frozen = false;
    analyzer.push(&vec![[0.0; 2]; 48_000 * 4]);
    // The curve is at the bottom, but the sound is still in the spectrogram.
    assert!(!analyzer.moves(false) && analyzer.moves(true));
}

/// Another average keeps all, another length keeps the spectrogram, other signals start again.
#[test]
fn new_values_keep_what_they_can() {
    let mut analyzer = Analyzer::default();
    analyzer.push(&sine(3_000.0, [1.0; 2], 8_192, 48_000.0));
    let level = |a: &Analyzer| a.curves()[0].level_at(3_000.0, 1.0);
    analyzer.set_up(with(Signals::Sum, Some(1.0)));
    assert!(level(&analyzer).abs() < 0.1);
    analyzer.set_up(Setup {
        size: 4_096,
        ..analyzer.setup()
    });
    assert_eq!((level(&analyzer), analyzer.line_count()), (FLOOR_DB, 8));
    analyzer.push(&sine(3_000.0, [1.0; 2], 48_000, 48_000.0));
    analyzer.set_up(with(Signals::Sides, Some(1.0)));
    assert_eq!(level(&analyzer), FLOOR_DB);
}

/// The time of one analysis. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn analysis_times() {
    for size in [2_048, 4_096, 8_192] {
        let mut analyzer = Analyzer::new(Setup {
            size,
            signals: Signals::MidSide,
            ..Setup::default()
        });
        let frames = sine(700.0, [0.5, 0.2], 1_024, 48_000.0);
        let mut times: Vec<f64> = (0..5_000)
            .map(|_| {
                let start = std::time::Instant::now();
                analyzer.push(std::hint::black_box(&frames));
                start.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        times.sort_by(f64::total_cmp);
        let [a, b, c] = [0.5, 0.99, 0.999].map(|p| times[(p * times.len() as f64) as usize]);
        println!("{size}: {a:.1} / {b:.1} / {c:.1} us each 21 ms");
    }
}
