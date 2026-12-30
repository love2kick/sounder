//! Window tests of phase 254: the keys that a menu entry shows do the same as the entry.
//!
//! Each case opens the same window two times: one window gets the click on the entry, the other one
//! gets the keys that the entry shows. Then both windows have the same project.

use sounder_model::DeviceKind;

use super::cells::{cell, cells_window, put_clip};
use super::mixer::{Window, name_rect, small_mixer};
use super::reverb_panel::{control, device_window};
use super::space::double_click;
use super::*;
use crate::controller::{DeviceChoice, NewTrack};

/// Make a window and give the place of the object with the menu.
type Case = fn() -> (Window, Pos2);

/// Tell if a menu can show `text` as keys.
fn is_keys(text: &str) -> bool {
    let keys = text.trim_end_matches(" (piano off)");
    ["Double-click", "Alt+click", "Ctrl+drag"].contains(&keys) || ui_driver::parse_key(keys).is_ok()
}

/// Give the rectangle and the keys of each control and menu entry with the name `name`.
pub(super) fn entries(harness: &Window, name: &str) -> Vec<(Rect, String)> {
    let nodes =
        harness.query_all_by(|node| node.label().is_some_and(|label| label.starts_with(name)));
    let all = nodes.map(|node| {
        let label = node.accesskit_node().label().unwrap_or_default();
        let keys = label[name.len()..].trim_matches(['⏵', ' ']);
        (node.rect(), keys.to_owned())
    });
    all.filter(|(_, keys)| keys.is_empty() || is_keys(keys))
        .collect()
}

/// Give the entry `name` of an open menu. The menu is over the view: an entry with keys, or the
/// last control with this name.
pub(super) fn entry(harness: &Window, name: &str) -> (Rect, String) {
    let mut found = entries(harness, name);
    let with_keys = found.iter().rposition(|(_, keys)| !keys.is_empty());
    let at = with_keys.or(found.len().checked_sub(1));
    found.swap_remove(at.unwrap_or_else(|| panic!("no menu entry {name}")))
}

/// Open the menu at `at` and give its entry `path`, after a click on the entries before it.
fn open_entry(harness: &mut Window, at: Pos2, path: &[&str]) -> (Rect, String) {
    right_click(harness, at);
    frames(harness, 3);
    let (last, first) = path.split_last().expect("the path has an entry");
    for name in first {
        let (rect, _) = entry(harness, name);
        click_at(harness, rect.center(), Modifiers::NONE);
        frames(harness, 6);
    }
    entry(harness, last)
}

/// Do what the text of the keys tells, at `at`.
fn use_keys(harness: &mut Window, at: Pos2, keys: &str) {
    match keys {
        "Double-click" => double_click(harness, at),
        "Alt+click" => click_at(harness, at, Modifiers::ALT),
        _ => {
            let keys = keys.trim_end_matches(" (piano off)");
            let (key, modifiers) = ui_driver::parse_key(keys).expect("the entry shows real keys");
            press_key(harness, key, modifiers);
        }
    }
    frames(harness, 4);
}

/// Give what the window has after an entry or its keys: the project, the messages to the engine,
/// the clip in the editor and the detail area.
fn result(harness: &mut Window) -> String {
    let state = harness.state();
    let tab = state.settings.saved().detail_tab;
    let editor = (state.editor.clip(), state.detail_state(), tab);
    let mut sent = std::mem::take(&mut controller_mut(harness).sent);
    // A click on a note plays it.
    sent.retain(|message| !message.starts_with("TrackNote"));
    let sent = sent.join("\n");
    let project = controller(harness).project_file_text();
    // Each new project has its own random ID.
    let lines = project.lines().filter(|l| {
        !["id: Some(", "time: "]
            .iter()
            .any(|start| l.trim_start().starts_with(start))
    });
    let project: Vec<&str> = lines.collect();
    format!("{}\n{sent}\n{editor:?}", project.join("\n"))
}

/// Make the window of `case` with its object selected.
fn selected(case: Case) -> (Window, Pos2) {
    let (mut harness, at) = case();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 4);
    controller_mut(&mut harness).sent.clear();
    (harness, at)
}

/// Check that the entry `path` shows `keys`, and that these keys do the same as a click on it.
fn check(case: Case, path: &[&str], keys: &str) {
    check_from(|| selected(case), path, keys);
}

