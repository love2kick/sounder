//! The beat repeat and the time shaper before project version 48, for the comparison of the
//! samples and of the time.

use std::time::Instant;

use super::testing::{Noise, noise};
use super::time_shaper::{self, TimeShaper};
use super::{beat_repeat, beat_repeat::BeatRepeat};
use crate::device::Device;
use crate::param::{ParamInfo, defaults};
use crate::transport::TransportInfo;

mod repeat;
mod shaper;

const RATE: f32 = 48_000.0;

type Pair = [Box<dyn Device>; 2];

fn repeats(params: &[f32]) -> Pair {
    [
        Box::new(BeatRepeat::new(RATE, params)),
        Box::new(repeat::OldBeatRepeat::new(RATE, params)),
    ]
}

fn shapers(params: &[f32]) -> Pair {
    [
        Box::new(TimeShaper::new(RATE, params)),
        Box::new(shaper::OldTimeShaper::new(RATE, params)),
    ]
}

/// The old values keep their places, their ranges and their defaults.
#[test]
fn the_old_parameters_are_the_first_ones() {
    let text = |infos: &[ParamInfo]| -> Vec<String> {
        (infos.iter())
            .map(|i| match i.steps.is_empty() {
                true => format!("{} {} {} {}", i.name, i.min, i.max, i.default),
                false => format!("{} {} {}", i.name, i.steps.join("|"), i.default),
            })
            .collect()
    };
    assert_eq!(
        text(&beat_repeat::PARAMS[..repeat::COUNT]),
        [
            "Interval 1/4|1/2|1 bar|2 bars|4 bars 2",
            "Offset 0 15 8",
            "Grid 1/32|1/16|1/8|1/4|1/2 1",
            "Gate 1 16 4",
            "Chance 0 1 1",
            "Decay 0 1 0",
            "Mode Mix|Insert|Gate 0",
            "Volume -36 6 0",
            "Pitch decay 0 12 0",
        ]
    );
    let shaper = text(&time_shaper::PARAMS[..shaper::COUNT]);
    assert_eq!(
        shaper[..8],
        [
            "Pattern Off|Tape stop|Brake|Half-time|Reverse 1/4|Reverse 1/8|Stutter 1/8|\
             Stutter 1/16|Stutter 1/32|Scratch|Drawn 0",
            "Length 1 bar|2 bars 0",
            "Change Now|1/16|1/4|1 bar 1",
            "Gate Off|1/4|1/8|1/16|1/32 0",
            "Gate width 0.05 1 0.5",
            "Smooth 0.0005 0.02 0.003",
            "Mix 0 1 1",
            "Points 0 16 4",
        ]
    );
    let start = [(0.0, 0.0), (0.5, 0.0), (0.5, 0.5), (1.0, 0.5)];
    for n in 0..16 {
        let (time, back) = start.get(n).copied().unwrap_or((1.0, 0.0));
        let names = [
            format!("Point {} time 0 1 {time}", n + 1),
            format!("Point {} back 0 1 {back}", n + 1),
        ];
        assert_eq!(shaper[8 + 2 * n..10 + 2 * n], names);
    }
}

/// Compare a device with its old form over some bars, with moves of the first `old` values, a
/// tempo that changes, a loop, a stop and another time signature.
fn compare(infos: &'static [ParamInfo], old: usize, make: fn(&[f32]) -> Pair) {
    let mut noise = Noise(17);
    for run in 0..40 {
        let mut random = |index: usize| infos[index].from_normalized(noise.next() * 0.5 + 0.5);
        let mut params = defaults(infos);
        if run > 0 {
            (0..old).for_each(|index| params[index] = random(index));
        }
        let mut devices = make(&params);
        devices[0].set_traced(run % 2 == 0);
        let mut beats = -0.3;
        for block in 0..1_500_usize {
            if run > 0 && block % 23 == 0 {
                let index = block / 23 * 7 % old;
                let value = random(index);
                devices.iter_mut().for_each(|d| d.set_param(index, value));
            }
            if block % 700 == 699 {
                beats = 4.0;
            }
            let tempo = 90.0 + run as f64 * 3.0 + (block / 300) as f64 * 11.0;
            let step = tempo / 60.0 / f64::from(RATE);
            let transport = TransportInfo {
                playing: block % 1_100 < 1_050,
                tempo,
                beats,
                beats_per_frame: step,
                numerator: if run % 3 == 2 { 3 } else { 4 },
                ..TransportInfo::default()
            };
            devices.iter_mut().for_each(|d| d.set_transport(&transport));
            beats += 256.0 * step;
            let input: Vec<(f32, f32)> = (0..256).map(|_| (random(0), 0.5)).collect();
            let [mut new, mut old] = [input.clone(), input];
            devices[0].process_frames(&mut new);
            devices[1].process_frames(&mut old);
            let _ = devices[0].take_trace(0.005);
            let is_same = (new.iter().zip(&old))
                .all(|(a, b)| a.0.to_bits() == b.0.to_bits() && a.1.to_bits() == b.1.to_bits());
            assert!(is_same, "run {run}, block {block}: {params:?}");
        }
    }
}

