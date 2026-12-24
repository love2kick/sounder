//! Changes while a sound runs: no click, an exact hold, and silence.

use super::*;

/// A delay with many repeats and all its functions free.
fn rich(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut all = vec![(TIME, 0.3), (FEEDBACK, 0.6)];
    all.extend_from_slice(changes);
    wet(&all)
}

/// Run a sound with changes at frame 48 000. Give the output from there on.
fn run_with(values: &[f32], input: &[(f32, f32)], changes: &[(usize, f32)]) -> Vec<(f32, f32)> {
    let mut device = Echo::new(RATE, values);
    let mut frames = input.to_vec();
    let (before, after) = frames.split_at_mut(48_000);
    device.process_frames(before);
    for (index, value) in changes {
        device.set_param(*index, *value);
    }
    device.process_frames(after);
    frames.split_off(47_900)
}

#[test]
fn a_change_has_no_click() {
    let base = rich(&[(MODULATION, 0.3), (DRIVE, 0.2)]);
    let digital = rich(&[(CHARACTER, 1.0)]);
    let still_values = rich(&[]);
    let mut runs: Vec<(Vec<f32>, (usize, f32))> = Vec::new();
    let mut both = |values: &[f32], change: (usize, f32)| {
        let mut other = values.to_vec();
        other[change.0] = change.1;
        runs.push((values.to_vec(), change));
        runs.push((other, (change.0, values[change.0])));
    };
    for values in [&base, &still_values, &digital] {
        for change in [
            (PING_PONG, 1.0),
            (CHARACTER, 1.0 - values[CHARACTER]),
            (REVERSE, 1.0),
            (FREEZE, 1.0),
            (DRIVE, 1.0),
            (MODULATION, 1.0),
            (DIFFUSION, 1.0),
            (WIDTH, 0.0),
            (DUCKING, 1.0),
            (MIX, 0.0),
            (FEEDBACK, 0.0),
        ] {
            both(values, change);
        }
    }
    for change in [
        (TIME, 0.05),
        (TIME, 1.0),
        (SYNC, 4.0),
        (RIGHT_TIME, 2.0),
        (RIGHT_TIME, 0.5),
    ] {
        both(&digital, change);
    }
    let low = sine(100.0, 0.5, 120_000);
    let hiss = noise(120_000, 0.3);
    let mut worst = -120.0_f32;
    for (values, change) in runs {
        // A click of a sine is above 4 kHz.
        let mut after = values.clone();
        after[change.0] = change.1;
        let click = db(clicks(&run_with(&values, &low, &[change])));
        // The hard curve has overtones there too.
        let still = [&values, &after].map(|values| db(clicks(&run_with(values, &low, &[]))));
        let name = format!("{change:?} character {}", values[CHARACTER]);
        println!("{name}: {click:.1} dB, still {still:.1?}");
        if click > still[0].max(still[1]) + 1.0 {
            worst = worst.max(click);
        }
        assert!(
            click < still[0].max(still[1]).max(-53.0) + 3.0,
            "{name}: {click} dB"
        );
        for input in [&low, &hiss] {
            let still =
                step(&run_with(&values, input, &[])).max(step(&run_with(&after, input, &[])));
            let moved = step(&run_with(&values, input, &[change]));
            assert!(moved < still * 1.1 + 0.02, "{name}: {moved}, still {still}");
        }
    }
    println!("worst {worst:.1} dB");
}

/// Right time in the character Tape: a bend of the pitch, no edge.
#[test]
fn a_tape_bends_the_pitch_and_digital_does_not() {
    let sound = sine(1_000.0, 0.5, 120_000);
    for (character, bends) in [(0.0, true), (1.0, false)] {
        let values = rich(&[(CHARACTER, character), (FEEDBACK, 0.0), (MIX, 1.0)]);
        let out = run_with(&values, &sound, &[(TIME, 0.33)]);
        // Count the waves in the 0.1 s of the glide: 30 % more delay takes 30 waves away.
        let part = &out[100..4_900];
        let waves = part
            .windows(2)
            .filter(|w| w[0].0 < 0.0 && w[1].0 >= 0.0)
            .count();
        assert_eq!(waves < 80, bends, "{character}: {waves}");
    }
}

/// Automation of the time in `Digital`: each 50 ms a new place, no click.
#[test]
fn a_time_that_moves_all_the_time_has_no_click() {
    let mut device = Echo::new(RATE, &rich(&[(CHARACTER, 1.0), (DIFFUSION, 0.5)]));
    let mut frames = sine(100.0, 0.5, 144_000);
    for (n, part) in frames.chunks_mut(512).enumerate() {
        let place = (n as f32 * 0.05).sin() * 0.5 + 0.5;
        device.set_param(TIME, 0.1 + 0.4 * place);
        device.process_frames(part);
    }
    let click = db(clicks(&frames[24_000..]));
    assert!(click < -50.0, "{click} dB");
}

