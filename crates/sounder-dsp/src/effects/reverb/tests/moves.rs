//! Changes while a sound runs: no click, a hold without loss, and silence.

use super::*;

/// Run a sound with changes at frame 48 000. Give the output from there on.
fn run_with(values: &[f32], input: &[(f32, f32)], changes: &[(usize, f32)]) -> Vec<(f32, f32)> {
    let mut device = Reverb::new(RATE, values);
    let mut frames = input.to_vec();
    let (before, after) = frames.split_at_mut(48_000);
    device.process_frames(before);
    for (index, value) in changes {
        device.set_param(*index, *value);
    }
    device.process_frames(after);
    frames.split_off(47_900)
}

/// Give the peak of a signal above 4 kHz: a click of a low sine is there.
fn clicks(frames: &[(f32, f32)]) -> f32 {
    let mut filters = [Biquad::new(); 3];
    for filter in &mut filters {
        filter.set(BiquadShape::HighPass, 4_000.0, 0.707, 0.0, RATE);
    }
    (frames.iter().enumerate()).fold(0.0, |peak: f32, (n, frame)| {
        let start = (frame.0 - frames[0].0, frame.1 - frames[0].1);
        let out = filters
            .iter_mut()
            .fold(start, |f, filter| filter.process(f.0, f.1));
        // The filter starts in a sound.
        if n < 90 {
            peak
        } else {
            peak.max(out.0.abs()).max(out.1.abs())
        }
    })
}

/// Give the largest step between two frames.
fn step(frames: &[(f32, f32)]) -> f32 {
    frames.windows(2).fold(0.0, |step, pair| {
        let (a, b) = (pair[0], pair[1]);
        step.max((b.0 - a.0).abs()).max((b.1 - a.1).abs())
    })
}

/// Changes of each value, and back again.
#[test]
fn a_change_has_no_click() {
    let mut runs: Vec<(Vec<f32>, (usize, f32))> = Vec::new();
    for from in Kind::ALL {
        for to in Kind::ALL.into_iter().filter(|to| *to != from) {
            runs.push((wet(from, &[]), (TYPE, to.value())));
        }
    }
    let hall = wet(Kind::Hall, &[]);
    let changes = [
        (SIZE, 0.0),
        (SIZE, 1.0),
        (PRE_DELAY, 0.2),
        (FREEZE, 1.0),
        (LOW_CUT, 300.0),
        (HIGH_CUT, 1_000.0),
        (BALANCE, -1.0),
        (MODULATION, 1.0),
        (DECAY, 0.1),
        (MIX, 0.0),
        (DUCKING, 1.0),
        (DIFFUSION, 0.0),
        (WIDTH, 0.0),
    ];
    for (index, value) in changes {
        runs.push((hall.clone(), (index, value)));
        runs.push((wet(Kind::Hall, &[(index, value)]), (index, hall[index])));
    }
    let low = sine(100.0, 0.5, 96_000);
    let hiss = noise(96_000, 0.3);
    for (values, change) in runs {
        // A click of a sine is above 4 kHz: without a change -103 dB is there.
        let click = 20.0 * clicks(&run_with(&values, &low, &[change])).log10();
        let name = format!("{} {change:?}", Kind::from_value(values[TYPE]).name());
        assert!(click < -58.0, "{name}: {click} dB");
        for input in [&low, &hiss] {
            let mut after = values.clone();
            after[change.0] = change.1;
            let still =
                step(&run_with(&values, input, &[])).max(step(&run_with(&after, input, &[])));
            let moved = step(&run_with(&values, input, &[change]));
            assert!(moved < still * 1.1 + 0.02, "{name}: {moved}, still {still}");
        }
    }
}

/// Automation moves Size and Pre-delay the whole time.
#[test]
fn a_size_that_moves_all_the_time_has_no_click() {
    let mut device = Reverb::new(RATE, &wet(Kind::Hall, &[]));
    let mut frames = sine(100.0, 0.5, 96_000);
    for (n, part) in frames.chunks_mut(512).enumerate() {
        let place = (n as f32 * 0.05).sin() * 0.5 + 0.5;
        device.set_param(SIZE, place);
        device.set_param(PRE_DELAY, 0.2 * (1.0 - place));
        device.process_frames(part);
    }
    let click = 20.0 * clicks(&frames[24_000..]).log10();
    assert!(click < -58.0, "{click} dB");
}

/// Give a device with a sound that is frozen after one second.
fn frozen(kind: Kind, modulation: f32) -> Reverb {
    let mut device = Reverb::new(RATE, &wet(kind, &[(MODULATION, modulation)]));
    device.process_frames(&mut noise(48_000, 0.3));
    device.set_param(FREEZE, 1.0);
    device
}

fn silence(device: &mut Reverb, seconds: f32) -> Vec<f32> {
    let mut frames = vec![(0.0, 0.0); (seconds * RATE) as usize];
    device.process_frames(&mut frames);
    sides(&frames)[0].clone()
}