/// Do [`check`] with the object that `start` selects.
fn check_from(start: impl Fn() -> (Window, Pos2), path: &[&str], keys: &str) {
    let (mut clicked, at) = start();
    let before = result(&mut clicked);
    let (rect, shown) = open_entry(&mut clicked, at, path);
    assert_eq!(shown, shortcuts::system_keys(keys), "{path:?}");
    controller_mut(&mut clicked).sent.clear();
    click_at(&mut clicked, rect.center(), Modifiers::NONE);
    frames(&mut clicked, 4);
    let after_click = result(&mut clicked);
    assert!(after_click != before, "{path:?} does nothing");

    let (mut pressed, at) = start();
    use_keys(&mut pressed, at, &shown);
    let after_keys = result(&mut pressed);
    let differs = after_click
        .lines()
        .zip(after_keys.lines())
        .find(|(a, b)| a != b);
    assert!(
        after_click == after_keys,
        "{keys} is not {path:?}: {differs:?}"
    );
}

/// Check that the entry `name` and a double-click open the clip in the hidden clip editor.
fn check_edit(case: Case, name: &str) {
    let start = || {
        let (mut harness, at) = selected(case);
        harness.state_mut().show_detail(DetailTab::Devices);
        frames(&mut harness, 3);
        (harness, at)
    };
    check_from(start, &[name], "Double-click");
}

/// Check that the entry `path` shows no keys.
fn check_no_keys(case: Case, path: &[&str]) {
    let (mut harness, at) = selected(case);
    assert_eq!(open_entry(&mut harness, at, path).1, "", "{path:?}");
}

/// A MIDI clip in a slot of the Session, and a copy of it.
fn slot_case() -> (Window, Pos2) {
    let (mut harness, [_, synth, _]) = cells_window();
    put_clip(controller_mut(&mut harness), synth, 0);
    frames(&mut harness, 2);
    let at = cell(&harness, synth, 0).center();
    (harness, at)
}

fn empty_slot_case() -> (Window, Pos2) {
    let (mut harness, [_, synth, _]) = cells_window();
    controller_mut(&mut harness).add_scenes_until(2);
    frames(&mut harness, 2);
    // Left of the button "+ 4 bars".
    let slot = cell(&harness, synth, 1);
    let mut empty = rects_of(&harness, "Empty").into_iter();
    let at = empty.find(|rect| slot.contains(rect.center()));
    let at = at.expect("the slot is empty").center();
    (harness, at)
}

#[test]
fn the_keys_of_a_slot_do_the_same_as_its_menu() {
    check_edit(slot_case, "Edit");
    check(slot_case, &["● Overdub"], "R");
    check(slot_case, &["Duplicate to new line 2"], "Ctrl+D");
    check(slot_case, &["Delete"], "Delete");
    check(slot_case, &["More", "Cut"], "Ctrl+X");
    check(empty_slot_case, &["New clip, 4 bars"], "N");
    check(empty_slot_case, &["● Record 4 bars"], "R");
}

fn line_case() -> (Window, Pos2) {
    let (mut harness, [drums, synth, _]) = cells_window();
    put_clip(controller_mut(&mut harness), synth, 0);
    frames(&mut harness, 2);
    let at = lines::line(&harness, drums, 0);
    // The right part of the cell is the name.
    let at = Pos2::new(at.center().x, at.top() + 8.0);
    (harness, at)
}

#[test]
fn enter_launches_the_line_as_its_menu() {
    check(line_case, &["Launch"], "Enter");
}

/// A timeline clip of one bar in the Arrangement view.
fn clip_case() -> (Window, Pos2) {
    let (harness, [track, _]) = midi_window();
    let id = controller(&harness).project().track(track).unwrap().clips[0].id;
    let at = timeline_clip(&harness, id).center();
    (harness, at)
}

/// A free place of a row, with a copied clip.
fn row_case() -> (Window, Pos2) {
    let (mut harness, at) = clip_case();
    click_at(&mut harness, at, Modifiers::NONE);
    press_key(&mut harness, Key::C, Modifiers::COMMAND);
    let track = controller(&harness).project().tracks()[0].id;
    let at = row_point(&harness, track, 4.0 * BAR) + Vec2::new(4.0, 0.0);
    (harness, at)
}

#[test]
fn the_keys_of_a_timeline_clip_do_the_same_as_its_menu() {
    check_edit(clip_case, "Edit notes…");
    check(clip_case, &["Duplicate"], "Ctrl+D");
    check(clip_case, &["Cut"], "Ctrl+X");
    check(clip_case, &["Delete"], "Delete");
    check(clip_case, &["Loop this"], "Ctrl+Shift+L");
    // The split of the menu is at the pointer, the split of the key at the play head.
    check_no_keys(clip_case, &["Split here"]);
}

