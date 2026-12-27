//! Tests of the multiband compressor.

use std::time::Instant;

use super::*;
use crate::analysis::{has_subnormal, magnitude, rms};
use crate::effects::testing::{clicks, noise, sine};
use crate::param::defaults;

const RATE: f32 = 48_000.0;
const LOW: BandPlaces = BAND[0];
const MID: BandPlaces = BAND[1];
const HIGH: BandPlaces = BAND[2];

fn values(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = defaults(&PARAMS);
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

fn multiband(changes: &[(usize, f32)]) -> Multiband {
    Multiband::new(RATE, &values(changes))
}

/// The changes that turn the compression down off.
const NO_DOWN: [(usize, f32); 3] = [(LOW.ratio, 1.0), (MID.ratio, 1.0), (HIGH.ratio, 1.0)];

/// A device that only lifts, with a floor of -70 dB.
fn lifting(changes: &[(usize, f32)]) -> Multiband {
    let up = BAND.map(|place| (place.up_ratio, 4.0));
    multiband(&[&NO_DOWN, &up[..], changes].concat())
}

/// Give the output amplitude of a sine at `hz` with an input amplitude `amplitude`.
fn response(device: &mut Multiband, hz: f32, amplitude: f32) -> f32 {
    let mut frames = sine(hz, amplitude, 96_000);
    device.process_frames(&mut frames);
    let out: Vec<f32> = frames.iter().map(|frame| frame.0).collect();
    assert!(!has_subnormal(&out));
    magnitude(&out[48_000..], hz, RATE) / amplitude
}

/// Give the gain in dB of a sine at `hz` with a peak level in dB.
fn gain_db(device: &mut Multiband, hz: f32, level: f32) -> f32 {
    20.0 * response(device, hz, db_to_gain(level)).log10()
}

#[test]
fn bands_add_up_to_a_flat_response() {
    for hz in [50.0, 200.0, 700.0, 3_000.0, 10_000.0] {
        let gain = response(&mut multiband(&NO_DOWN), hz, 0.5);
        assert!((gain - 1.0).abs() < 0.012, "{hz} Hz: {gain}");
    }
}

#[test]
fn loud_low_band_is_compressed_and_high_band_is_not() {
    let changes = [
        (LOW.threshold, -30.0),
        (LOW.ratio, 10.0),
        (HIGH.threshold, -30.0),
    ];
    let low = response(&mut multiband(&changes), 60.0, 0.5);
    assert!(low < 0.2, "{low}");
    let high = response(&mut multiband(&changes), 8_000.0, 0.01);
    assert!((high - 1.0).abs() < 0.02, "{high}");
}

#[test]
fn band_gain_lifts_only_its_band() {
    let changes = [&NO_DOWN[..], &[(HIGH.gain, 6.0206)]].concat();
    assert!((response(&mut multiband(&changes), 12_000.0, 0.1) - 2.0).abs() < 0.05);
    assert!((response(&mut multiband(&changes), 60.0, 0.1) - 1.0).abs() < 0.02);
}

#[test]
fn the_parameters_have_their_places() {
    let words = [
        "threshold",
        "ratio",
        "gain",
        "attack",
        "release",
        "up threshold",
        "up ratio",
    ];
    let mut own = Vec::new();
    for (n, place) in BAND.iter().enumerate() {
        for (index, word) in place.all().into_iter().zip(words) {
            assert_eq!(PARAMS[index].name, format!("{} {word}", BAND_NAMES[n]));
            assert_eq!(band_of(index), Some(n));
            own.push(index);
        }
    }
    for (index, name) in [
        (LOW_SPLIT, "Low split"),
        (HIGH_SPLIT, "High split"),
        (ATTACK, "Attack"),
        (RELEASE, "Release"),
        (OUTPUT, "Output"),
        (UP_LIMIT, "Up limit"),
        (UP_FLOOR, "Up floor"),
        (AMOUNT, "Amount"),
    ] {
        assert_eq!(PARAMS[index].name, name);
        assert_eq!(band_of(index), None);
        own.push(index);
    }
    own.sort_unstable();
    assert_eq!(own, (0..COUNT).collect::<Vec<_>>());
}

/// The multiband compressor of format 40 and older (14 parameters), for the
/// comparison of the bits and of the time.
struct Old {
    ramps: Ramps<COUNT>,
    crossovers: [Crossover; 2],
    first: SvfCoefficients,
    second: SvfCoefficients,
    reduction: [f32; 3],
    attack: f32,
    release: f32,
}

impl Old {
    fn new(params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, RATE);
        Self {
            first: SvfCoefficients::new(ramps.get(LOW_SPLIT), SQRT_2, RATE),
            second: SvfCoefficients::new(ramps.get(HIGH_SPLIT), SQRT_2, RATE),
            crossovers: [Crossover::default(); 2],
            reduction: [0.0; 3],
            attack: time_coefficient(ramps.target(ATTACK), RATE),
            release: time_coefficient(ramps.target(RELEASE), RATE),
            ramps,
        }
    }
}

