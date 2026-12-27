use super::*;
use crate::analysis::{magnitude, rms};
use crate::param::defaults;

const SAMPLE_RATE: f32 = 48_000.0;

fn redux(changes: &[(usize, f32)]) -> Redux {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    Redux::new(48_000.0, &params)
}

#[test]
fn rate_reduction_holds_each_frame_for_one_period() {
    let mut device = redux(&[(BITS, 16.0), (RATE, 1_000.0)]);
    let out: Vec<f32> = (0..480)
        .map(|n| device.process(n as f32 / 1_000.0, 0.0).0)
        .collect();
    // 48 frames for each held value at 1 kHz.
    let changes = out.windows(2).filter(|w| w[0] != w[1]).count();
    assert_eq!(changes, 9);
    assert!((out[47] - out[0]).abs() < 1e-4);
}

#[test]
fn one_bit_gives_three_levels() {
    let mut device = redux(&[(BITS, 1.0), (RATE, 48_000.0)]);
    for n in 0..1_000 {
        let x = (n as f32 * 0.01).sin() * 0.9;
        let y = device.process(x, x).0;
        assert!([-1.0, 0.0, 1.0].contains(&y), "{y}");
    }
}

#[test]
fn full_rate_and_16_bits_change_nearly_nothing() {
    let mut device = redux(&[(BITS, 16.0), (RATE, 48_000.0)]);
    for n in 0..1_000 {
        let x = (n as f32 * 0.01).sin() * 0.5;
        assert!((device.process(x, x).0 - x).abs() < 1e-4);
    }
}

/// The redux before the cuts and the dither.
struct Old {
    ramps: Ramps<COUNT>,
    phase: f32,
    held: (f32, f32),
    seed: u32,
}

impl Old {
    fn new(params: &[f32]) -> Self {
        Self {
            ramps: Ramps::new(&PARAMS, params, SAMPLE_RATE),
            phase: 1.0,
            held: (0.0, 0.0),
            seed: 0x9E37_79B9,
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            self.held = (left, right);
            let jitter = self.ramps.get(JITTER);
            if jitter > 0.0 {
                self.phase -= jitter * random(&mut self.seed) * 0.5;
            }
        }
        self.phase += (self.ramps.get(RATE) / SAMPLE_RATE).min(1.0);
        let bits = self.ramps.get(BITS);
        let quantize = |x: f32| {
            let steps = 2.0_f32.powf(bits - 1.0);
            (x * steps).round() / steps
        };
        let wet = (quantize(self.held.0), quantize(self.held.1));
        mix((left, right), wet, self.ramps.get(MIX))
    }
}

fn sine(hz: f32, level: f32, n: usize) -> f32 {
    level * (std::f32::consts::TAU * hz * n as f32 / SAMPLE_RATE).sin()
}

/// Give the left side of a mono sine through a device, without its start.
fn run(device: &mut Redux, hz: f32, level: f32) -> Vec<f32> {
    let out: Vec<f32> = (0..57_600)
        .map(|n| (sine(hz, level, n), sine(hz, level, n)))
        .map(|(left, right)| device.process(left, right).0)
        .collect();
    out[9_600..].to_vec()
}

/// FX-1: with the old values the samples are the old ones, bit for bit, also
/// while the values move.
#[test]
fn an_old_redux_keeps_its_samples() {
    for params in [
        [8.0, 11_025.0, 0.0, 1.0],
        [3.5, 4_000.0, 0.7, 0.6],
        [16.0, 48_000.0, 0.2, 1.0],
    ] {
        let (mut old, mut new) = (Old::new(&params), Redux::new(SAMPLE_RATE, &params));
        for n in 0..24_000 {
            let change = match n {
                6_000 => Some((BITS, 5.0)),
                6_200 => Some((RATE, 2_000.0)),
                9_000 => Some((MIX, 0.3)),
                12_000 => Some((JITTER, 1.0)),
                _ => None,
            };
            if let Some((index, value)) = change {
                old.ramps.set(index, value);
                new.set_param(index, value);
            }
            let (left, right) = (sine(300.0, 0.7, n), sine(1_700.0, 0.4, n));
            assert_eq!(old.process(left, right), new.process(left, right), "{n}");
        }
    }
}