#[test]
fn the_defaults_of_the_new_values_keep_the_samples_of_beat_repeat() {
    compare(&beat_repeat::PARAMS, repeat::COUNT, repeats);
}

#[test]
fn the_defaults_of_the_new_values_keep_the_samples_of_the_time_shaper() {
    compare(&time_shaper::PARAMS, shaper::COUNT, shapers);
}

/// Give the median, the 99 % and the 99.9 % block time of a playing device in microseconds.
/// `change` gets the number of each block.
fn times(device: &mut dyn Device, change: impl Fn(&mut dyn Device, usize)) -> [f64; 3] {
    let sound = noise(256, 0.5);
    let step = 2.0 / f64::from(RATE);
    let mut times: Vec<f64> = (0..20_000)
        .map(|n| {
            let mut block = sound.clone();
            let start = Instant::now();
            device.set_transport(&TransportInfo {
                playing: true,
                beats: n as f64 * 256.0 * step,
                beats_per_frame: step,
                ..TransportInfo::default()
            });
            change(device, n);
            device.process_frames(&mut block);
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    times.sort_by(f64::total_cmp);
    [0.5, 0.99, 0.999].map(|part| times[(part * times.len() as f64) as usize])
}

/// The block times of the old and of the new devices. It is ignored: the time depends on the
/// computer. Run it in a release build.
#[test]
#[ignore = "timing"]
fn block_times() {
    let still = |_: &mut dyn Device, _: usize| {};
    let with = |infos: &[ParamInfo], changes: &[(usize, f32)]| {
        let mut params = defaults(infos);
        for (index, value) in changes {
            params[*index] = *value;
        }
        params
    };
    let print = |name: &str, times: [f64; 3]| {
        let [a, b, c] = times;
        println!("{name}: {a:.2} / {b:.2} / {c:.2} us");
    };
    let both = |name: &str, [mut new, mut old]: Pair, move_index: Option<usize>| {
        let turn = move |device: &mut dyn Device, n: usize| {
            if let Some(index) = move_index {
                device.set_param(index, (n % 100) as f32 / 100.0);
            }
        };
        print(&format!("{name}, old"), times(&mut *old, turn));
        print(&format!("{name}, new"), times(&mut *new, turn));
    };
    use beat_repeat as br;
    let full = [
        (br::GATE, 16.0),
        (br::DECAY, 0.1),
        (br::PITCH_DECAY, 1.0),
        (br::MODE, 1.0),
    ];
    let params = with(&br::PARAMS, &full);
    both("beat repeat", repeats(&defaults(&br::PARAMS)), None);
    both("beat repeat, pitch and decay", repeats(&params), None);
    let mut filtered = params;
    for (index, value) in [
        (br::GRID, 0.0),
        (br::TRIPLET, 1.0),
        (br::VARIATION, 0.5),
        (br::FILTER, 1.0),
    ] {
        filtered[index] = value;
    }
    let [mut new, _] = repeats(&filtered);
    new.set_traced(true);
    print("beat repeat, full", times(&mut *new, still));
    let turn = |device: &mut dyn Device, n: usize| {
        device.set_param(br::FREQUENCY, 200.0 + 40.0 * (n % 100) as f32);
    };
    print(
        "beat repeat, full, the filter moves",
        times(&mut *new, turn),
    );

    use time_shaper as ts;
    let pattern = |step: f32| with(&ts::PARAMS, &[(ts::PATTERN, step)]);
    for (name, step) in [("off", 0.0), ("half-time", 3.0), ("stutter 1/32", 8.0)] {
        both(
            &format!("time shaper {name}"),
            shapers(&pattern(step)),
            None,
        );
    }
    let drawn = pattern(ts::DRAWN as f32);
    both("time shaper drawn", shapers(&drawn), None);
    let name = "time shaper drawn, a point moves";
    both(name, shapers(&drawn), Some(ts::FIRST_POINT + 3));
    let mut full = drawn;
    full[ts::REPEAT] = 7.0;
    full[ts::VOLUME_ON] = 1.0;
    full[ts::VOLUME_CURVE.repeats] = 7.0;
    for curve in [ts::TIME_CURVE, ts::VOLUME_CURVE] {
        full[curve.count] = 16.0;
        for n in 0..16 {
            full[curve.time(n)] = n as f32 / 16.0;
            full[curve.value(n)] = (n * 7 % 16) as f32 / 16.0;
            full[curve.line(n)] = 1.0;
        }
    }
    let [mut new, _] = shapers(&full);
    new.set_traced(true);
    print("time shaper, full", times(&mut *new, still));
    let turn = |device: &mut dyn Device, n: usize| {
        for curve in [ts::TIME_CURVE, ts::VOLUME_CURVE] {
            device.set_param(curve.value(3), (n % 100) as f32 / 100.0);
        }
    };
    print(
        "time shaper, full, both curves move",
        times(&mut *new, turn),
    );
}
