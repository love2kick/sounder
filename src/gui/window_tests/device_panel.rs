//! The device chain and the panels of the devices.

use super::*;

/// W-023: the device panel shows the impulse file of a convolution reverb and
/// the measure of an external instrument.
#[test]
fn device_panel_shows_the_impulse_and_the_measure() {
    use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack};
    let mut harness = window();
    let track = {
        let controller = harness.state_mut().controller.as_mut().unwrap();
        let track = controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::External))),
                None,
            )
            .unwrap();
        controller
            .insert_device(
                sounder_engine::ChannelTarget::Track(track),
                None,
                &DeviceChoice::Builtin(sounder_engine::DeviceKind::Convolution),
            )
            .unwrap();
        track
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    frames(&mut harness, 4);
    assert!(!rects_of(&harness, "Load impulse…").is_empty());
    assert!(!rects_of(&harness, "Measure").is_empty());
}

/// W-027: a long device chain scrolls. A click on a device in the chain
/// strip shows its box in the detail area, and a click on a device title
/// folds the box to its title.
#[test]
fn a_long_device_chain_scrolls_to_the_clicked_device_and_folds() {
    use sounder_model::DeviceKind;
    let mut harness = window();
    let track = controller(&harness).project().tracks()[0].id;
    // Another channel shows: a new device of the shown channel scrolls into the view.
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Master);
    frames(&mut harness, 2);
    {
        let c = harness
            .state_mut()
            .controller
            .as_mut()
            .expect("the window runs");
        for kind in [
            DeviceKind::Eq,
            DeviceKind::Compressor,
            DeviceKind::Delay,
            DeviceKind::Reverb,
            DeviceKind::Lfo,
        ] {
            c.insert_device(
                ChannelTarget::Track(track),
                None,
                &crate::controller::DeviceChoice::Builtin(kind),
            )
            .expect("the track takes the device");
        }
    }
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 3);
    let (_, detail) = harness.state().layout_rects;
    let maps = rects_of(&harness, "Map");
    assert!(
        maps.iter().all(|rect| !detail.contains_rect(*rect)),
        "the LFO is out of the view before the click: {maps:?}"
    );
    // The chain strip at the top of the chain has a box for each device.
    let strip = texts_in(&harness, detail)
        .into_iter()
        .find(|(text, _)| text.contains("LFO") && text.starts_with('●'))
        .expect("the chain strip shows the LFO");
    click_at(&mut harness, strip.1.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    let map = rects_of(&harness, "Map");
    assert!(
        map.iter().any(|rect| detail.contains_rect(*rect)),
        "the click scrolls the LFO into the view: {map:?} in {detail:?}"
    );
    // A click on the title folds the box: its knobs go away.
    let lfo_title = texts_in(&harness, detail)
        .into_iter()
        .find(|(text, _)| text == "LFO 1")
        .expect("the LFO box has its title");
    click_at(&mut harness, lfo_title.1.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(
        rects_of(&harness, "Map").is_empty(),
        "the folded LFO shows no Map"
    );
}

/// W-027: the Devices tab follows the track of a clicked slot clip when no
/// track is selected, so the Clip tab and the Devices tab show one track.
#[test]
fn the_devices_tab_follows_the_track_of_the_selected_clip() {
    let mut harness = window();
    harness.state_mut().selection.put_track(None);
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Master);
    frames(&mut harness, 2);
    let (view, _) = harness.state().layout_rects;
    let slot = texts_in(&harness, view)
        .into_iter()
        .find(|(text, _)| text.starts_with("vocal_count"))
        .expect("the Session view shows the count-in slot");
    click_at(&mut harness, slot.1.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let track = controller(&harness)
        .project()
        .tracks()
        .iter()
        .find(|t| t.name == "Count-in")
        .map(|t| t.id)
        .expect("the demo has the count-in track");
    assert_eq!(harness.state().selection.track(), None);
    assert_eq!(
        harness.state().devices.channel(),
        Some(ChannelTarget::Track(track))
    );
}

/// Phase 77: the sampler box has "Loop follows the tempo". A click turns
/// it on with the tempo of the file name.
#[test]
fn the_sampler_turns_loop_follows_the_tempo_on() {
    use crate::controller::{InstrumentChoice, NewTrack};
    let mut harness = window();
    let track = {
        let controller = harness.state_mut().controller.as_mut().unwrap();
        let track = controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Sampler))),
                None,
            )
            .unwrap();
        let buffer = sounder_core::buffer::AudioBuffer::new(48_000, vec![vec![0.0; 96_000]]);
        controller.set_sample_for_test(
            track,
            0,
            sounder_model::SamplerSample::new(
                std::sync::Arc::new(buffer),
                Some("/loops/break_92.wav".into()),
            ),
        );
        track
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    frames(&mut harness, 4);
    click_label(&mut harness, "Loop follows the tempo");
    frames(&mut harness, 2);
    let warp = controller(&harness)
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .and_then(|i| i.sample(0))
        .and_then(|s| s.warp)
        .expect("the sample has warp");
    assert_eq!(warp.tempo, 92.0);
    assert!(shows_text(&harness, "÷2") && shows_text(&harness, "×2"));
}