/// A cut before the steps removes the sound that folds back, a cut after them
/// the edges of the steps.
#[test]
fn the_cuts_work_before_and_after_the_steps() {
    let steps = [(BITS, 16.0), (RATE, 8_000.0)];
    let level = |changes: &[(usize, f32)], hz: f32, heard: f32| {
        let mut device = redux(&[&steps[..], changes].concat());
        magnitude(&run(&mut device, hz, 0.5), heard, SAMPLE_RATE)
    };
    // 7 kHz folds back to 1 kHz at a rate of 8 kHz.
    let folded = level(&[], 7_000.0, 1_000.0);
    let before = level(&[(CUT_BEFORE, 1_500.0)], 7_000.0, 1_000.0);
    assert!(folded > 0.3 && before < 0.08 * folded, "{folded} {before}");
    // 1 kHz has an edge part at 7 kHz.
    let edge = level(&[], 1_000.0, 7_000.0);
    let after = level(&[(CUT_AFTER, 1_500.0)], 1_000.0, 7_000.0);
    assert!(edge > 0.05 && after < 0.08 * edge, "{edge} {after}");
    // The picture shows the gain of the filter that runs.
    let gain = 20.0 * (level(&[(CUT_AFTER, 1_500.0)], 1_000.0, 7_000.0) / edge).log10();
    let shown = cut_db(1_500.0, 7_000.0, SAMPLE_RATE);
    assert!((gain - shown).abs() < 0.3, "{gain} {shown}");
    assert_eq!(cut_db(CUT_OFF, 7_000.0, SAMPLE_RATE), 0.0);
}

/// A cut goes on, moves and goes off without a click.
#[test]
fn a_moved_cut_has_no_click() {
    for index in [CUT_BEFORE, CUT_AFTER] {
        let mut device = redux(&[(BITS, 16.0), (RATE, 48_000.0)]);
        let mut last = [0.0_f32; 2];
        for n in 0..48_000 {
            match n {
                10_000 => device.set_param(index, 300.0),
                20_000 => device.set_param(index, 9_000.0),
                30_000 => device.set_param(index, CUT_OFF),
                _ => {}
            }
            let x = sine(100.0, 0.5, n);
            let y = device.process(x, x).0;
            let bend = y - 2.0 * last[1] + last[0];
            assert!(n < 100 || bend.abs() < 3e-3, "{index} {n}: {bend}");
            last = [last[1], y];
        }
        // The cut is off again: no part of its work stays.
        assert!(!device.has_cuts() && device.line.is_none());
        assert!((last[1] - sine(100.0, 0.5, 47_999)).abs() < 1e-4);
    }
}

/// A sound under half a step is silence without the dither. With it, the
/// sound is there, and the noise has about the level of a step.
#[test]
fn the_dither_keeps_a_sound_under_one_step() {
    let step = 1.0 / 128.0;
    let run = |dither: f32| {
        let mut device = redux(&[(BITS, 8.0), (RATE, 48_000.0), (DITHER, dither)]);
        run(&mut device, 1_000.0, 0.4 * step)
    };
    assert!(run(0.0).iter().all(|y| *y == 0.0));
    let out = run(1.0);
    let level = magnitude(&out, 1_000.0, SAMPLE_RATE);
    assert!((level / (0.4 * step) - 1.0).abs() < 0.1, "{level}");
    let noise = rms(&out);
    assert!(noise > 0.3 * step && noise < step, "{noise}");
    // Half of it is still a noise, and all values are whole steps.
    assert!(run(0.7).iter().any(|y| *y != 0.0));
    assert!(
        out.iter()
            .all(|y| (y / step - (y / step).round()).abs() < 1e-3)
    );
}