impl Device for Old {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
        self.attack = time_coefficient(self.ramps.target(ATTACK), RATE);
        self.release = time_coefficient(self.ramps.target(RELEASE), RATE);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.first = SvfCoefficients::new(self.ramps.get(LOW_SPLIT), SQRT_2, RATE);
            self.second = SvfCoefficients::new(self.ramps.get(HIGH_SPLIT), SQRT_2, RATE);
        }
        let bands_left = self.crossovers[0].split(left, &self.first, &self.second);
        let bands_right = self.crossovers[1].split(right, &self.first, &self.second);
        let mut out = (0.0, 0.0);
        for band in 0..3 {
            let (l, r) = (bands_left[band], bands_right[band]);
            let place = 2 + 3 * band;
            let over = level_db(l.abs().max(r.abs())) - self.ramps.get(place);
            let ratio = self.ramps.get(place + 1);
            let target = if over > 0.0 {
                (1.0 / ratio - 1.0) * over
            } else {
                0.0
            };
            let current = self.reduction[band];
            let coefficient = if target < current {
                self.attack
            } else {
                self.release
            };
            self.reduction[band] = target + coefficient * (current - target);
            let gain = db_to_gain(self.reduction[band] + self.ramps.get(place + 2));
            out.0 += l * gain;
            out.1 += r * gain;
        }
        let output = db_to_gain(self.ramps.get(OUTPUT));
        (out.0 * output, out.1 * output)
    }

    fn gain_reduction(&self) -> f32 {
        self.reduction.into_iter().fold(0.0, f32::min)
    }
}

/// An old project (14 values) and all neutral values give the samples of the
/// old device, also while all old parameters move, while a panel shows the
/// levels, and after the new functions were on.
#[test]
fn neutral_values_keep_the_bits_of_the_old_device() {
    let old_values = [
        300.0, 2_000.0, -40.0, 6.0, 3.0, -30.0, 2.0, -2.0, -45.0, 12.0, 1.0, 0.002, 0.08, -3.0,
    ];
    let all_values = [&old_values, &defaults(&PARAMS)[OLD_COUNT..]].concat();
    // The last part is silence: the levels fall for a long time.
    let mut input = noise(72_000, 0.8);
    input[60_000..].fill((0.0, 0.0));
    for (params, traced) in [
        (&old_values[..], false),
        (&all_values, false),
        (&all_values, true),
        (&old_values, true),
    ] {
        let (mut old, mut new) = (Old::new(params), Multiband::new(RATE, params));
        new.set_traced(traced);
        for (n, part) in input.chunks(100).enumerate() {
            if n % 9 == 4 {
                let index = n / 9 % OLD_COUNT;
                let info = &PARAMS[index];
                let value = info.from_normalized((n * 7 % 11) as f32 / 10.0);
                old.set_param(index, value);
                new.set_param(index, value);
            }
            let (mut wanted, mut got) = (part.to_vec(), part.to_vec());
            old.process_frames(&mut wanted);
            new.process_frames(&mut got);
            assert!(got == wanted, "part {n}, traced {traced}");
            assert_eq!(new.gain_reduction(), old.gain_reduction());
        }
        assert_eq!(new.take_trace(1.0).is_some(), traced);
    }
    // One frame at a time gives the same as a block.
    let mut single = Multiband::new(RATE, &old_values);
    let mut block = input[..4_800].to_vec();
    Multiband::new(RATE, &old_values).process_frames(&mut block);
    for (frame, wanted) in input.iter().zip(&block) {
        assert_eq!(single.process(frame.0, frame.1), *wanted);
    }
}

