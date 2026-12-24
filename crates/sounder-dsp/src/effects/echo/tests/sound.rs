//! The sound of the full path: times, sides, drive, modulation, diffusion, reverse.

use super::*;

/// The seven ratios of the panel for the right side.
const RATIOS: [f32; 7] = [0.5, 2.0 / 3.0, 0.75, 1.0, 4.0 / 3.0, 1.5, 2.0];

/// A value that changes no sound turns the full path on.
const NEUTRAL: (usize, f32) = (WIDTH, 1.0 - f32::EPSILON);

const CLICK: [(f32, f32); 1] = [(1.0, 1.0)];

#[test]
fn the_parameters_have_their_places() {
    let names: Vec<&str> = PARAMS.iter().map(|info| info.name).collect();
    assert_eq!(
        names,
        [
            "Sync",
            "Time",
            "Feedback",
            "Ping-pong",
            "Low cut",
            "High cut",
            "Mix",
            "Triplet",
            "Right time",
            "Width",
            "Character",
            "Drive",
            "Modulation",
            "Mod rate",
            "Diffusion",
            "Reverse",
            "Freeze",
            "Ducking"
        ]
    );
    for (new, old) in PARAMS.iter().zip(&OLD_PARAMS) {
        let group = old.in_group(new.group);
        assert_eq!(*new, group, "{}", old.name);
    }
}

#[test]
fn the_full_path_without_a_function_sounds_as_the_plain_path() {
    for ping_pong in [0.0, 1.0] {
        let mut values = defaults(&PARAMS);
        values[PING_PONG] = ping_pong;
        let sound = noise(48_000, 0.5);
        let plain = render(&values, &sound, 2.0);
        values[NEUTRAL.0] = NEUTRAL.1;
        assert!(Echo::new(RATE, &values).full.runs);
        let full = render(&values, &sound, 2.0);
        for (n, (a, b)) in plain.iter().zip(&full).enumerate() {
            let far = (a.0 - b.0).abs().max((a.1 - b.1).abs());
            assert!(far < 1e-6, "{ping_pong} {n}: {a:?} {b:?}");
        }
    }
}

