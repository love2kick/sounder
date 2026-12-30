//! Window tests of the automation lanes in the Arrangement (phase 154): the names in
//! the headers, the click to the knob, and the strip of folded lanes.

use sounder_engine::DeviceKind;
use sounder_model::{AutomationOwner, AutomationTarget, LearnTarget};

use super::mixer::Window;
use super::*;
use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack};
use crate::settings::{Settings, Theme};

const VOLUME: AutomationTarget = AutomationTarget::Volume;

/// The parts of the project of the tests.
struct Lanes {
    /// The track with the lanes: the cutoff of the second filter, the volume and a
    /// knob of the synth.
    track: TrackId,
    /// A track without lanes.
    other: TrackId,
    /// The lane targets of `track` in their order.
    targets: [AutomationTarget; 3],
}

/// Open the Arrangement view with the project of [`Lanes`].
fn lanes_window(zoom: f32) -> (Window, Lanes) {
    let mut c = offline_controller();
    c.stop_autosave();
    let synth = || {
        let kind = sounder_engine::InstrumentKind::Synth2;
        NewTrack::Midi(Some(InstrumentChoice::Builtin(kind)))
    };
    let track = c.add_track(synth(), None).unwrap();
    let other = c.add_track(synth(), None).unwrap();
    let filter = DeviceChoice::Builtin(DeviceKind::Filter);
    let channel = ChannelTarget::Track(track);
    c.insert_device(channel, None, &filter).unwrap();
    let second = c.insert_device(channel, None, &filter).unwrap();
    let cutoff = sounder_dsp::effects::filter::CUTOFF;
    let synth_cutoff = sounder_dsp::synth2::PARAMS
        .iter()
        .position(|info| info.name == "Filter 1 cutoff")
        .unwrap();
    let targets = [
        AutomationTarget::Device(second, cutoff),
        VOLUME,
        AutomationTarget::Instrument(synth_cutoff),
    ];
    for target in targets {
        c.add_automation_lane(AutomationOwner::Track(track), target)
            .unwrap();
    }
    let mut saved = Settings::default();
    saved.zoom = zoom;
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut window = open_window(c, saved, View::Arrangement);
    // All rows are in the view.
    window.state_mut().set_detail_hidden(true);
    frames(&mut window, 3);
    let lanes = Lanes {
        track,
        other,
        targets,
    };
    (window, lanes)
}

/// The header of lane `lane` of `track`.
fn lane_header(harness: &Window, track: TrackId, lane: usize) -> Rect {
    let arrangement = &harness.state().arrangement;
    let header = arrangement
        .header_rect(ChannelTarget::Track(track))
        .unwrap();
    let lane = arrangement.lane_rect(track, lane).unwrap();
    Rect::from_x_y_ranges(header.x_range(), lane.y_range())
}

/// The texts in `area`, without the texts that only touch its edge.
fn texts(harness: &Window, area: Rect) -> Vec<(String, Rect)> {
    texts_in(harness, area.shrink(2.0))
}

fn has_text(harness: &Window, area: Rect, text: &str) -> bool {
    texts(harness, area).iter().any(|(t, _)| t == text)
}

/// Tell if a text has a raw device ID such as `d6`.
fn has_id(text: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric()).any(|word| {
        let number = word.strip_prefix('d').unwrap_or_default();
        !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
    })
}

fn folded(harness: &Window, owner: AutomationOwner) -> bool {
    controller(harness).project().lanes_folded(owner)
}

/// The first of the nodes `label`: the arrows and the strips have one for each channel.
fn click_first(harness: &mut Window, label: &str) {
    let rect = *rects_of(harness, label).first().expect(label);
    click_at(harness, rect.center(), Modifiers::NONE);
    frames(harness, 3);
}

/// Right-click the header of `track` and click the item `item`.
fn click_menu(harness: &mut Window, track: TrackId, item: &str) {
    let row = harness.state().arrangement.row_rect(track).unwrap();
    right_click(
        harness,
        row.left_top() + egui::vec2(14.0, row.height() - 8.0),
    );
    click_label(harness, item);
    frames(harness, 3);
}

