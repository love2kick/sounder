//! Tests of the gate, the dynamics, the feedback and the width of a band.

use super::*;

/// The parameters of the band in most tests.
const B: BandParams = BAND[0];

/// A device with one band of the type `kind` and `changes`.
fn one(kind: Kind, changes: &[(usize, f32)]) -> Distortion {
    one_at(RATE, kind, changes)
}

fn one_at(rate: f32, kind: Kind, changes: &[(usize, f32)]) -> Distortion {
    let mut list = all(1, kind);
    list.extend(changes);
    Distortion::new(rate, &values(&list))
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-10).log10()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

/// Give the strongest frequency near `hz` in the ring after a burst.
fn ring(rate: f32, kind: Kind, hz: f32, drive: f32) -> f32 {
    let changes = [(B.feedback, 0.95), (B.feedback_freq, hz), (B.drive, drive)];
    let mut device = one_at(rate, kind, &changes);
    let mut input: Vec<(f32, f32)> = noise((rate / hz) as usize);
    input.iter_mut().for_each(|x| *x = (0.3 * x.0, 0.3 * x.0));
    input.resize((0.9 * rate) as usize, (0.0, 0.0));
    let out = left(&run(&mut device, &input));
    let tail = &out[(0.1 * rate) as usize..];
    let level = |step: i32| magnitude(tail, hz * (1.0 + step as f32 * 0.002), rate);
    let best = (-50..=50).max_by(|a, b| level(*a).total_cmp(&level(*b)));
    best.unwrap() as f32 * 0.2
}

/// A loop that is too short for a part of 32 frames is also in tune.
#[test]
fn the_feedback_rings_at_its_frequency() {
    for rate in [44_100.0, 192_000.0] {
        for (kind, drive) in [(Kind::Clean, 0.0), (Kind::Soft, 24.0), (Kind::Hard, 48.0)] {
            for hz in [30.0, 110.0, 440.0, 1_024.0] {
                let error = ring(rate, kind, hz, drive);
                assert!(error.abs() <= 3.0, "{rate} {kind:?} {hz} Hz: {error} %");
            }
        }
    }
}

/// The values for all functions of all bands.
fn full(kind: Kind) -> Vec<(usize, f32)> {
    let mut changes = all(4, kind);
    for (n, band) in BAND.iter().enumerate() {
        let n = n as f32;
        changes.extend([
            (band.gate, -50.0 + 10.0 * n),
            (band.gate_amount, 1.0 - 0.5 * n),
            (band.dynamics, 0.6 * n - 1.0),
            (band.feedback, 0.3 + 0.2 * n),
            (
                band.feedback_freq,
                [16.0, 300.0, 1_024.0, 700.0][n as usize],
            ),
            (band.spread, 0.5 * n - 1.0),
            (band.width, 0.5 * n),
        ]);
    }
    changes
}

#[test]
fn the_size_of_the_parts_does_not_change_the_samples_of_all_functions() {
    let mut start = full(Kind::Tube);
    start.push((BAND[1].kind, Kind::Clean.value()));
    let moves = [
        (BAND[1].feedback_freq, 1_000.0),
        (BAND[0].gate, -80.0),
        (BAND[1].feedback, 0.0),
        (BAND[2].kind, Kind::Clean.value()),
        (COUNT, 1.0),
        (BAND[1].dynamics, 0.0),
        (BAND[1].gate, -80.0),
        (BAND[1].dynamics, 0.9),
        (BAND[0].state, STATE_BYPASS),
        (BAND[0].state, STATE_ON),
    ];
    let input: Vec<_> = (noise(14_000).iter().enumerate())
        // Loud and quiet parts move the gates.
        .map(|(n, x)| match n / 700 % 2 {
            0 => *x,
            _ => (0.0, x.1 * 0.01),
        })
        .collect();
    let run_parts = |size: usize| {
        let mut device = device(&start);
        let mut out = Vec::new();
        for (n, block) in input.chunks(1_000).enumerate() {
            if let Some((index, value)) = n.checked_sub(2).and_then(|n| moves.get(n)) {
                device.set_param(*index, *value);
            }
            for part in block.chunks(size) {
                out.extend(run(&mut device, part));
            }
        }
        out
    };
    let whole = run_parts(1_000);
    for size in [1, 7, 32] {
        assert_eq!(run_parts(size), whole, "{size}");
    }
}