#[test]
fn the_freeze_holds_each_octave_and_lets_go() {
    let levels = |signal: &[f32]| OCTAVES.map(|hz| db(energy(&octave(signal, hz, RATE)[4_800..])));
    for kind in TANKS {
        for modulation in [0.0, 1.0] {
            let mut device = frozen(kind, modulation);
            silence(&mut device, 1.0);
            let start = levels(&silence(&mut device, 2.0));
            // Another Size, a new Decay and new sound do not change the hold.
            device.set_param(SIZE, 0.1);
            device.set_param(DECAY, 0.3);
            silence(&mut device, 56.0);
            let end = levels(&silence(&mut device, 2.0));
            for (a, b) in start.iter().zip(end) {
                assert!(
                    (a - b).abs() < 1.0,
                    "{} {modulation}: {start:?} {end:?}",
                    kind.name()
                );
            }
            assert!(!device.skip_silence(512) && device.has_echo());
            device.set_param(DECAY, 2.0);
            device.set_param(MODULATION, 0.0);
            device.set_param(FREEZE, 0.0);
            silence(&mut device, 0.1);
            let shown = Response::new(&wet(kind, &[(SIZE, 0.1)]), RATE).decay_seconds(1_000.0);
            let sound = decay_time(&octave(&silence(&mut device, 4.0), 1_000.0, RATE), RATE);
            assert!(
                (sound / shown - 1.0).abs() < 0.1,
                "{} {sound} {shown}",
                kind.name()
            );
        }
    }
}

#[test]
fn a_hold_of_ten_minutes_does_not_grow() {
    sounder_core::denormal::flush_denormals();
    let mut device = frozen(Kind::Ambience, 0.0);
    silence(&mut device, 1.0);
    let level = |device: &mut Reverb| db(energy(&silence(device, 5.0)));
    let start = level(&mut device);
    for _ in 0..59 {
        silence(&mut device, 10.0);
    }
    let change = level(&mut device) - start;
    assert!(change.abs() < 0.1, "{change} dB");
}

/// Only new sound stays out of a frozen tail. Its reflections sound.
#[test]
fn a_frozen_tail_takes_no_new_sound() {
    let mut device = Reverb::new(RATE, &tail(Kind::Hall, &[(FREEZE, 1.0)]));
    let mut frames = noise(48_000, 0.5);
    device.process_frames(&mut frames);
    assert!(frames.iter().all(|frame| *frame == (0.0, 0.0)));
    device.set_param(BALANCE, 0.0);
    let mut frames = noise(48_000, 0.5);
    device.process_frames(&mut frames);
    assert!(energy(&sides(&frames)[0]) > 1.0);
}

/// The device sleeps after the tail, and only then.
#[test]
fn the_silence_after_a_tail_costs_nothing() {
    let mut device = Reverb::new(RATE, &wet(Kind::Hall, &[(MODULATION, 1.0)]));
    assert!(device.skip_silence(512) && device.at_rest());
    device.process_frames(&mut noise(4_800, 0.5));
    let mut seconds = 0.0;
    while !device.skip_silence(480) {
        assert!(device.has_echo() && !device.at_rest());
        silence(&mut device, 0.01);
        seconds += 0.01;
    }
    assert!((4.0..10.0).contains(&seconds), "{seconds} s");
    // The same value again, as automation sends it, does not wake it.
    device.set_param(MIX, 1.0);
    assert!(device.at_rest());
    device.set_param(MIX, 0.5);
    assert!(!device.at_rest());
    silence(&mut device, 0.05);
    assert!(device.at_rest());
    // A pre-delay of a wet sound waits in the line.
    let mut device = Reverb::new(RATE, &wet(Kind::Hall, &[(PRE_DELAY, 0.2)]));
    device.process_frames(&mut noise(480, 0.5));
    assert!(silence(&mut device, 0.1).iter().all(|x| *x == 0.0));
    assert!(device.has_echo());
}

/// The window sees the peak of the wet signal, which falls slowly.
#[test]
fn the_shown_level_is_the_wet_level() {
    for kind in Kind::ALL {
        let mut device = Reverb::new(RATE, &wet(kind, &[(MIX, 0.2)]));
        assert_eq!(device.display_value(), -120.0);
        device.process_frames(&mut sine(500.0, 0.5, 48_000));
        let loud = device.display_value();
        assert!((-30.0..10.0).contains(&loud), "{} {loud}", kind.name());
        silence(&mut device, 3.0);
        assert!(device.display_value() < loud - 30.0, "{}", kind.name());
    }
}

#[test]
fn a_reset_clears_all_sound() {
    for kind in Kind::ALL {
        let mut device = Reverb::new(RATE, &wet(kind, &[]));
        device.process_frames(&mut noise(48_000, 0.5));
        device.reset();
        assert!(silence(&mut device, 0.5).iter().all(|x| *x == 0.0));
    }
}