/// LN-1: the header has the device, the parameter and the value, in the smallest
/// lane too, at 100 % and 125 % and in all themes. No text has an ID or is cut
/// by the lane.
#[test]
fn a_lane_header_names_the_device_the_parameter_and_the_value() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.25),
    ] {
        let (mut harness, t) = lanes_window(zoom);
        settings::apply_theme(&harness.ctx, theme);
        for height in [None, Some(sounder_model::MIN_TRACK_HEIGHT)] {
            let c = controller_mut(&mut harness);
            c.set_track_heights(&[(t.track, height), (t.other, height)]);
            frames(&mut harness, 3);
            let synth = controller(&harness)
                .target_label(ChannelTarget::Track(t.track), t.targets[2])
                .device
                .unwrap();
            let wanted = [
                ["Filter 2", "Cutoff"],
                ["Mixer", "Volume"],
                [&synth, "Filter 1"],
            ];
            for (lane, [device, param]) in wanted.into_iter().enumerate() {
                let area = lane_header(&harness, t.track, lane);
                let found = texts(&harness, area);
                let at = |start: &str| {
                    let mut texts = found.iter();
                    let text = texts.find(|(text, _)| text.starts_with(start));
                    text.unwrap_or_else(|| panic!("{start}: {found:?}")).1
                };
                assert!(at(device).bottom() <= at(param).top() + 1.0, "{found:?}");
                let info = controller(&harness)
                    .target_info(t.track, t.targets[lane])
                    .unwrap();
                let value = controller(&harness)
                    .target_value(t.track, info.target)
                    .unwrap();
                let value = at(&info.scale.format(value));
                assert!(value.left() > at(param).right(), "{found:?}");
                for (text, rect) in &found {
                    assert!(!has_id(text), "{text}");
                    assert!(
                        area.expand(0.5).contains_rect(*rect),
                        "{text}: {rect:?} in {area:?}"
                    );
                }
                assert_eq!(overlaps(&found), []);
            }
        }
    }
}

