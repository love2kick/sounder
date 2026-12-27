use super::*;
use crate::analysis::{has_subnormal, magnitude, peak};
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn run(changes: &[(usize, f32)], hz: f32, amplitude: f32) -> Vec<f32> {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    let mut device = Saturator::new(RATE, &params);
    (0..48_000)
        .map(|n| {
            let x = amplitude * (std::f32::consts::TAU * hz * n as f32 / RATE).sin();
            device.process(x, x).0
        })
        .collect()
}

#[test]
fn drive_makes_odd_harmonics() {
    let out = run(&[(DRIVE, 24.0)], 1_000.0, 0.5);
    let third = magnitude(&out[4_800..], 3_000.0, RATE);
    assert!(third > 0.05, "{third}");
    assert!(!has_subnormal(&out));
}

#[test]
fn hard_curve_stays_near_the_output_level() {
    let out = run(
        &[(DRIVE, 36.0), (CURVE, 2.0), (OUTPUT, -6.0206)],
        100.0,
        0.9,
    );
    // The half-band filter rings a little after the clip edges.
    assert!(peak(&out) < 0.6, "{}", peak(&out));
}

/// A quiet sine through the tape curve is nearly the input: at each mix
/// the level stays, so the two paths do not cancel.
#[test]
fn each_mix_keeps_the_level_of_the_high_frequencies() {
    for hz in [1_000.0, 10_000.0, 14_000.0] {
        let level = |mix: f32| {
            let out = run(&[(DRIVE, 0.0), (MIX, mix)], hz, 0.01);
            magnitude(&out[4_800..], hz, RATE)
        };
        let (dry, wet) = (level(0.0), level(1.0));
        for mix in [0.25, 0.5, 0.75] {
            let expected = dry + (wet - dry) * mix;
            let ratio = level(mix) / expected;
            assert!((ratio - 1.0).abs() < 0.002, "{hz} Hz, {mix}: {ratio}");
        }
    }
}

#[test]
fn dry_mix_gives_the_delayed_input() {
    let out = run(&[(MIX, 0.0)], 440.0, 0.5);
    // The delay of the oversampler: half a frame less than the latency.
    let delay = LATENCY as f32 - 0.5;
    for (n, y) in out.iter().enumerate().skip(1_000).take(100) {
        let x = 0.5 * (std::f32::consts::TAU * 440.0 * (n as f32 - delay) / RATE).sin();
        assert!((y - x).abs() < 1e-3, "frame {n}: {y} {x}");
    }
}

#[test]
fn small_signal_with_soft_curve_keeps_its_level() {
    // A quiet sine goes through the near-linear part of the curve.
    let out = run(&[(DRIVE, 0.0), (CURVE, 1.0)], 1_000.0, 0.01);
    let level = magnitude(&out[4_800..], 1_000.0, RATE);
    assert!((level - 0.01).abs() < 0.000_5, "{level}");
}

/// A mono input runs one oversampler with the samples of two.
#[test]
fn a_mono_input_gives_the_samples_of_the_two_channel_path() {
    let params = defaults(&PARAMS);
    let mut mono = Saturator::new(RATE, &params);
    let mut stereo = Saturator::new(RATE, &params);
    for n in 0..4_800 {
        let x = 0.7 * (std::f32::consts::TAU * 330.0 * n as f32 / RATE).sin();
        let (left, right) = mono.process(x, x);
        assert_eq!(left, right);
        assert_eq!(left, stereo.process(x, 0.1).0, "frame {n}");
    }
}

/// The saturator before the drawn curve, the tone and the DC filter.
struct Old {
    ramps: Ramps<COUNT>,
    oversamplers: [Oversampler2x; 2],
    dry: DryDelay,
}

