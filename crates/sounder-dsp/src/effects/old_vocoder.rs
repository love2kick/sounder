//! The vocoder before project version 50, for the comparison of the samples and of the time.

use std::time::Instant;

use super::testing::Noise;
use super::vocoder::{self as voc, Vocoder};
use crate::device::Device;
use crate::param::{ParamInfo, defaults};

mod device;

/// The number of parameters of the old vocoder.
const OLD: usize = 9;

/// The sizes of the blocks in frames.
const SIZES: [usize; 7] = [32, 96, 240, 256, 441, 1, 512];

/// The old values keep their places, their ranges and their defaults.
#[test]
fn the_old_parameters_are_the_first_ones() {
    for (new, old) in voc::PARAMS.iter().zip(&device::PARAMS) {
        assert_eq!(new, old);
    }
    let gain = &voc::PARAMS[voc::FIRST_GAIN + 31];
    assert_eq!((gain.name, gain.default), ("Band gain 32", 0.0));
}

/// Compare the device with its old form while the values `moved` change.
fn compare(rate: f32, moved: &[usize], keeps_jumps: bool) {
    let infos = &voc::PARAMS;
    let mut noise = Noise(23);
    for run in 0..24_usize {
        let mut random = |index: usize| infos[index].from_normalized(noise.next() * 0.5 + 0.5);
        let mut params = defaults(infos);
        if run > 0 {
            (0..OLD).for_each(|index| params[index] = random(index));
        }
        params[voc::CARRIER] = (run % 3) as f32;
        let mut new = Vocoder::new(rate, &params).keep_jumps(keeps_jumps);
        let mut old = device::OldVocoder::new(rate, &params[..OLD]);
        new.set_traced(run % 2 == 0);
        let (mut frame, mut modulator_on) = (0, true);
        for block in 0..220_usize {
            if block % 5 == 0 && !moved.is_empty() {
                let index = moved[block / 5 % moved.len()];
                let value = random(index);
                new.set_param(index, value);
                old.set_param(index, value);
            }
            if block % 40 == 20 {
                modulator_on = !modulator_on;
            }
            for _ in 0..SIZES[(block + run) % SIZES.len()] {
                frame += 1;
                let part = (frame % 300) as f32 / 300.0;
                let level = if modulator_on { 0.4 } else { 0.0 };
                let x = (part * std::f32::consts::TAU).sin() * level + random(voc::MIX) * 0.1;
                let side = random(voc::MIX) - 0.5;
                // The side-chain has two sides, one side, or no source.
                if run % 4 != 3 {
                    let right = if run % 2 == 0 { side } else { part - 0.5 };
                    new.set_sidechain(side, right);
                    old.set_sidechain(side, right);
                }
                let (a, b) = (new.process(x, 0.7 * x), old.process(x, 0.7 * x));
                assert_eq!(
                    (a.0.to_bits(), a.1.to_bits()),
                    (b.0.to_bits(), b.1.to_bits()),
                    "run {run}, block {block}: {a:?} {b:?}"
                );
            }
            let _ = new.take_trace(0.005);
        }
    }
}

/// A device of an older project has the same samples while each old value moves.
#[test]
fn an_older_project_keeps_its_samples_while_all_values_move() {
    let all: Vec<usize> = (0..OLD).collect();
    compare(48_000.0, &all, true);
    compare(44_100.0, &all, true);
}

/// A new device has the same samples too, but the steps and the ends of the bands move in another way.
#[test]
fn a_new_device_has_the_old_samples() {
    let smooth = [voc::WIDTH, voc::ATTACK, voc::RELEASE, voc::GAIN, voc::MIX];
    compare(48_000.0, &smooth, false);
    compare(96_000.0, &[], false);
}

/// Give the median, the 99 % and the 99.9 % time of a block of 256 frames in microseconds.
fn times(device: &mut dyn Device, change: &dyn Fn(&mut dyn Device, usize)) -> [f64; 3] {
    let mut noise = Noise(5);
    let sound: Vec<[f32; 3]> = (0..256).map(|_| [(); 3].map(|()| noise.next())).collect();
    let mut times: Vec<f64> = (0..12_000)
        .map(|n| {
            let start = Instant::now();
            change(device, n);
            for [x, left, right] in &sound {
                device.set_sidechain(*left, *right);
                std::hint::black_box(device.process(*x, *x));
            }
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    times.sort_by(f64::total_cmp);
    [0.5, 0.99, 0.999].map(|part| times[(part * times.len() as f64) as usize])
}

type Change<'a> = &'a dyn Fn(&mut dyn Device, usize);

/// The block times of the old and of the new device. It is ignored: the time depends on the
/// computer. Run it in a release build.
#[test]
#[ignore = "timing"]
fn block_times() {
    let print = |name: &str, times: [f64; 3]| {
        let [a, b, c] = times;
        println!("{name}: {a:.2} / {b:.2} / {c:.2} us");
    };
    let with = |changes: &[(usize, f32)]| {
        let mut params = defaults(&voc::PARAMS as &[ParamInfo]);
        for (index, value) in changes {
            params[*index] = *value;
        }
        params
    };
    let place = |index: usize| {
        move |device: &mut dyn Device, n: usize| {
            let value = voc::PARAMS[index].from_normalized((n % 100) as f32 / 100.0);
            device.set_param(index, value);
        }
    };
    let still: Change<'_> = &|_, _| {};
    let (low, width, gain) = (place(voc::LOW), place(voc::WIDTH), place(voc::GAIN));
    for (step, count) in [(1.0, 16), (3.0, 32)] {
        for (name, carrier, change) in [
            ("neutral, stereo carrier", 0.0, still),
            ("neutral, noise", 1.0, still),
            ("Low moves", 0.0, &low as Change<'_>),
            ("Width moves", 0.0, &width),
            ("Gain moves", 0.0, &gain),
        ] {
            let params = with(&[(voc::BANDS, step), (voc::CARRIER, carrier)]);
            let mut old = device::OldVocoder::new(48_000.0, &params[..OLD]);
            print(&format!("{count} {name}, old"), times(&mut old, change));
            let mut new = Vocoder::new(48_000.0, &params);
            print(&format!("{count} {name}, new"), times(&mut new, change));
        }
    }
    let full = with(&[
        (voc::BANDS, 3.0),
        (voc::FORMANT, 5.0),
        (voc::SPREAD, 1.0),
        (voc::CONSONANTS, 1.0),
        (voc::GATE, -40.0),
    ]);
    let all = |device: &mut dyn Device, n: usize| {
        for index in voc::FIRST_GAIN..voc::PARAMS.len() {
            place(index)(device, n + index);
        }
    };
    let ends = |device: &mut dyn Device, n: usize| {
        for index in [voc::LOW, voc::HIGH, voc::FORMANT] {
            place(index)(device, n);
        }
    };
    let bands =
        |device: &mut dyn Device, n: usize| device.set_param(voc::BANDS, (n / 8 % 4) as f32);
    for (name, change) in [
        ("still", still),
        ("all band gains move", &all as Change<'_>),
        ("Low, High and Formant move", &ends),
        ("Bands changes each 8 blocks", &bands),
    ] {
        let mut new = Vocoder::new(48_000.0, &full);
        new.set_traced(true);
        print(&format!("32 full, {name}"), times(&mut new, change));
    }
    let mut old = Vocoder::new(48_000.0, &with(&[(voc::BANDS, 3.0)])).keep_jumps(true);
    print("32 older project, Low moves", times(&mut old, &low));
}