#[test]
fn a_click_comes_out_at_the_time_of_each_side() {
    for bpm in [90.0, 120.0, 174.0] {
        for (step, beats) in SYNC_BEATS.iter().enumerate().skip(1) {
            for triplet in [0.0, 1.0] {
                for ratio in RATIOS {
                    let values = wet(&[
                        (SYNC, step as f32),
                        (TRIPLET, triplet),
                        (RIGHT_TIME, ratio),
                        (WIDTH, 1.0),
                    ]);
                    let mut echo = Echo::new(RATE, &values);
                    echo.set_tempo(bpm);
                    // The glide to the tempo ends.
                    echo.process_frames(&mut vec![(0.0, 0.0); 4_832]);
                    let mut frames = vec![(0.0, 0.0); 4 * RATE as usize + 10];
                    frames[0] = (1.0, 1.0);
                    echo.process_frames(&mut frames);
                    let factor = if triplet > 0.5 { 2.0 / 3.0 } else { 1.0 };
                    let left = beats * factor * 60.0 / bpm * f64::from(RATE);
                    let longest = f64::from(4.0 * RATE);
                    for (side, time) in [left, left * f64::from(ratio)].into_iter().enumerate() {
                        let at = loudest(&frames, side) as f64;
                        let time = time.min(longest);
                        assert!(
                            (at - time).abs() <= 1.0,
                            "{bpm} {step} {ratio}: {at} {time}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn ping_pong_with_two_times_goes_from_side_to_side() {
    let values = wet(&[
        (TIME, 0.1),
        (RIGHT_TIME, 1.5),
        (PING_PONG, 1.0),
        (FEEDBACK, 0.8),
    ]);
    let frames = render(&values, &CLICK, 1.0);
    let hits: Vec<(usize, usize)> = (0..frames.len())
        .filter_map(|n| match frames[n] {
            (l, _) if l.abs() > 0.15 => Some((n, 0)),
            (_, r) if r.abs() > 0.15 => Some((n, 1)),
            _ => None,
        })
        .collect();
    let first = [
        (4_800, 0),
        (12_000, 1),
        (16_800, 0),
        (24_000, 1),
        (28_800, 0),
    ];
    assert_eq!(hits[..5], first);
}

#[test]
fn the_width_brings_both_sides_together() {
    let sound = noise(9_600, 0.5);
    let wide = render(&wet(&[(TIME, 0.1), (RIGHT_TIME, 1.5)]), &sound, 1.0);
    for width in [0.0, 0.4] {
        let frames = render(
            &wet(&[(TIME, 0.1), (RIGHT_TIME, 1.5), (WIDTH, width)]),
            &sound,
            1.0,
        );
        for (a, b) in wide.iter().zip(&frames) {
            let (mid, side) = ((a.0 + a.1) / 2.0, (a.0 - a.1) / 2.0 * width);
            assert!((b.0 - mid - side).abs() < 1e-6 && (b.1 - mid + side).abs() < 1e-6);
        }
    }
}

/// The levels of the first repeat of a sine against the input.
#[test]
fn the_drive_keeps_the_level_of_a_sine_of_12_db_under_full_scale() {
    // Drive, and the change in dB at -24, -12 and 0 dB.
    let tape = [
        (0.25, [0.3, -0.1, -3.6]),
        (0.5, [1.0, 0.1, -6.1]),
        (1.0, [5.6, 1.2, -9.2]),
    ];
    let digital = [(1.0, [6.1, 2.1, -9.1])];
    let all = tape.iter().map(|row| (0.0, row));
    for (character, (drive, levels)) in all.chain(digital.iter().map(|row| (1.0, row))) {
        for (input, change) in [-24.0_f32, -12.0, 0.0].into_iter().zip(levels) {
            let sound = sine(300.0, 10.0_f32.powf(input / 20.0), 24_000);
            let values = wet(&[(TIME, 0.5), (DRIVE, *drive), (CHARACTER, character)]);
            let out = render(&values, &sound, 1.0);
            let got = rms_db(&out[26_000..46_000]) - rms_db(&sound);
            println!("{character} {drive} {input}: {got:.2} model {change}");
            assert!((got - change).abs() < 1.0, "{drive} {input}: {got}");
        }
    }
}

fn rms_db(frames: &[(f32, f32)]) -> f32 {
    let sum: f64 = frames.iter().map(|f| f64::from(f.0).powi(2)).sum();
    10.0 * (sum / frames.len() as f64).log10() as f32
}

#[test]
fn quiet_repeats_fall_with_the_feedback_at_each_drive() {
    for drive in [0.0, 0.05, 0.5, 1.0] {
        for character in [0.0, 1.0] {
            let mut sound = sine(1_000.0, 0.01, 4_800);
            // The start and the end of the burst have no edge.
            for (n, frame) in sound.iter_mut().enumerate() {
                let level = (n.min(4_799 - n) as f32 / 480.0).min(1.0);
                *frame = (frame.0 * level, frame.1 * level);
            }
            let values = wet(&[
                (TIME, 0.25),
                (FEEDBACK, 0.5),
                (DRIVE, drive),
                (CHARACTER, character),
            ]);
            let out = render(&values, &sound, 2.0);
            let levels: Vec<f32> = (2..6)
                .map(|n| rms_db(&out[n * 12_000..n * 12_000 + 4_800]))
                .collect();
            for pair in levels.windows(2) {
                let fall = pair[0] - pair[1];
                assert!((fall - 6.02).abs() < 0.2, "{drive}: {fall} dB");
            }
        }
    }
}

/// Noise at full scale with 95 % feedback: the loop never runs away, and
/// after the noise it ends in exact silence.
#[test]
fn the_loop_never_runs_away() {
    sounder_core::denormal::flush_denormals();
    let sound = noise(10 * RATE as usize, 1.0);
    for character in [0.0, 1.0] {
        for drive in [0.0, 0.05, 0.1, 0.5, 1.0] {
            for (diffusion, reverse) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
                for time in [0.001, 0.05, 2.0] {
                    let mut values = wet(&[
                        (TIME, time),
                        (FEEDBACK, 0.95),
                        (CHARACTER, character),
                        (DRIVE, drive),
                        (DIFFUSION, diffusion),
                        (REVERSE, reverse),
                    ]);
                    if time == 2.0 {
                        values[RIGHT_TIME] = 2.0;
                    }
                    let name = format!("{character} {drive} {diffusion} {reverse} {time}");
                    let out = render(&values, &sound, 0.0);
                    let level = db(peak(&out));
                    let most = if drive >= 0.1 { 0.0 } else { 27.0 };
                    assert!(level.is_finite() && level < most, "{name}: {level} dB");
                }
            }
        }
    }
}

#[test]
fn a_tail_ends_in_silence_without_subnormal_numbers() {
    for (drive, diffusion, reverse) in [
        (0.0, 0.0, 0.0),
        (0.5, 0.0, 0.0),
        (0.0, 1.0, 0.0),
        (0.3, 0.0, 1.0),
    ] {
        let values = wet(&[
            (TIME, 0.05),
            (FEEDBACK, 0.95),
            (DRIVE, drive),
            (DIFFUSION, diffusion),
            (REVERSE, reverse),
            NEUTRAL,
        ]);
        let mut echo = Echo::new(RATE, &values);
        echo.process_frames(&mut noise(48_000, 1.0));
        let (mut seconds, mut heard) = (0, 0);
        while !echo.at_rest() {
            let waits = echo.has_echo();
            heard += usize::from(waits);
            let mut frames = vec![(0.0, 0.0); RATE as usize];
            echo.process_frames(&mut frames);
            // Nobody hears an echo that the engine can cut.
            let loud = frames.iter().any(|(l, r)| l.abs().max(r.abs()) > 2e-6);
            assert!(waits || !loud && !echo.has_echo());
            let (left, right): (Vec<f32>, Vec<f32>) = frames.into_iter().unzip();
            assert!(!has_subnormal(&left) && !has_subnormal(&right));
            seconds += 1;
            assert!(seconds < 60, "{drive} {diffusion} {reverse}");
        }
        println!("{drive} {diffusion} {reverse}: {seconds} s, an echo in {heard} s");
        assert!(heard > 2 && !echo.has_echo() && echo.skip_silence(512));
    }
}

/// The repeats of a cloud are in time: the middle of their energy is on the grid.
#[test]
fn the_diffusion_keeps_the_time_and_the_energy_of_each_repeat() {
    let run = |diffusion: f32| {
        let values = wet(&[
            (TIME, 1.0),
            (FEEDBACK, 0.95),
            (LOW_CUT, 20.0),
            (DIFFUSION, diffusion),
            NEUTRAL,
        ]);
        render(&values, &CLICK, 9.0)
    };
    // Give the energy, the middle and the spread of repeat `n` in ms.
    let measure = |frames: &[(f32, f32)], n: usize, side: usize| {
        let middle = n * 48_000;
        let part = frames[middle - 24_000..middle + 24_000].iter().enumerate();
        let (mut sum, mut first, mut second) = (0.0, 0.0, 0.0);
        for (at, frame) in part {
            let x = f64::from(if side == 0 { frame.0 } else { frame.1 });
            let ms = (at as f64 - 24_000.0) / 48.0;
            sum += x * x;
            first += x * x * ms;
            second += x * x * ms * ms;
        }
        let place = first / sum;
        (sum, place, (second / sum - place * place).sqrt())
    };
    let clean = run(0.0);
    for (diffusion, spread) in [(0.25, 5.0), (0.5, 10.5), (1.0, 27.7)] {
        let cloud = run(diffusion);
        for side in 0..2 {
            for n in [1, 2, 3, 4, 8] {
                let (energy, place, wide) = measure(&cloud, n, side);
                let (before, still, _) = measure(&clean, n, side);
                let change = 10.0 * (energy / before).log10();
                // A wide cloud is not all in the measured time.
                if spread * n as f64 <= 110.0 {
                    assert!((place - still).abs() < 1.0);
                    assert!(change.abs() < 0.2);
                }
                if n > 1 && n < 4 {
                    let wanted = spread * (n as f64 - 1.0);
                    assert!((wide / wanted - 1.0).abs() < 0.15, "{wide} {wanted}");
                }
            }
        }
    }
}

/// Give the largest change of the pitch in cents of a sine of 1 kHz, from
/// the times between its zero crossings.
fn largest_bend(frames: &[(f32, f32)], side: usize) -> f64 {
    let x: Vec<f64> = (frames.iter())
        .map(|f| f64::from(if side == 0 { f.0 } else { f.1 }))
        .collect();
    let crossings: Vec<f64> = (1..x.len())
        .filter(|n| x[n - 1] < 0.0 && x[*n] >= 0.0)
        .map(|n| n as f64 - x[n] / (x[n] - x[n - 1]))
        .collect();
    // The mean over some waves takes the noise of the measure away.
    (crossings.windows(9))
        .map(|w| (1_200.0 * (8.0 * 48.0 / (w[8] - w[0])).log2()).abs())
        .fold(0.0, f64::max)
}

#[test]
fn the_modulation_bends_the_pitch_by_30_cents_at_the_most() {
    let sound = sine(1_000.0, 0.5, 48_000 * 12);
    for character in [0.0, 1.0] {
        for (hz, least) in [(0.5, 20.0), (2.0, 20.0), (0.1, 5.0), (10.0, 14.0)] {
            let values = wet(&[
                (TIME, 0.25),
                (MODULATION, 1.0),
                (MOD_RATE, hz),
                (CHARACTER, character),
            ]);
            let out = render(&values, &sound, 0.0);
            for side in 0..2 {
                let bend = largest_bend(&out[20_000..], side);
                println!("{character} {hz} {side}: {bend:.1} cents");
                assert!(bend < 32.0 && bend > least, "{character} {hz}: {bend}");
            }
        }
    }
}

/// The transport of a song at a place in quarter notes.
fn song(beats: f64, bpm: f64) -> TransportInfo {
    TransportInfo {
        playing: true,
        tempo: bpm,
        beats,
        beats_per_frame: bpm / 60.0 / f64::from(RATE),
        ..TransportInfo::default()
    }
}

#[test]
fn a_reverse_window_gives_the_sound_backward() {
    // A free window starts with the first sound and has 12 000 frames.
    let values = wet(&[(TIME, 0.25), (REVERSE, 1.0)]);
    let ramp: Vec<(f32, f32)> = (1..=12_000).map(|n| (n as f32 / 12_000.0, 0.5)).collect();
    let out = render(&values, &ramp, 1.0);
    let at = |frame: usize| out[2 * 12_000 - 1 - frame].0;
    for frame in [500, 3_000, 9_000, 11_000] {
        let wanted = ramp[frame].0;
        assert!(
            (at(frame) - wanted).abs() < 1e-6,
            "{frame}: {} {wanted}",
            at(frame)
        );
    }
}

#[test]
fn a_hit_on_the_grid_grows_into_the_next_but_one_beat() {
    // A quarter note at 120 BPM has 24 000 frames; the song starts between two beats.
    let values = wet(&[(SYNC, 4.0), (REVERSE, 1.0)]);
    let mut echo = Echo::new(RATE, &values);
    let start = 7_000;
    echo.set_transport(&song(start as f64 / 24_000.0, 120.0));
    let mut frames = vec![(0.0, 0.0); 100_000];
    let beat = 24_000 - start;
    frames[beat] = (1.0, 1.0);
    // The engine tells the place again for each block.
    for (n, part) in frames.chunks_mut(512).enumerate() {
        echo.set_transport(&song((start + n * 512) as f64 / 24_000.0, 120.0));
        echo.process_frames(part);
    }
    for side in 0..2 {
        let at = loudest(&frames, side);
        let wanted = beat + 2 * 24_000 - 480;
        assert!(at.abs_diff(wanted) <= 2, "{at} {wanted}");
    }
}

#[test]
fn a_long_reverse_time_has_shorter_windows() {
    let rate = RATE;
    assert_eq!(shape::window(24_000.0, rate), (24_000.0, 1));
    assert_eq!(shape::window(96_000.0, rate), (48_000.0, 2));
    assert_eq!(shape::window(192_000.0, rate), (48_000.0, 4));
    assert_eq!(shape::window(48.0, rate), (960.0, 1));
}

/// A louder input makes the wet sound quieter, with the numbers of the reverb.
#[test]
fn the_ducking_follows_the_input() {
    let sound = sine(300.0, 1.0, 96_000);
    let mut echo = Echo::new(RATE, &wet(&[(TIME, 0.1), (DUCKING, 0.5)]));
    let mut frames = sound.clone();
    echo.process_frames(&mut frames);
    let level = db(peak(&frames[80_000..]));
    assert!((level + 12.0).abs() < 0.5, "{level} dB");
    assert!((echo.gain_reduction() + 12.0).abs() < 0.5);
    let shown = echo.display_value();
    assert!((shown + 12.0).abs() < 1.0, "{shown} dB");
}

#[test]
fn all_functions_work_at_each_rate() {
    for rate in [22_050.0, 44_100.0, 96_000.0, 192_000.0] {
        for reverse in [0.0, 1.0] {
            let values = wet(&[
                (TIME, 0.2),
                (RIGHT_TIME, 1.5),
                (FEEDBACK, 0.8),
                (DRIVE, 0.5),
                (MODULATION, 1.0),
                (DIFFUSION, 1.0),
                (DUCKING, 0.5),
                (REVERSE, reverse),
            ]);
            let mut echo = Echo::new(rate, &values);
            let mut frames = noise(rate as usize * 2, 0.5);
            echo.process_frames(&mut frames);
            let level = db(peak(&frames));
            assert!(
                (-30.0..0.0).contains(&level),
                "{rate} {reverse}: {level} dB"
            );
        }
    }
}
