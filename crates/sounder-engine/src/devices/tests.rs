use sounder_dsp::effects::{compressor, distortion, reverb, time_shaper, utility};
use sounder_dsp::param::defaults;
use sounder_model::DeviceKind;

use super::create::create_device;
use super::*;
use crate::plugins::NoPlugins;

const RATE: u32 = 48_000;

/// Process one frame through a chain.
fn frame(chain: &mut DeviceChain, left: f32, right: f32) -> (f32, f32) {
    let mut frames = [(left, right)];
    chain.process_block(&mut frames);
    frames[0]
}

fn model(id: u32, kind: DeviceKind, changes: &[(usize, f32)]) -> DeviceModel {
    let mut params = defaults(device_params(kind));
    for (index, value) in changes {
        params[*index] = *value;
    }
    DeviceModel {
        old_ranges: false,
        modulation: Vec::new(),
        modulator: None,
        sidechain: None,
        id: DeviceId(id),
        kind,
        params,
        bypass: false,
        plugin: None,
        rack: None,
        impulse: None,
        patch: None,
    }
}

#[test]
fn all_kinds_make_devices_with_their_parameters() {
    for kind in DeviceKind::ALL {
        let params = defaults(device_params(kind));
        let model = DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: DeviceId(1),
            kind,
            params: params.clone(),
            bypass: false,
            plugin: None,
            rack: None,
            impulse: None,
            patch: None,
        };
        let mut device = create_device(&model, RATE, &mut NoPlugins);
        let (l, r) = device.process(0.1, 0.1);
        assert!(l.is_finite() && r.is_finite(), "{kind:?}");
        assert_eq!(
            device_latency(kind, &params, RATE),
            device.latency(),
            "{kind:?}"
        );
    }
}

#[test]
fn chain_latency_is_sum_of_lookaheads() {
    let lookahead = (compressor::LOOKAHEAD, 0.001);
    let chain = DeviceChain::new(
        &[
            model(1, DeviceKind::Compressor, &[lookahead]),
            model(2, DeviceKind::Eq, &[]),
            model(3, DeviceKind::Compressor, &[lookahead]),
        ],
        RATE,
        &mut NoPlugins,
    );
    assert_eq!(chain.latency(), 96);
    assert!(param_changes_latency(
        DeviceKind::Compressor,
        compressor::LOOKAHEAD
    ));
    assert!(!param_changes_latency(DeviceKind::Eq, 0));
    // The 4x of the distortion has the latency of 2x: no new graph.
    let fourfold = distortion::OVERSAMPLING;
    assert!(!param_changes_latency(DeviceKind::Distortion, fourfold));
}

#[test]
fn bypass_fades_to_dry_signal() {
    // A utility at -6 dB: active gives 0.5, bypassed gives the input.
    let mut chain = DeviceChain::new(
        &[model(1, DeviceKind::Utility, &[(utility::GAIN, -6.0206)])],
        RATE,
        &mut NoPlugins,
    );
    for _ in 0..2_000 {
        frame(&mut chain, 1.0, 1.0);
    }
    assert!((frame(&mut chain, 1.0, 1.0).0 - 0.5).abs() < 1e-3);
    assert!(chain.set_bypass(DeviceId(1), true));
    let fade: Vec<f32> = (0..1_000).map(|_| frame(&mut chain, 1.0, 1.0).0).collect();
    let steps = fade
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(steps < 0.01, "the bypass fades: {steps}");
    assert_eq!(fade[999], 1.0);
    assert!(!chain.set_bypass(DeviceId(7), true));
}

#[test]
fn bypass_keeps_lookahead_delay() {
    let lookahead = (compressor::LOOKAHEAD, 0.001); // 48 frames
    let mut params = model(
        1,
        DeviceKind::Compressor,
        &[lookahead, (compressor::THRESHOLD, 0.0)],
    );
    params.bypass = true;
    let mut chain = DeviceChain::new(&[params], RATE, &mut NoPlugins);
    let out: Vec<f32> = (0..49).map(|_| frame(&mut chain, 0.25, 0.25).0).collect();
    assert_eq!(out[47], 0.0);
    assert_eq!(out[48], 0.25);
}