/// The dither has the same samples each time, a silent input stays silent
/// and a mono input stays mono.
#[test]
fn the_dither_repeats_and_makes_no_noise_in_silence() {
    let changes = [(BITS, 6.0), (RATE, 9_000.0), (DITHER, 1.0), (JITTER, 0.5)];
    let (mut a, mut b) = (redux(&changes), redux(&changes));
    let first = run(&mut a, 500.0, 0.3);
    assert_eq!(first, run(&mut b, 500.0, 0.3));
    for n in 0..4_800 {
        let x = sine(440.0, 0.1, n);
        let (left, right) = a.process(x, x);
        assert_eq!(left, right);
    }
    let silence: Vec<f32> = (0..4_800).map(|_| a.process(0.0, 0.0).0).collect();
    assert!(silence[100..].iter().all(|y| *y == 0.0));
    // The dither does not move the hold clock.
    let mut plain = redux(&changes[..2]);
    let mut noisy = redux(&changes[..3]);
    let edges = |device: &mut Redux| -> Vec<(f32, f32)> {
        (0..500)
            .map(|n| (n as f32 / 500.0, 0.0))
            .map(|x| {
                device.process(x.0, x.1);
                device.held
            })
            .collect()
    };
    assert_eq!(edges(&mut plain), edges(&mut noisy));
}

/// The size of the blocks does not change the samples, also with a moving cut.
#[test]
fn the_blocks_have_the_samples_of_single_frames() {
    let changes = [(CUT_BEFORE, 4_000.0), (CUT_AFTER, 6_000.0), (DITHER, 0.8)];
    let (mut single, mut blocks) = (redux(&changes), redux(&changes));
    let mut seen = 0;
    for size in [1, 7, 64, 256, 33].into_iter().cycle().take(200) {
        let target = match seen {
            3_000..6_000 => 700.0,
            6_000..9_000 => CUT_OFF,
            _ => 4_000.0,
        };
        for device in [&mut single, &mut blocks] {
            device.set_param(CUT_BEFORE, target);
        }
        let frames: Vec<(f32, f32)> = (seen..seen + size)
            .map(|n| (sine(210.0, 0.8, n), sine(3_333.0, 0.4, n)))
            .collect();
        let mut out = frames.clone();
        blocks.process_frames(&mut out);
        for (frame, out) in frames.iter().zip(&out) {
            assert_eq!(single.process(frame.0, frame.1), *out);
        }
        seen += size;
    }
}

/// The picture has the steps of the bits over the height and of the rate over the time.
#[test]
fn the_picture_shows_the_steps() {
    let of = |changes: &[(usize, f32)]| {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        picture(&params, SAMPLE_RATE)
    };
    let coarse = of(&[(BITS, 2.0), (RATE, 48_000.0)]);
    assert_eq!(coarse.len(), 240);
    assert!(coarse.iter().all(|[_, y]| (y * 2.0).fract() == 0.0));
    assert!((coarse[0][0]).abs() < 1e-4 && (coarse[30][0] - 1.0).abs() < 1e-3);
    // 4 kHz gives 20 steps in 5 ms.
    let slow = of(&[(BITS, 16.0), (RATE, 4_000.0)]);
    let steps = slow.windows(2).filter(|pair| pair[0][1] != pair[1][1]);
    assert!((18..=20).contains(&steps.count()));
    let smooth = of(&[(BITS, 16.0), (RATE, 4_000.0), (CUT_AFTER, 1_000.0)]);
    let largest = |list: &[[f32; 2]]| {
        let steps = list.windows(2).map(|pair| (pair[1][1] - pair[0][1]).abs());
        steps.fold(0.0, f32::max)
    };
    assert!(largest(&smooth) < 0.5 * largest(&slow));
    assert_eq!(of(&[(DITHER, 1.0)]), of(&[(DITHER, 1.0)]));
}