/// An audio clip in the Arrangement view, with the computer keyboard piano off.
fn audio_case() -> (Window, Pos2) {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    harness.state_mut().keyboard.enabled = false;
    frames(&mut harness, 4);
    let (project, arrangement) = (controller(&harness).project(), &harness.state().arrangement);
    let tempo = controller(&harness).settings().tempo;
    let mut places = project.tracks().iter().flat_map(|track| {
        let clips = track.clips.iter().filter(|clip| {
            let content = &clip.content;
            matches!(content, sounder_model::TimelineContent::Audio(_))
        });
        clips.filter_map(|clip| arrangement.timeline_rect(track.id, clip.start(), clip.end(tempo)))
    });
    let place = places.find(|rect| rect.is_positive());
    let at = place.expect("an audio clip shows").center();
    (harness, at)
}

#[test]
fn the_warp_key_does_the_same_as_the_menu_of_an_audio_clip() {
    check(audio_case, &["Warp off"], "W (piano off)");
}

/// The entries of a free place act at the pointer, Ctrl+V and Shift+Insert at the insert marker.
#[test]
fn the_menu_of_a_free_place_shows_no_keys_that_act_elsewhere() {
    check_no_keys(row_case, &["Paste here (bar 5)"]);
    check_no_keys(row_case, &["Insert silence here (1 bar)"]);
}

fn section_case() -> (Window, Pos2) {
    let (mut harness, [track, _]) = midi_window();
    let c = controller_mut(&mut harness);
    c.insert_timeline_midi_clip(track, 2.0 * BAR, 2.0 * BAR)
        .unwrap();
    c.add_locator(0.0, "Verse");
    c.add_locator(2.0 * BAR, "Drop");
    frames(&mut harness, 2);
    let section = &controller(&harness).sections()[1];
    let at = harness.state().arrangement.section_rect(section).center();
    (harness, at)
}

#[test]
fn the_keys_of_a_section_do_the_same_as_its_menu() {
    check(section_case, &["Loop this"], "Double-click");
    check(section_case, &["Delete section"], "Delete");
}

fn track_case() -> (Window, Pos2) {
    let (harness, [_, snare, ..], _) = small_mixer();
    let at = name_rect(&harness, ChannelTarget::Track(snare)).center();
    (harness, at)
}

fn master_case() -> (Window, Pos2) {
    let (harness, ..) = small_mixer();
    let at = name_rect(&harness, ChannelTarget::Master).center();
    (harness, at)
}

#[test]
fn the_keys_of_a_track_do_the_same_as_its_menu() {
    check(track_case, &["Delete the track"], "Delete");
    check(track_case, &["Add audio track"], "Ctrl+T");
    check(master_case, &["Add return track"], "Ctrl+Shift+B");
}

/// Two effects on a track. The place is the title of the first one. The copy has the second one.
fn device_case() -> (Window, Pos2) {
    let kind = DeviceKind::Eq;
    let new = NewTrack::Midi(None);
    let (mut harness, eq) = device_window(kind, "EQ picture", SIZE, new, |_| {});
    let track = controller(&harness).project().tracks().last().unwrap().id;
    let c = controller_mut(&mut harness);
    let choice = DeviceChoice::Builtin(DeviceKind::Utility);
    let target = ChannelTarget::Track(track);
    let utility = c.insert_device(target, None, &choice).unwrap();
    c.copy_device(utility).unwrap();
    harness.state_mut().devices.select_device(target, eq);
    frames(&mut harness, 3);
    let picture = control(&harness, "EQ picture");
    // The free edge of the box, left of the picture.
    let at = Pos2::new(picture.left() - 4.0, picture.center().y);
    (harness, at)
}

#[test]
fn the_keys_of_a_device_do_the_same_as_its_menu() {
    check(device_case, &["Duplicate"], "Ctrl+D");
    check(device_case, &["Cut"], "Ctrl+X");
    check(device_case, &["Paste after"], "Ctrl+V");
    check(device_case, &["Remove"], "Delete");
    check(device_case, &["Group into a rack"], "Ctrl+G");
}

fn eq_point_case() -> (Window, Pos2) {
    let (harness, _) = eq_panel::standard();
    let at = eq_panel::handle(&harness, 3);
    (harness, at)
}

fn eq_place_case() -> (Window, Pos2) {
    let (harness, _) = eq_panel::standard();
    let at = eq_panel::free_place(&harness);
    (harness, at)
}

/// Open a device panel and give a free place of its picture.
fn picture_case(kind: DeviceKind, picture: &str) -> (Window, Pos2) {
    let (harness, _) = device_window(kind, picture, SIZE, NewTrack::Midi(None), |_| {});
    let area = control(&harness, picture);
    (harness, area.min + area.size() * Vec2::new(0.6, 0.15))
}

