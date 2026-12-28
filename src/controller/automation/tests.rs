use super::*;

#[test]
fn gain_scale_has_silence_at_bottom() {
    assert_eq!(ValueScale::Gain.position_of(0.0), 0.0);
    assert_eq!(ValueScale::Gain.value_at(0.0), 0.0);
    let unity = ValueScale::Gain.position_of(1.0);
    assert!((ValueScale::Gain.value_at(unity) - 1.0).abs() < 1e-4);
    assert_eq!(ValueScale::Gain.format(0.0), "-inf dB");
    assert_eq!(ValueScale::Gain.format(0.5), "-6.0 dB");
}

#[test]
fn scales_give_finite_numbers_for_nan() {
    for scale in [ValueScale::Gain, ValueScale::Pan, ValueScale::Toggle] {
        assert_eq!(scale.position_of(f32::NAN), 0.0, "{scale:?}");
        assert!(scale.value_at(f32::NAN).is_finite(), "{scale:?}");
    }
}

#[test]
fn pan_and_toggle_scales() {
    assert_eq!(ValueScale::Pan.position_of(-1.0), 0.0);
    assert_eq!(ValueScale::Pan.value_at(0.75), 0.5);
    assert_eq!(ValueScale::Pan.format(-0.5), "L50");
    assert_eq!(ValueScale::Pan.format(0.0), "C");
    assert_eq!(ValueScale::Toggle.value_at(0.7), 1.0);
    assert_eq!(ValueScale::Toggle.clamp(0.2), 0.0);
    assert_eq!(ValueScale::Toggle.format(1.0), "on");
}

#[test]
fn new_lane_starts_at_the_value_of_the_target() {
    use sounder_engine::ChannelParam;

    use crate::controller::{DeviceChoice, NewTrack, offline_controller};

    // D15: a new lane is a flat line at the fader, the knob or the send.
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Audio, None).unwrap();
    let channel = ChannelTarget::Track(track);
    controller
        .set_channel(channel, ChannelParam::Volume(0.5))
        .unwrap();
    controller
        .set_channel(channel, ChannelParam::Pan(-0.25))
        .unwrap();
    let ret = controller.add_return("Verb");
    controller.set_send(track, ret, 0.3, false).unwrap();
    let eq = controller
        .insert_device(
            channel,
            None,
            &DeviceChoice::Builtin(sounder_engine::DeviceKind::Eq),
        )
        .unwrap();
    let knob = controller.set_device_param(eq, 0, 440.0).unwrap();
    let owner = AutomationOwner::Track(track);
    let first_point = |c: &Controller, target| {
        let lanes = c.project().lanes(owner).unwrap();
        let points = lane(lanes, target).unwrap().envelope.points().to_vec();
        assert_eq!(points.len(), 1, "{target}");
        (points[0].tick, points[0].value)
    };
    for (target, value) in [
        (AutomationTarget::Volume, 0.5),
        (AutomationTarget::Pan, -0.25),
        (AutomationTarget::Send(ret), 0.3),
        (AutomationTarget::Device(eq, 0), knob),
        (AutomationTarget::Mute, 0.0),
    ] {
        controller.add_automation_lane(owner, target).unwrap();
        assert_eq!(first_point(&controller, target), (0.0, value), "{target}");
    }
    // A lane that exists keeps its points.
    controller
        .add_automation_point(owner, AutomationTarget::Volume, 960.0, 1.0)
        .unwrap();
    controller
        .add_automation_lane(owner, AutomationTarget::Volume)
        .unwrap();
    let lanes = controller.project().lanes(owner).unwrap();
    let volume = lane(lanes, AutomationTarget::Volume).unwrap();
    assert_eq!(volume.envelope.points().len(), 2);
    // One undo removes the new lane.
    controller.undo().unwrap();
    controller.undo().unwrap();
    let lanes = controller.project().lanes(owner).unwrap();
    assert!(lane(lanes, AutomationTarget::Mute).is_none());
}

mod defects {
    use std::sync::Arc;

    use sounder_engine::{ChannelParam, DeviceKind, LaneStatus, TrackId};
    use sounder_model::{MidiClip, SlotModel, automation::lane};

    use super::*;
    use crate::controller::{DeviceChoice, NewTrack, offline_controller};

    fn ticks(c: &Controller, owner: AutomationOwner, target: AutomationTarget) -> Vec<f64> {
        lane(c.project().lanes(owner).unwrap(), target)
            .unwrap()
            .envelope
            .points()
            .iter()
            .map(|p| p.tick)
            .collect()
    }

    fn overridden(c: &Controller, owner: AutomationOwner, target: AutomationTarget) -> bool {
        lane(c.project().lanes(owner).unwrap(), target)
            .unwrap()
            .overridden
    }

