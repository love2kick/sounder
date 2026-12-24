//! Window tests of "Add instrument" (phase 152): the window from the three
//! views, the group of the new track, the change of an instrument at its name,
//! the drops from the browser, and the selection after the choice.

use sounder_model::DeviceKind;

use super::mixer::{Window, name_rect};
use super::*;
use crate::controller::{InstrumentChoice, NewTrack, TrackDrop};
use crate::settings::Settings;

/// Make a window with the group Bus (Bass, Keys) and the audio track Voice. Give
/// the IDs of Bus, Bass, Keys and Voice.
pub(super) fn bus_window(view: View) -> (Window, [TrackId; 4]) {
    let mut c = offline_controller();
    c.stop_autosave();
    add_synth_plugins(&mut c);
    let synth = || NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2)));
    let mut add = |new: NewTrack, name: &str| {
        let id = c.add_track(new, None).unwrap();
        c.rename_track(id, name).unwrap();
        id
    };
    let (bass, keys) = (add(synth(), "Bass"), add(synth(), "Keys"));
    let voice = add(NewTrack::Audio, "Voice");
    let bus = c.group_tracks(&[bass, keys]).unwrap();
    c.rename_track(bus, "Bus").unwrap();
    let mut saved = Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(c, saved, view);
    wait_for(&mut harness, "the presets", |h| {
        h.state().browser.catalog().1 > 0
    });
    (harness, [bus, bass, keys, voice])
}

pub(super) fn order(harness: &Window) -> Vec<TrackId> {
    let tracks = controller(harness).project().tracks().iter();
    tracks.map(|t| t.id).collect()
}

pub(super) fn instrument(harness: &Window, track: TrackId) -> &str {
    let track = controller(harness).project().track(track).unwrap();
    super::super::menus::instrument_label(track)
}

/// The place of the name of `track` in the header of the open view.
pub(super) fn name_at(harness: &Window, track: TrackId) -> Pos2 {
    if harness.state().view == View::Mixer {
        return name_rect(harness, ChannelTarget::Track(track)).center();
    }
    let name = &controller(harness).project().track(track).unwrap().name;
    let area = harness.state().layout_rects.0;
    let texts = texts_in(harness, area);
    let name = format!("{track} {name}");
    let found = texts.iter().find(|(text, _)| *text == name);
    found.unwrap_or_else(|| panic!("no {name}")).1.center()
}

/// The place of the instrument of `track` in the header of the open view.
pub(super) fn instrument_at(harness: &Window, track: TrackId) -> Pos2 {
    let name = name_at(harness, track);
    let area = harness.state().layout_rects.0;
    let label = instrument(harness, track).to_owned();
    let labels = texts_in(harness, area).into_iter();
    let labels = labels.filter(|(text, _)| *text == label);
    let places = labels.map(|(_, rect)| rect.center());
    places
        .min_by(|a, b| a.distance_sq(name).total_cmp(&b.distance_sq(name)))
        .expect("the instrument")
}

pub(super) fn is_open(harness: &Window) -> bool {
    harness.state().sounds.is_open()
}

/// The area of the window "Add instrument".
pub(super) fn window_rect(harness: &Window) -> Rect {
    let id = egui::Id::unique("add instrument");
    harness.ctx.memory(|m| m.area_rect(id)).expect("it is open")
}

/// The title of the window.
fn title(harness: &Window) -> String {
    let texts = texts_in(harness, window_rect(harness));
    let first = texts.iter().find(|(text, _)| text.contains("instrument ·"));
    first.expect("the title").0.clone()
}

/// The new track: it has the highest number.
pub(super) fn newest(harness: &Window) -> TrackId {
    order(harness).into_iter().max_by_key(|id| id.0).unwrap()
}

/// Search for "sup" and press Enter. A plugin loads some frames later.
fn choose_supernova(harness: &mut Window) -> TrackId {
    type_text(harness, "sup");
    press_key(harness, Key::Enter, Modifiers::NONE);
    frames(harness, 6);
    assert!(!is_open(harness));
    let new = newest(harness);
    assert_eq!(instrument(harness, new), "Supernova");
    new
}

