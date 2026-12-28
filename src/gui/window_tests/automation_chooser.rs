//! Window tests of "Add automation" (phase 153): the entries in the Arrangement
//! and at the knobs, the search and the keys, the lane after the choice, and the
//! full way to a fade.

use sounder_engine::{ChannelParam, DeviceKind};
use sounder_model::{AutomationOwner, AutomationTarget, Envelope, LearnTarget};

use super::mixer::Window;
use super::*;
use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack};
use crate::settings::Settings;

const VOLUME: AutomationTarget = AutomationTarget::Volume;

/// The choice of a MIDI track with the built-in synth.
fn synth() -> NewTrack {
    let kind = sounder_engine::InstrumentKind::Synth2;
    NewTrack::Midi(Some(InstrumentChoice::Builtin(kind)))
}

/// Make a window of the Arrangement view with two tracks of the built-in synth.
pub(super) fn synth_window() -> (Window, [TrackId; 2]) {
    let mut c = offline_controller();
    c.stop_autosave();
    let tracks = [(); 2].map(|()| c.add_track(synth(), None).unwrap());
    for track in tracks {
        c.insert_timeline_midi_clip(track, 0.0, BAR).unwrap();
    }
    let mut saved = Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    (open_window(c, saved, View::Arrangement), tracks)
}

pub(super) fn chooser_open(harness: &Window) -> bool {
    harness.state().automation.is_open()
}

/// The window "Add automation" as the area around its title and its last line.
pub(super) fn chooser(harness: &Window) -> Rect {
    let id = egui::Id::unique("add automation");
    harness.ctx.memory(|m| m.area_rect(id)).expect("it is open")
}

fn header(harness: &Window, channel: ChannelTarget) -> Rect {
    let arrangement = &harness.state().arrangement;
    arrangement.header_rect(channel).expect("the header shows")
}

/// A free place of the header of a track: at its left side, over its lanes.
fn free_place(harness: &Window, track: TrackId) -> Pos2 {
    let header = header(harness, ChannelTarget::Track(track));
    Pos2::new(
        header.left() + 14.0,
        header.top() + header.height().min(56.0) - 8.0,
    )
}

/// Open the window with a right-click on the header of `track`.
fn open_from_header(harness: &mut Window, track: TrackId) {
    let at = free_place(harness, track);
    right_click(harness, at);
    click_label(harness, "Add automation…");
    frames(harness, 2);
    assert!(chooser_open(harness));
}

/// The rows of the list that start with `prefix`, only in the window.
pub(super) fn row(harness: &Window, name: &str) -> Rect {
    let area = chooser(harness);
    let rows = rects_of(harness, name);
    let mut rows = rows.into_iter().filter(|r| area.contains(r.center()));
    rows.next().unwrap_or_else(|| panic!("no row {name}"))
}

/// Open the window as the shortcut does, without a frame after it.
fn open_for(harness: &mut Window, track: TrackId) {
    let app = harness.state_mut();
    let live = app.controller.take().expect("the window runs");
    app.choose_automation(&live, ChannelTarget::Track(track));
    app.controller = Some(live);
}

/// Go to the volume lane of `track` as "Show automation" does.
fn show_lane(harness: &mut Window, track: TrackId) {
    let app = harness.state_mut();
    let mut live = app.controller.take().expect("the window runs");
    app.show_automation(&mut live, ChannelTarget::Track(track), VOLUME);
    app.controller = Some(live);
}

fn lanes(harness: &Window, owner: AutomationOwner) -> Vec<AutomationTarget> {
    let lanes = controller(harness).project().lanes(owner).unwrap();
    lanes.iter().map(|lane| lane.target).collect()
}

fn value(harness: &Window, track: TrackId, tick: f64) -> f32 {
    let owner = AutomationOwner::Track(track);
    let lanes = controller(harness).project().lanes(owner).unwrap();
    let envelope: &Envelope = &lanes[0].envelope;
    envelope.value_at(tick, false).expect("the lane has points")
}