#[test]
fn the_plain_path_comes_back_after_each_new_function() {
    for (index, on, off) in [
        (MID.up_ratio, 8.0, 1.0),
        (AMOUNT, 0.3, 1.0),
        (SOLO, 2.0, 0.0),
    ] {
        let mut device = multiband(&[]);
        assert!(!device.is_full);
        device.set_param(index, on);
        assert!(device.is_full);
        device.process_frames(&mut noise(48_000, 0.005));
        assert!(device.is_full, "{index}");
        device.set_param(index, off);
        device.process_frames(&mut noise(48_000, 0.005));
        device.process_frames(&mut noise(512, 0.005));
        assert!(!device.is_full, "{index}");
    }
}

/// The gain of the engine is the formula of the picture, for each band. Near the floor a
/// bass note gets less: the held level falls a little between two peaks.
#[test]
fn quiet_sound_gets_louder_as_the_curve_tells() {
    for (band, hz) in [(0, 60.0), (1, 800.0), (2, 9_000.0)] {
        for level in [-20.0, -45.0, -52.0, -66.0] {
            let curve = LiftCurve::from_params(band, &lifting_values());
            let gain = gain_db(&mut lifting(&[]), hz, level);
            let wanted = curve.gain(level);
            assert!(
                (gain - wanted).abs() < if level < -60.0 { 1.3 } else { 0.8 },
                "{hz} Hz, {level} dB: {gain} {wanted}"
            );
        }
    }
}

fn lifting_values() -> Vec<f32> {
    let mut list = values(&NO_DOWN);
    for place in BAND {
        list[place.up_ratio] = 4.0;
    }
    list
}

#[test]
fn the_gain_up_has_a_limit_and_a_floor() {
    let curve = |changes: &[(usize, f32)]| {
        let up = [(LOW.up_ratio, 4.0)];
        LiftCurve::from_params(0, &values(&[&up, changes].concat()))
    };
    let start = curve(&[]);
    // Over the threshold, 4:1 under it, the limit, the line to the floor, under the floor.
    for (level, wanted) in [
        (-30.0, 0.0),
        (-48.0, 6.0),
        (-57.0, 12.0),
        (-65.0, 5.0),
        (-70.0, 0.0),
        (-120.0, 0.0),
    ] {
        assert!((start.gain(level) - wanted).abs() < 1e-4, "{level} dB");
    }
    assert_eq!(curve(&[(UP_LIMIT, 3.0)]).gain(-57.0), 3.0);
    assert_eq!(curve(&[(UP_FLOOR, -50.0)]).gain(-57.0), 0.0);
    // The threshold up stays under the threshold down: louder in is louder out.
    let near = curve(&[(LOW.up_threshold, 0.0), (LOW.up_ratio, 20.0)]);
    assert_eq!(near.threshold, -24.0);
    let mut last = f32::NEG_INFINITY;
    for step in -1_200..=0 {
        let level = step as f32 / 10.0;
        let out = level + near.gain(level);
        assert!(out > last - 1e-4, "{level} dB");
        last = out;
    }
}

/// The highest gain cannot lift silence or a noise under the floor.
#[test]
fn silence_and_noise_under_the_floor_stay_as_they_are() {
    let strong = [
        (UP_LIMIT, 36.0),
        (LOW.up_ratio, 20.0),
        (MID.up_ratio, 20.0),
        (HIGH.up_ratio, 20.0),
    ];
    let mut device = lifting(&strong);
    device.process_frames(&mut noise(48_000, 0.01));
    assert!(device.lifts.iter().any(|lift| lift.gain > 6.0));
    let quiet = db_to_gain(-85.0);
    let mut frames = noise(96_000, quiet);
    device.process_frames(&mut frames);
    let (out, input) = (&frames[48_000..], &noise(96_000, quiet)[48_000..]);
    let level = |frames: &[(f32, f32)]| rms(&frames.iter().map(|f| f.0).collect::<Vec<_>>());
    assert!((level(out) / level(input) - 1.0).abs() < 0.02);
    let mut silence = vec![(0.0, 0.0); 96_000];
    device.process_frames(&mut silence);
    assert!(silence[48_000..].iter().all(|frame| frame.0.abs() < 1e-9));
    assert!(device.lifts.iter().all(|lift| lift.gain == 0.0));
}

/// The gain up of a low note moves little in one wave: it does not distort the note.
#[test]
fn the_gain_up_is_steady_for_a_bass_note() {
    let mut device = lifting(&[]);
    device.process_frames(&mut sine(40.0, db_to_gain(-50.0), 96_000));
    let (mut low, mut high) = (f32::INFINITY, 0.0_f32);
    for frame in sine(40.0, db_to_gain(-50.0), 4_800) {
        device.process(frame.0, frame.1);
        low = low.min(device.lifts[0].gain);
        high = high.max(device.lifts[0].gain);
    }
    assert!(high - low < 0.6 && low > 6.5, "{low} to {high} dB");
}