#[test]
fn the_keys_of_a_picture_do_the_same_as_its_menu() {
    check(eq_point_case, &["On"], "Enter");
    check(eq_point_case, &["Remove"], "Delete");
    check(eq_place_case, &["Add a point here"], "Double-click");
    let distortion: Case = || picture_case(DeviceKind::Distortion, "Distortion picture");
    check(distortion, &["On"], "Enter");
    check(distortion, &["Split here"], "Double-click");
    check(distortion, &["Remove band"], "Delete");
    let utility: Case = || picture_case(DeviceKind::Utility, "Stereo picture");
    check(utility, &["Hear in mono"], "Enter");
    check_no_keys(utility, &["Swap sides"]);
    let lfo: Case = || picture_case(DeviceKind::Lfo, "LFO picture");
    check(lfo, &["Draw this shape"], "Enter");
}

fn module_case() -> (Window, Pos2) {
    let (harness, owner) = patch_menus::cable_window();
    let at = patch_menus::title(&harness, owner, patch_menus::OSC);
    (harness, at)
}

#[test]
fn the_keys_of_a_module_do_the_same_as_its_menu() {
    check(module_case, &["Duplicate"], "Ctrl+D");
    check(module_case, &["Remove"], "Delete");
}

/// The piano roll of a clip with one note off the grid.
fn note_case() -> (Window, Pos2) {
    let (mut harness, [track, _]) = midi_window();
    let id = controller(&harness).project().track(track).unwrap().clips[0].id;
    let clip = ClipRef::Timeline(id);
    let note = sounder_model::Note {
        start: 100.0,
        length: 900.0,
        pitch: 60,
        velocity: 100,
        chance: sounder_model::FULL_CHANCE,
        ..sounder_model::Note::default()
    };
    let c = controller_mut(&mut harness);
    c.set_notes(clip, vec![note], "Notes").unwrap();
    harness.state_mut().editor.open(clip);
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 4);
    let at = harness.state().editor.note_point(500.0, 60);
    (harness, at)
}

#[test]
fn the_keys_of_a_note_do_the_same_as_its_menu() {
    check(note_case, &["Quantize"], "Ctrl+U");
    check(note_case, &["Duplicate"], "Ctrl+D");
    check(note_case, &["Delete"], "Delete");
    check(note_case, &["Mute"], "Alt+click");
    check(note_case, &["Transpose", "Octave up"], "Shift+Up");
    check(note_case, &["Transpose", "Octave down"], "Shift+Down");
    check_no_keys(note_case, &["Legato"]);
}

/// The window "Notes" with a note.
fn project_note_case() -> (Window, Pos2) {
    let (mut harness, _) = midi_window();
    let place = crate::controller::NotePlace::default();
    controller_mut(&mut harness)
        .add_note("More bass", place)
        .unwrap();
    press_key(&mut harness, Key::F3, Modifiers::NONE);
    frames(&mut harness, 3);
    let at = rects_of(&harness, "More bass")[0].center();
    (harness, at)
}

#[test]
fn the_keys_of_a_project_note_do_the_same_as_its_menu() {
    check(project_note_case, &["Set to done"], "Space");
    check(project_note_case, &["Delete the note"], "Delete");
}

/// The longest entries of a menu and their keys are inside the window at each interface size,
/// and the keys do not touch the name.
#[test]
fn the_menus_with_keys_fit_the_window() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.5),
        (Theme::HighContrast, 1.5),
    ] {
        let (mut harness, _) = clip_case();
        settings::apply_theme(&harness.ctx, theme);
        scale_interface(&mut harness, zoom);
        let id = controller(&harness).project().tracks()[0].clips[0].id;
        let at = timeline_clip(&harness, id).center();
        right_click(&mut harness, at);
        frames(&mut harness, 3);
        for name in ["Duplicate", "Loop this", "Consolidate", "Edit notes…"] {
            let (rect, keys) = entry(&harness, name);
            assert!(harness.ctx.content_rect().contains_rect(rect), "{name}");
            assert!(rect.width() < 280.0, "{name}: {}", rect.width());
            let texts = texts_in(&harness, rect);
            let place = |text: &str| texts.iter().find(|(t, _)| t == text).map(|(_, r)| *r);
            let (name_at, keys_at) = (place(name).unwrap(), place(&keys).unwrap());
            assert!(keys_at.left() > name_at.right() + 8.0, "{name} {keys}");
        }
    }
}
