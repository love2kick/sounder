//! The automation lanes and the map mode.

use super::*;

/// D14 and D15: an automation lane shows its target, its value, its scale and
/// the value of the point under the pointer. A new volume lane starts at the fader.
#[test]
fn automation_lanes_show_the_target_and_the_values() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    let (track, target, info, point) = {
        let controller = controller(&harness);
        let track = controller
            .project()
            .tracks()
            .iter()
            .find(|t| !t.automation.is_empty())
            .expect("the demo has a lane");
        let lane = &track.automation[0];
        let info = controller
            .target_info(track.id, lane.target)
            .expect("the target exists");
        let point = lane.envelope.points()[0];
        (track.id, lane.target, info, point)
    };
    frames(&mut harness, 3);
    for part in [info.label.part(), &info.label.param] {
        let short: String = part.chars().take(6).collect();
        assert!(shows_text(&harness, &short), "the header names {part}");
    }
    let start_value = controller(&harness)
        .project()
        .track(track)
        .and_then(|t| sounder_model::automation::lane(&t.automation, target))
        .and_then(|l| l.envelope.value_at(0.0, info.scale.holds()))
        .expect("the lane has a value");
    assert!(shows_text(&harness, &info.scale.format(start_value)));
    let [top, _, bottom] = envelope::paint::scale_texts(info.scale);
    assert!(shows_text(&harness, &top) && shows_text(&harness, &bottom));

    // The pointer on a point shows its time and value.
    let at = harness
        .state()
        .arrangement
        .lane_point(track, 0, (point.tick, point.value), info.scale)
        .expect("the lane shows");
    play(
        &mut harness,
        VecDeque::from([vec![Event::PointerMoved(at)]]),
    );
    let time = sounder_core::time::MusicalPosition::from_ticks(
        point.tick,
        controller(&harness).settings().time_signature,
    );
    assert!(
        shows_text(
            &harness,
            &format!("{time} · {}", info.scale.format(point.value))
        ),
        "the label of the point"
    );
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert_eq!(overlaps(&texts_in(&harness, all)), []);

    // A new volume lane is a flat line at the fader value.
    let (track, fader) = controller(&harness)
        .project()
        .tracks()
        .iter()
        .find(|t| t.automation.is_empty())
        .map(|t| (t.id, t.channel.volume))
        .expect("the demo has a track without lanes");
    harness
        .state_mut()
        .controller
        .as_mut()
        .expect("the window runs")
        .add_automation_lane(
            sounder_model::AutomationOwner::Track(track),
            sounder_model::AutomationTarget::Volume,
        )
        .expect("the track has a volume");
    frames(&mut harness, 2);
    let volume = controller(&harness)
        .project()
        .track(track)
        .and_then(|t| {
            sounder_model::automation::lane(&t.automation, sounder_model::AutomationTarget::Volume)
        })
        .map(|l| l.envelope.points().to_vec())
        .expect("the lane exists");
    assert_eq!(volume.len(), 1);
    assert_eq!((volume[0].tick, volume[0].value), (0.0, fader));
    assert!(shows_text(&harness, "Volume"));
}

/// L-015: "Map" on an LFO, then a click on the Cutoff knob of a filter makes
/// the knob a target. The knob keeps its value.
#[test]
fn map_mode_of_a_modulator_connects_the_clicked_knob() {
    let mut harness = window();
    let track = controller(&harness)
        .project()
        .tracks()
        .iter()
        .find(|t| !t.is_midi() && t.devices.is_empty())
        .map(|t| t.id)
        .expect("the demo has an audio track without devices");
    let (filter, lfo) = {
        let c = harness
            .state_mut()
            .controller
            .as_mut()
            .expect("the window runs");
        let mut add = |kind| {
            c.insert_device(
                ChannelTarget::Track(track),
                None,
                &crate::controller::DeviceChoice::Builtin(kind),
            )
            .expect("the track takes the device")
        };
        (
            add(sounder_model::DeviceKind::Filter),
            add(sounder_model::DeviceKind::Lfo),
        )
    };
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Track(track));
    frames(&mut harness, 3);
    let cutoff = controller(&harness)
        .project()
        .device(filter)
        .map(|d| d.params[sounder_dsp::effects::filter::CUTOFF])
        .expect("the filter exists");
    let map = rects_of(&harness, "Map");
    assert_eq!(map.len(), 1, "one modulator box");
    click_at(&mut harness, map[0].center(), Modifiers::NONE);
    assert_eq!(controller(&harness).modulation_mapping(), Some(lfo));
    let knob = rects_of(&harness, "Cutoff")[0];
    click_at(&mut harness, knob.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let c = controller(&harness);
    assert_eq!(c.modulation_mapping(), None, "the map mode ends");
    let model = c.project().device(lfo).expect("the LFO exists");
    assert_eq!(model.modulation.len(), 1);
    assert_eq!(
        model.modulation[0].target,
        sounder_model::AutomationTarget::Device(filter, sounder_dsp::effects::filter::CUTOFF)
    );
    assert_eq!(
        c.project()
            .device(filter)
            .map(|d| d.params[sounder_dsp::effects::filter::CUTOFF]),
        Some(cutoff),
        "the knob keeps its value"
    );
    assert!(
        shows_text(&harness, "Filter: Cutoff"),
        "the target row names the parameter"
    );
    assert!(!shows_text(&harness, "No targets"));
}