/// D71: a press on a drum pad plays it with the velocity of the press height, and the
/// release ends the note.
#[test]
fn a_press_on_a_drum_pad_plays_it_and_the_release_ends_it() {
    use crate::controller::{InstrumentChoice, NewTrack};
    let mut harness = window();
    let track = {
        let controller = harness.state_mut().controller.as_mut().unwrap();
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Drums))),
                None,
            )
            .unwrap()
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    frames(&mut harness, 4);
    let rect = super::super::drums::pad_rect(&harness.ctx, track, 0).expect("the pads show");
    harness
        .state_mut()
        .controller
        .as_mut()
        .unwrap()
        .sent
        .clear();
    // A press near the top of the pad, then the release in a later frame.
    let pos = Pos2::new(rect.center().x, rect.top() + 2.0);
    let press = vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    ];
    let release = vec![Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }];
    play(&mut harness, VecDeque::from([press, Vec::new(), release]));
    let pads: Vec<String> = controller(&harness)
        .sent
        .iter()
        .filter(|c| c.starts_with("PadNote"))
        .cloned()
        .collect();
    assert_eq!(pads.len(), 2, "{pads:?}");
    let velocity = |c: &str| -> u8 {
        c.trim_end_matches(')')
            .rsplit(", ")
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    assert!(velocity(&pads[0]) >= 120, "{pads:?}");
    assert_eq!(velocity(&pads[1]), 0, "{pads:?}");
}

/// W-030 step 4: with no open clip, the Clip tab shows a clip of the selected track.
#[test]
fn the_clip_tab_shows_a_clip_of_the_selected_track() {
    let mut harness = window();
    assert!(harness.state().editor.clip().is_none());
    let track = controller(&harness)
        .project()
        .tracks()
        .iter()
        .find(|t| t.slots.iter().any(Option::is_some))
        .map(|t| t.id)
        .expect("the demo has a track with a slot clip");
    harness.state_mut().select_track(track);
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 2);
    let clip = harness.state().editor.clip().expect("the tab opens a clip");
    assert!(
        matches!(clip, ClipRef::Slot(t, _) if t == track),
        "{clip:?}"
    );
    assert!(!shows_text(&harness, "No clip."));
}

/// W-030: a device that comes new in the shown chain is selected and
/// scrolls into view (here the last of five, an LFO).
#[test]
fn a_new_device_scrolls_into_view() {
    use sounder_model::DeviceKind;
    let mut harness = window();
    let track = controller(&harness).project().tracks()[0].id;
    harness.state_mut().select_track(track);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 2);
    for kind in [
        DeviceKind::Eq,
        DeviceKind::Compressor,
        DeviceKind::Delay,
        DeviceKind::Reverb,
        DeviceKind::Lfo,
    ] {
        controller_mut(&mut harness)
            .insert_device(
                ChannelTarget::Track(track),
                None,
                &crate::controller::DeviceChoice::Builtin(kind),
            )
            .expect("the track takes the device");
        frames(&mut harness, 3);
    }
    let (_, detail) = harness.state().layout_rects;
    let map = rects_of(&harness, "Map");
    assert!(
        map.iter().any(|rect| detail.contains_rect(*rect)),
        "the new LFO is in the view: {map:?} in {detail:?}"
    );
}

/// The map of the chain shows the mark of a device that an agent changed in each frame, on the
/// corner of its box, until the person edits the project.
#[test]
fn the_map_of_the_chain_shows_the_change_of_an_agent() {
    use crate::controller::DeviceChoice;
    use sounder_model::DeviceKind;
    let mut harness = window();
    let track = controller(&harness).project().tracks()[0].id;
    let target = ChannelTarget::Track(track);
    let live = controller_mut(&mut harness);
    let eq = live
        .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Eq))
        .unwrap();
    live.insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Filter))
        .unwrap();
    let label = live.device_label(eq);
    harness.state_mut().devices.show_channel(target);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 4);
    let marks = |h: &Harness<'static, SounderApp>| -> Vec<Pos2> {
        let detail = h.state().layout_rects.1;
        let shapes = h.output().shapes.iter();
        let circles = shapes.filter_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.fill == crate::gui::agents::MARK_COLOR => Some(c.center),
            _ => None,
        });
        circles.filter(|at| detail.contains(*at)).collect()
    };
    assert_eq!(marks(&harness), []);
    let live = controller_mut(&mut harness);
    let before = live.begin_agent_edit();
    live.set_device_params(eq, &[(1, -6.0)]).unwrap();
    live.end_agent_edit(&before);
    frames(&mut harness, 5);
    let found = marks(&harness);
    let detail = harness.state().layout_rects.1;
    let name = texts_in(&harness, detail)
        .into_iter()
        .find(|(text, _)| *text == format!("● {label}"))
        .expect("the box of the device");
    assert_eq!(found.len(), 1, "{found:?}");
    let way = found[0] - name.1.right_top();
    assert!(way.x > 0.0 && way.x < 40.0 && way.y.abs() < 10.0, "{way:?}");
}
