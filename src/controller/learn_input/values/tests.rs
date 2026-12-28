use sounder_model::{DeviceId, MidiSource, RackOwner, TrackId};

use super::*;
use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack, offline_controller};

const KNOB: MidiSource = MidiSource::Control(0, 20);
const PAD: MidiSource = MidiSource::Note(9, 36);

/// The value 64 of a controller as a position from 0 to 1.
const MIDDLE: f32 = 64.0 / 127.0;

/// Send `values` of `source` in one tick.
fn send(c: &mut Controller, source: MidiSource, values: &[u8]) {
    for value in values {
        c.receive_for_tests(source, *value);
    }
    c.tick();
}

/// Connect `source` to `target` in place of the last connection.
fn connect(c: &mut Controller, source: MidiSource, target: LearnTarget) {
    c.learn.map = vec![(source, target)];
    c.learn.buttons.clear();
}

fn value(c: &Controller, target: LearnTarget) -> f32 {
    c.learn_param(target).unwrap().1
}

/// Move all `count` parameters of an owner with a knob. Each one gets the last value of the tick
/// with no new graph.
fn move_all(c: &mut Controller, count: usize, target: impl Fn(usize) -> LearnTarget) {
    c.tick();
    for index in 0..count {
        let target = target(index);
        connect(c, KNOB, target);
        let (info, old) = c.learn_param(target).unwrap();
        let (name, slow) = (c.control_name(target), c.is_slow(target));
        c.learn.slow.clear();
        let (rebuilds, sent) = (c.rebuilds.len(), c.sent.len());
        send(c, KNOB, &[1, 126, 64]);
        let wanted = info.clamp(info.from_normalized(MIDDLE));
        assert_eq!(value(c, target), wanted, "{name}");
        if !slow {
            assert_eq!(c.rebuilds.len(), rebuilds, "{name} makes no graph");
            assert!(
                c.sent.len() <= sent + 2,
                "{name}: one change for all messages"
            );
            assert!(
                c.sent.len() > sent || old == wanted,
                "{name}: the engine gets it"
            );
        }
    }
}

fn add_device(c: &mut Controller, kind: DeviceKind) -> DeviceId {
    let new = if kind.is_midi() {
        NewTrack::Midi(None)
    } else {
        NewTrack::Audio
    };
    let track = c.add_track(new, None).unwrap();
    let choice = DeviceChoice::Builtin(kind);
    c.insert_device(ChannelTarget::Track(track), None, &choice)
        .unwrap()
}

fn add_instrument(c: &mut Controller, kind: InstrumentKind) -> TrackId {
    let choice = InstrumentChoice::Builtin(kind);
    c.add_track(NewTrack::Midi(Some(choice)), None).unwrap()
}

/// Add a rack with an instrument of `kind` in its chain and give the ID of the instrument.
fn add_chain(c: &mut Controller, kind: InstrumentKind) -> DeviceId {
    let track = add_instrument(c, InstrumentKind::Rack);
    c.set_chain_instrument(track, 0, Some(kind)).unwrap();
    let rack = c.project().rack(RackOwner::Instrument(track)).unwrap();
    rack.chains[0].instrument.as_ref().unwrap().id.unwrap()
}

#[test]
fn a_knob_moves_each_parameter_of_each_device() {
    for kind in DeviceKind::ALL {
        if kind == DeviceKind::Plugin {
            continue;
        }
        let mut c = offline_controller();
        let id = add_device(&mut c, kind);
        let count = c.device_param_list(id).unwrap().len();
        move_all(&mut c, count, |index| LearnTarget::Device(id, index));
    }
}

#[test]
fn a_knob_moves_each_parameter_of_each_instrument() {
    for kind in InstrumentKind::ALL {
        if kind == InstrumentKind::Plugin {
            continue;
        }
        let mut c = offline_controller();
        let track = add_instrument(&mut c, kind);
        let instrument = c.project().track(track).unwrap().instrument.as_ref();
        let count = instrument_model_params(instrument.unwrap()).len();
        move_all(&mut c, count, |index| LearnTarget::Instrument(track, index));
    }
}

#[test]
fn a_knob_moves_each_parameter_of_an_instrument_in_a_rack() {
    let kinds = [
        InstrumentKind::Synth,
        InstrumentKind::Synth2,
        InstrumentKind::Sampler,
        InstrumentKind::Patch,
    ];
    for kind in kinds {
        let mut c = offline_controller();
        let id = add_chain(&mut c, kind);
        let count = c.device_param_list(id).unwrap().len();
        move_all(&mut c, count, |index| LearnTarget::Device(id, index));
    }
}

/// Give a parameter of `id` with more than two steps, and the number of its steps.
fn choice_of(c: &Controller, id: DeviceId) -> (LearnTarget, usize) {
    let infos = c.device_param_list(id).unwrap();
    let index = infos.iter().position(|info| info.steps.len() > 2).unwrap();
    (LearnTarget::Device(id, index), infos[index].steps.len())
}

#[test]
fn a_press_gives_the_next_value_of_a_choice() {
    let mut c = offline_controller();
    let id = add_device(&mut c, DeviceKind::Filter);
    let (target, count) = choice_of(&c, id);
    c.start_learn(target);
    send(&mut c, PAD, &[90, 0]);
    let start = value(&c, target);
    assert_eq!(c.midi_source(target), Some(PAD));
    assert_eq!(c.learn_waiting(), None, "the press connects the pad");
    for n in 1..=count {
        send(&mut c, PAD, &[90, 0]);
        let wanted = (start as usize + n) % count;
        assert_eq!(value(&c, target), wanted as f32, "one step for each press");
    }
}

