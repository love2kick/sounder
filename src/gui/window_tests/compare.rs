//! Window tests of the A/B compare in the header of the synths.

use sounder_plugin::Owner;
use sounder_test_dir::TestDir;

use super::*;

type Window = Harness<'static, SounderApp>;

/// Tell which letter the header shows: the copy button starts with the letter that plays.
fn letter(harness: &Window) -> &'static str {
    match (shows_text(harness, "A→B"), shows_text(harness, "B→A")) {
        (true, false) => "A",
        (false, true) => "B",
        both => panic!("one copy button, not {both:?}"),
    }
}

/// Save the project, open it again and show the synth of `track`.
fn reopen(harness: &mut Window, track: sounder_engine::TrackId, folder: &TestDir) {
    let c = controller_mut(harness);
    let path = c.save_project(Some(folder.join("song"))).unwrap();
    c.new_project();
    c.open_project(&path).unwrap();
    assert!(!c.is_dirty());
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(harness, 4);
}

/// Both sides and the letter are there after a save and an open. A click on
/// the other letter plays the other side, Ctrl+Z goes back, and no button moves.
#[test]
fn a_saved_project_opens_with_both_sides() {
    let folder = TestDir::new("window-compare");
    let mut harness = window();
    controller_mut(&mut harness).stop_autosave();
    let track = synth2_page(&mut harness, 2);
    let owner = Owner::Instrument(track);
    let cutoff = sounder_dsp::synth2::FILTER1 + sounder_dsp::synth2::CUTOFF;
    let value = |h: &Window| instrument_values(h, track)[cutoff];
    let set = |h: &mut Window, value: f32| {
        controller_mut(h)
            .set_instrument_param(track, cutoff, value)
            .unwrap();
        frames(h, 2);
    };
    set(&mut harness, 4_000.0);
    assert_eq!(letter(&harness), "A");
    let places = [rects_of(&harness, "A"), rects_of(&harness, "B")];
    click_exact(&mut harness, "B");
    frames(&mut harness, 2);
    assert_eq!(letter(&harness), "B");
    set(&mut harness, 300.0);
    reopen(&mut harness, track, &folder);
    assert_eq!((letter(&harness), value(&harness)), ("B", 300.0));
    assert_eq!([rects_of(&harness, "A"), rects_of(&harness, "B")], places);
    click_exact(&mut harness, "A");
    frames(&mut harness, 2);
    assert_eq!((letter(&harness), value(&harness)), ("A", 4_000.0));
    assert!(controller_mut(&mut harness).is_dirty());
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!((letter(&harness), value(&harness)), ("B", 300.0));
    // The copy button makes both sides equal: the file has no other side.
    click_exact(&mut harness, "B→A");
    frames(&mut harness, 2);
    let label = controller(&harness).undo_label();
    assert_eq!(label, Some("Copy B to A"));
    reopen(&mut harness, track, &folder);
    assert_eq!((letter(&harness), value(&harness)), ("A", 300.0));
    assert!(!controller(&harness).compare_b(owner));
    click_exact(&mut harness, "B");
    frames(&mut harness, 2);
    assert_eq!((letter(&harness), value(&harness)), ("B", 300.0));
    assert!(!controller_mut(&mut harness).is_dirty());
}