#[test]
fn a_mono_input_gives_the_samples_of_two_channels_with_all_functions() {
    let (mut mono, mut stereo) = (device(&full(Kind::Soft)), device(&full(Kind::Soft)));
    stereo.mono = false;
    let input: Vec<_> = noise(6_000).iter().map(|x| (x.0, x.0)).collect();
    assert_eq!(run(&mut mono, &input), run(&mut stereo, &input));
    let input = noise(3_000);
    assert_eq!(run(&mut mono, &input), run(&mut stereo, &input));
}

/// The feedback at its limits: the output stays bounded, and it ends after the input.
#[test]
fn the_feedback_stays_bounded_and_ends_after_the_input() {
    sounder_core::denormal::flush_denormals();
    for kind in Kind::ALL {
        for (drive, extra) in [(48.0_f32, 0.0_f32), (48.0, 1.0), (0.0, -1.0), (-12.0, 0.0)] {
            let changes = [
                (B.drive, drive),
                (B.feedback, 0.95),
                (B.feedback_freq, 1_024.0 / (2.0 + drive.abs())),
                (B.shape, extra.max(0.0)),
                (B.bias, extra),
                (B.dynamics, extra),
                (B.spread, 1.0),
            ];
            let mut device = one(kind, &changes);
            let mut out = left(&run(&mut device, &noise(48_000)));
            out.extend(left(&run(&mut device, &sine(97.0, 1.0, 48_000))));
            let loud = peak(&out);
            // Without a feedback the curves and their gain can give this level too.
            assert!(loud < 8.0, "{kind:?} {drive} {extra}: {loud}");
            let silence = [(0.0, 0.0); 4_800];
            let mut tail = Vec::new();
            let mut seconds = 0.0;
            while !device.skip_silence(1) && seconds < 9.0 {
                tail.extend(left(&run(&mut device, &silence)));
                seconds += 0.1;
            }
            let late = peak(&tail[2 * 48_000.min(tail.len() / 2)..]);
            assert!(late < 1e-4, "{kind:?} {drive}: {late}");
            assert!(!has_subnormal(&tail), "{kind:?}");
            assert!(seconds < 5.0, "{kind:?} {drive} {extra}: {seconds} s");
        }
    }
}

/// A feedback does not make a band much louder: the knob is safe while the song plays.
#[test]
fn the_feedback_keeps_the_level_of_a_band() {
    for kind in Kind::ALL {
        for drive in [0.0, 12.0, 48.0] {
            let input: Vec<_> = noise(48_000)
                .iter()
                .map(|x| (0.3 * x.0, 0.3 * x.0))
                .collect();
            let level = |feedback| {
                let mut device = one(kind, &[(B.drive, drive), (B.feedback, feedback)]);
                db(rms(&left(&run(&mut device, &input))[12_000..]))
            };
            let change = level(0.95) - level(0.0);
            assert!(change.abs() < 5.0, "{kind:?} {drive}: {change} dB");
        }
    }
}

/// The name, the other values, the parameter that turns and its values.
type Turn<'a> = (&'a str, &'a [(usize, f32)], usize, &'a [f32]);