#[test]
fn a_press_turns_a_mute_and_a_solo_on_and_off() {
    let mut c = offline_controller();
    let track = ChannelTarget::Track(c.add_track(NewTrack::Audio, None).unwrap());
    for target in [LearnTarget::Mute(track), LearnTarget::Solo(track)] {
        connect(&mut c, PAD, target);
        let is_on = |c: &Controller| {
            let channel = c.project().channel(track).unwrap();
            match target {
                LearnTarget::Mute(_) => channel.mute,
                _ => channel.solo,
            }
        };
        for wanted in [true, false, true] {
            send(&mut c, PAD, &[90, 0]);
            assert_eq!(is_on(&c), wanted, "{target:?}");
        }
        // A controller gives the value: the upper half is on.
        connect(&mut c, KNOB, target);
        send(&mut c, KNOB, &[100]);
        assert!(is_on(&c));
        send(&mut c, KNOB, &[20]);
        assert!(!is_on(&c));
    }
}

#[test]
fn a_press_never_removes_a_point_of_the_eq() {
    let mut c = offline_controller();
    let id = add_device(&mut c, DeviceKind::Eq);
    let point = &eq::POINT[0];
    c.set_device_param(id, point.state, eq::STATE_ON).unwrap();
    let target = LearnTarget::Device(id, point.state);
    connect(&mut c, PAD, target);
    for wanted in [eq::STATE_OFF, eq::STATE_ON, eq::STATE_OFF] {
        send(&mut c, PAD, &[90, 0]);
        assert_eq!(value(&c, target), wanted);
    }
    // A place without a point stays free.
    c.set_device_param(id, point.state, eq::STATE_NONE).unwrap();
    send(&mut c, PAD, &[90, 0]);
    assert_eq!(value(&c, target), eq::STATE_NONE);
}

#[test]
fn a_computer_key_gives_the_next_value_of_a_choice() {
    let mut c = offline_controller();
    let id = add_device(&mut c, DeviceKind::Filter);
    let (target, count) = choice_of(&c, id);
    let start = value(&c, target) as usize;
    c.start_key_learn(target);
    assert!(c.press_key("Q"));
    assert!(c.press_key("Q"));
    assert_eq!(value(&c, target), ((start + 1) % count) as f32);
}

#[test]
fn a_knob_in_the_same_step_changes_nothing() {
    let mut c = offline_controller();
    let id = add_device(&mut c, DeviceKind::Filter);
    let (target, _) = choice_of(&c, id);
    connect(&mut c, KNOB, target);
    send(&mut c, KNOB, &[0]);
    let (sent, depth) = (c.sent.len(), c.history_depth());
    send(&mut c, KNOB, &[1]);
    send(&mut c, KNOB, &[2]);
    assert_eq!((c.sent.len(), c.history_depth()), (sent, depth));
}

#[test]
fn a_slow_parameter_changes_at_most_ten_times_a_second_and_gets_the_last_value() {
    let mut c = offline_controller();
    let id = add_device(&mut c, DeviceKind::Compressor);
    let index = (0..c.device_param_list(id).unwrap().len())
        .find(|index| param_changes_latency(DeviceKind::Compressor, *index))
        .unwrap();
    let target = LearnTarget::Device(id, index);
    let start = Instant::now();
    c.apply_value(target, 0);
    c.apply_slow_values(start);
    let rebuilds = c.rebuilds.len();
    for n in 1..=90 {
        c.apply_value(target, n);
        c.apply_slow_values(start + Duration::from_millis(u64::from(n)));
    }
    assert_eq!(c.rebuilds.len(), rebuilds, "the values wait");
    assert_eq!(c.learn.slow.due(), Some(start + SLOW_STEP));
    c.apply_slow_values(start + SLOW_STEP);
    assert_eq!(c.rebuilds.len(), rebuilds + 1, "one graph for all of them");
    let info = c.learn_param(target).unwrap().0;
    let wanted = info.clamp(info.from_normalized(90.0 / 127.0));
    assert_eq!(value(&c, target), wanted);
    assert_eq!(c.learn.slow.due(), None);
}

/// The connection of a synth in a rack holds on while other chains go away and come back. The
/// chain of the synth takes it away, and an undo of this does not bring it back (D217).
#[test]
fn a_connection_of_a_rack_synth_stays_with_its_chain() {
    let mut c = offline_controller();
    let track = add_instrument(&mut c, InstrumentKind::Rack);
    let owner = RackOwner::Instrument(track);
    c.add_rack_chain(owner).unwrap();
    c.set_chain_instrument(track, 1, Some(InstrumentKind::Synth))
        .unwrap();
    let id_of = |c: &Controller, chain: usize| {
        let rack = c.project().rack(owner).unwrap();
        rack.chains[chain].instrument.as_ref().unwrap().id.unwrap()
    };
    let id = id_of(&c, 1);
    let target = LearnTarget::Device(id, 0);
    connect(&mut c, KNOB, target);
    c.remove_rack_chain(owner, 0).unwrap();
    assert_eq!(id_of(&c, 0), id);
    assert_eq!(c.midi_source(target), Some(KNOB));
    c.undo().unwrap();
    assert_eq!(id_of(&c, 1), id);
    assert_eq!(c.midi_source(target), Some(KNOB));
    c.remove_rack_chain(owner, 1).unwrap();
    assert_eq!(c.midi_source(target), None);
    c.undo().unwrap();
    assert_eq!(id_of(&c, 1), id, "the synth has its ID again");
    assert_eq!(c.midi_source(target), None);
}
