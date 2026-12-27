//! Tests of the switch, the polarity and the limits of modulator targets.

use sounder_dsp::effects::{auto_filter, compressor, filter, limiter};
use sounder_dsp::modulator::lfo;
use sounder_engine::ChannelTarget;
use sounder_model::LearnTarget;

use super::*;
use crate::controller::{DeviceChoice, NewTrack, offline_controller};

fn add(c: &mut Controller, channel: ChannelTarget, kind: DeviceKind) -> DeviceId {
    c.insert_device(channel, None, &DeviceChoice::Builtin(kind))
        .unwrap()
}

/// Make a controller with a track.
fn with_track() -> (Controller, ChannelTarget) {
    let mut c = offline_controller();
    c.new_project();
    let track = c.add_track(NewTrack::Audio, None).unwrap();
    (c, ChannelTarget::Track(track))
}

/// Give the saved polarity of the first target of `device`.
fn saved(c: &Controller, device: DeviceId) -> Option<bool> {
    c.project().device(device).unwrap().modulation[0].bipolar
}

/// RP-11: a change of the polarity is one undo step and keeps the amount. The polarity
/// of the modulator itself is the neutral state, and then the target follows the LFO.
#[test]
fn the_polarity_of_a_target_is_one_undo_step() {
    let (mut c, channel) = with_track();
    let effect = add(&mut c, channel, DeviceKind::Filter);
    let cutoff = AutomationTarget::Device(effect, filter::CUTOFF);
    for (kind, native) in [
        (DeviceKind::Lfo, true),
        (DeviceKind::EnvelopeFollower, false),
        (DeviceKind::StepModulator, true),
        (DeviceKind::RandomModulator, true),
    ] {
        let source = add(&mut c, channel, kind);
        assert!(c.set_modulation_polarity(source, cutoff, true).is_err());
        c.set_modulation(source, cutoff, Some(0.4)).unwrap();
        let view = |c: &Controller| {
            let views = c.modulations_on(LearnTarget::Device(effect, filter::CUTOFF));
            *views.iter().find(|v| v.source == source).unwrap()
        };
        assert!(view(&c).on);
        assert_eq!(view(&c).bipolar, native, "{kind:?}");
        let steps = c.history_labels().0.len();
        c.set_modulation_polarity(source, cutoff, native).unwrap();
        assert_eq!(c.history_labels().0.len(), steps, "nothing changes");
        c.set_modulation_polarity(source, cutoff, !native).unwrap();
        assert_eq!(c.history_labels().0.len(), steps + 1);
        assert_eq!((view(&c).bipolar, view(&c).amount), (!native, 0.4));
        assert_eq!(saved(&c, source), Some(!native));
        // A new depth keeps the polarity.
        c.set_modulation(source, cutoff, Some(-0.2)).unwrap();
        assert_eq!((view(&c).bipolar, view(&c).amount), (!native, -0.2));
        c.undo().unwrap();
        c.undo().unwrap();
        assert_eq!((view(&c).bipolar, view(&c).amount), (native, 0.4));
        c.redo().unwrap();
        c.set_modulation_polarity(source, cutoff, native).unwrap();
        assert_eq!(saved(&c, source), None);
    }
    let source = c.modulators(channel).next().unwrap();
    c.set_device_param(source, lfo::POLARITY, 1.0).unwrap();
    let view = &c.modulations_on(LearnTarget::Device(effect, filter::CUTOFF))[0];
    assert!(!view.bipolar, "the target follows the LFO");
}

/// RP-11: the switch is the bypass of the modulator. The targets keep their amounts.
#[test]
fn a_modulator_that_is_off_keeps_its_targets() {
    let (mut c, channel) = with_track();
    let source = add(&mut c, channel, DeviceKind::Lfo);
    c.set_modulation(source, AutomationTarget::Volume, Some(0.4))
        .unwrap();
    let steps = c.history_labels().0.len();
    c.set_device_bypass(source, true).unwrap();
    let view = &c.modulations_on(LearnTarget::Volume(channel))[0];
    assert_eq!((view.on, view.amount), (false, 0.4));
    assert_eq!(c.history_labels().0.len(), steps + 1);
    c.undo().unwrap();
    assert!(c.modulations_on(LearnTarget::Volume(channel))[0].on);
}

/// RP-12: a list and a switch take a modulator. A switch starts with the full amount.
#[test]
fn lists_and_switches_take_a_modulator() {
    let (mut c, channel) = with_track();
    let effect = add(&mut c, channel, DeviceKind::AutoFilter);
    let list = LearnTarget::Device(effect, auto_filter::TYPE);
    let source = c.add_lfo_on(list).unwrap();
    assert_eq!(c.modulations_on(list)[0].amount, 0.5);
    let dynamics = add(&mut c, channel, DeviceKind::Compressor);
    let infos = sounder_engine::device_params(DeviceKind::Compressor);
    let switch = infos.iter().position(|info| info.steps.len() == 2).unwrap();
    let switch = AutomationTarget::Device(dynamics, switch);
    assert_eq!(c.start_amount(channel, switch), 1.0);
    c.set_modulation(source, switch, Some(1.0)).unwrap();
}

/// RP-12: a control that the engine cannot move tells why, and has no undo step.
#[test]
fn a_control_that_no_modulator_moves_tells_why() {
    let (mut c, channel) = with_track();
    let source = add(&mut c, channel, DeviceKind::Lfo);
    let space = sounder_dsp::effects::convolution::SPACE;
    let cases = [
        (DeviceKind::Limiter, limiter::TRUE_PEAK, "latency"),
        (DeviceKind::Compressor, compressor::LOOKAHEAD, "latency"),
        (DeviceKind::Convolution, space, "impulse"),
    ];
    for (kind, index, word) in cases {
        let device = add(&mut c, channel, kind);
        let steps = c.history_labels().0.len();
        let error = c.modulation_target(LearnTarget::Device(device, index));
        assert!(error.unwrap_err().contains(word), "{kind:?}");
        let target = AutomationTarget::Device(device, index);
        assert!(c.set_modulation(source, target, Some(0.5)).is_err());
        assert_eq!(c.history_labels().0.len(), steps);
    }
}