/// Double-click at `at` as a person does: a click just before is not a part of it.
pub(super) fn double_click(harness: &mut Window, at: Pos2) {
    frames(harness, 10);
    super::space::double_click(harness, at);
}

/// The point of the first lane of `track` at a time and a height from 0 (the
/// bottom) to 1.
fn lane_at(harness: &Window, track: TrackId, tick: f64, height: f32) -> Pos2 {
    let arrangement = &harness.state().arrangement;
    let scale = controller(harness)
        .target_info(track, VOLUME)
        .unwrap()
        .scale;
    let x = arrangement
        .lane_point(track, 0, (tick, 0.3), scale)
        .unwrap()
        .x;
    let lane = arrangement.lane_rect(track, 0).unwrap();
    Pos2::new(x, lane.bottom() - lane.height() * height)
}

/// Tell if the first lane of `track` shows the hint of an empty lane.
fn hint_shows(harness: &Window, track: TrackId) -> bool {
    let lane = harness.state().arrangement.lane_rect(track, 0).unwrap();
    let texts = texts_in(harness, lane);
    let hint = "Double-click to add a point. Drag a point to move it.";
    texts.iter().any(|(text, _)| text == hint)
}

/// Phase 153, the way of a beginner: right-click the header, "Add automation…",
/// "Volume", two double-clicks. The song gets quieter between the two points.
#[test]
fn a_fade_is_three_clicks_and_two_double_clicks() {
    let (mut harness, [a, _]) = synth_window();
    open_from_header(&mut harness, a);
    let volume = row(&harness, "Volume");
    click_at(&mut harness, volume.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!chooser_open(&harness), "the choice closes the window");
    assert_eq!(lanes(&harness, AutomationOwner::Track(a)), [VOLUME]);
    assert!(hint_shows(&harness, a));
    let high = lane_at(&harness, a, 0.5 * BAR, 0.8);
    double_click(&mut harness, high);
    let low = lane_at(&harness, a, 2.5 * BAR, 0.1);
    double_click(&mut harness, low);
    assert!(!hint_shows(&harness, a), "two points: the hint goes");
    let steps = [0.5, 1.0, 1.5, 2.0, 2.5].map(|bar| value(&harness, a, bar * BAR));
    assert!(steps.is_sorted_by(|a, b| a > b), "{steps:?}");

    // The same with a range and "Ramp down" at the top of the menu.
    let (mut harness, [a, _]) = synth_window();
    open_from_header(&mut harness, a);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(lanes(&harness, AutomationOwner::Track(a)), [VOLUME]);
    let middle = lane_at(&harness, a, 1.5 * BAR, 0.4);
    right_click(&mut harness, middle);
    click_exact(&mut harness, "Ramp down");
    assert!(hint_shows(&harness, a), "without a range it does nothing");
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    let (from, to) = (
        lane_at(&harness, a, 1.02 * BAR, 0.4),
        lane_at(&harness, a, 1.98 * BAR, 0.4),
    );
    play(
        &mut harness,
        ui_driver::drag_events(from, to, Modifiers::SHIFT),
    );
    right_click(&mut harness, middle);
    click_exact(&mut harness, "Ramp down");
    frames(&mut harness, 2);
    let steps = [1.01, 1.25, 1.5, 1.75, 1.98].map(|bar| value(&harness, a, bar * BAR));
    assert!(steps.is_sorted_by(|a, b| a > b), "{steps:?}");
}

