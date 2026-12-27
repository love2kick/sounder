//! The grain delay and the filter delay before project version 46, for the comparison of the
//! samples and of the time.

use std::time::Instant;

use super::testing::noise;
use super::{filter_delay, grain_delay, old_moves};
use crate::device::Device;
use crate::param::{ParamInfo, defaults};

mod filter;
mod grain;

/// The sample rate in Hz.
const RATE: f32 = 48_000.0;

fn grains(params: &[f32]) -> [Box<dyn Device>; 2] {
    [
        Box::new(grain_delay::GrainDelay::new(RATE, params)),
        Box::new(grain::OldGrainDelay::new(RATE, params)),
    ]
}

fn lines(params: &[f32]) -> [Box<dyn Device>; 2] {
    [
        Box::new(filter_delay::FilterDelay::new(RATE, params)),
        Box::new(filter::OldFilterDelay::new(RATE, params)),
    ]
}

/// The old values keep their places, their ranges and their defaults.
#[test]
fn the_old_parameters_are_the_first_ones() {
    let texts = |infos: &[ParamInfo]| infos.iter().map(|i| format!("{i:?}")).collect::<Vec<_>>();
    assert_eq!(
        texts(&grain_delay::PARAMS)[..grain::PARAMS.len()],
        texts(&grain::PARAMS)
    );
    assert_eq!(
        texts(&filter_delay::PARAMS)[..filter::PARAMS.len()],
        texts(&filter::PARAMS)
    );
}

/// The new devices give the old samples while the old values move.
#[test]
fn the_defaults_of_the_new_values_keep_the_samples() {
    old_moves::compare(&grain_delay::PARAMS, grain::PARAMS.len(), &[], grains);
    old_moves::compare(&filter_delay::PARAMS, filter::PARAMS.len(), &[], lines);
}

/// A trace of the levels does not change the samples.
#[test]
fn a_shown_panel_keeps_the_samples() {
    for (make, count) in [
        (grains as fn(&[f32]) -> [Box<dyn Device>; 2], 7),
        (lines, 19),
    ] {
        let infos: &[ParamInfo] = if count == 7 {
            &grain_delay::PARAMS
        } else {
            &filter_delay::PARAMS
        };
        let [mut new, mut old] = make(&defaults(infos));
        assert!(new.take_trace(0.1).is_none());
        new.set_traced(true);
        let mut blocks = [noise(48_000, 0.5), noise(48_000, 0.5)];
        new.process_frames(&mut blocks[0]);
        old.process_frames(&mut blocks[1]);
        assert_eq!(blocks[0], blocks[1]);
        assert!(new.take_trace(1.0).unwrap().level > -30.0);
    }
}

/// Give the median, the 99 % and the 99.9 % block time of a device in microseconds. `change`
/// gets the number of each block.
fn times(device: &mut dyn Device, change: impl Fn(&mut dyn Device, usize)) -> [f64; 3] {
    let sound = noise(256, 0.5);
    let mut times: Vec<f64> = (0..20_000)
        .map(|n| {
            let mut block = sound.clone();
            let start = Instant::now();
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
    let print = |name: &str, times: [f64; 3]| {
        println!(
            "{name}: {:.2} / {:.2} / {:.2} us",
            times[0], times[1], times[2]
        );
    };
    let still = |_: &mut dyn Device, _: usize| {};
    let with = |infos: &[ParamInfo], changes: &[(usize, f32)]| {
        let mut params = defaults(infos);
        for (index, value) in changes {
            params[*index] = *value;
        }
        params
    };
    for (name, make, infos, moved, full) in [
        (
            "grain delay",
            grains as fn(&[f32]) -> [Box<dyn Device>; 2],
            &grain_delay::PARAMS[..],
            grain_delay::PITCH,
            vec![
                (grain_delay::GRAINS, 2.0),
                (grain_delay::FREQUENCY, 100.0),
                (grain_delay::RANDOM_PITCH, 12.0),
                (grain_delay::REVERSE, 0.5),
                (grain_delay::SPREAD, 1.0),
                (grain_delay::SPRAY, 0.2),
            ],
        ),
        (
            "filter delay",
            lines,
            &filter_delay::PARAMS[..],
            filter_delay::FREQUENCY,
            (0..3)
                .map(|n| (filter_delay::param(n, filter_delay::TYPE), 1.0))
                .chain([(filter_delay::param(1, filter_delay::VOLUME), 0.0)])
                .collect(),
        ),
    ] {
        let info = infos[moved];
        let turn = |device: &mut dyn Device, n: usize| {
            device.set_param(moved, info.from_normalized((n % 100) as f32 / 100.0));
        };
        let [mut new, mut old] = make(&defaults(infos));
        print(&format!("{name}, old"), times(&mut *old, still));
        print(&format!("{name}, new"), times(&mut *new, still));
        new.set_traced(true);
        print(&format!("{name}, new, traced"), times(&mut *new, still));
        let [mut new, mut old] = make(&defaults(infos));
        print(
            &format!("{name}, a value moves, old"),
            times(&mut *old, turn),
        );
        print(
            &format!("{name}, a value moves, new"),
            times(&mut *new, turn),
        );
        let [mut new, _] = make(&with(infos, &full));
        print(&format!("{name}, full"), times(&mut *new, still));
        print(
            &format!("{name}, full, a value moves"),
            times(&mut *new, turn),
        );
    }
}
