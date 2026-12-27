//! Tests of the filter core through its two devices.

use super::*;
use crate::analysis::{has_subnormal, magnitude};
use crate::effects::testing::{Noise, clicks, noise, sine};
use crate::effects::{auto_filter as auto, filter};
use crate::param::defaults;
use crate::transport::TransportInfo;
use crate::{AutoFilter, Device, FilterEffect};
use old::{OldAuto, OldFilter};

mod old;

const RATE: f32 = 48_000.0;

/// The steps of the types.
const LOW: f32 = 0.0;
const HIGH: f32 = 1.0;
const BAND: f32 = 2.0;
const NOTCH: f32 = 3.0;
const COMB: f32 = 4.0;
const COMB_ODD: f32 = 5.0;
const VOWEL: f32 = 6.0;

/// Give the default values with changes.
fn with(infos: &[ParamInfo], changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = defaults(infos);
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

fn filter_of(changes: &[(usize, f32)]) -> FilterEffect {
    FilterEffect::new(RATE, &with(&filter::PARAMS, changes))
}

fn auto_of(changes: &[(usize, f32)]) -> AutoFilter {
    AutoFilter::new(RATE, &with(&auto::PARAMS, changes))
}

/// Run a sound through a device in blocks. `change` gets the number of each block first.
fn run<D: Device>(
    device: &mut D,
    sound: &[(f32, f32)],
    mut change: impl FnMut(&mut D, usize),
) -> Vec<(f32, f32)> {
    let mut out = sound.to_vec();
    for (n, block) in out.chunks_mut(64).enumerate() {
        change(device, n);
        device.process_frames(block);
    }
    out
}

fn assert_same(n: usize, a: (f32, f32), b: (f32, f32)) {
    let bits = |x: (f32, f32)| (x.0.to_bits(), x.1.to_bits());
    assert_eq!(bits(a), bits(b), "frame {n}: {a:?} {b:?}");
}

/// A filter of an older project has the same samples: at rest, in ramps, and during changes
/// of the type, also two of them in one fade.
#[test]
fn the_old_functions_of_the_filter_keep_their_samples() {
    for (cutoff, resonance, mix) in [(2_000.0, 0.2, 1.0), (90.0, 1.0, 0.4), (20_000.0, 0.0, 0.8)] {
        let start = [LOW, cutoff, resonance, mix];
        let (mut new, mut old) = (FilterEffect::new(RATE, &start), OldFilter::new(&start));
        let sound = noise(48_000, 0.7);
        for (block, frames) in sound.chunks(96).enumerate() {
            let change = match block {
                20..60 => Some((filter::CUTOFF, 100.0 * (block as f32 - 18.0))),
                70..80 => Some((filter::RESONANCE, block as f32 * 0.1 - 7.0)),
                90 | 200 => Some((filter::TYPE, HIGH)),
                100 | 202 => Some((filter::TYPE, BAND)),
                120 | 204 => Some((filter::TYPE, NOTCH)),
                140 | 206 => Some((filter::TYPE, LOW)),
                160..180 => Some((filter::MIX, (block % 3) as f32 / 2.0)),
                _ => None,
            };
            if let Some((index, value)) = change {
                new.set_param(index, value);
                old.set(index, value);
            }
            let mut out = frames.to_vec();
            new.process_frames(&mut out);
            for (n, (frame, input)) in out.iter().zip(frames).enumerate() {
                assert_same(block * 96 + n, *frame, old.process(input.0, input.1));
            }
        }
    }
}

/// An auto filter of an older project has the same samples with each LFO shape, with sync, a
/// phase, the envelope and changes of the type.
#[test]
fn the_old_functions_of_the_auto_filter_keep_their_samples() {
    for shape in 0..LFO_SHAPES {
        let start = [
            (auto::SHAPE, shape as f32),
            (auto::RATE, 7.0),
            (auto::LFO_AMOUNT, 2.0),
            (auto::PHASE, if shape % 2 == 0 { 0.0 } else { 130.0 }),
            (auto::ENV_AMOUNT, shape as f32 - 3.0),
        ];
        let values = with(&auto::PARAMS, &start);
        // An older file has 12 values.
        let (mut new, mut old) = (AutoFilter::new(RATE, &values[..12]), OldAuto::new(&values));
        let mut transport = TransportInfo {
            playing: true,
            beats: 3.2,
            beats_per_frame: 2.1 / f64::from(RATE),
            ..TransportInfo::default()
        };
        let sound = noise(48_000, 0.7);
        for (block, frames) in sound.chunks(100).enumerate() {
            let change = match block {
                40 => Some((auto::SYNC, 7.0)),
                60..70 => Some((auto::CUTOFF, 90.0 * (block as f32 - 58.0))),
                90..98 => Some((auto::TYPE, (block % 4) as f32)),
                120..130 => Some((auto::PHASE, 36.0 * (block as f32 - 121.0))),
                140 => Some((auto::ENV_ATTACK, 0.2)),
                150 => Some((auto::MIX, 0.6)),
                200 => Some((auto::SYNC, 0.0)),
                _ => None,
            };
            if let Some((index, value)) = change {
                new.set_param(index, value);
                old.set(index, value);
            }
            new.set_transport(&transport);
            old.transport = transport;
            transport = transport.advanced(frames.len() as u32);
            let mut out = frames.to_vec();
            new.process_frames(&mut out);
            for (n, (frame, input)) in out.iter().zip(frames).enumerate() {
                assert_same(block * 100 + n, *frame, old.process(input.0, input.1));
            }
        }
    }
}

const LFO_SHAPES: usize = crate::lfo::LfoShape::ALL.len();

/// Give the gain of a device in dB for a quiet sine.
fn gain_db(device: &mut dyn Device, hz: f32) -> f32 {
    let mut out = sine(hz, 0.01, 72_000);
    device.process_frames(&mut out);
    let left: Vec<f32> = out[24_000..].iter().map(|frame| frame.0).collect();
    20.0 * (magnitude(&left, hz, RATE) / 0.01).max(1e-6).log10()
}

/// The curve of the window is the gain of the device, for each type and slope, also with a
/// part of the dry sound.
#[test]
fn the_curve_is_the_gain_of_a_sine() {
    let sines = [60.0, 500.0, 900.0, 1_100.0, 2_500.0, 6_000.0, 15_000.0];
    for kind in [LOW, HIGH, BAND, NOTCH, COMB, COMB_ODD, VOWEL] {
        for (slope, resonance, mix) in [(0.0, 0.1, 1.0), (1.0, 0.6, 1.0), (1.0, 0.3, 0.5)] {
            let cutoff = 930.0;
            let changes = [
                (filter::TYPE, kind),
                (filter::SLOPE, slope),
                (filter::CUTOFF, cutoff),
                (filter::RESONANCE, resonance),
                (filter::MIX, mix),
            ];
            let still = [
                (auto::TYPE, kind),
                (auto::SLOPE, slope),
                (auto::CUTOFF, cutoff),
                (auto::RESONANCE, resonance),
                (auto::MIX, mix),
                (auto::LFO_AMOUNT, 0.0),
            ];
            let shape = filter::shape(&with(&filter::PARAMS, &changes));
            assert_eq!(shape, auto::shape(&with(&auto::PARAMS, &still)));
            for hz in sines {
                let shown = shape.db(hz, RATE);
                let mut devices: [Box<dyn Device>; 2] =
                    [Box::new(filter_of(&changes)), Box::new(auto_of(&still))];
                for device in &mut devices {
                    let real = gain_db(device.as_mut(), hz);
                    let is_low = shown < -60.0 && real < -60.0;
                    assert!(
                        is_low || (real - shown).abs() < 0.2,
                        "type {kind}, slope {slope}, {hz} Hz: {real} {shown}"
                    );
                }
            }
        }
    }
}

/// 24 dB/octave is two times as steep, and the peak at the cutoff stays.
#[test]
fn the_steep_slope_falls_with_24_db_for_an_octave() {
    let level = |slope: f32, hz: f32| {
        let changes = [(filter::SLOPE, slope), (filter::CUTOFF, 500.0)];
        gain_db(&mut filter_of(&changes), hz)
    };
    let fall = |slope| level(slope, 2_000.0) - level(slope, 4_000.0);
    assert!((fall(0.0) - 12.0).abs() < 0.8, "{}", fall(0.0));
    assert!((fall(1.0) - 24.0).abs() < 1.6, "{}", fall(1.0));
}

/// The comb has its peaks at the harmonics of the cutoff, Comb - at the odd ones.
#[test]
fn the_combs_have_their_peaks_at_the_harmonics() {
    let level = |kind: f32, hz: f32| {
        let changes = [
            (filter::TYPE, kind),
            (filter::CUTOFF, 480.0),
            (filter::RESONANCE, 0.8),
        ];
        gain_db(&mut filter_of(&changes), hz)
    };
    for hz in [480.0, 960.0, 1_440.0] {
        assert!(level(COMB, hz) > level(COMB, hz + 240.0) + 12.0, "{hz}");
    }
    assert!(level(COMB_ODD, 480.0) > level(COMB_ODD, 960.0) + 12.0);
    assert!(level(COMB_ODD, 1_440.0) > level(COMB_ODD, 960.0) + 12.0);
}

/// The cutoff moves the vowel: A has its first peak over the one of I.
#[test]
fn the_cutoff_moves_the_vowel() {
    let level = |n: usize, hz: f32| {
        let changes = [(filter::TYPE, VOWEL), (filter::CUTOFF, Shape::vowel_hz(n))];
        gain_db(&mut filter_of(&changes), hz)
    };
    assert!(level(0, 800.0) > level(0, 300.0) + 6.0);
    assert!(level(2, 300.0) > level(2, 800.0) + 6.0);
    assert!((Shape::vowel_hz(4) - 20_000.0).abs() < 1.0);
}

/// A change of the type or the slope has no click, also when the next one comes in the fade.
#[test]
fn a_new_type_or_slope_has_no_click() {
    let sound = sine(150.0, 0.5, 48_000);
    let changes = [
        [LOW, 1.0],
        [HIGH, 1.0],
        [COMB, 1.0],
        [COMB_ODD, 0.0],
        [VOWEL, 0.0],
        [NOTCH, 1.0],
        [BAND, 0.0],
        [COMB, 0.0],
        [LOW, 0.0],
    ];
    // Two changes between the old types in one fade have a step, as in older versions.
    let new_only = [LOW, HIGH, COMB, VOWEL, COMB_ODD, NOTCH, VOWEL, BAND, COMB];
    // 77 blocks end at each phase of the sine. 3 blocks are shorter than a fade.
    for (every, limit) in [(77, 0.01), (3, 0.01)] {
        let slope = if every < 8 { 1.0 } else { 0.0 };
        let sets = |n: usize| {
            let next = n / every % 9;
            let change = if every < 8 {
                [new_only[next], 1.0]
            } else {
                changes[next]
            };
            (n > 40 && n.is_multiple_of(every)).then_some(change)
        };
        let mut device = filter_of(&[(filter::CUTOFF, 400.0), (filter::SLOPE, slope)]);
        let out = run(&mut device, &sound, |device, n| {
            if let Some([kind, slope]) = sets(n) {
                device.set_param(filter::TYPE, kind);
                device.set_param(filter::SLOPE, slope);
            }
        });
        assert!(clicks(&out) < limit, "filter, {every}: {}", clicks(&out));
        // The drive makes harmonics over 4 kHz: a little drive only turns the fade on.
        let start = [
            (auto::CUTOFF, 400.0),
            (auto::LFO_AMOUNT, 0.5),
            (auto::SLOPE, slope),
            (auto::DRIVE, 0.1),
        ];
        let out = run(&mut auto_of(&start), &sound, |device, n| {
            if let Some([kind, slope]) = sets(n) {
                device.set_param(auto::TYPE, kind);
                device.set_param(auto::SLOPE, slope);
            }
        });
        assert!(
            clicks(&out) < limit,
            "auto filter, {every}: {}",
            clicks(&out)
        );
    }
}

/// The highest resonance with the fastest LFO, all shapes and the highest drive stays
/// finite and not too loud, and the sound ends after the input.
#[test]
fn the_extreme_settings_are_stable() {
    for kind in [LOW, HIGH, BAND, NOTCH, COMB, COMB_ODD, VOWEL] {
        for shape in 0..LFO_SHAPES {
            let mut device = auto_of(&[
                (auto::TYPE, kind),
                (auto::SLOPE, 1.0),
                (auto::RESONANCE, 1.0),
                (auto::DRIVE, 24.0),
                (auto::LFO_AMOUNT, 4.0),
                (auto::ENV_AMOUNT, 4.0),
                (auto::RATE, 20.0),
                (auto::SHAPE, shape as f32),
                (auto::PHASE, 90.0),
            ]);
            let mut sound = noise(48_000, 1.0);
            sound.resize(48_000 * 12, (0.0, 0.0));
            let out = run(&mut device, &sound, |_, _| {});
            let peak = |part: &[(f32, f32)]| {
                part.iter()
                    .fold(0.0_f32, |peak, f| peak.max(f.0.abs()).max(f.1.abs()))
            };
            assert!(out.iter().all(|f| f.0.is_finite() && f.1.is_finite()));
            assert!(peak(&out) < 12.0, "{kind} {shape}: {}", peak(&out));
            let end = peak(&out[48_000 * 11..]);
            assert!(end < 1e-3, "{kind} {shape}: {end}");
            let left: Vec<f32> = out.iter().map(|f| f.0).collect();
            assert!(!has_subnormal(&left), "{kind} {shape}");
        }
    }
}

/// A fast LFO on a new type gives no tones of the coefficient steps (each 8 frames, 6 kHz):
/// next to a sine of 300 Hz, the sound over 4 kHz stays very quiet.
#[test]
fn a_fast_lfo_has_no_zipper_noise() {
    for (kind, slope, limit) in [
        (LOW, 1.0, 1e-3),
        (BAND, 1.0, 1e-3),
        (COMB, 0.0, 4e-3),
        (VOWEL, 0.0, 1e-3),
    ] {
        let mut device = auto_of(&[
            (auto::TYPE, kind),
            (auto::SLOPE, slope),
            (auto::RESONANCE, 0.6),
            (auto::CUTOFF, 500.0),
            (auto::LFO_AMOUNT, 1.0),
            (auto::RATE, 15.0),
        ]);
        let out = run(&mut device, &sine(300.0, 0.5, 48_000), |_, _| {});
        let heard = clicks(&out[4_800..]);
        assert!(heard < limit, "{kind}: {heard}");
    }
}

/// The ramp of a cutoff gives no steps, and a jump of the LFO on a comb gives no large one.
#[test]
fn a_moved_cutoff_has_no_click() {
    for kind in [LOW, COMB, VOWEL] {
        let mut device = filter_of(&[(filter::TYPE, kind), (filter::SLOPE, 1.0)]);
        let out = run(&mut device, &sine(150.0, 0.5, 48_000), |device, n| {
            if n % 40 == 20 {
                let cutoff = if n % 80 == 20 { 300.0 } else { 3_000.0 };
                device.set_param(filter::CUTOFF, cutoff);
            }
        });
        assert!(clicks(&out) < 0.02, "{kind}: {}", clicks(&out));
    }
}

/// The drive is exact when it is off, comes in without a jump, makes harmonics, and has much
/// less aliasing than the plain curve.
#[test]
fn the_drive_clips_without_much_aliasing() {
    let mut drive = SoftDrive::new(0.0);
    assert!(!drive.is_on());
    // From 0 dB up: no jump at the first steps.
    let sound = sine(150.0, 0.9, 9_600);
    let out: Vec<(f32, f32)> = (sound.iter().enumerate())
        .map(|(n, (x, _))| {
            drive.set(n as f32 / 9_600.0 * 24.0);
            let y = if drive.is_on() {
                drive.process(0, *x)
            } else {
                *x
            };
            (y, y)
        })
        .collect();
    assert!(clicks(&out[..1_200]) < 2e-3, "{}", clicks(&out[..1_200]));
    let hz = 5_000.0;
    let gain = 10.0_f32.powf(24.0 / 20.0);
    let mut drive = SoftDrive::new(24.0);
    let sound = sine(hz, 0.9, 52_800);
    let new: Vec<f32> = sound.iter().map(|f| drive.process(0, f.0)).collect();
    let plain: Vec<f32> = (sound.iter())
        .map(|f| f.0 * gain / (1.0 + (f.0 * gain).powi(2)).sqrt() / gain.sqrt())
        .collect();
    let level = |samples: &[f32], hz: f32| magnitude(&samples[4_800..], hz, RATE);
    // The third harmonic is there. The seventh (35 kHz) folds back to 13 kHz.
    assert!(level(&new, 15_000.0) > 0.02 * level(&new, hz));
    let (folded, before) = (level(&new, 13_000.0), level(&plain, 13_000.0));
    assert!(folded < 0.35 * before, "{folded} {before}");
    drive.reset();
    assert!(drive.is_clear());
}

/// The drive makes a loud sound denser, and its level stays within a few dB.
#[test]
fn the_drive_keeps_the_level() {
    let level = |db: f32| {
        let changes = [(filter::CUTOFF, 20_000.0), (filter::DRIVE, db)];
        let mut out = noise(48_000, 0.7);
        filter_of(&changes).process_frames(&mut out);
        let power: f32 = out[4_800..].iter().map(|f| f.0 * f.0).sum();
        10.0 * (power / 43_200.0).log10()
    };
    let off = level(0.0);
    for db in [3.0, 12.0, 24.0] {
        assert!((level(db) - off).abs() < 7.0, "{db}: {} {off}", level(db));
    }
}

/// A sound waits in the comb line after the input ends: the device does not sleep then.
#[test]
fn a_comb_has_an_echo_until_it_is_quiet() {
    let mut device = filter_of(&[
        (filter::TYPE, COMB),
        (filter::CUTOFF, 40.0),
        (filter::RESONANCE, 0.5),
    ]);
    assert!(device.at_rest() && !device.has_echo());
    device.process(0.5, 0.5);
    assert!(!device.at_rest() && device.has_echo());
    let mut frames = 0;
    while device.has_echo() {
        device.process(0.0, 0.0);
        frames += 1;
        assert!(frames < 96_000);
    }
    assert!(frames > 4_800, "{frames}");
    assert!(device.at_rest());
    device.process(0.5, 0.5);
    device.reset();
    assert!(!device.has_echo());
    assert_eq!(device.process(0.0, 0.0), (0.0, 0.0));
}

/// The trace has the filter of now only while a panel shows it.
#[test]
fn the_trace_tells_where_the_filter_is() {
    let mut device = auto_of(&[
        (auto::LFO_AMOUNT, 1.0),
        (auto::RATE, 2.0),
        (auto::PHASE, 180.0),
        (auto::ENV_AMOUNT, 1.0),
        (auto::ENV_ATTACK, 0.001),
    ]);
    device.process(0.0, 0.0);
    assert!(device.take_trace(0.1).is_none());
    device.set_traced(true);
    let mut noise = Noise(9);
    for _ in 0..6_000 {
        let x = noise.next() * 0.8;
        device.process(x, x);
    }
    let point = device.take_trace(0.125).unwrap();
    let state = point.movement;
    // An eighth of a second at 2 Hz is a quarter of the cycle: the crest of the sine.
    assert!((state.phase - 0.25).abs() < 1e-3, "{state:?}");
    assert!(state.lfo[0] > 0.999 && state.lfo[1] < -0.999, "{state:?}");
    assert!(state.envelope > 0.4 && state.envelope <= 1.0, "{state:?}");
    let wanted = [1.0, -1.0].map(|lfo| 1_000.0 * (lfo + state.envelope).exp2());
    for (cutoff, wanted) in state.cutoff.iter().zip(wanted) {
        assert!((cutoff / wanted - 1.0).abs() < 0.1, "{cutoff} {wanted}");
    }
    let mut device = filter_of(&[(filter::CUTOFF, 700.0)]);
    assert!(device.take_trace(0.1).is_none());
    device.set_traced(true);
    assert_eq!(device.take_trace(0.1).unwrap().movement.cutoff, [700.0; 2]);
}

/// The block size does not change the samples.
#[test]
fn each_block_size_gives_the_same_samples() {
    let sound = noise(20_000, 0.6);
    for kind in [HIGH, COMB, VOWEL] {
        let render = |size: usize| {
            let mut device = filter_of(&[(filter::TYPE, kind), (filter::DRIVE, 6.0)]);
            device.set_param(filter::SLOPE, 1.0);
            let mut out = sound.clone();
            for block in out.chunks_mut(size) {
                device.process_frames(block);
            }
            out
        };
        assert_eq!(render(1), render(777));
    }
}