/// AU-2: the search has the keyboard. Letters play no notes, Space does not start
/// the song, the arrows and Enter choose, Esc closes only this window.
#[test]
fn the_search_takes_all_keys() {
    let (mut harness, [a, _]) = synth_window();
    let notes = controller(&harness).undo_label().map(str::to_owned);
    open_from_header(&mut harness, a);
    // As a keyboard does: the key and its text.
    for (key, text) in [(Key::C, "c"), (Key::U, "u"), (Key::T, "t")] {
        let mut events = ui_driver::key_events(key, Modifiers::NONE);
        events[0].push(Event::Text(text.to_owned()));
        play(&mut harness, events);
    }
    frames(&mut harness, 2);
    let area = chooser(&harness);
    assert!(texts_in(&harness, area).iter().any(|(t, _)| t == "cut"));
    assert!(
        texts_in(&harness, area)
            .iter()
            .any(|(t, _)| t.contains("utoff"))
    );
    let mut events = ui_driver::key_events(Key::Space, Modifiers::NONE);
    events[0].push(Event::Text(" ".to_owned()));
    play(&mut harness, events);
    assert!(!controller(&harness).settings().playing);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(controller(&harness).undo_label(), notes.as_deref());
    assert_eq!(controller(&harness).project().tracks().len(), 2);

    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    let owner = AutomationOwner::Track(a);
    let target = lanes(&harness, owner)[0];
    let info = controller(&harness).target_info(a, target).unwrap();
    assert!(info.name().to_lowercase().contains("cut"), "{info:?}");

    // Down selects the next row, and Esc adds nothing.
    open_from_header(&mut harness, a);
    let selected = harness.state().selected_channel();
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(!chooser_open(&harness));
    assert_eq!(lanes(&harness, owner).len(), 1);
    assert_eq!(harness.state().selected_channel(), selected);
    open_from_header(&mut harness, a);
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(lanes(&harness, owner)[1], AutomationTarget::Pan);
    assert!(!controller(&harness).settings().playing);
}

/// AU-2: text that comes in the first frame after the window opens is in the search.
#[test]
fn text_before_the_focus_goes_into_the_search() {
    let (mut harness, [a, _]) = synth_window();
    open_for(&mut harness, a);
    type_text(&mut harness, "pa");
    type_text(&mut harness, "n");
    let area = chooser(&harness);
    assert!(texts_in(&harness, area).iter().any(|(t, _)| t == "pan"));
}

/// AU-2: a click outside closes the window and does nothing else. A click in
/// the window keeps the keyboard in the search.
#[test]
fn a_click_outside_only_closes_the_window() {
    let (mut harness, [a, b]) = synth_window();
    open_from_header(&mut harness, a);
    let selected = harness.state().selected_channel();
    let synth = row(&harness, "Usual");
    click_at(&mut harness, synth.center(), Modifiers::NONE);
    type_text(&mut harness, "volume");
    assert!(
        texts_in(&harness, chooser(&harness))
            .iter()
            .any(|(t, _)| t == "volume")
    );
    let mute = rects_of(&harness, "M");
    let row_b = harness.state().arrangement.row_rect(b).unwrap();
    let mute = mute
        .into_iter()
        .find(|r| row_b.contains(r.center()))
        .unwrap();
    assert!(!chooser(&harness).contains(mute.center()));
    click_at(&mut harness, mute.center(), Modifiers::NONE);
    assert!(!chooser_open(&harness));
    let track = controller(&harness).project().track(b).unwrap();
    assert!(!track.channel.mute, "the click only closed the window");
    assert_eq!(harness.state().selected_channel(), selected);
}