/// AI-1 to AI-3 and AI-7: right-click a member of a group, "Add instrument…",
/// type, Enter. The new track is in the frame, selected, and has the keys.
#[test]
fn add_instrument_in_the_arrangement_joins_the_group() {
    let (mut harness, [bus, bass, keys, voice]) = bus_window(View::Arrangement);
    let at = name_at(&harness, bass);
    right_click(&mut harness, at);
    click_label(&mut harness, "Add instrument…");
    frames(&mut harness, 2);
    assert_eq!(
        title(&harness),
        format!("Add instrument · after {bass} Bass · in Bus")
    );
    let steps = controller(&harness).history_depth();
    let new = choose_supernova(&mut harness);
    assert_eq!(order(&harness), [bus, bass, new, keys, voice]);
    let project = controller(&harness).project();
    assert_eq!(project.group_of(new), Some(bus));
    assert_eq!(controller(&harness).history_depth(), steps + 1);
    // The header is inside the frame of the group.
    let frames_now = harness.state().arrangement.group_rects();
    let row = harness.state().arrangement.row_rect(new).unwrap();
    let frame = frames_now.iter().find(|(id, _)| *id == bus).unwrap().1;
    assert!(frame.y_range().contains(row.center().y));
    assert_eq!(harness.state().selected_track, Some(new));
    assert_eq!(controller(&harness).keys_track(), Some(new));
    assert_eq!(controller(&harness).armed_track(), None);
    let channel = harness.state().devices.channel();
    assert_eq!(channel, Some(ChannelTarget::Track(new)));
    let text = format!("Supernova added after {bass} Bass, in the group Bus");
    assert!(shows_text(&harness, &text), "the message");
    // Undo selects the start track, redo the new one.
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 3);
    assert_eq!(order(&harness), [bus, bass, keys, voice]);
    assert_eq!(harness.state().selected_track, Some(bass));
    press_key(&mut harness, Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 3);
    assert_eq!(order(&harness), [bus, bass, new, keys, voice]);
    assert_eq!(harness.state().selected_track, Some(new));
}

/// The same from a header of the Session and from a strip of the mixer. The
/// selected slot goes to the same scene of the new track.
#[test]
fn add_instrument_in_the_session_and_the_mixer() {
    for view in [View::Session, View::Mixer] {
        let (mut harness, [bus, bass, keys, voice]) = bus_window(view);
        controller_mut(&mut harness).add_scenes_until(3);
        frames(&mut harness, 2);
        if view == View::Session {
            let slot = harness.state().session.slot_rect((bass, 1)).unwrap();
            click_at(&mut harness, slot.center(), Modifiers::NONE);
        }
        let at = name_at(&harness, bass);
        right_click(&mut harness, at);
        click_label(&mut harness, "Add instrument…");
        frames(&mut harness, 2);
        let new = choose_supernova(&mut harness);
        assert_eq!(order(&harness), [bus, bass, new, keys, voice], "{view:?}");
        assert_eq!(harness.state().selected_track, Some(new));
        if view == View::Session {
            let slot = harness.state().session.selected_slot();
            assert_eq!(slot, Some((new, 1)));
        }
    }
}

/// AI-3: Ctrl+Alt+I, Ctrl+T and Ctrl+Shift+T add next to the selected track.
/// "+ Track" under the headers of the Arrangement adds at the end.
#[test]
fn the_shortcuts_add_to_the_group_and_the_button_adds_at_the_end() {
    let (mut harness, [bus, bass, keys, voice]) = bus_window(View::Arrangement);
    let at = name_at(&harness, bass);
    click_at(&mut harness, at, Modifiers::NONE);
    press_key(&mut harness, Key::T, Modifiers::COMMAND);
    frames(&mut harness, 3);
    let audio = newest(&harness);
    press_key(&mut harness, Key::T, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 3);
    let midi = newest(&harness);
    press_key(&mut harness, Key::I, Modifiers::COMMAND | Modifiers::ALT);
    frames(&mut harness, 2);
    let new = choose_supernova(&mut harness);
    let all = [bus, bass, audio, midi, new, keys, voice];
    assert_eq!(order(&harness), all);
    for id in [audio, midi, new] {
        assert_eq!(controller(&harness).project().group_of(id), Some(bus));
    }
    // The button is under the last header: it scrolls into the view.
    harness.state_mut().arrangement.track_scroll = f32::MAX;
    frames(&mut harness, 2);
    click_exact(&mut harness, "+ Track");
    frames(&mut harness, 2);
    assert!(!labels_with(&harness, "Add return track").is_empty());
    click_label(&mut harness, "Add instrument…");
    frames(&mut harness, 2);
    assert_eq!(title(&harness), "Add instrument · at the end");
    // Esc closes and adds nothing.
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!is_open(&harness));
    assert_eq!(order(&harness), all);
    click_exact(&mut harness, "+ Track");
    frames(&mut harness, 2);
    click_label(&mut harness, "Add instrument…");
    frames(&mut harness, 2);
    let last = choose_supernova(&mut harness);
    assert_eq!(order(&harness).last(), Some(&last));
    assert_eq!(controller(&harness).project().group_of(last), None);
}

