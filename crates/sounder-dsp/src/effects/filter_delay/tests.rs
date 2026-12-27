//! Tests of the filter delay.

use super::*;
use crate::analysis::{has_subnormal, rms};
use crate::effects::testing::{clicks, noise, sine};
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn params(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    params
}

/// Give the values with only line 2 on, without the dry sound.
fn only_line_2(changes: &[(usize, f32)]) -> Vec<f32> {
    let alone = [
        (DRY, 0.0),
        (param(0, VOLUME), -60.0),
        (param(2, VOLUME), -60.0),
        (param(1, VOLUME), 0.0),
        (param(1, FEEDBACK), 0.0),
    ];
    params(&[&alone[..], changes].concat())
}

fn run(device: &mut FilterDelay, mut sound: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    device.process_frames(&mut sound);
    sound
}

fn left(frames: &[(f32, f32)]) -> Vec<f32> {
    frames.iter().map(|frame| frame.0).collect()
}

/// Give the frame of the largest output after an impulse, with only line 2 on.
fn echo_frame(changes: &[(usize, f32)], tempo: f64) -> usize {
    let mut device = FilterDelay::new(RATE, &only_line_2(changes));
    device.set_tempo(tempo);
    // A glide to the tempo time: wait for it before the impulse.
    run(&mut device, vec![(0.0, 0.0); 9_600]);
    let mut sound = vec![(0.0, 0.0); 30_000];
    sound[0] = (1.0, 1.0);
    let out = left(&run(&mut device, sound));
    assert!(!has_subnormal(&out));
    let loudest = |a: &(usize, &f32), b: &(usize, &f32)| a.1.abs().total_cmp(&b.1.abs());
    out.iter().enumerate().max_by(loudest).unwrap().0
}

#[test]
fn free_time_gives_the_echo_at_that_time() {
    let frame = echo_frame(&[(param(1, SYNC), 0.0), (param(1, TIME), 0.1)], 120.0);
    // The band-pass rings: the peak is close after the delay.
    assert!((4_800..4_900).contains(&frame), "{frame}");
}

#[test]
fn synced_time_follows_the_tempo() {
    // 1/8 at 120 BPM is 0.25 s.
    let frame = echo_frame(&[(param(1, SYNC), 2.0)], 120.0);
    assert!((12_000..12_100).contains(&frame), "{frame}");
}

#[test]
fn dry_only_passes_the_input() {
    let quiet = [0, 1, 2].map(|line| (param(line, VOLUME), -60.0));
    let mut device = FilterDelay::new(RATE, &params(&quiet));
    let (l, r) = device.process(0.5, -0.25);
    assert!((l - 0.5).abs() < 1e-6 && (r + 0.25).abs() < 1e-6);
}

/// Each offset of each line has its own index and its own name.
#[test]
fn each_index_has_a_line_and_an_offset() {
    let ends = [
        "sync", "time", "freq", "feedback", "pan", "volume", "type", "Q",
    ];
    for line in 0..LINES {
        for (offset, end) in ends.iter().enumerate() {
            let index = param(line, offset);
            assert_eq!(line_of(index), Some((line, offset)));
            assert_eq!(PARAMS[index].name, format!("Line {} {end}", line + 1));
        }
    }
    assert_eq!([line_of(DRY), line_of(COUNT)], [None, None]);
}

/// The picture has the levels of sines through each filter, for one and for three turns.
#[test]
fn the_response_is_the_one_of_the_sound() {
    for kind in 0..4 {
        for quality in [0.5, OLD_QUALITY, 8.0] {
            for hz in [200.0, 850.0, 1_000.0, 1_120.0, 6_000.0] {
                let values = only_line_2(&[
                    (param(1, SYNC), 0.0),
                    // The place between two frames matters at high frequencies.
                    (param(1, TIME), 24_000.4 / RATE),
                    (param(1, FEEDBACK), 0.9),
                    (param(1, FREQUENCY), 1_000.0),
                    (param(1, TYPE), kind as f32),
                    (param(1, QUALITY), quality),
                ]);
                let response = Response::new(&values, 120.0, RATE);
                let mut device = FilterDelay::new(RATE, &values);
                let mut sound = sine(hz, 0.5, 20_000);
                let level = rms(&left(&sound));
                sound.resize(96_000, (0.0, 0.0));
                let out = left(&run(&mut device, sound));
                for turns in [1, 3] {
                    // The middle of the repeat, where the filter is settled.
                    let part = &out[turns * 24_000 + 10_000..][..9_000];
                    let db = 20.0 * (rms(part) / level / 0.9_f32.powi(turns as i32 - 1)).log10();
                    let wanted = response.db(1, hz, turns);
                    assert!(
                        (db - wanted).abs() < 0.2 || wanted < -70.0,
                        "{kind} {quality} {hz} {turns}: {db}, not {wanted}"
                    );
                }
            }
        }
    }
}