#[test]
fn each_band_has_its_part_of_the_times() {
    let after = |place: BandPlaces, hz: f32, part: f32, changes: &[(usize, f32)]| {
        let all = [&[(RELEASE, 0.2), (place.release, part)], changes].concat();
        let mut device = multiband(&all);
        device.process_frames(&mut sine(hz, 0.9, 48_000));
        device.process_frames(&mut vec![(0.0, 0.0); 9_600]);
        device.gain_reduction()
    };
    // After 0.2 s about 1/e of the reduction is left, with 400 % much more.
    for (place, hz) in [(LOW, 60.0), (MID, 800.0), (HIGH, 9_000.0)] {
        let (one, slow, fast) = (
            after(place, hz, 1.0, &[]),
            after(place, hz, 4.0, &[]),
            after(place, hz, 0.1, &[]),
        );
        assert!(slow < 1.7 * one && fast > 0.1 * one, "{slow} {one} {fast}");
    }
    // The part of another band changes nothing.
    let other = after(LOW, 60.0, 1.0, &[(HIGH.release, 10.0)]);
    assert_eq!(other, after(LOW, 60.0, 1.0, &[]));
    let attack = |part: f32| {
        let mut device = multiband(&[(ATTACK, 0.02), (MID.attack, part)]);
        device.process_frames(&mut sine(800.0, 0.9, 480));
        device.reduction[1]
    };
    assert!(attack(0.1) < 2.0 * attack(1.0) && attack(10.0) > 0.3 * attack(1.0));
}

#[test]
fn the_amount_is_a_part_of_both_gain_changes() {
    let changes = |amount: f32| [(MID.threshold, -30.0), (AMOUNT, amount), (MID.gain, 2.0)];
    let down = |amount| gain_db(&mut multiband(&changes(amount)), 800.0, -6.0) - 2.0;
    let up = |amount| gain_db(&mut lifting(&[(AMOUNT, amount)]), 800.0, -52.0);
    for full in [down(1.0), up(1.0)] {
        assert!(full.abs() > 6.0, "{full}");
    }
    assert!((down(0.5) - 0.5 * down(1.0)).abs() < 0.3);
    assert!((up(0.5) - 0.5 * up(1.0)).abs() < 0.3);
    assert!(down(0.0).abs() < 0.1 && up(0.0).abs() < 0.1);
    let mut off = multiband(&changes(0.0));
    off.process_frames(&mut sine(800.0, 0.9, 4_800));
    assert_eq!(off.gain_reduction().to_bits(), 0.0_f32.to_bits());
}

/// The solo gives one band until all values come from the project again.
#[test]
fn a_solo_lets_one_band_sound() {
    let quiet = 0.01;
    for (band, hz) in [(1.0, 50.0), (2.0, 800.0), (3.0, 12_000.0)] {
        for tone in [50.0, 800.0, 12_000.0] {
            let mut device = multiband(&[]);
            device.set_param(SOLO, band);
            let gain = response(&mut device, tone, quiet);
            if tone == hz {
                assert!((gain - 1.0).abs() < 0.03, "band {band}, {tone} Hz: {gain}");
            } else {
                assert!(gain < 0.01, "band {band}, {tone} Hz: {gain}");
            }
        }
    }
    let mut device = multiband(&[]);
    let mut list = values(&[]);
    list.push(3.0);
    device.set_params(&list);
    assert!(response(&mut device, 50.0, quiet) < 0.01);
    device.set_params(&list[..COUNT]);
    assert!((response(&mut device, 50.0, quiet) - 1.0).abs() < 0.03);
}

/// The new functions have no click when they go on and off.
#[test]
fn the_new_functions_have_no_click() {
    for (index, on, off) in [
        (LOW.up_ratio, 8.0, 1.0),
        (AMOUNT, 0.0, 1.0),
        (SOLO, 3.0, 0.0),
        (UP_FLOOR, -30.0, -90.0),
    ] {
        let mut device = lifting(&[(LOW.threshold, -40.0), (LOW.ratio, 4.0)]);
        let mut frames = sine(100.0, 0.05, 96_000);
        for (n, part) in frames.chunks_mut(512).enumerate() {
            if n > 60 && n % 10 == 0 {
                device.set_param(index, if n % 20 == 0 { on } else { off });
            }
            device.process_frames(part);
        }
        let click = clicks(&frames[30_000..]);
        assert!(click < 1e-3, "parameter {index}: {click}");
    }
}