/// AI-4: the track menu shows the instrument, and does not change it.
#[test]
fn the_track_menu_has_no_instrument_list() {
    let (mut harness, [_, bass, ..]) = bus_window(View::Arrangement);
    for view in [View::Arrangement, View::Session, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 4);
        let at = name_at(&harness, bass);
        right_click(&mut harness, at);
        assert!(rects_of(&harness, "Instrument").is_empty(), "{view:?}");
        assert!(labels_with(&harness, "Insert").is_empty(), "{view:?}");
        assert!(rects_of(&harness, "Replace instrument…").is_empty());
        click_exact(&mut harness, "Show instrument");
        frames(&mut harness, 3);
        assert_eq!(harness.state().selected_track, Some(bass));
        let channel = harness.state().devices.channel();
        assert_eq!(channel, Some(ChannelTarget::Track(bass)));
    }
}

/// AI-4: a right-click on the instrument name opens "Replace instrument…" in
/// each view. The device panel has the button too.
#[test]
fn the_instrument_name_replaces_the_instrument() {
    let (mut harness, [bus, bass, keys, voice]) = bus_window(View::Arrangement);
    for view in [View::Arrangement, View::Session, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 4);
        let at = instrument_at(&harness, bass);
        right_click(&mut harness, at);
        click_label(&mut harness, "Replace instrument…");
        frames(&mut harness, 2);
        assert_eq!(title(&harness), format!("Replace instrument · {bass} Bass"));
        press_key(&mut harness, Key::Escape, Modifiers::NONE);
        frames(&mut harness, 2);
        assert!(!is_open(&harness));
    }
    // A click on the name shows the instrument.
    let at = instrument_at(&harness, bass);
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(harness.state().selected_track, Some(bass));
    click_exact(&mut harness, "Replace…");
    frames(&mut harness, 2);
    let steps = controller(&harness).history_depth();
    type_text(&mut harness, "sampler");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(instrument(&harness, bass), "Sampler");
    assert_eq!(order(&harness), [bus, bass, keys, voice]);
    assert_eq!(controller(&harness).history_depth(), steps + 1);
}

/// AI-5: a drop on the timeline row adds a track, a drop on the instrument
/// name replaces the instrument. The label tells it before the drop.
#[test]
fn a_drop_on_a_row_adds_and_a_drop_on_the_instrument_replaces() {
    let (mut harness, [bus, bass, keys, voice]) = bus_window(View::Arrangement);
    find_in_browser(&mut harness, "Sampler");
    let browser = harness.state().browser.rect().unwrap();
    let row = |h: &Window| {
        let rows = rects_of(h, "Sampler").into_iter();
        let mut rows = rows.filter(|r| browser.contains(r.center()));
        rows.next().expect("the row in the browser").center()
    };
    // Hold the item over a place, then drop it there.
    let drop_on = |h: &mut Window, to: Pos2, label: &str| {
        let mut events = ui_driver::drag_events(row(h), to, Modifiers::NONE);
        let release = events.split_off(events.len() - 2);
        play(h, events);
        frames(h, 1);
        let release: Vec<Event> = release.into_iter().flatten().collect();
        assert!(shows_text(h, label), "no label {label}");
        play(h, VecDeque::from([release]));
        frames(h, 3);
    };
    let lane = harness.state().arrangement.row_rect(bass).unwrap();
    let at = Pos2::new(lane.right() - 200.0, lane.center().y);
    let add = format!("Add Sampler after {bass} Bass, in the group Bus");
    drop_on(&mut harness, at, &add);
    let new = newest(&harness);
    assert_eq!(order(&harness), [bus, bass, new, keys, voice]);
    assert_eq!(instrument(&harness, bass), "Synth");
    assert_eq!(instrument(&harness, new), "Sampler");

    let count = order(&harness).len();
    let replace = format!("Replace Synth with Sampler on {bass} Bass");
    let at = instrument_at(&harness, bass);
    drop_on(&mut harness, at, &replace);
    assert_eq!(instrument(&harness, bass), "Sampler");
    assert_eq!(order(&harness).len(), count);
    for view in [View::Session, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 4);
        let at = instrument_at(&harness, keys);
        let replace = format!("Replace Synth with Sampler on {keys} Keys");
        drop_on(&mut harness, at, &replace);
        assert_eq!(instrument(&harness, keys), "Sampler", "{view:?}");
        assert_eq!(order(&harness).len(), count);
        controller_mut(&mut harness).undo().unwrap();
        frames(&mut harness, 2);
    }
}