/// Give a delay that holds a sound from the end of the first second.
fn frozen(changes: &[(usize, f32)]) -> Echo {
    let mut device = Echo::new(RATE, &rich(changes));
    device.process_frames(&mut noise(48_000, 0.3));
    device.set_param(FREEZE, 1.0);
    device
}

fn silence(device: &mut Echo, frames: usize) -> Vec<(f32, f32)> {
    let mut frames = vec![(0.0, 0.0); frames];
    device.process_frames(&mut frames);
    frames
}

#[test]
fn the_freeze_holds_each_bit() {
    // Times with a part of a frame, two times, and Ping-pong with both.
    let cases: [(&[(usize, f32)], usize); 5] = [
        (&[(TIME, 0.123_456)], 5_926),
        (&[(TIME, 0.05), (RIGHT_TIME, 1.5)], 2 * 3_600),
        (&[(TIME, 0.05), (RIGHT_TIME, 1.5), (PING_PONG, 1.0)], 6_000),
        (&[(TIME, 0.001), (DRIVE, 0.5)], 48),
        (&[(TIME, 0.1), (DIFFUSION, 1.0), (MODULATION, 1.0)], 4_800),
    ];
    for (changes, length) in cases {
        let mut device = frozen(changes);
        // The modulation ends in half a second.
        silence(&mut device, length * 2 + 48_000);
        let second = silence(&mut device, length);
        for _ in 0..1_000 {
            silence(&mut device, length);
        }
        assert!(peak(&second) > 0.05, "{changes:?} {}", peak(&second));
        assert_eq!(silence(&mut device, length), second, "{changes:?}");
        // New values of the loop and a new sound do not change it.
        for (index, value) in [(FEEDBACK, 0.1), (TIME, 0.4), (LOW_CUT, 500.0)] {
            device.set_param(index, value);
        }
        device.process_frames(&mut noise(length * 40, 0.5));
        assert_eq!(silence(&mut device, length), second, "{changes:?}");
        assert!(device.has_echo() && !device.at_rest() && !device.skip_silence(512));
    }
}

#[test]
fn a_hold_of_ten_minutes_ends_with_the_feedback() {
    let mut device = frozen(&[(TIME, 0.25), (FEEDBACK, 0.5)]);
    silence(&mut device, 24_000);
    let start = silence(&mut device, 12_000);
    for _ in 0..600 {
        silence(&mut device, 48_000);
    }
    assert_eq!(silence(&mut device, 12_000), start);
    device.set_param(FREEZE, 0.0);
    let mut levels: Vec<f32> = (0..5)
        .map(|_| {
            let part = silence(&mut device, 12_000);
            let sum: f64 = part.iter().map(|f| f64::from(f.0).powi(2)).sum();
            10.0 * (sum as f32).log10()
        })
        .collect();
    // The first turn plays the held sound, then each turn is 6 dB quieter.
    levels.remove(0);
    for pair in levels.windows(2) {
        assert!((pair[0] - pair[1] - 6.02).abs() < 0.8, "{levels:?}");
    }
    while !device.at_rest() {
        silence(&mut device, 4_800);
    }
}

/// The size of the calls does not change a bit, also with a skip of the silence.
#[test]
fn each_size_of_the_calls_gives_the_same_bits() {
    let all = [
        (RIGHT_TIME, 1.5),
        (PING_PONG, 1.0),
        (DRIVE, 0.4),
        (MODULATION, 1.0),
        (DUCKING, 0.5),
        (WIDTH, 0.7),
    ];
    let mut cases = vec![rich(&all), rich(&[(TIME, 0.001), (MODULATION, 1.0)])];
    for extra in [(DIFFUSION, 0.8), (REVERSE, 1.0), (CHARACTER, 1.0)] {
        let mut values = rich(&all);
        values[extra.0] = extra.1;
        cases.push(values);
    }
    let mut sound = noise(20_000, 0.5);
    sound.resize(9 * 48_000, (0.0, 0.0));
    sound.extend(noise(20_011, 0.5));
    for values in cases {
        let run = |size: usize, skips: bool| {
            let mut device = Echo::new(RATE, &values);
            device.set_param(FEEDBACK, 0.1);
            let mut frames = sound.clone();
            let mut skipped = 0;
            for (n, part) in frames.chunks_mut(size).enumerate() {
                if n * size == 3_584 * 3 {
                    device.set_param(TIME, 0.2);
                    device.set_param(LOW_CUT, 300.0);
                }
                let silent = skips && part.iter().all(|frame| *frame == (0.0, 0.0));
                if silent && device.skip_silence(part.len()) {
                    skipped += part.len();
                } else {
                    device.process_frames(part);
                }
            }
            (frames, skipped)
        };
        let (reference, _) = run(512, false);
        for size in [1, 7, 32] {
            assert!(run(size, false).0 == reference, "{values:?} {size}");
        }
        let (skipping, skipped) = run(512, true);
        assert!(
            skipping == reference && skipped > 48_000,
            "{values:?} {skipped}"
        );
    }
}