/// AU-2: a parameter with a lane says "Show" and goes to the lane. Nothing is added.
#[test]
fn a_parameter_with_a_lane_shows_it() {
    let (mut harness, [a, _]) = synth_window();
    let owner = AutomationOwner::Track(a);
    controller_mut(&mut harness)
        .add_automation_lane(owner, VOLUME)
        .unwrap();
    let undo = controller(&harness).undo_label().map(str::to_owned);
    open_from_header(&mut harness, a);
    let volume = row(&harness, "Volume");
    let texts = texts_in(&harness, volume);
    assert!(texts.iter().any(|(t, _)| t == "Show"), "{texts:?}");
    assert!(texts.iter().any(|(t, _)| t.contains("dB")), "{texts:?}");
    click_at(&mut harness, volume.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(lanes(&harness, owner), [VOLUME]);
    assert_eq!(controller(&harness).undo_label(), undo.as_deref());
}

/// AU-2: "Last moved" names the knob that the user turned last.
#[test]
fn the_last_moved_knob_is_the_first_row() {
    let (mut harness, [a, _]) = synth_window();
    open_from_header(&mut harness, a);
    assert!(!shows_text(&harness, "Last moved"));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    controller_mut(&mut harness)
        .set_channel(ChannelTarget::Track(a), ChannelParam::Pan(0.4))
        .unwrap();
    open_from_header(&mut harness, a);
    assert!(shows_text(&harness, "Last moved"));
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    let owner = AutomationOwner::Track(a);
    assert_eq!(lanes(&harness, owner), [AutomationTarget::Pan]);
}

/// AU-3: the item is only in the Arrangement. The lowest header, the "A" button,
/// the shortcut, the return tracks and the master open the window too.
#[test]
fn all_entries_of_the_arrangement_open_the_window() {
    let (mut harness, [a, b]) = synth_window();
    let row_a = header(&harness, ChannelTarget::Track(a));
    let mut buttons = rects_of(&harness, "A").into_iter();
    let button = buttons.find(|r| row_a.contains(r.center())).unwrap();
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 1);
    assert!(chooser_open(&harness), "the button");
    press_key(&mut harness, Key::Escape, Modifiers::NONE);

    let at = free_place(&harness, b);
    click_at(&mut harness, at, Modifiers::NONE);
    press_key(&mut harness, Key::A, Modifiers::COMMAND | Modifiers::ALT);
    frames(&mut harness, 1);
    assert!(chooser_open(&harness), "the shortcut");
    assert!(shows_text(&harness, "Add automation · 2"));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);

    harness
        .state_mut()
        .arrangement
        .reveal_lane(AutomationOwner::Master, VOLUME);
    frames(&mut harness, 3);
    let at = header(&harness, ChannelTarget::Master).left_center() + egui::vec2(8.0, 0.0);
    right_click(&mut harness, at);
    click_label(&mut harness, "Add automation…");
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "Add automation · Master"));
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(lanes(&harness, AutomationOwner::Master), [VOLUME]);

    // The other views have the same menu without the item.
    for view in [View::Session, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 3);
        let name = controller(&harness)
            .project()
            .track(a)
            .unwrap()
            .name
            .clone();
        let area = Rect::from_min_size(Pos2::ZERO, SIZE);
        let texts = texts_in(&harness, area);
        let mut names = texts
            .iter()
            .filter(|(t, r)| t.ends_with(&name) && r.left() > 200.0);
        let at = names.next().expect("the name shows").1.center();
        right_click(&mut harness, at);
        assert!(!labels_with(&harness, "Duplicate").is_empty(), "{view:?}");
        assert!(
            labels_with(&harness, "Add automation").is_empty(),
            "{view:?}"
        );
        press_key(&mut harness, Key::Escape, Modifiers::NONE);
    }
}