/// The level of a repeat is the highest one of its curve.
#[test]
fn a_repeat_has_the_level_of_its_loudest_frequency() {
    for kind in 0..4 {
        for quality in [0.5, 1.0, 8.0] {
            let values = params(&[
                (param(0, TYPE), kind as f32),
                (param(0, QUALITY), quality),
                (param(0, FEEDBACK), 0.5),
                (param(0, VOLUME), -6.0),
                (param(0, PAN), 0.0),
            ]);
            let response = Response::new(&values, 120.0, RATE);
            let second = response.repeats(0).nth(1).unwrap();
            assert_eq!((second.line, second.number, second.seconds), (0, 2, 0.5));
            let sweep = (0..3_000).map(|n| 20.0 * 1_000.0_f32.powf(n as f32 / 3_000.0));
            let top = sweep.map(|hz| response.db(0, hz, 2)).fold(-99.0, f32::max);
            for gain in second.gains {
                let db = 20.0 * gain.log10();
                let wanted = top - 6.0 + 20.0 * 0.5_f32.log10();
                assert!((db - wanted).abs() < 0.1, "{kind} {quality}: {db} {wanted}");
            }
        }
    }
}

/// The loop does not get louder at the highest feedback with each filter.
#[test]
fn the_highest_feedback_is_stable_with_each_filter() {
    for kind in 0..4 {
        for (quality, hz) in [(0.5, 50.0), (8.0, 300.0), (8.0, 18_000.0)] {
            let changes: Vec<_> = (0..LINES)
                .flat_map(|line| {
                    [
                        (param(line, TYPE), kind as f32),
                        (param(line, QUALITY), quality),
                        (param(line, FREQUENCY), hz),
                        (param(line, FEEDBACK), 0.95),
                        (param(line, SYNC), 0.0),
                        (param(line, TIME), 0.01 + 0.003 * line as f32),
                        (param(line, VOLUME), 0.0),
                    ]
                })
                .collect();
            let mut device = FilterDelay::new(RATE, &params(&changes));
            let loud = run(&mut device, noise(96_000, 1.0));
            let peak = loud.iter().fold(0.0_f32, |p, f| p.max(f.0.abs()));
            assert!(peak < 40.0, "{kind} {quality}: {peak}");
            let mut last = f32::MAX;
            for _ in 0..4 {
                let level = rms(&left(&run(&mut device, vec![(0.0, 0.0); 48_000])));
                assert!(level < 0.5 * last, "{kind} {quality}: {level} {last}");
                last = level.max(1e-6);
            }
        }
    }
}

/// A change of a value during a low sine has no click.
#[test]
fn a_change_has_no_click() {
    let sound = || sine(60.0, 0.5, 96_000);
    let start = [
        (param(1, SYNC), 0.0),
        (param(1, TIME), 0.11),
        (param(1, FREQUENCY), 120.0),
        (param(1, FEEDBACK), 0.6),
    ];
    let still = clicks(&run(
        &mut FilterDelay::new(RATE, &only_line_2(&start)),
        sound(),
    ));
    for (offset, values) in [
        (TYPE, [1.0, 2.0]),
        (TYPE, [3.0, 0.0]),
        (QUALITY, [8.0, 0.5]),
        (FREQUENCY, [2_000.0, 60.0]),
        (TIME, [0.2, 0.05]),
        (SYNC, [2.0, 1.0]),
        (PAN, [1.0, -1.0]),
    ] {
        let mut device = FilterDelay::new(RATE, &only_line_2(&start));
        let mut out = Vec::new();
        for (n, block) in sound().chunks(240).enumerate() {
            // The second change of each pair comes during the fade of the first one.
            if n % 40 == 20 || n % 40 == 21 {
                device.set_param(param(1, offset), values[n % 2]);
            }
            out.extend(run(&mut device, block.to_vec()));
        }
        let level = clicks(&out);
        assert!(level < still + 3e-3, "{offset}: {level}, still {still}");
    }
}

/// The trace has the level of each line only while a panel shows it.
#[test]
fn the_trace_has_the_level_of_each_line() {
    let values = params(&[(param(1, VOLUME), -12.0), (param(2, VOLUME), -60.0)]);
    let mut device = FilterDelay::new(RATE, &values);
    device.set_traced(true);
    run(&mut device, sine(1_500.0, 0.5, 96_000));
    device.take_trace(2.0);
    run(&mut device, sine(1_500.0, 0.5, 9_600));
    let point = device.take_trace(0.2).unwrap();
    let [first, second, third] = point.bands.map(|band| band.level);
    // Line 2 has the sine in the middle of its band and repeats it with 40 %.
    assert!((-24.0..-12.0).contains(&second), "{second}");
    assert!(first > -60.0 && first < 0.0, "{first}");
    assert_eq!(third, -120.0);
    assert_eq!(point.level, first.max(second));
}
