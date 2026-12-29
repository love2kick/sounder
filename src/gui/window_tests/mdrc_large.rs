//! Window tests of phase 245: the large window of MDRC, its sizes in a tab, the pictures of all
//! tables, the marks and the keys of the steps.

use sounder_mdrc::{LiveSound, index};
use sounder_ui::knob::KNOB_CELL;

use super::mdrc_pages::{LOOKS, mdrc, pitches, set_tables, sound, tables};
use super::reverb_panel::{Window, control, depth, drag_by, hover, undo};
use super::*;

/// The size of a window with room for the large window of the synth.
const WIDE: Vec2 = Vec2::new(1_500.0, 960.0);

/// Give the place of the large window of `track`, or `None` if it is closed.
fn large_window(harness: &Window, track: TrackId) -> Option<Rect> {
    let id = synth_window::window_id(track);
    let is_open = harness.ctx.memory(|m| {
        let layer = egui::LayerId::new(egui::Order::Middle, id);
        m.areas().is_visible(&layer)
    });
    let rect = harness.ctx.memory(|m| m.area_rect(id));
    rect.filter(|_| is_open)
}

/// Open the large window of a new MDRC with a pitch table.
fn large(change: impl FnOnce(&mut crate::settings::Settings)) -> (Window, TrackId) {
    let (mut harness, track) = mdrc(0, change);
    harness.set_size(WIDE);
    frames(&mut harness, 3);
    let line = "frametables 1 wave:o7,s1,l-,r-:N,TP,P pitch:o7,s2,l1,r3:+0,+4,+7,+12";
    set_tables(&mut harness, track, line);
    click_exact(&mut harness, "Large");
    frames(&mut harness, 4);
    (harness, track)
}

/// The controls `label` in `area`.
fn within(harness: &Window, area: Rect, label: &str) -> Vec<Rect> {
    let mut found = rects_of(harness, label);
    found.retain(|rect| area.contains_rect(*rect));
    found
}

/// The one control `label` in the large window.
fn in_window(harness: &Window, track: TrackId, label: &str) -> Rect {
    let area = large_window(harness, track).expect("an open window");
    let found = within(harness, area, label);
    assert_eq!(found.len(), 1, "{label}: {found:?}");
    found[0]
}

/// The rects of the knobs in `area`.
pub(super) fn knobs_in(harness: &Window, area: Rect) -> Vec<Rect> {
    let ids = 0..sounder_mdrc::PARAM_COUNT;
    let names = ids.map(|n| sounder_mdrc::PARAMS[n].name);
    names
        .flat_map(|name| {
            let is_named = |label: &String| label.starts_with(name);
            let labels = labels_with(harness, name).into_iter().filter(is_named);
            labels.collect::<Vec<_>>()
        })
        .flat_map(|label| within(harness, area, &label))
        .filter(|rect| rect.height() > 40.0)
        .collect()
}