impl Old {
    fn new(params: &[f32]) -> Self {
        Self {
            ramps: Ramps::new(&PARAMS, params, RATE),
            oversamplers: [Oversampler2x::new(); 2],
            dry: DryDelay::new(),
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let (drive, output) = gains(&self.ramps);
        let curve = self.ramps.get(CURVE) as usize;
        let shape = |x: f32| match curve {
            0 => x / (1.0 + x.abs()),
            1 => crate::approx::tanh_fine(x),
            2 => x.clamp(-1.0, 1.0),
            _ => (x * std::f32::consts::FRAC_PI_2).sin(),
        };
        let mut wet = [left, right];
        for (sample, oversampler) in wet.iter_mut().zip(&mut self.oversamplers) {
            *sample = oversampler.process(*sample, |x| shape(x * drive)) * output;
        }
        let amount = self.ramps.get(MIX);
        let dry = self.dry.process(left, right, amount);
        mix(dry, (wet[0], wet[1]), amount)
    }
}

/// A sound with noise, a sine and an offset between the sides.
fn sound(n: usize) -> (f32, f32) {
    let x = (n as f32 * 0.031).sin();
    let noise = ((n as u32).wrapping_mul(0x9E37_79B9) >> 16) as f32 / 65_536.0 - 0.5;
    (0.8 * x + 0.2 * noise, 0.5 * x * x - 0.3 * noise)
}

fn device(changes: &[(usize, f32)]) -> Saturator {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    Saturator::new(RATE, &params)
}

/// FX-1: with the old values the samples are the old ones, bit for bit, also
/// while the values move and when the curve changes.
#[test]
fn an_old_saturator_keeps_its_samples() {
    for curve in 0..4 {
        for amount in [1.0, 0.4] {
            let params = [12.0, curve as f32, -3.0, amount];
            let (mut old, mut new) = (Old::new(&params), Saturator::new(RATE, &params));
            for n in 0..24_000 {
                let change = match n {
                    6_000 => Some((DRIVE, 30.0)),
                    6_300 => Some((OUTPUT, -12.0)),
                    9_000 => Some((MIX, 0.7)),
                    12_000 => Some((CURVE, ((curve + 1) % 4) as f32)),
                    12_100 => Some((CURVE, ((curve + 2) % 4) as f32)),
                    _ => None,
                };
                if let Some((index, value)) = change {
                    old.ramps.set(index, value);
                    new.set_param(index, value);
                }
                let (left, right) = sound(n);
                let right = if n < 3_000 { left } else { right };
                assert_eq!(
                    old.process(left, right),
                    new.process(left, right),
                    "{curve}, {n}"
                );
            }
        }
    }
}

#[test]
fn the_patch_and_the_old_projects_have_the_old_curves() {
    assert_eq!(OLD_PARAMS[CURVE].steps, ["Soft", "Tape", "Hard", "Fold"]);
    assert_eq!(OLD_RANGE_PARAMS[CURVE].max, 3.0);
    assert_eq!(PARAMS[CURVE].steps.len(), 8);
    assert_eq!(PARAMS[CURVE].steps[FREE as usize], "Free");
    for (index, info) in PARAMS.iter().enumerate().filter(|(n, _)| *n != CURVE) {
        assert_eq!(OLD_RANGE_PARAMS[index].name, info.name);
        assert_eq!(
            (OLD_RANGE_PARAMS[index].min, OLD_RANGE_PARAMS[index].max),
            (info.min, info.max)
        );
    }
}

/// The three curves of the distortion have the harmonics that their hints promise.
#[test]
fn the_new_curves_have_their_harmonics() {
    let parts = |curve: f32| {
        let out = run(&[(DRIVE, 12.0), (CURVE, curve)], 1_000.0, 0.5);
        [1_000.0, 2_000.0, 3_000.0].map(|hz| magnitude(&out[4_800..], hz, RATE))
    };
    for curve in [4.0, 5.0] {
        let [first, second, _] = parts(curve);
        assert!(second > 0.05 * first, "{curve}: {first} {second}");
    }
    let [first, second, third] = parts(6.0);
    assert!(
        second < 1e-3 && third > 0.05 * first,
        "{first} {second} {third}"
    );
}

/// A straight free curve is the hard curve, and the points change the sound.
#[test]
fn the_free_curve_follows_its_points() {
    let hard = run(&[(DRIVE, 18.0), (CURVE, 2.0)], 200.0, 0.5);
    let free = run(&[(DRIVE, 18.0), (CURVE, FREE)], 200.0, 0.5);
    for (a, b) in hard.iter().zip(&free) {
        assert!((a - b).abs() < 1e-5, "{a} {b}");
    }
    let transfer = |changes: &[(usize, f32)]| {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        Transfer::new(&params)
    };
    let changes = [(CURVE, FREE), (POINT + 5, 0.9), (POINT, 0.2)];
    let drawn = transfer(&changes);
    assert!((drawn.shape(0.5) - 0.9).abs() < 1e-6);
    assert!((drawn.shape(-3.0) - 0.2).abs() < 1e-6);
    // The points can copy each other curve.
    let tape = transfer(&[(CURVE, 1.0)]);
    let mut copy = tape.points().to_vec();
    copy.push((CURVE, FREE));
    let copy = transfer(&copy);
    for n in -100..=100 {
        let x = n as f32 / 100.0;
        assert!((copy.shape(x) - tape.shape(x)).abs() < 5e-3, "{x}");
    }
}

/// The picture has the output of the device for a slow signal.
#[test]
fn the_transfer_curve_is_the_one_of_the_device() {
    let mut params = defaults(&PARAMS);
    (params[DRIVE], params[OUTPUT], params[MIX]) = (9.0, -4.0, 0.8);
    for curve in 0..8 {
        params[CURVE] = curve as f32;
        let transfer = Transfer::new(&params);
        for x in [-0.7, -0.2, 0.3, 0.9] {
            let mut device = Saturator::new(RATE, &params);
            let mut out = 0.0;
            for _ in 0..200 {
                out = device.process(x, x).0;
            }
            assert!((out - transfer.at(x)).abs() < 1e-3, "{curve} {x}: {out}");
        }
    }
    assert!((Transfer::new(&params).straight(0.5) - 0.5 * (1.0 + 0.8 * 0.7783)).abs() < 1e-3);
}

/// A change to a new curve and a moved point have a fade: the output has no jump.
#[test]
fn a_change_of_a_new_curve_has_no_click() {
    let mut device = device(&[(DRIVE, 6.0), (CURVE, 1.0)]);
    let mut last = 0.0_f32;
    let mut largest = 0.0_f32;
    for n in 0..48_000 {
        match n {
            10_000 => device.set_param(CURVE, FREE),
            // During the fade: the next one starts after it.
            10_100 => device.set_param(POINT + 5, -0.8),
            10_200 => device.set_param(POINT + 4, 0.7),
            20_000 => device.set_param(CURVE, 4.0),
            30_000 => device.set_param(CURVE, 0.0),
            _ => {}
        }
        // A constant input: each step of the output comes from the change.
        let y = device.process(0.25, 0.25).0;
        if n > 1_000 {
            largest = largest.max((y - last).abs());
        }
        last = y;
        if n == 19_999 {
            let free = [
                (CURVE, FREE),
                (POINT + 5, -0.8),
                (POINT + 4, 0.7),
                (DRIVE, 6.0),
            ];
            let mut params = defaults(&PARAMS);
            free.iter()
                .for_each(|(index, value)| params[*index] = *value);
            assert!((y - Transfer::new(&params).at(0.25)).abs() < 1e-3);
        }
    }
    assert!(largest > 0.0 && largest < 0.01, "{largest}");
}

#[test]
fn the_tone_changes_the_wet_sound_before_and_after_the_curve() {
    // A quiet sound: the curve is nearly a line, so both places give the same tone.
    let level = |changes: &[(usize, f32)], hz: f32| {
        let changes = [changes, &[(DRIVE, 0.0)]].concat();
        20.0 * (magnitude(&run(&changes, hz, 0.001)[9_600..], hz, RATE) / 0.001).log10()
    };
    for index in [TONE_BEFORE, TONE_AFTER] {
        assert!((level(&[(index, 6.0)], 8_000.0) - 6.0).abs() < 0.5);
        assert!((level(&[(index, 6.0)], 50.0) + 6.0).abs() < 0.3);
        assert!(level(&[(index, 6.0), (MIX, 0.0)], 8_000.0).abs() < 0.1);
    }
    // One takes the other back.
    let both = [(TONE_BEFORE, 9.0), (TONE_AFTER, -9.0)];
    assert!(level(&both, 8_000.0).abs() < 0.1);
    // Before the curve the tone changes the harmonics: less bass goes into the drive.
    let harmonic = |tone: f32| {
        let out = run(&[(DRIVE, 12.0), (TONE_BEFORE, tone)], 100.0, 0.3);
        magnitude(&out[9_600..], 300.0, RATE)
    };
    assert!(harmonic(9.0) < 0.3 * harmonic(0.0));
}

/// The tones start and end without a jump.
#[test]
fn a_moved_tone_has_no_click() {
    let mut device = device(&[(DRIVE, 0.0), (CURVE, 2.0)]);
    let sine = |n: usize| 0.2 * (std::f32::consts::TAU * 100.0 * n as f32 / RATE).sin();
    let mut last = [0.0_f32; 2];
    for n in 0..48_000 {
        match n {
            10_000 => device.set_param(TONE_AFTER, 12.0),
            20_000 => device.set_param(TONE_AFTER, 0.0),
            30_000 => device.set_param(TONE_BEFORE, -12.0),
            _ => {}
        }
        let y = device.process(sine(n), sine(n)).0;
        // The second difference finds a corner that a slow sine does not have.
        let bend = y - 2.0 * last[1] + last[0];
        assert!(n < 100 || bend.abs() < 2e-3, "{n}: {bend}");
        last = [last[1], y];
    }
}

#[test]
fn the_dc_filter_removes_the_offset_of_an_uneven_curve() {
    let mean = |on: f32| {
        let changes = [(DRIVE, 18.0), (CURVE, 5.0), (DC_FILTER, on)];
        let out = run(&changes, 100.0, 0.5);
        let end = &out[24_000..];
        end.iter().sum::<f32>() / end.len() as f32
    };
    assert!(mean(0.0) > 0.1, "{}", mean(0.0));
    assert!(mean(1.0).abs() < 1e-3, "{}", mean(1.0));
}

/// FX-1 in the engine, which gives whole blocks: each old curve keeps its
/// samples, also while a value moves and when the other functions go on and off.
#[test]
fn the_blocks_of_an_old_saturator_keep_their_samples() {
    for curve in 0..4 {
        let params = [12.0, curve as f32, -3.0, 0.7];
        let (mut old, mut new) = (Old::new(&params), Saturator::new(RATE, &params));
        for block in 0..60 {
            if block == 20 {
                old.ramps.set(DRIVE, 25.0);
                new.set_param(DRIVE, 25.0);
            }
            if block == 40 {
                old.ramps.set(CURVE, ((curve + 1) % 4) as f32);
                new.set_param(CURVE, ((curve + 1) % 4) as f32);
            }
            let input: Vec<_> = (block * 256..(block + 1) * 256)
                .map(sound)
                .map(|(left, right)| (left, if block < 10 { left } else { right }))
                .collect();
            let mut out = input.clone();
            new.process_frames(&mut out);
            for (frame, out) in input.iter().zip(&out) {
                assert_eq!(old.process(frame.0, frame.1), *out, "{curve}, {block}");
            }
        }
    }
}

/// Each curve has the same samples in blocks and frame by frame, also around the
/// time in which a tone or the DC filter works.
#[test]
fn the_loop_without_a_tone_has_the_samples_of_the_other_one() {
    for curve in 0..8 {
        let changes = [(CURVE, curve as f32), (POINT + 1, -0.9)];
        let (mut single, mut blocks) = (device(&changes), device(&changes));
        for block in 0..120 {
            let change = match block {
                20 => Some((TONE_BEFORE, 6.0)),
                40 => Some((TONE_BEFORE, 0.0)),
                60 => Some((DC_FILTER, 1.0)),
                80 => Some((DC_FILTER, 0.0)),
                100 => Some((CURVE, ((curve + 5) % 8) as f32)),
                _ => None,
            };
            if let Some((index, value)) = change {
                single.set_param(index, value);
                blocks.set_param(index, value);
            }
            let input: Vec<_> = (block * 100..(block + 1) * 100).map(sound).collect();
            let mut out = input.clone();
            blocks.process_frames(&mut out);
            for (frame, out) in input.iter().zip(&out) {
                assert_eq!(single.process(frame.0, frame.1), *out, "{curve}, {block}");
            }
        }
        assert!(blocks.is_plain());
    }
}

/// The size of the blocks does not change the samples, and a stereo sound
/// after a mono one has the state of the left side.
#[test]
fn blocks_and_a_late_stereo_sound_keep_the_samples() {
    let all = [
        (DRIVE, 15.0),
        (CURVE, FREE),
        (MIX, 0.6),
        (TONE_BEFORE, 5.0),
        (TONE_AFTER, -4.0),
        (DC_FILTER, 1.0),
        (POINT + 1, -0.9),
    ];
    let (mut single, mut blocks) = (device(&all), device(&all));
    let (mut other, mut seen) = (device(&all), 0);
    for size in [1, 7, 64, 256, 33].into_iter().cycle().take(200) {
        if seen > 9_000 {
            single.set_param(POINT, -0.3);
            blocks.set_param(POINT, -0.3);
        }
        let frames: Vec<(f32, f32)> = (seen..seen + size).map(sound).collect();
        let mut out = frames.clone();
        blocks.process_frames(&mut out);
        for (frame, out) in frames.iter().zip(&out) {
            assert_eq!(single.process(frame.0, frame.1), *out);
        }
        seen += size;
    }
    // The left side alone, then both sides.
    let mut mono = device(&all);
    for n in 0..9_600 {
        let (left, right) = sound(n);
        let right_now = if n < 4_800 { left } else { right };
        let with_noise = if n == 0 { left + 1e-6 } else { right_now };
        let (a, b) = (
            mono.process(left, right_now),
            other.process(left, with_noise),
        );
        assert!(
            (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-4,
            "{n}: {a:?} {b:?}"
        );
    }
}

/// The live level is the one before the drive, after the first tone.
#[test]
fn the_live_level_is_the_peak_before_the_drive() {
    let mut device = device(&[(DRIVE, 24.0)]);
    assert_eq!(device.display_value(), super::super::FLOOR_DB);
    let mut block = vec![(0.5, -0.25); 256];
    device.process_frames(&mut block);
    assert!((device.display_value() + 6.02).abs() < 0.01);
    for _ in 0..400 {
        device.process_frames(&mut vec![(0.0, 0.0); 256]);
    }
    assert!(device.display_value() < -40.0);
}