#[test]
fn a_jump_of_the_song_has_no_click_in_reverse() {
    let mut device = Echo::new(RATE, &rich(&[(SYNC, 4.0), (REVERSE, 1.0)]));
    let mut frames = sine(100.0, 0.5, 144_000);
    for (n, part) in frames.chunks_mut(512).enumerate() {
        // A jump about each second, at a tempo that moves.
        let jump = (n / 90) as f64 * 1.37;
        let bpm = 120.0 + n as f64 * 0.05;
        device.set_tempo(bpm);
        device.set_transport(&TransportInfo {
            playing: true,
            tempo: bpm,
            beats: jump + (n * 512) as f64 / 24_000.0,
            beats_per_frame: bpm / 60.0 / 48_000.0,
            ..TransportInfo::default()
        });
        device.process_frames(part);
    }
    let click = db(clicks(&frames[24_000..]));
    assert!(click < -50.0, "{click} dB");
}

/// A sound that waits in the line keeps the device awake.
#[test]
fn the_silence_between_two_repeats_is_no_rest() {
    for changes in [vec![], vec![(MODULATION, 1.0)], vec![(REVERSE, 1.0)]] {
        let mut device = Echo::new(RATE, &wet(&[(TIME, 1.0)]));
        for (index, value) in changes {
            device.set_param(index, value);
        }
        silence(&mut device, 48_000);
        assert!(device.at_rest() && !device.has_echo());
        device.process_frames(&mut noise(480, 0.5));
        assert_eq!(peak(&silence(&mut device, 40_000)), 0.0);
        assert!(device.has_echo() && !device.at_rest() && !device.skip_silence(512));
        assert!(peak(&silence(&mut device, 96_000)) > 0.1);
        silence(&mut device, 5 * 48_000);
        assert!(device.at_rest() && !device.has_echo() && device.skip_silence(512));
        assert_eq!(device.display_value(), -120.0);
    }
}

/// Without a sound in the line, a synth can set Ping-pong with no fade.
#[test]
fn a_switch_in_silence_acts_at_once_and_all_functions_go_off_again() {
    let mut device = Echo::new(RATE, &wet(&[(TIME, 0.1)]));
    device.set_param(PING_PONG, 1.0);
    assert!(!device.full.runs);
    device.process_frames(&mut noise(48_000, 0.5));
    let defaults = defaults(&PARAMS);
    let on = [
        (PING_PONG, 0.0),
        (RIGHT_TIME, 2.0),
        (WIDTH, 0.5),
        (CHARACTER, 1.0),
        (DRIVE, 1.0),
        (MODULATION, 1.0),
        (DIFFUSION, 1.0),
        (REVERSE, 1.0),
        (FREEZE, 1.0),
        (DUCKING, 1.0),
    ];
    for (index, value) in on {
        device.set_param(index, value);
        assert!(device.full.runs, "{}", PARAMS[index].name);
        device.process_frames(&mut noise(12_000, 0.5));
        device.set_param(index, defaults[index]);
        // The ducking ends with its gain, the modulation in half a second.
        device.process_frames(&mut noise(48_000, 0.5));
        assert!(!device.full.runs, "{}", PARAMS[index].name);
    }
}

#[test]
fn a_reset_clears_all_sound() {
    for extra in [(DIFFUSION, 1.0), (REVERSE, 1.0), (FREEZE, 1.0), (MIX, 1.0)] {
        let mut device = Echo::new(RATE, &rich(&[]));
        device.process_frames(&mut noise(20_000, 0.5));
        device.set_param(extra.0, extra.1);
        device.process_frames(&mut noise(20_000, 0.5));
        device.reset();
        assert_eq!(peak(&silence(&mut device, 48_000)), 0.0, "{extra:?}");
    }
}