/// A turn of each knob in one step while a sine plays: no step in the output.
#[test]
fn a_quick_turn_of_each_knob_has_no_click() {
    let feedback = [(B.feedback, 0.8), (B.feedback_freq, 100.0)];
    let changes: &[Turn] = &[
        ("gate", &[], B.gate, &[-6.0, -30.0, -80.0, 0.0, -80.0]),
        (
            "gate amount",
            &[(B.gate, -6.0)],
            B.gate_amount,
            &[0.0, -1.0, 1.0],
        ),
        ("dynamics", &[], B.dynamics, &[1.0, -1.0, 0.0, -0.5, 0.0]),
        ("feedback", &[], B.feedback, &[0.95, 0.0, 0.5]),
        (
            "freq",
            &feedback,
            B.feedback_freq,
            &[1_024.0, 16.0, 300.0, 100.0],
        ),
        ("spread", &feedback, B.spread, &[1.0, -1.0, 0.0]),
        ("width", &[], B.width, &[0.0, 2.0, 1.0]),
        ("type", &feedback, B.kind, &[0.0, 1.0, 4.0, 0.0]),
        (
            "state",
            &feedback,
            B.state,
            &[STATE_BYPASS, STATE_ON, STATE_MUTE, STATE_ON],
        ),
        ("bands", &feedback, COUNT, &[1.0, 0.0, 3.0]),
    ];
    let input = sine(100.0, 0.25, 48_000);
    // Two channels that differ, for the width and the spread.
    let input: Vec<_> = input.iter().map(|x| (x.0, -0.4 * x.0)).collect();
    for kind in [Kind::Clean, Kind::Soft] {
        for (name, start, index, steps) in changes {
            for gap in [150, 4_000] {
                let mut list = start.to_vec();
                list.push((B.drive, 0.0));
                let mut device = one(kind, &list);
                let mut out = run(&mut device, &input[..9_600]);
                for (n, part) in input[9_600..].chunks(gap).enumerate() {
                    if let Some(value) = steps.get(n) {
                        device.set_param(*index, *value);
                    }
                    out.extend(run(&mut device, part));
                }
                let out = left(&out);
                // The feedback adds to the level of the sine.
                let step = largest_step(&out[4_800..], peak(&out));
                let level = db(peak(&out) / 0.25);
                assert!(step < 0.02, "{kind:?} {name} each {gap} frames: {step}");
                assert!(
                    level < 12.0,
                    "{kind:?} {name} each {gap} frames: {level} dB"
                );
            }
        }
    }
}

/// Give the gain in dB of a band for a sine of 200 Hz at `level` in dB.
fn gain_at(changes: &[(usize, f32)], level: f32) -> f32 {
    let input = sine(200.0, 10.0_f32.powf(level / 20.0), 48_000);
    let out = left(&run(&mut one(Kind::Clean, changes), &input));
    db(rms(&out[24_000..])) - db(rms(&left(&input[24_000..])))
}

#[test]
fn the_gate_opens_at_its_threshold_and_a_negative_amount_turns_it_around() {
    let gate =
        |amount: f32, level: f32| gain_at(&[(B.gate, -30.0), (B.gate_amount, amount)], level);
    assert!(gate(1.0, -34.0) < -100.0);
    assert!(gate(1.0, -29.0).abs() < 0.01);
    assert!((gate(0.5, -34.0) + 6.02).abs() < 0.05);
    assert!(gate(-1.0, -34.0).abs() < 0.01);
    assert!(gate(-1.0, -29.0) < -100.0);
    assert!((gate(-0.5, -29.0) + 6.02).abs() < 0.05);
    assert_eq!(gate(0.0, -34.0), 0.0);
}

/// The gate of a high band hears the full input: the kick opens the gate of the hats.
#[test]
fn the_gate_of_each_band_hears_the_full_input() {
    let changes = [(COUNT, 1.0), (SPLIT, 1_000.0), (BAND[1].gate, -20.0)];
    let high = sine(6_000.0, 0.01, 24_000);
    let level = |low: f32| {
        let input: Vec<_> = (high.iter().zip(sine(50.0, low, 24_000)))
            .map(|(a, b)| (a.0 + b.0, a.1 + b.1))
            .collect();
        magnitude(
            &left(&run(&mut device(&changes), &input))[12_000..],
            6_000.0,
            RATE,
        )
    };
    let (closed, open) = (level(0.0), level(0.5));
    assert!(closed < 1e-5 && open > 0.005, "{closed} {open}");
}