#[test]
fn the_large_window_has_the_sound_and_all_tables_and_works_for_another_track() {
    let (mut harness, track) = large(|_| {});
    let area = large_window(&harness, track).expect("an open window");
    assert!(area.width() > 1_300.0 && area.height() > 700.0, "{area:?}");
    for label in [
        "Osc 1",
        "Filter picture",
        "Wave steps",
        "Wave lane",
        "Pitch lane",
        "Pulse lane",
        "Cutoff lane",
    ] {
        in_window_any(&harness, area, label);
    }
    // Another track in the device panel: the window stays and still changes its synth.
    let other = plugin_track(&mut harness, sounder_mono::ID);
    frames(&mut harness, 4);
    assert_ne!(other, track);
    assert!(large_window(&harness, track).is_some());
    let steps = depth(&harness);
    let button = in_window(&harness, track, "8580").center();
    click_at(&mut harness, button, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(instrument_values(&harness, track)[index::CHIP], 1.0);
    assert_eq!(depth(&harness), steps + 1);
    // The size does not grow on its own.
    let before = large_window(&harness, track);
    frames(&mut harness, 20);
    assert_eq!(large_window(&harness, track), before);
    // The window of a synth that is gone closes.
    controller_mut(&mut harness).remove_track(track).unwrap();
    frames(&mut harness, 3);
    assert!(large_window(&harness, track).is_none());
}

fn in_window_any(harness: &Window, area: Rect, label: &str) {
    assert!(!within(harness, area, label).is_empty(), "{label}");
}

#[test]
fn the_button_opens_and_closes_the_window_and_only_mdrc_has_it() {
    let (mut harness, track) = mdrc(0, |_| {});
    let button = control(&harness, "Large");
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(large_window(&harness, track).is_some());
    // The window is over the button: its cross closes it.
    let close = rects_of(&harness, "Close window")[0].center();
    click_at(&mut harness, close, Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(large_window(&harness, track).is_none());
    plugin_track(&mut harness, sounder_mono::ID);
    frames(&mut harness, 4);
    assert!(rects_of(&harness, "Large").is_empty());
}

/// The size of the window changes with the mouse, and the next start of the window keeps it.
#[test]
fn a_drag_of_the_corner_changes_the_size_and_the_window_keeps_it() {
    let (mut harness, track) = large(|_| {});
    let before = large_window(&harness, track).unwrap();
    let knobs = knobs_in(&harness, before);
    let corner = before.right_bottom() - Vec2::splat(2.0);
    drag(&mut harness, corner, corner - Vec2::new(250.0, 120.0));
    frames(&mut harness, 4);
    let after = large_window(&harness, track).unwrap();
    assert!(
        (before.width() - after.width() - 250.0).abs() < 12.0,
        "{after:?}"
    );
    let small = knobs_in(&harness, after);
    assert_eq!(small.len(), knobs.len(), "all knobs are in the window");
    assert!(small[0].width() < knobs[0].width(), "the next smaller step");
    let button = control(&harness, "Large").center();
    let toggle = |harness: &mut Window| {
        let close = rects_of(harness, "Close window")[0].center();
        click_at(harness, close, Modifiers::NONE);
        frames(harness, 3);
        click_at(harness, button, Modifiers::NONE);
        frames(harness, 4);
    };
    toggle(&mut harness);
    let again = large_window(&harness, track).unwrap();
    assert!((again.size() - after.size()).length() < 2.0, "{again:?}");
}

/// Everything is in the window in each look, and no text covers another one.
#[test]
fn the_window_fits_in_each_look() {
    for (zoom, theme) in LOOKS {
        for larger in [false, true] {
            let (mut harness, track) = large(|s| {
                s.zoom = zoom;
                s.theme = theme;
                s.larger_text = larger;
            });
            controller_mut(&mut harness).report_live_sound(track, sound());
            frames(&mut harness, 3);
            let area = large_window(&harness, track).unwrap();
            assert!(harness.ctx.content_rect().contains_rect(area), "{area:?}");
            let lane = in_window(&harness, track, "Cutoff lane");
            assert!(lane.height() > 30.0, "{lane:?}");
            let texts = texts_in(&harness, area);
            // The texts of the window come after those of the panels under it.
            let first = texts
                .iter()
                .rposition(|(text, _)| text.starts_with("Presets"));
            let texts = &texts[first.expect("the preset header")..];
            assert_eq!(overlaps(texts), [], "{zoom} {theme:?} {larger}");
        }
    }
}

#[test]
fn a_click_on_a_picture_of_a_table_selects_it() {
    let (mut harness, track) = mdrc(1, |_| {});
    let line = "frametables 1 wave:o7,s1,l-,r-:N,TP,P pitch:o7,s2,l1,r-:+0,+4,+7";
    set_tables(&mut harness, track, line);
    assert!(
        rects_of(&harness, "Wave lane").is_empty(),
        "the shown table"
    );
    let steps = depth(&harness);
    let lane = control(&harness, "Pitch lane").center();
    click_at(&mut harness, lane, Modifiers::NONE);
    frames(&mut harness, 2);
    control(&harness, "Table steps");
    control(&harness, "Wave lane");
    assert!(rects_of(&harness, "Pitch lane").is_empty());
    assert_eq!(depth(&harness), steps, "a selection is no edit");
}

#[test]
fn the_marks_of_the_loop_and_the_release_drag_in_one_undo_step() {
    let (mut harness, track) = mdrc(1, |_| {});
    let line = "frametables 1 pitch:o7,s1,l0,r3:+0,+4,+7,+12";
    set_tables(&mut harness, track, line);
    let column = control(&harness, "Table steps").width() / 4.0;
    let marks = |harness: &Window| {
        let settings = tables(harness, track).pitch.settings();
        (settings.loop_step, settings.release)
    };
    let steps = depth(&harness);
    let by = Vec2::new(2.0 * column, 0.0);
    drag_by(&mut harness, "Loop mark", by, Modifiers::NONE);
    assert_eq!(marks(&harness), (Some(2), Some(3)));
    assert_eq!(depth(&harness), steps + 1);
    drag_by(&mut harness, "Release mark", -by, Modifiers::NONE);
    assert_eq!(marks(&harness), (Some(2), Some(1)));
    assert_eq!(depth(&harness), steps + 2);
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(marks(&harness), (Some(0), Some(3)));
    assert_eq!(pitches(&harness, track), ["+0", "+4", "+7", "+12"]);
}

#[test]
fn the_keys_select_and_change_the_steps_under_the_pointer() {
    let (mut harness, track) = mdrc(1, |_| {});
    set_tables(
        &mut harness,
        track,
        "frametables 1 pitch:o7,s1,l0,r-:+0,+4,+7",
    );
    let at = control(&harness, "Table steps").center();
    hover(&mut harness, at);
    let press = |harness: &mut Window, keys: &[Key]| {
        for key in keys {
            press_key(harness, *key, Modifiers::NONE);
        }
        frames(harness, 2);
    };
    // The first key selects the first step.
    press(&mut harness, &[Key::ArrowRight]);
    assert_eq!(pitches(&harness, track), ["+0", "+4", "+7"]);
    press(&mut harness, &[Key::ArrowRight, Key::ArrowUp, Key::ArrowUp]);
    assert_eq!(pitches(&harness, track), ["+0", "+6", "+7"]);
    press(&mut harness, &[Key::ArrowRight, Key::PageDown]);
    assert_eq!(pitches(&harness, track), ["+0", "+6", "-5"]);
    press(&mut harness, &[Key::Enter]);
    assert_eq!(pitches(&harness, track), ["+0", "+6", "=60"]);
    press(&mut harness, &[Key::ArrowLeft, Key::Insert]);
    assert_eq!(pitches(&harness, track), ["+0", "+6", "+6", "=60"]);
    press(&mut harness, &[Key::Delete, Key::Delete]);
    assert_eq!(pitches(&harness, track), ["+0", "+6"]);
    let project = controller(&harness).project();
    assert!(project.track(track).is_some(), "Delete is for the step");
    assert!(project.track(track).unwrap().instrument.is_some());

    set_tables(&mut harness, track, "frametables 1 wave:o7,s1,l-,r-:N,P");
    synth_wave_keys(&mut harness, track, at);
}

/// The keys of the wave table: Up and Down select a button, Enter switches it.
fn synth_wave_keys(harness: &mut Window, track: TrackId, at: Pos2) {
    hover(harness, at);
    for key in [Key::ArrowDown, Key::ArrowRight, Key::ArrowDown, Key::Enter] {
        press_key(harness, key, Modifiers::NONE);
    }
    frames(harness, 2);
    let wave = tables(harness, track).wave;
    let texts: Vec<String> = wave.steps().iter().map(ToString::to_string).collect();
    assert_eq!(texts, ["N", "SP"]);
}

/// The tab of the devices has larger knobs than the device panel, and a value moves no control.
#[test]
fn the_tab_has_larger_knobs_and_fixed_places() {
    for (size, scale) in [
        (Vec2::new(1_536.0, 864.0), synth_skin::CHIP_MEDIUM_DENSITY),
        (Vec2::new(1_800.0, 900.0), 1.0),
        (Vec2::new(2_400.0, 1_400.0), synth_skin::HERO_DENSITY),
    ] {
        let (mut harness, track) = mdrc(0, |_| {});
        harness.set_size(size);
        frames(&mut harness, 3);
        click_exact(&mut harness, "Open as a tab");
        frames(&mut harness, 3);
        // The tab gets the height of the clip area.
        click_exact(&mut harness, "Hide");
        frames(&mut harness, 3);
        let all = harness.ctx.content_rect();
        let knobs = knobs_in(&harness, all);
        assert!(knobs.len() >= 20, "{}", knobs.len());
        for knob in &knobs {
            let wanted = KNOB_CELL * scale;
            assert!((knob.size() - wanted).length() < 0.5, "{knob:?}");
        }
        controller_mut(&mut harness).report_live_sound(track, sound());
        frames(&mut harness, 2);
        assert_eq!(knobs_in(&harness, all), knobs);
        controller_mut(&mut harness).report_live_sound(track, LiveSound::default());
        let area = rects_of(&harness, "Osc 1")[0];
        let texts = texts_in(&harness, Rect::from_min_max(area.min, all.max));
        assert_eq!(overlaps(&texts), [], "{size:?}");
    }
}

/// The time of the large window with a sound. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_mdrc_window() {
    let (mut harness, track) = large(|_| {});
    // The device panel shows another track: only the window counts.
    controller_mut(&mut harness).report_live_sound(track, sound());
    plugin_track(&mut harness, sounder_mono::ID);
    frames(&mut harness, 4);
    let with = mean_ui_ms(&mut harness);
    let close = rects_of(&harness, "Close window")[0].center();
    click_at(&mut harness, close, Modifiers::NONE);
    frames(&mut harness, 4);
    let without = mean_ui_ms(&mut harness);
    println!("Large window: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 3.0);
}