/// AU-3, AU-5: at the lowest track height the menu works, and the new lane is
/// high enough for a point and in the view.
#[test]
fn a_new_lane_is_high_enough_and_in_the_view() {
    let mut c = offline_controller();
    c.stop_autosave();
    let tracks: Vec<TrackId> = (0..24)
        .map(|_| c.add_track(NewTrack::Midi(None), None).unwrap())
        .collect();
    let mut saved = Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(c, saved, View::Arrangement);
    click_exact(&mut harness, "↕ Fit");
    frames(&mut harness, 3);
    assert!(rects_of(&harness, "A").is_empty(), "the rows are low");
    harness.state_mut().arrangement.view.track_scroll = 10_000.0;
    frames(&mut harness, 2);
    let last = tracks[23];
    let owner = AutomationOwner::Track(last);
    open_from_header(&mut harness, last);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    let view = harness.state().arrangement.view.timeline;
    let lane = harness.state().arrangement.lane_rect(last, 0).unwrap();
    assert!(lane.height() >= 28.0, "{lane:?}");
    assert!(view.expand(1.0).contains_rect(lane), "{lane:?} {view:?}");

    // Scrolled away in both directions, "Show automation" goes back to the lane.
    for (track, scroll) in [(last, 0.0), (tracks[0], 10_000.0)] {
        harness.state_mut().arrangement.view.track_scroll = scroll;
        frames(&mut harness, 2);
        show_lane(&mut harness, track);
        frames(&mut harness, 3);
        let lane = harness.state().arrangement.lane_rect(track, 0).unwrap();
        assert!(view.expand(1.0).contains_rect(lane), "{lane:?} {view:?}");
    }
    assert_eq!(lanes(&harness, owner), [VOLUME]);
}

/// AU-5: the mark of the lane ends after two seconds, and the window sleeps.
#[test]
fn the_mark_ends_and_the_window_sleeps() {
    let (mut harness, [a, _]) = synth_window();
    open_from_header(&mut harness, a);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(harness.state().arrangement.reveal.marked.is_some());
    wait_for(&mut harness, "a lane without a mark", |h| {
        h.state().arrangement.reveal.marked.is_none()
    });
    wait_for(&mut harness, "a quiet window", |h| {
        let output = &h.output().viewport_output[&egui::ViewportId::ROOT];
        output.repaint_delay > Duration::from_secs(1)
    });
}

/// AU-5: the lane of a track in a folded group shows: its groups unfold.
#[test]
fn the_groups_around_the_lane_unfold() {
    let (mut harness, [a, _]) = synth_window();
    let live = controller_mut(&mut harness);
    let inner = live.group_tracks(&[a]).unwrap();
    let outer = live.group_tracks(&[inner]).unwrap();
    live.set_folded(inner, true).unwrap();
    live.set_folded(outer, true).unwrap();
    frames(&mut harness, 2);
    show_lane(&mut harness, a);
    frames(&mut harness, 3);
    assert!(harness.state().arrangement.lane_rect(a, 0).is_some());
    // A group has the mixer and its effects, no instrument.
    let groups = controller(&harness).automation_groups(outer);
    assert_eq!(groups.len(), 1);
    open_from_header(&mut harness, outer);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(lanes(&harness, AutomationOwner::Track(outer)), [VOLUME]);
}

/// AU-4: the menu of a knob adds its lane and goes to the Arrangement, then it
/// says "Show automation". A latency knob tells why it has no lane.
#[test]
fn a_knob_adds_its_lane_or_tells_the_reason() {
    let (mut harness, [a, _]) = synth_window();
    let channel = ChannelTarget::Track(a);
    let at = free_place(&harness, a);
    click_at(&mut harness, at, Modifiers::NONE);
    let choice = DeviceChoice::Builtin(DeviceKind::Reverb);
    let reverb = controller_mut(&mut harness)
        .insert_device(channel, None, &choice)
        .unwrap();
    harness.state_mut().view = View::Session;
    frames(&mut harness, 5);
    let infos = sounder_engine::device_params(DeviceKind::Reverb);
    let mix = infos.iter().position(|info| info.name == "Mix").unwrap();
    let knob = *rects_of(&harness, "Mix").last().expect("the knob shows");
    right_click(&mut harness, knob.center());
    click_exact(&mut harness, "Add automation");
    frames(&mut harness, 3);
    assert_eq!(harness.state().shown_view(), Some(View::Arrangement));
    let owner = AutomationOwner::Track(a);
    assert_eq!(
        lanes(&harness, owner),
        [AutomationTarget::Device(reverb, mix)]
    );
    let knob = *rects_of(&harness, "Mix").last().unwrap();
    right_click(&mut harness, knob.center());
    assert!(rects_of(&harness, "Add automation").is_empty());
    click_exact(&mut harness, "Show automation");
    frames(&mut harness, 2);
    assert_eq!(lanes(&harness, owner).len(), 1);
}