/// Sounds near the threshold and a sound that fades: the gate moves one time.
#[test]
fn the_gate_does_not_chatter_and_does_not_click() {
    for hz in [25.0, 50.0, 440.0] {
        // From -20 dB to -60 dB in 2 s, with a wave on the level like a room.
        let input: Vec<_> = (sine(hz, 1.0, 96_000).iter().enumerate())
            .map(|(n, x)| {
                let time = n as f32 / RATE;
                let level = -20.0 - 20.0 * time + (TAU * 7.0 * time).sin();
                x.0 * 10.0_f32.powf(level / 20.0)
            })
            .map(|x| (x, x))
            .collect();
        let mut device = one(Kind::Clean, &[(B.gate, -40.0), (B.gate_release, 0.02)]);
        let mut moves = 0;
        let mut out = Vec::new();
        for frame in input.chunks(1) {
            let was_open = device.bands[0].gate.is_open();
            out.extend(left(&run(&mut device, frame)));
            moves += usize::from(device.bands[0].gate.is_open() != was_open);
        }
        assert_eq!(moves, 2, "{hz} Hz: one time open, one time closed");
        // The end of the sound at -43 dB is not a step.
        let step = largest_step(&out[48_000..], 0.01 * hz / 100.0);
        assert!(step < 0.0005, "{hz} Hz: {step}");
        assert_eq!(peak(&out[90_000..]), 0.0, "{hz} Hz");
    }
}

#[test]
fn thick_lifts_quiet_sounds_and_sharp_lifts_attacks() {
    let thick = [(B.dynamics, -1.0)];
    let (quiet, loud) = (gain_at(&thick, -40.0), gain_at(&thick, -6.0));
    assert!(
        (quiet - 16.8).abs() < 1.0 && loud.abs() < 0.05,
        "{quiet} {loud}"
    );
    assert!((gain_at(&[(B.dynamics, -0.5)], -40.0) - quiet / 2.0).abs() < 0.5);
    let sharp = [(B.dynamics, 1.0)];
    assert!(gain_at(&sharp, -20.0).abs() < 1.0, "a long sound stays");

    // A burst after silence: its first 5 ms get louder, the rest stays.
    let mut input = vec![(0.0, 0.0); 4_800];
    input.extend(sine(1_000.0, 0.1, 24_000));
    input.extend(sine(1_000.0, 0.02, 4_800));
    let run = |amount: f32| left(&run(&mut one(Kind::Clean, &[(B.dynamics, amount)]), &input));
    let (plain, sharp, thick) = (run(0.0), run(1.0), run(-1.0));
    let change = |out: &[f32], from: usize, frames: usize| {
        let place = DELAY + 4_800 + from..DELAY + 4_800 + from + frames;
        db(rms(&out[place.clone()]) / rms(&plain[place]))
    };
    let (start, later) = (change(&sharp, 0, 240), change(&sharp, 12_000, 4_800));
    assert!(start > 8.0 && later.abs() < 1.0, "{start} {later}");
    // The tail gets lower.
    assert!(change(&sharp, 25_000, 2_000) < -2.0);
    // The loud start does not get the gain of the silence before it.
    let start = change(&thick, 48, 240);
    assert!(start < 6.0, "{start}");
}

/// A turn of the dynamics in a sound is not an attack.
#[test]
fn the_dynamics_go_on_without_a_jump() {
    for amount in [-1.0, 1.0] {
        let mut device = one(Kind::Clean, &[]);
        let input = sine(200.0, 0.25, 9_600);
        run(&mut device, &input);
        device.set_param(B.dynamics, amount);
        let out = left(&run(&mut device, &input));
        assert!(peak(&out) < 0.27, "{amount}: {}", peak(&out));
    }
}