/// AI-7: the time selection goes to the new track with its times, and the
/// Insert key makes a clip of that length.
#[test]
fn the_time_selection_moves_to_the_new_track() {
    let (mut harness, [_, bass, ..]) = bus_window(View::Arrangement);
    let row = harness.state().arrangement.row_rect(bass).unwrap();
    let place = |h: &Window, bar: f64| {
        let start = bar * BAR;
        let rect = h
            .state()
            .arrangement
            .timeline_rect(bass, start, start + BAR);
        Pos2::new(rect.unwrap().left(), row.center().y)
    };
    let (from, to) = (place(&harness, 2.0), place(&harness, 5.0));
    drag(&mut harness, from, to);
    let before = harness.state().arrangement.time_selection();
    let (tracks, start, end) = before.expect("a time selection");
    assert_eq!((tracks, end - start), (vec![bass], 3.0 * BAR));
    press_key(&mut harness, Key::I, Modifiers::COMMAND | Modifiers::ALT);
    frames(&mut harness, 2);
    let new = choose_supernova(&mut harness);
    let after = harness.state().arrangement.time_selection();
    assert_eq!(after, Some((vec![new], start, end)));
    press_key(&mut harness, Key::Insert, Modifiers::NONE);
    frames(&mut harness, 3);
    let track = controller(&harness).project().track(new).unwrap();
    let clips: Vec<(f64, f64)> = track
        .clips
        .iter()
        .map(|c| (c.start(), c.end(120.0)))
        .collect();
    assert_eq!(clips, [(start, end)]);
}

/// AI-7: a new track below the view scrolls into it.
#[test]
fn the_view_scrolls_to_the_new_track() {
    let (mut harness, _) = bus_window(View::Arrangement);
    for _ in 0..20 {
        controller_mut(&mut harness)
            .add_track(NewTrack::Audio, None)
            .unwrap();
    }
    frames(&mut harness, 3);
    harness.state_mut().arrangement.track_scroll = 0.0;
    let first = order(&harness)[1];
    harness.state_mut().select_track(first);
    frames(&mut harness, 2);
    // "+ Track" is under the last header: scroll down, then back up.
    let app = harness.state_mut();
    app.choose_sound(&app_ctx(), super::super::SoundGoal::Add(None));
    frames(&mut harness, 2);
    let new = choose_supernova(&mut harness);
    let row = harness.state().arrangement.row_rect(new).unwrap();
    let view = harness.state().layout_rects.0;
    assert!(view.y_range().contains(row.center().y), "{row} in {view}");
}

/// A context without a pointer: the window opens at the top.
fn app_ctx() -> egui::Context {
    egui::Context::default()
}

/// The window stays in the program window at 125 % and in a small window, in
/// all themes. The search has a way out of an empty result.
#[test]
fn the_window_stays_in_the_screen() {
    let (mut harness, [.., voice]) = bus_window(View::Arrangement);
    for (size, zoom) in [(SIZE, 1.0), (SIZE, 1.25), (Vec2::new(900.0, 520.0), 1.25)] {
        harness.set_size(size);
        harness.ctx.set_zoom_factor(zoom);
        frames(&mut harness, 4);
        let ctx = harness.ctx.clone();
        let goal = super::super::SoundGoal::Add(Some(voice));
        harness.state_mut().choose_sound(&ctx, goal);
        for theme in [Theme::Light, Theme::HighContrast, Theme::Dark] {
            settings::apply_theme(&harness.ctx, theme);
            frames(&mut harness, 3);
            let screen = harness.ctx.content_rect();
            let area = window_rect(&harness);
            assert!(screen.contains_rect(area), "{area} in {screen}");
            let texts = texts_in(&harness, area);
            let texts: Vec<_> = texts
                .into_iter()
                .filter(|(_, rect)| area.contains_rect(*rect))
                .collect();
            assert!(texts.iter().any(|(text, _)| text == "Usual"), "{theme:?}");
        }
        press_key(&mut harness, Key::Tab, Modifiers::NONE);
        assert!(shows_text(&harness, "Acid bass"), "the part Tracks");
        type_text(&mut harness, "xyzzy");
        frames(&mut harness, 1);
        let empty = "No instrument or preset has \"xyzzy\".";
        assert!(shows_text(&harness, empty));
        press_key(&mut harness, Key::Enter, Modifiers::NONE);
        assert!(is_open(&harness), "nothing to add");
        click_exact(&mut harness, "Clear the search");
        frames(&mut harness, 1);
        assert!(shows_text(&harness, "Acid bass"));
        // A click outside closes the window and does nothing else.
        let outside = harness.ctx.content_rect().right_bottom() - egui::vec2(3.0, 3.0);
        click_at(&mut harness, outside, Modifiers::NONE);
        frames(&mut harness, 2);
        assert!(!is_open(&harness));
        assert_eq!(order(&harness).len(), 4);
    }
}