/// AU-4: the rows of the plugin list have the item too. The tests of the mixer and
/// of the rack look for it there.
#[test]
fn the_plugin_list_has_the_item() {
    let (mut harness, a) = big_plugin_window();
    let device = controller(&harness).project().track(a).unwrap().devices[0].id;
    let owner = sounder_plugin::Owner::Device(device);
    harness.state_mut().plugin_params.open(owner);
    frames(&mut harness, 3);
    let name = *rects_of(&harness, "Knob 3").last().expect("the list shows");
    let slider = Pos2::new(name.left() + 190.0, name.center().y);
    right_click(&mut harness, slider);
    click_exact(&mut harness, "Add automation");
    frames(&mut harness, 2);
    let target = AutomationTarget::Device(device, 3);
    assert_eq!(lanes(&harness, AutomationOwner::Track(a)), [target]);
}

/// AU-4: the item of a control in each place: with a lane, with a reason, without
/// an item.
#[test]
fn the_item_follows_the_control() {
    use crate::controller::Controller;
    let mut c: Controller = offline_controller();
    let track = c.add_track(synth(), None).unwrap();
    let channel = ChannelTarget::Track(track);
    let limiter = DeviceChoice::Builtin(DeviceKind::Limiter);
    let limiter = c.insert_device(channel, None, &limiter).unwrap();
    let slow = (0..sounder_engine::device_params(DeviceKind::Limiter).len())
        .find(|i| sounder_engine::param_changes_latency(DeviceKind::Limiter, *i))
        .expect("the look-ahead");
    let cases = [
        (Some(LearnTarget::Instrument(track, 0)), Some(true)),
        (Some(LearnTarget::Device(limiter, slow)), Some(false)),
        (None, Some(false)),
        (Some(LearnTarget::SceneUp), None),
    ];
    for (control, enabled) in cases {
        let mut harness = Harness::new_ui(|ui| {
            crate::gui::automation_chooser::menu_item(ui, &c, control, &mut Vec::new());
        });
        harness.run();
        let node = harness.query_by_label("Add automation");
        let found = node.map(|node| !node.accesskit_node().is_disabled());
        assert_eq!(found, enabled, "{control:?}");
    }
}

/// AU-6: the window tells about a frozen track and a playing Session.
#[test]
fn the_notes_tell_what_does_not_work() {
    let (mut harness, [a, _]) = synth_window();
    controller_mut(&mut harness).report_source_for_tests(sounder_engine::Source::Grid, true, 0.0);
    open_from_header(&mut harness, a);
    assert!(shows_text(&harness, "The Session plays now"));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    controller_mut(&mut harness).report_source_for_tests(
        sounder_engine::Source::Arrangement,
        false,
        0.0,
    );
    let at = free_place(&harness, a);
    right_click(&mut harness, at);
    click_exact(&mut harness, "Freeze to audio");
    wait_renders(&mut harness);
    open_from_header(&mut harness, a);
    assert!(shows_text(&harness, "The track is frozen"));
    assert_eq!(controller(&harness).automation_groups(a).len(), 1);
}