#[test]
fn the_width_changes_the_sides_and_the_spread_the_channels_of_the_feedback() {
    let (l, r) = (sine(500.0, 0.2, 9_600), sine(900.0, 0.2, 9_600));
    let input: Vec<_> = l.iter().zip(&r).map(|(l, r)| (l.0, r.0)).collect();
    let out =
        |changes: &[(usize, f32)]| run(&mut one(Kind::Clean, changes), &input)[4_800..].to_vec();
    let mono = out(&[(B.width, 0.0)]);
    assert!(mono.iter().all(|x| x.0 == x.1));
    let side = |frames: &[(f32, f32)]| rms(&frames.iter().map(|x| x.0 - x.1).collect::<Vec<_>>());
    let ratio = side(&out(&[(B.width, 2.0)])) / side(&out(&[]));
    assert!((ratio - 2.0).abs() < 0.01, "{ratio}");

    // A burst on the left side: where does its first repeat come?
    let mut input = vec![(0.0, 0.0); 9_600];
    input[..200].iter_mut().zip(&l).for_each(|(x, l)| x.0 = l.0);
    let repeat = |spread: f32| {
        let changes = [
            (B.feedback, 0.5),
            (B.feedback_freq, 16.0),
            (B.spread, spread),
        ];
        let out = run(&mut one(Kind::Clean, &changes), &input);
        let (l, r): (Vec<f32>, Vec<f32>) = out[2_900..4_000].iter().copied().unzip();
        [peak(&l), peak(&r)]
    };
    let ([a, b], [c, d], [e, f]) = (repeat(1.0), repeat(0.0), repeat(-1.0));
    assert!(a > 0.08 && b == 0.0, "{a} {b}");
    assert!(c > 0.04 && c == d, "{c} {d}");
    assert!(e == 0.0 && f > 0.08, "{e} {f}");
}

/// The engine lets a silent device sleep only when nothing in it moves on.
#[test]
fn a_device_rests_only_after_its_gate_and_its_loop() {
    let click = |changes: &[(usize, f32)]| {
        let mut device = one(Kind::Clean, changes);
        let mut input = vec![(0.5, 0.5); 100];
        input.resize(1_000, (0.0, 0.0));
        run(&mut device, &input);
        let first = (device.at_rest(), device.has_echo());
        // The slow follower needs 15 times its 300 ms from 0.5 to the floor.
        run(&mut device, &vec![(0.0, 0.0); 48_000 * 6]);
        assert!(device.at_rest() && !device.has_echo());
        first
    };
    assert_eq!(click(&[]), (true, false));
    assert_eq!(click(&[(B.gate, -40.0)]), (false, false));
    assert_eq!(click(&[(B.dynamics, 0.5)]), (false, false));
    assert_eq!(click(&[(B.feedback, 0.5)]), (false, true));
}

/// The functions of a band that does not distort do nothing.
#[test]
fn a_bypassed_band_ignores_all_functions() {
    let mut changes = full(Kind::Soft);
    changes.extend([(COUNT, 0.0), (B.state, STATE_BYPASS)]);
    let input = noise(3_000);
    let out = run(&mut device(&changes), &input);
    assert_eq!(out[DELAY..], input[..input.len() - DELAY]);
}

/// The live level of the window has the gate and the dynamics in it.
#[test]
fn the_watched_level_is_the_one_before_the_curve() {
    let level = |changes: &[(usize, f32)]| {
        let mut device = one(Kind::Soft, changes);
        device.set_param(WATCH, 1.0);
        run(&mut device, &sine(200.0, 0.01, 24_000));
        device.display_value()
    };
    // -40 dB and a drive of 12 dB.
    assert!((level(&[]) + 28.0).abs() < 0.3);
    assert!(level(&[(B.gate, -20.0)]) < -100.0);
    assert!((level(&[(B.dynamics, -1.0)]) + 11.2).abs() < 1.0);
}