/// LN-1: the remove button in the header removes only its lane.
#[test]
fn the_remove_button_of_a_header_keeps_its_function() {
    let (mut harness, t) = lanes_window(1.0);
    let area = lane_header(&harness, t.track, 1);
    let buttons = rects_of(&harness, "✕").into_iter();
    let remove: Vec<Rect> = buttons.filter(|r| area.contains(r.center())).collect();
    assert_eq!(remove.len(), 1);
    click_at(&mut harness, remove[0].center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let track = controller(&harness).project().track(t.track).unwrap();
    let left: Vec<_> = track.automation.iter().map(|lane| lane.target).collect();
    assert_eq!(left, [t.targets[0], t.targets[2]]);
    assert_eq!(harness.state().view, View::Arrangement);
}

/// LN-1: a click on a header goes to the knob, from another track, with the clip
/// editor in front and with a folded device box.
#[test]
fn a_click_on_a_header_shows_the_knob() {
    let (mut harness, t) = lanes_window(1.0);
    let AutomationTarget::Device(filter, cutoff) = t.targets[0] else {
        unreachable!("the first lane is a device lane");
    };
    let AutomationTarget::Instrument(synth_cutoff) = t.targets[2] else {
        unreachable!("the last lane is an instrument lane");
    };
    let folded = sounder_model::CollapsedBox::Device(filter);
    let c = controller_mut(&mut harness);
    c.set_collapsed(folded, true);
    let clip = c.insert_timeline_midi_clip(t.other, 0.0, BAR).unwrap();
    harness.state_mut().editor.open(ClipRef::Timeline(clip));
    harness.state_mut().show_detail(DetailTab::Clip);
    harness.state_mut().select_track(t.other);
    frames(&mut harness, 3);
    for (lane, learn) in [
        (0, LearnTarget::Device(filter, cutoff)),
        (2, LearnTarget::Instrument(t.track, synth_cutoff)),
    ] {
        assert!(!knob_link::lit(&harness.ctx, learn));
        let at = lane_header(&harness, t.track, lane).center();
        click_at(&mut harness, at, Modifiers::NONE);
        frames(&mut harness, 5);
        assert!(knob_link::lit(&harness.ctx, learn), "lane {lane}");
        let app = harness.state();
        assert_eq!(app.selection.track(), Some(t.track));
        assert_eq!(app.view, View::Arrangement);
    }
    assert!(!controller(&harness).is_collapsed(folded));
}

/// LN-1: the volume, the mute and the crossfader are in the mixer: a click shows
/// them there, also with hidden routing rows.
#[test]
fn a_click_on_a_mixer_lane_shows_its_control_in_the_mixer() {
    let master = ChannelTarget::Master;
    let (harness, t) = lanes_window(1.0);
    drop(harness);
    let channel = ChannelTarget::Track(t.track);
    for (channel, target, learn) in [
        (channel, VOLUME, LearnTarget::Volume(channel)),
        (channel, AutomationTarget::Mute, LearnTarget::Mute(channel)),
        (master, AutomationTarget::Mute, LearnTarget::Mute(master)),
        (
            master,
            AutomationTarget::Crossfader,
            LearnTarget::Crossfader,
        ),
    ] {
        let (mut harness, _) = lanes_window(1.0);
        let owner = AutomationOwner::of_channel(channel);
        controller_mut(&mut harness)
            .add_automation_lane(owner, target)
            .unwrap();
        frames(&mut harness, 3);
        let name = controller(&harness).target_label(channel, target).param;
        let column = harness.state().arrangement.header_rect(channel).unwrap();
        let found = texts(&harness, column);
        let at = found.iter().find(|(text, _)| *text == name).unwrap().1;
        click_at(&mut harness, at.center(), Modifiers::NONE);
        frames(&mut harness, 5);
        assert_eq!(harness.state().view, View::Mixer, "{learn}");
        assert!(knob_link::lit(&harness.ctx, learn), "{learn}");
    }
}

/// LN-2: the arrow folds the lanes to a strip, a click on the strip (at the header or
/// on the timeline) and the menu show them again. The points and the undo steps stay.
#[test]
fn the_lanes_fold_into_a_strip_and_unfold() {
    let (mut harness, t) = lanes_window(1.0);
    let owner = AutomationOwner::Track(t.track);
    let before = controller(&harness)
        .project()
        .lanes(owner)
        .unwrap()
        .to_vec();
    let undo = controller(&harness).undo_label().map(str::to_owned);
    let row = |harness: &Window| {
        let header = harness
            .state()
            .arrangement
            .header_rect(ChannelTarget::Track(t.track));
        header.unwrap()
    };
    let open = row(&harness);
    let clip_row = harness
        .state()
        .arrangement
        .row_rect(t.track)
        .unwrap()
        .height();

    click_first(&mut harness, "Fold the lanes");
    assert!(folded(&harness, owner));
    let strip = rects_of(&harness, "3 lanes")[0];
    assert!((row(&harness).height() - clip_row - strip.height()).abs() < 3.0);
    assert!(row(&harness).height() < open.height() - 60.0);
    assert!(has_text(&harness, row(&harness), "3 lanes"));
    assert!(!has_text(&harness, row(&harness), "Filter 2"));

    click_first(&mut harness, "3 lanes");
    assert!(!folded(&harness, owner));
    assert_eq!(row(&harness), open);

    click_menu(&mut harness, t.track, "Hide automation lanes");
    assert!(folded(&harness, owner));
    let strip = rects_of(&harness, "3 lanes")[0];
    let on_timeline = Pos2::new(strip.right() + 300.0, strip.center().y);
    click_at(&mut harness, on_timeline, Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(!folded(&harness, owner));

    click_menu(&mut harness, t.track, "Hide automation lanes");
    click_menu(&mut harness, t.track, "Show automation lanes");
    assert!(!folded(&harness, owner));

    let lanes = controller(&harness).project().lanes(owner).unwrap();
    assert_eq!(lanes, before);
    assert_eq!(controller(&harness).undo_label(), undo.as_deref());

    // A track without lanes has no item.
    let at = harness.state().arrangement.row_rect(t.other).unwrap();
    right_click(
        &mut harness,
        at.left_top() + egui::vec2(14.0, at.height() - 8.0),
    );
    assert!(!labels_with(&harness, "Add automation…").is_empty());
    assert!(rects_of(&harness, "Hide automation lanes").is_empty());
}

/// LN-2: a lane from an agent or a recording stays in the strip. "Add automation"
/// unfolds the lanes, marks the new one and shows its hint.
#[test]
fn a_new_lane_of_the_user_unfolds_the_lanes() {
    let (mut harness, t) = lanes_window(1.0);
    let owner = AutomationOwner::Track(t.track);
    click_first(&mut harness, "Fold the lanes");
    controller_mut(&mut harness)
        .add_automation_lane(owner, AutomationTarget::Mute)
        .unwrap();
    frames(&mut harness, 3);
    assert!(folded(&harness, owner), "not a click of the user");
    assert_eq!(rects_of(&harness, "4 lanes").len(), 1);

    click_menu(&mut harness, t.track, "Add automation…");
    type_text(&mut harness, "pan");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(!folded(&harness, owner));
    let marked = harness
        .state()
        .arrangement
        .reveal
        .marked
        .expect("the lane has a mark");
    assert_eq!((marked.0, marked.1), (owner, AutomationTarget::Pan));
    let lane = harness.state().arrangement.lane_rect(t.track, 4).unwrap();
    let view = harness.state().arrangement.view.timeline;
    assert!(
        view.y_range().contains(lane.center().y),
        "{lane:?} {view:?}"
    );
}

/// LN-2: the Delete key does not remove points of lanes that do not show.
#[test]
fn folded_lanes_lose_the_selection_of_their_points() {
    let (mut harness, t) = lanes_window(1.0);
    let owner = AutomationOwner::Track(t.track);
    let c = controller_mut(&mut harness);
    c.add_automation_point(owner, VOLUME, BAR, 0.5).unwrap();
    frames(&mut harness, 3);
    let scale = controller(&harness)
        .target_info(t.track, VOLUME)
        .unwrap()
        .scale;
    let point = harness
        .state()
        .arrangement
        .lane_point(t.track, 1, (BAR, 0.5), scale);
    click_at(
        &mut harness,
        point.unwrap(),
        // Cmd on macOS is only `COMMAND`, without the real Ctrl key (D248).
        Modifiers::COMMAND,
    );
    frames(&mut harness, 2);
    assert!(harness.state().arrangement.lanes.has_selection());
    // A Cmd+click beside the point keeps the selection too.
    let beside = point.unwrap() + Vec2::new(40.0, 0.0);
    click_at(&mut harness, beside, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert!(harness.state().arrangement.lanes.has_selection());
    let c = controller_mut(&mut harness);
    c.set_lanes_folded(ChannelTarget::Track(t.track), true)
        .unwrap();
    frames(&mut harness, 2);
    assert!(!harness.state().arrangement.lanes.has_selection());
}

/// LN-2: the return tracks and the master fold too, each on its own. "Mixer lanes"
/// hides and shows their rows and keeps the folds.
#[test]
fn the_lanes_of_the_returns_and_the_master_fold() {
    let (mut harness, t) = lanes_window(1.0);
    let c = controller_mut(&mut harness);
    let ret = AutomationOwner::Return(c.add_return("Hall"));
    for target in [VOLUME, AutomationTarget::Pan] {
        c.add_automation_lane(ret, target).unwrap();
    }
    c.add_automation_lane(AutomationOwner::Master, VOLUME)
        .unwrap();
    c.set_lanes_folded(ChannelTarget::Track(t.track), true)
        .unwrap();
    frames(&mut harness, 3);
    assert_eq!(rects_of(&harness, "Fold the lanes").len(), 2);
    for _ in 0..2 {
        click_first(&mut harness, "Fold the lanes");
    }
    assert!(folded(&harness, ret) && folded(&harness, AutomationOwner::Master));
    assert_eq!(rects_of(&harness, "2 lanes").len(), 1);
    assert_eq!(rects_of(&harness, "1 lane").len(), 1);
    click_exact(&mut harness, "Mixer lanes");
    frames(&mut harness, 3);
    assert!(rects_of(&harness, "2 lanes").is_empty());
    click_exact(&mut harness, "Mixer lanes");
    frames(&mut harness, 3);
    assert_eq!(rects_of(&harness, "2 lanes").len(), 1);
    click_first(&mut harness, "2 lanes");
    assert!(!folded(&harness, ret));
    assert!(folded(&harness, AutomationOwner::Master));
}

/// LN-2: the frame of a group ends under the strip of its last track, and the rows
/// after it follow without a gap.
#[test]
fn a_group_frame_holds_the_strip() {
    let (mut harness, t) = lanes_window(1.0);
    let c = controller_mut(&mut harness);
    let group = c.group_tracks(&[t.track]).unwrap();
    frames(&mut harness, 3);
    let frame = |harness: &Window| harness.state().arrangement.group_rects()[0];
    let open = frame(&harness);
    assert_eq!(open.0, group);
    click_first(&mut harness, "Fold the lanes");
    let strip = rects_of(&harness, "3 lanes")[0];
    let closed = frame(&harness).1;
    assert!(closed.height() < open.1.height() - 60.0);
    assert!(closed.bottom() >= strip.bottom() && closed.bottom() < strip.bottom() + 8.0);
    assert!(
        strip.left() > closed.left(),
        "the strip is a part of the member"
    );
    let next = harness.state().arrangement.row_rect(t.other).unwrap();
    assert!(next.top() >= closed.bottom() && next.top() < closed.bottom() + 8.0);
    // A folded group hides the strip, and "Show automation" opens both.
    controller_mut(&mut harness)
        .set_folded(group, true)
        .unwrap();
    frames(&mut harness, 3);
    assert!(rects_of(&harness, "3 lanes").is_empty());
    let app = harness.state_mut();
    let mut live = app.controller.take().expect("the window runs");
    app.show_automation(&mut live, ChannelTarget::Track(t.track), VOLUME);
    app.controller = Some(live);
    frames(&mut harness, 3);
    assert!(!folded(&harness, AutomationOwner::Track(t.track)));
    assert!(harness.state().arrangement.reveal.marked.is_some());
}
