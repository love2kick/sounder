//! The utility before project version 52, for the comparison of the samples and of the time.

use std::time::Instant;

use super::*;

/// The number of parameters of the old utility.
const OLD: usize = 3;

static OLD_PARAMS: [ParamInfo; OLD] = [
    ParamInfo::linear("Gain", -36.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Pan", -1.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::linear("Width", 0.0, 2.0, 1.0, Unit::Percent),
];

struct OldUtility {
    ramps: Ramps<OLD>,
}

impl OldUtility {
    fn new(rate: f32, params: &[f32]) -> Self {
        Self {
            ramps: Ramps::new(&OLD_PARAMS, params, rate),
        }
    }
}

impl Device for OldUtility {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let mid = 0.5 * (left + right);
        let side = 0.5 * (left - right) * self.ramps.get(WIDTH);
        let gain = db_to_gain(self.ramps.get(GAIN));
        let (pan_left, pan_right) = constant_power_pan(self.ramps.get(PAN));
        (
            (mid + side) * gain * pan_left,
            (mid - side) * gain * pan_right,
        )
    }
}

/// The new values come after the old ones, and their switches are off.
#[test]
fn the_old_parameters_are_the_first_ones() {
    assert_eq!(PARAMS[..OLD], OLD_PARAMS);
    let switches = PARAMS[OLD..].iter().filter(|info| !info.steps.is_empty());
    assert_eq!(
        switches.map(|info| info.default).collect::<Vec<_>>(),
        [0.0; 5]
    );
}

/// The samples are the same bit for bit while the old values move, for each size of the blocks.
#[test]
fn an_older_project_keeps_its_samples_while_the_values_move() {
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        for run in 0..16_usize {
            let mut values = Noise(run as u32 + 7);
            let mut random = |index: usize| {
                let place = values.next() * 0.5 + 0.5;
                PARAMS[index].from_normalized(place)
            };
            let params: Vec<f32> = match run {
                0 => Vec::new(),
                _ => (0..OLD).map(&mut random).collect(),
            };
            let mut old = OldUtility::new(rate, &params);
            let mut new = Utility::new(rate, &params);
            let mut sound = noise(60_000, 0.9).into_iter();
            for block in 0..140_usize {
                let size = [32, 96, 240, 441, 256, 1, 512][(block + run) % 7];
                if block % 3 == 0 && run % 4 != 1 {
                    let index = block / 3 % OLD;
                    let value = random(index);
                    old.set_param(index, value);
                    new.set_param(index, value);
                }
                // The picture of the panel does not change the sound.
                if block % 20 == 10 {
                    new.set_traced(block % 40 == 10);
                }
                let input: Vec<_> = sound.by_ref().take(size).collect();
                let mut out = input.clone();
                new.process_frames(&mut out);
                for (frame, out) in input.iter().zip(&out) {
                    let wanted = old.process(frame.0, frame.1);
                    let bits = |f: (f32, f32)| (f.0.to_bits(), f.1.to_bits());
                    assert_eq!(bits(wanted), bits(*out), "run {run}, block {block}");
                }
                let _ = new.take_trace(0.005);
            }
        }
    }
}

/// Give the median, the 99 % and the 99.9 % time of a block of 256 frames in microseconds.
fn times(device: &mut dyn Device, change: &dyn Fn(&mut dyn Device, usize)) -> [f64; 3] {
    let sound = noise(256, 0.5);
    let mut times: Vec<f64> = (0..20_000)
        .map(|n| {
            let mut frames = sound.clone();
            let start = Instant::now();
            change(device, n);
            device.process_frames(std::hint::black_box(&mut frames));
            std::hint::black_box(device.take_trace(0.005));
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    times.sort_by(f64::total_cmp);
    [0.5, 0.99, 0.999].map(|part| times[(part * times.len() as f64) as usize])
}

/// The block times of the old and of the new device. It is ignored: the time depends on the
/// computer. Run it in a release build.
#[test]
#[ignore = "timing"]
fn block_times() {
    type Change<'a> = &'a dyn Fn(&mut dyn Device, usize);
    let still: Change<'_> = &|_, _| {};
    let moves = |index: usize| {
        move |device: &mut dyn Device, n: usize| {
            device.set_param(
                index,
                PARAMS[index].from_normalized((n % 100) as f32 / 100.0),
            );
        }
    };
    let (gain, width, freq) = (moves(GAIN), moves(WIDTH), moves(BASS_FREQ));
    let steps = |device: &mut dyn Device, n: usize| device.set_param(CHANNELS, (n / 4 % 6) as f32);
    let print = |name: &str, [a, b, c]: [f64; 3]| println!("{name}: {a:.2} / {b:.2} / {c:.2} us");
    for (name, change) in [
        ("neutral", still),
        ("Gain moves", &gain),
        ("Width moves", &width),
    ] {
        let mut old = OldUtility::new(48_000.0, &[]);
        print(&format!("{name}, old"), times(&mut old, change));
        let mut new = Utility::new(48_000.0, &[]);
        print(&format!("{name}, new"), times(&mut new, change));
        new.set_traced(true);
        print(
            &format!("{name}, new with its panel"),
            times(&mut new, change),
        );
    }
    let full = [3.0, 0.2, 1.4, 3.0, 1.0, 0.0, 1.0, 120.0, 1.0];
    for (name, change) in [
        ("still", still),
        ("Bass mono freq moves", &freq),
        ("Channels moves", &steps),
    ] {
        let mut new = Utility::new(48_000.0, &full);
        print(&format!("full, {name}"), times(&mut new, change));
        new.set_traced(true);
        print(
            &format!("full, {name}, with its panel"),
            times(&mut new, change),
        );
    }
}