    fn play_slot(c: &mut Controller, track: TrackId, scene: usize, since: f64) {
        c.session.insert(
            track,
            LaneStatus {
                playing: Some(scene),
                queued: None,
                arrangement: false,
                recording: None,
                since,
                changed_at: since,
                ..LaneStatus::default()
            },
        );
    }

    #[test]
    fn curve_edits_on_two_lanes_are_two_undo_steps() {
        // D39: the merge key had no owner and no target.
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let owner = AutomationOwner::Track(track);
        for target in [AutomationTarget::Volume, AutomationTarget::Pan] {
            c.add_automation_point(owner, target, 0.0, 0.5).unwrap();
            c.add_automation_point(owner, target, 960.0, 0.5).unwrap();
        }
        let depth = c.history_depth();
        c.set_automation_curve(owner, AutomationTarget::Volume, 0, 0.5)
            .unwrap();
        c.set_automation_curve(owner, AutomationTarget::Pan, 0, -0.5)
            .unwrap();
        assert_eq!(c.history_depth() - depth, 2);
        // Two drags of two lanes are two steps too.
        let depth = c.history_depth();
        c.move_automation_points(owner, AutomationTarget::Volume, &[1], 10.0, 0.0)
            .unwrap();
        c.move_automation_points(owner, AutomationTarget::Pan, &[1], 10.0, 0.0)
            .unwrap();
        assert_eq!(c.history_depth() - depth, 2);
    }

    #[test]
    fn failed_automation_edits_make_no_undo_step() {
        // D39: the checkpoint came before the checks.
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let owner = AutomationOwner::Track(track);
        let target = AutomationTarget::Volume;
        c.add_automation_point(owner, target, 0.0, 1.0).unwrap();
        let depth = c.history_depth();
        assert!(
            c.move_automation_point(owner, target, 7, 100.0, 0.5)
                .is_err()
        );
        assert!(
            c.add_automation_point(owner, target, 10.0, f32::NAN)
                .is_err()
        );
        assert!(
            c.move_automation_point(owner, target, 0, 10.0, f32::NAN)
                .is_err()
        );
        assert_eq!(c.history_depth(), depth, "{:?}", c.history_labels());
    }

    #[test]
    fn a_drag_past_tick_zero_keeps_all_points() {
        // D43: each point was clamped to 0 on its own, then the points merged.
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let owner = AutomationOwner::Track(track);
        let target = AutomationTarget::Pan;
        for (tick, value) in [(0.0, 0.0), (480.0, 0.5), (960.0, -0.5), (1920.0, 1.0)] {
            c.add_automation_point(owner, target, tick, value).unwrap();
        }
        let moved = c
            .move_automation_points(owner, target, &[1, 2], -960.0, 0.0)
            .unwrap();
        // The shift stops at -480: the first moved point lands on tick 0.
        assert_eq!(ticks(&c, owner, target), [0.0, 480.0, 1920.0]);
        assert_eq!(moved.len(), 2);
        let moved = c
            .move_automation_points(owner, target, &[0, 1, 2], -100.0, 0.0)
            .unwrap();
        assert_eq!(moved.len(), 3);
        assert_eq!(ticks(&c, owner, target), [0.0, 480.0, 1920.0]);
    }

    #[test]
    fn a_move_with_a_bad_value_keeps_the_point() {
        // D44: the point was removed, then the insert of NaN failed.
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let owner = AutomationOwner::Track(track);
        let target = AutomationTarget::Volume;
        c.add_automation_point(owner, target, 0.0, 1.0).unwrap();
        c.add_automation_point(owner, target, 960.0, 0.5).unwrap();
        assert!(
            c.move_automation_point(owner, target, 1, 1000.0, f32::NAN)
                .is_err()
        );
        assert_eq!(ticks(&c, owner, target), [0.0, 960.0]);
    }

