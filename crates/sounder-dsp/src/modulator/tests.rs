use super::*;
use crate::device::Device;
use crate::param::defaults;
use crate::transport::TransportInfo;

mod before;
mod notes;
mod values;

const RATE: f32 = 48_000.0;

fn outputs(device: &mut dyn Device, frames: usize, input: f32) -> Vec<f32> {
    (0..frames)
        .map(|_| {
            assert_eq!(device.process(input, -input), (input, -input));
            device.modulation().unwrap()
        })
        .collect()
}

#[test]
fn lfo_runs_at_its_rate_and_unipolar_stays_positive() {
    let mut params = defaults(&lfo::PARAMS);
    params[lfo::RATE] = 2.0;
    params[lfo::SHAPE] = 4.0; // square
    let mut device = LfoModulator::new(RATE, &params);
    let values = outputs(&mut device, 48_000, 0.3);
    let rises = values
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] > 0.0)
        .count();
    assert_eq!(rises, 1, "2 Hz: the second cycle starts after one rise");
    device.set_param(lfo::POLARITY, 1.0);
    assert!(
        outputs(&mut device, 48_000, 0.0)
            .iter()
            .all(|v| (0.0..=1.0).contains(v))
    );
}

#[test]
fn synced_lfo_follows_the_tempo_while_stopped() {
    let mut params = defaults(&lfo::PARAMS);
    params[lfo::SYNC] = 5.0; // 1/4
    params[lfo::SHAPE] = 4.0;
    let mut device = LfoModulator::new(RATE, &params);
    device.set_tempo(240.0);
    // 240 BPM: one quarter in 0.25 s, so 4 cycles in one second.
    let values = outputs(&mut device, 48_000, 0.0);
    let rises = values
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] > 0.0)
        .count();
    assert_eq!(rises, 3);
}

#[test]
fn follower_rises_with_the_input_and_falls_after_it() {
    let mut device = EnvelopeFollower::new(RATE, &defaults(&follower::PARAMS));
    let loud = outputs(&mut device, 4_800, 0.8);
    assert!((loud[4_799] - 0.8).abs() < 0.01, "{}", loud[4_799]);
    let quiet = outputs(&mut device, 48_000, 0.0);
    assert!(quiet[47_999] < 0.01);
    assert!(quiet[100] > 0.5, "the release is slow");
}

#[test]
fn follower_uses_the_side_chain_when_it_has_one() {
    let mut device = EnvelopeFollower::new(RATE, &defaults(&follower::PARAMS));
    for _ in 0..4_800 {
        device.set_sidechain(0.5, 0.0);
        device.process(0.0, 0.0);
    }
    assert!((device.modulation().unwrap() - 0.5).abs() < 0.01);
}

#[test]
fn steps_play_in_order_and_glide() {
    let mut params = defaults(&steps::PARAMS);
    params[steps::SYNC] = 0.0; // free
    params[steps::RATE] = 4.0;
    params[steps::LENGTH] = 4.0;
    let mut device = StepModulator::new(RATE, &params);
    let values = outputs(&mut device, 48_000, 0.0);
    // Four steps a second: 1, 0.5, 0, -0.5, then again.
    for (n, expected) in [1.0, 0.5, 0.0, -0.5].into_iter().enumerate() {
        assert_eq!(values[n * 12_000 + 6_000], expected);
    }
    device.set_param(steps::GLIDE, 0.5);
    let values = outputs(&mut device, 12_000, 0.0);
    assert!(
        values.windows(2).all(|w| (w[1] - w[0]).abs() < 0.01),
        "no jumps with glide"
    );
}

#[test]
fn random_holds_each_value_for_one_cycle() {
    let mut params = defaults(&random::PARAMS);
    params[random::RATE] = 10.0;
    let mut device = RandomModulator::new(RATE, &params);
    let values = outputs(&mut device, 48_000, 0.0);
    let changes = values.windows(2).filter(|w| w[0] != w[1]).count();
    assert_eq!(changes, 9);
    assert!(values.iter().all(|v| (-1.0..=1.0).contains(v)));
}

#[test]
fn process_frames_gives_the_output_of_frame_by_frame() {
    let playing = TransportInfo {
        playing: true,
        tempo: 120.0,
        beats: 3.25,
        beats_per_frame: 2.0 / f64::from(RATE),
        ..TransportInfo::default()
    };
    let lfo = |shape: f32, sync: f32| {
        let mut params = defaults(&lfo::PARAMS);
        params[lfo::SHAPE] = shape;
        params[lfo::SYNC] = sync;
        params[lfo::RATE] = 7.0;
        Box::new(LfoModulator::new(RATE, &params)) as Box<dyn Device>
    };
    let step = |sync: f32| {
        let mut params = defaults(&steps::PARAMS);
        params[steps::SYNC] = sync;
        params[steps::GLIDE] = 0.5;
        for index in 0..steps::STEPS {
            params[steps::param_of(index)] = (index as f32 * 0.37).sin();
        }
        Box::new(StepModulator::new(RATE, &params)) as Box<dyn Device>
    };
    type Make<'a> = &'a dyn Fn() -> Box<dyn Device>;
    let make: [(&str, Make); 7] = [
        ("lfo sine free", &|| lfo(0.0, 0.0)),
        ("lfo triangle synced", &|| lfo(1.0, 5.0)),
        ("lfo random free", &|| lfo(6.0, 0.0)),
        ("lfo sample and hold synced", &|| lfo(5.0, 3.0)),
        ("steps free", &|| step(0.0)),
        ("steps synced", &|| step(4.0)),
        ("random", &|| {
            Box::new(RandomModulator::new(RATE, &defaults(&random::PARAMS))) as Box<dyn Device>
        }),
    ];
    for transport in [playing, TransportInfo::default()] {
        for (name, make) in make {
            let (mut frame_by_frame, mut by_part) = (make(), make());
            frame_by_frame.set_transport(&transport);
            by_part.set_transport(&transport);
            for part in [1, 7, 32, 32, 5, 512, 32, 300] {
                for _ in 0..part {
                    frame_by_frame.process(0.3, -0.2);
                }
                let mut frames = vec![(0.3, -0.2); part];
                by_part.process_frames(&mut frames);
                assert!(frames.iter().all(|f| *f == (0.3, -0.2)), "{name}");
                let (a, b) = (
                    frame_by_frame.modulation().unwrap(),
                    by_part.modulation().unwrap(),
                );
                assert!((a - b).abs() < 1e-5, "{name}: {a} {b}");
            }
        }
    }
}