/// A row: a click selects it, a double-click adds its sound.
#[test]
fn a_double_click_adds_the_sound() {
    let (mut harness, [.., voice]) = bus_window(View::Arrangement);
    let ctx = harness.ctx.clone();
    let goal = super::super::SoundGoal::Add(Some(voice));
    harness.state_mut().choose_sound(&ctx, goal);
    frames(&mut harness, 3);
    let area = window_rect(&harness);
    let rows = rects_of(&harness, "Sampler");
    let row = rows.iter().rfind(|r| area.contains(r.center())).unwrap();
    // The list has the name also as a part at the left.
    let at = Pos2::new(area.right() - 60.0, row.center().y);
    let at = rows
        .iter()
        .find(|r| r.x_range().contains(at.x))
        .map_or(at, |r| r.center());
    click_at(&mut harness, at, Modifiers::NONE);
    assert!(is_open(&harness));
    frames(&mut harness, 10);
    super::space::double_click(&mut harness, at);
    frames(&mut harness, 3);
    assert!(!is_open(&harness));
    assert_eq!(instrument(&harness, newest(&harness)), "Sampler");
}

/// AI-8: "Move to group" of the track menu changes the group and the place. A
/// group that cannot take the track is grey.
#[test]
fn move_to_group_is_in_the_track_menu() {
    let (mut harness, [bus, bass, keys, voice]) = bus_window(View::Mixer);
    let open = |h: &mut Window, track: TrackId| {
        let at = name_at(h, track);
        right_click(h, at);
        let color = rects_of(h, "Color")[0];
        let routing = rects_of(h, "Routing").into_iter();
        let mut routing = routing.filter(|r| (1.0..40.0).contains(&(r.top() - color.top())));
        let routing = routing.next().unwrap().center();
        click_at(h, routing, Modifiers::NONE);
        frames(h, 3);
        click_label(h, "Move to group");
        frames(h, 3);
    };
    open(&mut harness, voice);
    let name = format!("{bus} Bus");
    let item = *rects_of(&harness, &name).last().unwrap();
    click_at(&mut harness, item.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(order(&harness), [bus, bass, keys, voice]);
    let group = |h: &Window, id| controller(h).project().group_of(id);
    assert_eq!(group(&harness, voice), Some(bus));
    open(&mut harness, bass);
    click_exact(&mut harness, "No group");
    frames(&mut harness, 3);
    assert_eq!(order(&harness), [bus, keys, voice, bass]);
    assert_eq!(group(&harness, bass), None);
    // The bass has a compressor that listens to the group: it cannot go in.
    let live = controller_mut(&mut harness);
    let target = ChannelTarget::Track(bass);
    let choice = crate::controller::DeviceChoice::Builtin(DeviceKind::Compressor);
    let device = live.insert_device(target, None, &choice).unwrap();
    let sidechain = sounder_model::Sidechain {
        track: bus,
        tap: sounder_model::Tap::PostMixer,
    };
    live.set_sidechain(device, Some(sidechain)).unwrap();
    let drop = TrackDrop {
        index: 1,
        group: Some(bus),
    };
    assert!(controller(&harness).plan_track_drop(bass, drop).is_err());
    frames(&mut harness, 2);
    open(&mut harness, bass);
    let item = *rects_of(&harness, &name).last().unwrap();
    click_at(&mut harness, item.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(group(&harness, bass), None, "the item is grey");
}