    #[test]
    fn manual_changes_override_return_master_and_crossfader_lanes() {
        // D45: only track lanes knew a touch.
        let mut c = offline_controller();
        let ret = c.add_return("Verb");
        let eq = c
            .insert_device(
                ChannelTarget::Return(ret),
                None,
                &DeviceChoice::Builtin(DeviceKind::Eq),
            )
            .unwrap();
        let cases = [
            (AutomationOwner::Master, AutomationTarget::Volume),
            (AutomationOwner::Master, AutomationTarget::Crossfader),
            (AutomationOwner::Return(ret), AutomationTarget::Pan),
            (
                AutomationOwner::Return(ret),
                AutomationTarget::Device(eq, 1),
            ),
        ];
        for (owner, target) in cases {
            c.add_automation_point(owner, target, 0.0, 0.2).unwrap();
            c.add_automation_point(owner, target, 960.0, 0.4).unwrap();
        }
        c.set_channel(ChannelTarget::Master, ChannelParam::Volume(0.3))
            .unwrap();
        c.set_crossfader(0.5);
        c.set_channel(ChannelTarget::Return(ret), ChannelParam::Pan(0.1))
            .unwrap();
        c.set_device_param(eq, 1, 0.0).unwrap();
        for (owner, target) in cases {
            assert!(overridden(&c, owner, target), "{owner} {target}");
        }
        assert!(c.has_automation_overrides());
        c.reenable_automation();
        for (owner, target) in cases {
            assert!(!overridden(&c, owner, target), "{owner} {target}");
        }
    }

    #[test]
    fn automation_record_writes_master_and_return_lanes() {
        // D45: nothing was written for the master and the return tracks.
        let mut c = offline_controller();
        let ret = c.add_return("Verb");
        c.set_automation_write(true);
        c.settings.playing = true;
        c.settings.position = 1920.0;
        c.set_channel(ChannelTarget::Master, ChannelParam::Volume(0.3))
            .unwrap();
        c.set_channel(ChannelTarget::Return(ret), ChannelParam::Pan(0.1))
            .unwrap();
        c.set_crossfader(-0.5);
        assert_eq!(
            ticks(&c, AutomationOwner::Master, AutomationTarget::Volume),
            [1920.0]
        );
        assert_eq!(
            ticks(&c, AutomationOwner::Master, AutomationTarget::Crossfader),
            [1920.0]
        );
        assert_eq!(
            ticks(&c, AutomationOwner::Return(ret), AutomationTarget::Pan),
            [1920.0]
        );
    }

    /// LN-2: a recording writes into folded lanes and does not unfold them. The
    /// fold is no undo step: an undo gives the fold of the state before the edit.
    #[test]
    fn folded_lanes_stay_folded_in_a_recording() {
        let mut c = offline_controller();
        let owner = AutomationOwner::Master;
        c.add_automation_lane(owner, AutomationTarget::Volume)
            .unwrap();
        let steps = c.history_depth();
        c.set_lanes_folded(ChannelTarget::Master, true).unwrap();
        assert_eq!(c.history_depth(), steps);
        c.set_automation_write(true);
        c.settings.playing = true;
        c.settings.position = 1920.0;
        c.set_channel(ChannelTarget::Master, ChannelParam::Volume(0.3))
            .unwrap();
        c.set_crossfader(-0.5);
        assert_eq!(c.project().lanes(owner).unwrap().len(), 2);
        assert!(c.project().lanes_folded(owner));

        c.set_automation_write(false);
        c.settings.playing = false;
        c.add_automation_point(owner, AutomationTarget::Volume, 3840.0, 0.5)
            .unwrap();
        c.set_lanes_folded(ChannelTarget::Master, false).unwrap();
        c.undo().unwrap();
        assert!(c.project().lanes_folded(owner), "as the fold of a group");
        let gone = ChannelTarget::Track(TrackId(99));
        assert!(c.set_lanes_folded(gone, true).is_err());
    }