/// The window fits into the program window and shows no text over text in each
/// theme, size and scale, at the first and at the last track.
#[test]
fn the_window_fits_in_each_theme_and_size() {
    for (theme, zoom, size) in [
        (Theme::Dark, 1.0, SIZE),
        (Theme::Light, 1.25, SIZE),
        (Theme::HighContrast, 1.0, SIZE),
        (Theme::Dark, 1.25, Vec2::new(800.0, 560.0)),
    ] {
        let (mut harness, [_, b]) = synth_window();
        settings::apply_theme(&harness.ctx, theme);
        harness.ctx.set_zoom_factor(zoom);
        harness.set_size(size);
        frames(&mut harness, 5);
        open_for(&mut harness, b);
        frames(&mut harness, 3);
        let window = harness.ctx.content_rect();
        let area = chooser(&harness);
        assert!(window.contains_rect(area), "{area:?} {window:?}");
        for text in ["", "cutoff", "zzz"] {
            press_key(&mut harness, Key::Tab, Modifiers::NONE);
            if !text.is_empty() {
                type_text(&mut harness, text);
            }
            frames(&mut harness, 2);
            assert_eq!(chooser(&harness), area, "the size stays");
            let own = own_texts(&harness, area);
            assert_eq!(overlaps(&own), [], "{theme:?} {zoom} {text:?}");
        }
        assert!(shows_text(&harness, "No parameter has these words"));
    }
}

/// Give the texts that the window paints: the views below it paint before its title.
fn own_texts(harness: &Window, area: Rect) -> Vec<(String, Rect)> {
    let texts = texts_in(harness, area.shrink(4.0)).into_iter();
    texts
        .skip_while(|(text, _)| !text.starts_with("Add automation ·"))
        .filter(|(_, rect)| area.contains(rect.center()))
        .collect()
}

/// AU-2: a plugin with hundreds of parameters draws only the visible rows, and
/// the end of the list follows the arrow keys.
#[test]
fn a_big_list_draws_only_its_visible_rows() {
    let (mut harness, a) = big_plugin_window();
    open_from_header(&mut harness, a);
    press_key(&mut harness, Key::Tab, Modifiers::SHIFT);
    frames(&mut harness, 2);
    assert!(harness.state().automation.row_count() > 600);
    let shown = labels_with(&harness, "Knob ").len();
    assert!((5..30).contains(&shown), "{shown}");
    for _ in 0..40 {
        press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    }
    frames(&mut harness, 2);
    let selected = row(&harness, "Knob 40");
    assert!(chooser(&harness).contains_rect(selected));
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    let target = lanes(&harness, AutomationOwner::Track(a))[0];
    assert!(
        matches!(target, AutomationTarget::Device(_, 40)),
        "{target:?}"
    );
}

/// Make a window with a track that has a plugin of 640 parameters.
pub(super) fn big_plugin_window() -> (Window, TrackId) {
    let (mut harness, [a, _]) = synth_window();
    let params = (0..640)
        .map(|id| sounder_model::PluginParam {
            id,
            name: format!("Knob {id}"),
            min: 0.0,
            max: 1.0,
            default: 0.0,
            stepped: false,
            steps: Vec::new(),
            unit: String::new(),
            module: format!("Part {}", id / 80),
        })
        .collect();
    let plugin = sounder_model::PluginRef {
        id: "org.example.big".into(),
        name: "Big".into(),
        vendor: String::new(),
        version: String::new(),
        params,
        state: None,
        favorites: Vec::new(),
        isolated: false,
        format: Default::default(),
    };
    controller_mut(&mut harness).insert_plugin_for_tests(ChannelTarget::Track(a), plugin);
    frames(&mut harness, 3);
    (harness, a)
}

/// The window costs little time in a frame, also with 640 parameters.
/// Run: `cargo test --release -- --ignored automation_chooser_frame --nocapture`.
#[test]
#[ignore = "a timing test: cargo test --release -- --ignored automation_chooser_frame"]
fn automation_chooser_frame_time() {
    let (mut harness, a) = big_plugin_window();
    let closed = mean_ui_ms(&mut harness);
    open_from_header(&mut harness, a);
    press_key(&mut harness, Key::Tab, Modifiers::SHIFT);
    let open = mean_ui_ms(&mut harness);
    type_text(&mut harness, "knob");
    let search = mean_ui_ms(&mut harness);
    println!("closed {closed:.3} ms, open {open:.3} ms, search {search:.3} ms");
    assert!(open - closed < 0.5 && search - closed < 0.5);
}