/// A distortion of version 33 has 51 values: it sounds as one with the
/// defaults for the others, sample for sample.
#[test]
fn a_distortion_with_the_values_of_version_33_sounds_the_same() {
    let new = model(
        1,
        DeviceKind::Distortion,
        &[(3, 3.0), (20, 20.0), (31, 5.0)],
    );
    let mut old = new.clone();
    old.params.truncate(51);
    let mut chains = [new, old].map(|m| DeviceChain::new(&[m], RATE, &mut NoPlugins));
    for n in 0..4_000 {
        let x = (n as f32 * 0.05).sin();
        let [new, old] = &mut chains;
        assert_eq!(frame(new, x, 0.5 * x), frame(old, x, 0.5 * x));
    }
    // Automation of a new parameter finds the value to go back to.
    chains[1].automate_param(DeviceId(1), 55, 0.5);
    chains[1].restore_param(DeviceId(1), 55);
    assert_eq!(chains[1].nodes[0].params[55], 0.0);
}

/// An echo that waits in a loop keeps the chain awake: its output is silent before it.
#[test]
fn a_feedback_that_waits_does_not_sleep() {
    use sounder_dsp::effects::distortion::{BAND, COUNT};
    let band = BAND[0];
    let feedback = [
        (band.feedback, 0.9),
        (band.feedback_freq, 16.0),
        (COUNT, 0.0),
    ];
    let mut chain = DeviceChain::new(
        &[model(1, DeviceKind::Distortion, &feedback)],
        RATE,
        &mut NoPlugins,
    );
    assert!(chain.can_sleep());
    frame(&mut chain, 1.0, 1.0);
    for _ in 0..500 {
        frame(&mut chain, 0.0, 0.0);
    }
    assert!(!chain.can_sleep());
    for _ in 0..4 * RATE {
        frame(&mut chain, 0.0, 0.0);
    }
    assert!(chain.can_sleep() && chain.at_rest());
}

/// All repeats of a delay come out, also while the transport stands: the
/// chain sleeps only after the last one.
#[test]
fn a_delay_sleeps_only_after_its_last_repeat() {
    use sounder_dsp::effects::echo;
    for reverse in [0.0, 1.0] {
        let changes = [
            (echo::SYNC, 0.0),
            (echo::TIME, 0.5),
            (echo::FEEDBACK, 0.5),
            (echo::REVERSE, reverse),
            (echo::MIX, 1.0),
        ];
        let mut chain = DeviceChain::new(
            &[model(1, DeviceKind::Delay, &changes)],
            RATE,
            &mut NoPlugins,
        );
        assert!(chain.can_sleep());
        frame(&mut chain, 1.0, 1.0);
        let mut repeats = 0;
        let mut seconds = 0;
        while !chain.can_sleep() {
            let peak = |peak: f32, x: f32| peak.max(x.abs());
            let frames = (0..RATE).map(|_| frame(&mut chain, 0.0, 0.0).0);
            let loud = frames.fold(0.0, peak) > 1e-5;
            repeats += usize::from(loud);
            seconds += 1;
            assert!(seconds < 200);
        }
        assert!(repeats > 5, "{repeats}");
        // Nobody can hear the rest.
        assert!((0..RATE).all(|_| frame(&mut chain, 0.0, 0.0).0.abs() < 2e-6));
    }
}

#[test]
fn swap_moves_device_state_and_new_params() {
    let reverb = model(5, DeviceKind::Reverb, &[(reverb::MIX, 1.0)]);
    let mut old = DeviceChain::new(std::slice::from_ref(&reverb), RATE, &mut NoPlugins);
    frame(&mut old, 1.0, 1.0);
    for _ in 0..4_800 {
        frame(&mut old, 0.0, 0.0);
    }
    let mut new = DeviceChain::new(&[reverb], RATE, &mut NoPlugins);
    new.take_state_from(&mut old);
    // The tail continues in the new chain.
    let tail: f32 = (0..4_800).map(|_| frame(&mut new, 0.0, 0.0).0.abs()).sum();
    assert!(tail > 0.0);
}