/// The points have the level and the gain change of each band.
#[test]
fn the_trace_has_each_band() {
    let mut device = lifting(&[(LOW.ratio, 4.0), (LOW.threshold, -26.0)]);
    assert_eq!(device.take_trace(1.0), None);
    device.set_traced(true);
    let mix = |frames: usize| -> Vec<(f32, f32)> {
        let (low, high) = (
            sine(60.0, db_to_gain(-6.0), frames),
            sine(9_000.0, db_to_gain(-52.0), frames),
        );
        let both = low.iter().zip(&high).map(|(a, b)| a.0 + b.0);
        both.map(|x| (x, x)).collect()
    };
    device.process_frames(&mut mix(96_000));
    device.take_trace(2.0);
    device.process_frames(&mut mix(4_800));
    let point = device.take_trace(0.1).unwrap();
    let [low, _, high] = point.bands;
    assert!((low.level + 6.0).abs() < 0.3, "{low:?}");
    assert!((low.change + 14.0).abs() < 1.5, "{low:?}");
    assert!((high.level + 52.0).abs() < 1.0, "{high:?}");
    assert!((high.change - 9.0).abs() < 1.0, "{high:?}");
    assert_eq!((point.seconds, point.level), (0.1, low.level));
    assert_eq!(point.reduction, low.change);
    // No frame since the last point: silence.
    assert_eq!(device.take_trace(0.0), Some(TracePoint::SILENCE));
}

/// The median and the highest time of a block in microseconds.
fn block_times(device: &mut dyn Device, drag: &[usize]) -> (f64, f64) {
    const BLOCK: usize = 256;
    let mut frames = noise(4_000 * BLOCK, 0.1);
    let mut times: Vec<f64> = Vec::new();
    for (n, block) in frames.chunks_mut(BLOCK).enumerate() {
        for index in drag {
            let part = (n % 100) as f32 / 100.0;
            device.set_param(*index, PARAMS[*index].from_normalized(part));
        }
        let start = Instant::now();
        device.process_frames(block);
        times.push(start.elapsed().as_secs_f64() * 1e6);
    }
    times.sort_by(f64::total_cmp);
    // The system can stop the test: the highest one of a thousand does not count.
    (times[times.len() / 2], times[times.len() * 999 / 1_000])
}

/// The time of a block of 256 frames. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn block_times_of_the_multiband_compressor() {
    let mut full = lifting_values();
    full[AMOUNT] = 0.8;
    for place in BAND {
        full[place.ratio] = 4.0;
        full[place.attack] = 2.0;
    }
    let neutral = values(&[]);
    let splits = [LOW_SPLIT, HIGH_SPLIT];
    let mut report = Vec::new();
    for _ in 0..3 {
        report.clear();
        let mut add = |name: &'static str, device: &mut dyn Device, drag: &[usize]| {
            report.push((name, block_times(device, drag)));
        };
        add("old", &mut Old::new(&neutral), &[]);
        add("new, neutral", &mut Multiband::new(RATE, &neutral), &[]);
        let mut traced = Multiband::new(RATE, &neutral);
        traced.set_traced(true);
        add("new, with the picture", &mut traced, &[]);
        let mut all = Multiband::new(RATE, &full);
        add("new, all on", &mut all, &[]);
        all.set_traced(true);
        add("new, all on with the picture", &mut all, &[]);
        add("old, drag of a threshold", &mut Old::new(&neutral), &[2]);
        add(
            "new, drag of a threshold",
            &mut Multiband::new(RATE, &neutral),
            &[2],
        );
        add("old, drag of a crossover", &mut Old::new(&neutral), &[0]);
        add(
            "new, drag of a crossover",
            &mut Multiband::new(RATE, &neutral),
            &[0],
        );
        add("new, all on, drag of both", &mut all, &splits);
    }
    for (name, (median, highest)) in &report {
        println!("{name}: {median:.1} / {highest:.1} us");
    }
    let of = |n: usize| report[n].1.0;
    assert!(of(1) < 1.1 * of(0), "the neutral setting costs more");
    assert!(of(3) < 1.6 * of(1), "all functions cost too much");
}