    #[test]
    fn clip_envelope_record_uses_the_loop_start() {
        // D46: the write position was the elapsed time modulo the length.
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Midi(None), None).unwrap();
        c.add_scene("");
        let clip = Arc::new(MidiClip::new(Vec::new(), 1920.0, true).with_loop(960.0, 1920.0));
        let slot = SlotModel::new("a", None, SlotClip::Midi(Arc::clone(&clip)));
        c.project.set_slot(track, 0, Some(slot)).unwrap();
        play_slot(&mut c, track, 0, 0.0);
        c.set_automation_write(true);
        c.settings.playing = true;
        c.settings.position = 2400.0;
        c.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(0.3))
            .unwrap();
        let expect = clip.loop_position(2400.0).1;
        assert_eq!(expect, 1440.0);
        let written = ticks(&c, AutomationOwner::Slot(track, 0), AutomationTarget::Pan);
        assert!(written.contains(&expect), "{written:?}");
    }

    #[test]
    fn reenable_turns_on_touched_clip_envelopes() {
        // D47: the slot lane stayed off after "Re-enable automation".
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Midi(None), None).unwrap();
        c.add_scene("");
        let clip = Arc::new(MidiClip::new(Vec::new(), 1920.0, true));
        let slot = SlotModel::new("a", None, SlotClip::Midi(clip));
        c.project.set_slot(track, 0, Some(slot)).unwrap();
        play_slot(&mut c, track, 0, 0.0);
        c.set_automation_write(true);
        c.settings.playing = true;
        c.settings.position = 480.0;
        c.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(0.3))
            .unwrap();
        let owner = AutomationOwner::Slot(track, 0);
        assert!(overridden(&c, owner, AutomationTarget::Pan));
        assert!(c.has_automation_overrides());
        c.reenable_automation();
        assert!(!overridden(&c, owner, AutomationTarget::Pan));
        assert!(c.automation.touches.is_empty());
    }

    #[test]
    fn a_device_in_a_rack_chain_has_a_lane_that_plays() {
        // D48: the lane of a device inside a rack had no target.
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let channel = ChannelTarget::Track(track);
        let eq = c
            .insert_device(channel, None, &DeviceChoice::Builtin(DeviceKind::Eq))
            .unwrap();
        let owner = AutomationOwner::Track(track);
        c.add_automation_point(owner, AutomationTarget::Device(eq, 1), 0.0, 0.2)
            .unwrap();
        c.group_into_rack(eq).unwrap();
        assert!(
            c.target_info(channel, AutomationTarget::Device(eq, 1))
                .is_some()
        );
        c.add_automation_point(owner, AutomationTarget::Device(eq, 1), 960.0, 0.4)
            .unwrap();
        assert_eq!(
            c.automated_value(owner, AutomationTarget::Device(eq, 1)),
            Some(0.2)
        );
    }

    #[test]
    fn a_touch_end_holds_the_last_value() {
        // D49: after the touch, the playback ramped back to the old points.
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let owner = AutomationOwner::Track(track);
        let target = AutomationTarget::Pan;
        c.add_automation_point(owner, target, 0.0, -1.0).unwrap();
        c.add_automation_point(owner, target, 7680.0, 1.0).unwrap();
        c.set_automation_write(true);
        c.settings.playing = true;
        c.settings.position = 960.0;
        c.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(0.5))
            .unwrap();
        c.settings.position = 1920.0;
        c.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(0.5))
            .unwrap();
        c.end_touches(true);
        let lanes = c.project().lanes(owner).unwrap();
        let envelope = &lane(lanes, target).unwrap().envelope;
        let points = envelope.points();
        let last_written = points.iter().position(|p| p.tick == 1920.0).unwrap();
        let hold = points[last_written + 1];
        assert!(hold.tick > 1920.0 && hold.tick < 7680.0, "{points:?}");
        assert_eq!(hold.value, 0.5);
        assert_eq!(points.last().unwrap().tick, 7680.0);
    }

    #[test]
    fn a_latched_touch_keeps_its_value_until_the_stop() {
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let owner = AutomationOwner::Track(track);
        let target = AutomationTarget::Pan;
        c.add_automation_point(owner, target, 0.0, -1.0).unwrap();
        c.add_automation_point(owner, target, 3840.0, -0.5).unwrap();
        c.add_automation_point(owner, target, 15360.0, 1.0).unwrap();
        c.set_automation_write(true);
        c.set_automation_latch(true);
        assert!(c.automation_latch());
        c.settings.playing = true;
        c.settings.position = 960.0;
        c.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(0.5))
            .unwrap();
        // Long after the touch timeout, the touch stays and writes at the play position.
        for (key, touch) in &mut c.automation.touches {
            assert_eq!(key.1, target);
            touch.time -= TOUCH_TIMEOUT * 4;
        }
        c.settings.position = 7680.0;
        c.end_touches(false);
        assert_eq!(c.automation.touches.len(), 1);
        // The stop ends the touch at the stop position.
        c.settings.position = 9600.0;
        c.end_touches(true);
        assert!(c.automation.touches.is_empty());
        let lanes = c.project().lanes(owner).unwrap();
        let envelope = &lane(lanes, target).unwrap().envelope;
        let ticks: Vec<f64> = envelope.points().iter().map(|p| p.tick).collect();
        // The old point at 3840 is gone, the value holds to 9600, the point at 15360 stays.
        assert!(!ticks.contains(&3840.0), "{ticks:?}");
        assert_eq!(envelope.value_at(5000.0, false), Some(0.5));
        assert_eq!(envelope.value_at(9600.0, false), Some(0.5));
        assert_eq!(ticks.last(), Some(&15360.0));
        assert!(!overridden(&c, owner, target));
    }
}

#[test]
fn param_scale_uses_parameter_range() {
    let info = &sounder_dsp::synth::PARAMS[sounder_dsp::synth::CUTOFF];
    let scale = ValueScale::Param(info);
    assert_eq!(scale.clamp(1.0e9), info.max);
    let middle = scale.value_at(0.5);
    assert!((scale.position_of(middle) - 0.5).abs() < 1e-4);
}