#[test]
fn set_param_reaches_device() {
    let mut chain = DeviceChain::new(&[model(2, DeviceKind::Utility, &[])], RATE, &mut NoPlugins);
    assert!(chain.set_param(DeviceId(2), utility::GAIN, -6.0206));
    for _ in 0..2_000 {
        frame(&mut chain, 1.0, 1.0);
    }
    assert!((frame(&mut chain, 1.0, 1.0).0 - 0.5).abs() < 1e-3);
    assert!(!chain.set_param(DeviceId(3), 0, 0.0));
    assert!(chain.has_device(DeviceId(2)));
}

#[test]
fn a_noted_value_does_not_reach_the_device_until_a_restore() {
    let mut chain = DeviceChain::new(&[model(2, DeviceKind::Utility, &[])], RATE, &mut NoPlugins);
    let settle = |chain: &mut DeviceChain| {
        for _ in 0..2_000 {
            frame(chain, 1.0, 1.0);
        }
        frame(chain, 1.0, 1.0).0
    };
    assert!(chain.note_param(DeviceId(2), utility::GAIN, -6.0206));
    assert!((settle(&mut chain) - 1.0).abs() < 1e-3);
    chain.restore_param(DeviceId(2), utility::GAIN);
    assert!((settle(&mut chain) - 0.5).abs() < 1e-3);
    assert!(!chain.note_param(DeviceId(3), 0, 0.0));
}

/// RP-3: the parameters of a band or a point that is not there tell what turns it on.
#[test]
fn parts_that_are_not_there_have_idle_params() {
    use sounder_dsp::effects::{distortion, eq};
    let kind = DeviceKind::Distortion;
    let idle = |params: &[f32]| {
        let all = 0..device_params(kind).len();
        all.filter(|index| idle_param(kind, params, *index).is_some())
            .count()
    };
    let mut params = sounder_dsp::param::defaults(device_params(kind));
    let band = distortion::BAND[0].all().len();
    // One split less than bands.
    for (count, bands) in [(0.0, 3), (1.0, 2), (2.0, 1), (3.0, 0)] {
        params[distortion::COUNT] = count;
        assert_eq!(idle(&params), bands * (band + 1), "{count}");
    }
    assert_eq!(idle(&[]), 2 * (band + 1), "the default is 2 bands");
    let reason = |params: &[f32], index| idle_param(kind, params, index).unwrap().reason;
    assert_eq!(
        reason(&[], distortion::BAND[2].drive),
        "Band 3 does not run: `Bands` is 2. Set `Bands` to 3 or more."
    );
    assert_eq!(
        reason(&[], distortion::SPLIT + 2),
        "Split 3 does not run: `Bands` is 2. Set `Bands` to 4 or more."
    );

    // A point that is off is there. The points 5 to 8 are not in the default.
    let mut params = sounder_dsp::param::defaults(device_params(DeviceKind::Eq));
    params[eq::POINT[0].state] = eq::STATE_OFF;
    for index in 0..params.len() {
        let missing = eq::point_of(index).is_some_and(|point| point >= 4);
        let idle = idle_param(DeviceKind::Eq, &params, index);
        assert_eq!(idle.is_some(), missing, "{index}");
    }
    let idle = idle_param(DeviceKind::Eq, &params, eq::POINT[5].q).unwrap();
    assert_eq!(idle.switch, eq::POINT[5].state);
    assert_eq!(
        idle.reason,
        "The EQ has no point 6. Set `Point 6 state` to `On` to add it."
    );
    assert_eq!(idle_param(DeviceKind::Reverb, &[], 0), None);

    // The default curves of the time shaper have 4 and 3 points.
    let kind = DeviceKind::TimeShaper;
    for (curve, count) in [(time_shaper::TIME_CURVE, 4), (time_shaper::VOLUME_CURVE, 3)] {
        for point in 0..time_shaper::MAX_POINTS {
            for index in [curve.time(point), curve.value(point), curve.line(point)] {
                let idle = idle_param(kind, &[], index);
                assert_eq!(idle.is_some(), point >= count, "{index}");
            }
        }
    }
    let last = idle_param(kind, &[], time_shaper::VOLUME_CURVE.line(3)).unwrap();
    assert_eq!(
        last.reason,
        "The curve has no point 4. Set `Volume points` to 4 or more to add it."
    );
    assert_eq!(idle_param(kind, &[], time_shaper::MIX), None);
}
