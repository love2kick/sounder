//! Window tests of phase 245: the pages "Sound" and "Tables" of MDRC with their live pictures.

use sounder_mdrc::{LiveSound, decode_frame_tables, index};

use super::pad_editor::panel;
use super::reverb_panel::{Window, control, depth, double_click, drag_by, menu, undo};
use super::*;
use crate::controller::mods::ModOwner;

/// The looks of the fit tests: the interface size and the theme.
pub(super) const LOOKS: [(f32, Theme); 6] = [
    (1.0, Theme::Dark),
    (1.0, Theme::Light),
    (1.0, Theme::HighContrast),
    (1.25, Theme::Dark),
    (1.25, Theme::Light),
    (1.25, Theme::HighContrast),
];

/// The page of the frame tables.
const TABLES: usize = 1;

/// The parameter `place` of oscillator 1.
const fn osc1(place: usize) -> usize {
    index::OSC[0] + place
}

/// Open the page `page` of a new MDRC in a window with 1400 × 860 points.
pub(super) fn mdrc(
    page: usize,
    change: impl FnOnce(&mut crate::settings::Settings),
) -> (Window, TrackId) {
    let mut harness = window_with(change);
    harness.set_size(Vec2::new(1_400.0, 860.0));
    let track = plugin_track(&mut harness, sounder_mdrc::ID);
    synth_ui::set_plugin_page(&harness.ctx, track, page);
    frames(&mut harness, 4);
    (harness, track)
}

fn value(harness: &Window, track: TrackId, index: usize) -> f32 {
    instrument_values(harness, track)[index]
}

/// The buttons `label` in the panel, from left to right.
fn buttons(harness: &Window, label: &str) -> Vec<Rect> {
    let mut found = rects_of(harness, label);
    found.retain(|rect| panel(harness).contains_rect(*rect));
    found.sort_by(|a, b| a.left().total_cmp(&b.left()));
    found
}

/// Click the button `label` with this place from the left.
fn click_button(harness: &mut Window, label: &str, place: usize) {
    let at = buttons(harness, label)[place].center();
    click_at(harness, at, Modifiers::NONE);
    frames(harness, 2);
}

/// Give a sound with a full wave in the first scope and in the output.
pub(super) fn sound() -> LiveSound {
    let wave = std::array::from_fn(|n| (n as f32 / 15.0).sin());
    let mut live = LiveSound {
        cutoff: 500.0,
        resonance: 0.5,
        steps: [None, Some(2), None, None],
        ..LiveSound::default()
    };
    live.scopes[0] = wave;
    live.scopes[3] = wave;
    live.sounding = [true, false, false, true];
    live.envelopes[0] = 0.6;
    live.chips[..2].copy_from_slice(&[0.6, 0.3]);
    live
}

/// Count the lines with the points of a scope in the color `color`.
fn scopes(harness: &Window, color: egui::Color32) -> usize {
    let is_scope = |shape: &egui::Shape| match shape {
        egui::Shape::Path(path) => {
            let wanted = egui::epaint::ColorMode::Solid(color);
            path.points.len() == sounder_mdrc::SCOPE_POINTS && path.stroke.color == wanted
        }
        _ => false,
    };
    let shapes = harness.output().shapes.iter();
    shapes.filter(|clipped| is_scope(&clipped.shape)).count()
}

fn repaint_delay(harness: &Window) -> Duration {
    harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

pub(super) fn tables(harness: &Window, track: TrackId) -> sounder_mdrc::FrameTables {
    let owner = ModOwner::Track(track);
    controller(harness).frame_tables(owner).unwrap()
}

/// Give the texts of the steps of the pitch table.
pub(super) fn pitches(harness: &Window, track: TrackId) -> Vec<String> {
    let table = tables(harness, track).pitch;
    table.steps().iter().map(ToString::to_string).collect()
}

pub(super) fn set_tables(harness: &mut Window, track: TrackId, line: &str) {
    controller_mut(harness)
        .set_frame_tables(ModOwner::Track(track), &decode_frame_tables(line))
        .unwrap();
    frames(harness, 3);
}

#[test]
fn the_wave_buttons_and_the_switches_change_one_value_in_one_undo_step() {
    let (mut harness, track) = mdrc(0, |_| {});
    let wave = osc1(index::WAVE);
    assert_eq!(value(&harness, track, wave), 4.0);
    let steps = depth(&harness);
    click_button(&mut harness, "T", 0);
    assert_eq!(value(&harness, track, wave), 5.0, "triangle and pulse");
    assert_eq!(depth(&harness), steps + 1);
    click_button(&mut harness, "P", 0);
    assert_eq!(value(&harness, track, wave), 1.0);
    click_button(&mut harness, "N", 1);
    assert_eq!(value(&harness, track, index::OSC[1] + index::WAVE), 8.0);
    for (label, param) in [
        ("Ring 3", osc1(index::RING)),
        ("Sync 3", osc1(index::SYNC)),
        ("Ring 1", index::OSC[1] + index::RING),
        ("Band", index::BAND_PASS),
        ("8580", index::CHIP),
        ("NTSC", index::CLOCK),
        ("Fault", index::ENVELOPE_FAULT),
    ] {
        click_button(&mut harness, label, 0);
        assert_eq!(value(&harness, track, param), 1.0, "{label}");
    }
    // A click on the present version is no change.
    let steps = depth(&harness);
    click_button(&mut harness, "8580", 0);
    assert_eq!(depth(&harness), steps);
    undo(&mut harness);
    assert_eq!(value(&harness, track, index::ENVELOPE_FAULT), 0.0);
}

#[test]
fn a_step_menu_sets_its_step() {
    let (mut harness, track) = mdrc(0, |_| {});
    let cell = control(&harness, "Osc 1 attack: 2 ms").center();
    click_at(&mut harness, cell, Modifiers::NONE);
    frames(&mut harness, 2);
    let item = rects_of(&harness, "100 ms")[0].center();
    click_at(&mut harness, item, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, track, osc1(index::ATTACK)), 8.0);
    assert!(rects_of(&harness, "500 ms").is_empty(), "the list closes");
}

#[test]
fn a_drag_of_the_filter_handle_sets_the_cutoff_and_the_resonance() {
    let (mut harness, track) = mdrc(0, |_| {});
    let (cutoff, resonance) = (index::CUTOFF, index::RESONANCE);
    let (before, steps) = (instrument_values(&harness, track), depth(&harness));
    let hz = |value: f32| {
        let register = (value * 2_047.0).round() as u16;
        sounder_mdrc::Version::Mos6581.cutoff_hz(register, 0.0)
    };
    let octave = control(&harness, "Filter picture").width() / 1_000_f32.log2();
    let by = Vec2::new(-2.0 * octave, -15.0);
    drag_by(&mut harness, "Filter handle", by, Modifiers::NONE);
    let after = instrument_values(&harness, track);
    let part = hz(after[cutoff]) / hz(before[cutoff]);
    assert!((part - 0.25).abs() < 0.03, "{part}");
    assert!(after[resonance] > before[resonance] + 0.1);
    assert_eq!(depth(&harness), steps + 1);
    undo(&mut harness);
    assert_eq!(instrument_values(&harness, track), before);
    // Up and down only: the cutoff keeps its value.
    let by = Vec2::new(0.0, -15.0);
    drag_by(&mut harness, "Filter handle", by, Modifiers::NONE);
    assert_eq!(value(&harness, track, cutoff), before[cutoff]);
    double_click(&mut harness, "Filter handle");
    assert_eq!(value(&harness, track, resonance), 0.2_f32);
}

#[test]
fn the_pictures_are_live_only_while_a_chip_sounds() {
    let (mut harness, track) = mdrc(0, |_| {});
    let live = {
        let visuals = &harness.ctx.global_style().visuals;
        synth_skin::SkinColors::of(&synth_skin::MDRC, visuals).line
    };
    assert_eq!(scopes(&harness, live), 0, "calculated waves at rest");
    frames(&mut harness, 10);
    assert!(repaint_delay(&harness) > Duration::from_millis(100));
    let places = control_rects(&harness, track);
    controller_mut(&mut harness).report_live_sound(track, sound());
    frames(&mut harness, 2);
    assert_eq!(scopes(&harness, live), 2);
    assert!(repaint_delay(&harness) <= Duration::from_millis(40));
    assert_eq!(control_rects(&harness, track), places, "no control moves");
    controller_mut(&mut harness).report_live_sound(track, LiveSound::default());
    frames(&mut harness, 10);
    assert_eq!(scopes(&harness, live), 0);
    assert!(repaint_delay(&harness) > Duration::from_millis(100));
}

/// The rects of the knobs and the menus of the panel.
fn control_rects(harness: &Window, track: TrackId) -> Vec<Rect> {
    let menus = step_menus(harness, track).into_iter().map(|(_, rect)| rect);
    panel_knobs(harness).into_iter().chain(menus).collect()
}

#[test]
fn a_drag_over_the_steps_draws_them_in_one_undo_step() {
    let (mut harness, track) = mdrc(TABLES, |_| {});
    set_tables(
        &mut harness,
        track,
        "frametables 1 pitch:o1,s1,l0,r-:+0,+0,+0,=60",
    );
    let area = control(&harness, "Table steps");
    let steps = depth(&harness);
    // Almost at the top of the first three steps.
    let x = |step: f32| area.left() + area.width() / 4.0 * (step + 0.5);
    let y = area.top() + 4.0;
    drag(&mut harness, Pos2::new(x(0.0), y), Pos2::new(x(2.0), y));
    let drawn = pitches(&harness, track);
    assert_eq!(drawn[0], drawn[2]);
    let top: i8 = drawn[0].parse().unwrap();
    assert!(top >= 22, "{drawn:?}");
    assert_eq!(drawn[3], "=60");
    assert_eq!(depth(&harness), steps + 1);
    undo(&mut harness);
    assert_eq!(pitches(&harness, track), ["+0", "+0", "+0", "=60"]);
    // A fixed key stays one.
    let at = Pos2::new(x(3.0), y);
    drag(&mut harness, at, at + Vec2::new(0.0, 1.0));
    assert!(pitches(&harness, track)[3].starts_with("=8"));
}

#[test]
fn the_wave_buttons_of_the_steps_switch_with_a_click_and_a_drag() {
    let (mut harness, track) = mdrc(TABLES, |_| {});
    set_tables(&mut harness, track, "frametables 1 wave:o7,s1,l-,r-:N,.,P");
    let waves = |harness: &Window| {
        let table = tables(harness, track).wave;
        let texts: Vec<String> = table.steps().iter().map(ToString::to_string).collect();
        texts.join(" ")
    };
    let area = control(&harness, "Wave steps");
    let at = |step: f32, row: f32| {
        let size = Vec2::new(area.width() / 3.0, area.height() / 8.0);
        area.min + size * Vec2::new(step + 0.5, row + 0.5)
    };
    let steps = depth(&harness);
    click_at(&mut harness, at(0.0, 0.0), Modifiers::NONE);
    assert_eq!(waves(&harness), "TN . P");
    assert_eq!(depth(&harness), steps + 1);
    // The first button is off: the drag switches the saw on in all steps.
    drag(&mut harness, at(0.0, 1.0), at(2.0, 1.0));
    assert_eq!(waves(&harness), "TSN S SP");
    assert_eq!(depth(&harness), steps + 2);
}

#[test]
fn the_table_buttons_the_menu_and_the_text_change_the_steps() {
    let (mut harness, track) = mdrc(TABLES, |_| {});
    click_button(&mut harness, "Pitch table", 0);
    click_button(&mut harness, "First step of the table", 0);
    click_button(&mut harness, "+", 0);
    click_button(&mut harness, "Next step of the table", 0);
    assert_eq!(pitches(&harness, track), ["+0"; 3]);
    click_button(&mut harness, "−", 0);
    assert_eq!(pitches(&harness, track).len(), 2);

    let area = control(&harness, "Table steps");
    let second = area.center() + Vec2::new(area.width() / 4.0, 0.0);
    menu(&mut harness, second, "Held key");
    menu(&mut harness, second, "Loop from here");
    menu(&mut harness, second, "Add a step after it");
    assert_eq!(pitches(&harness, track), ["+0", "k1", "k1"]);
    assert_eq!(tables(&harness, track).pitch.settings().loop_step, Some(1));
    // The loop stays at its step when the step before it goes away.
    let first = area.left_center() + Vec2::new(10.0, 0.0);
    menu(&mut harness, first, "Remove");
    assert_eq!(pitches(&harness, track), ["k1", "k1"]);
    assert_eq!(tables(&harness, track).pitch.settings().loop_step, Some(0));
    click_button(&mut harness, "2", 0);
    assert_eq!(tables(&harness, track).pitch.settings().oscillators, 5);

    let field = labels_with(&harness, "The steps as text")[0].clone();
    for (text, wanted) in [
        ("+3, k2 =36", vec!["+3", "k2", "=36"]),
        ("+99", vec!["+3", "k2", "=36"]),
    ] {
        let at = control(&harness, &field).center();
        click_at(&mut harness, at, Modifiers::NONE);
        press_key(&mut harness, Key::A, Modifiers::COMMAND);
        type_text(&mut harness, text);
        press_key(&mut harness, Key::Enter, Modifiers::NONE);
        frames(&mut harness, 2);
        assert_eq!(pitches(&harness, track), wanted);
    }
    let texts = texts_in(&harness, panel(&harness));
    let has_error = texts
        .iter()
        .any(|(text, _)| text.contains("is not a pitch step"));
    assert!(has_error, "{texts:?}");
}

/// Each page is in the panel in all looks, and no text covers another one.
#[test]
fn the_pages_fit_in_each_look() {
    for (zoom, theme) in LOOKS {
        for page in [0, TABLES] {
            let (mut harness, track) = mdrc(page, |s| {
                s.zoom = zoom;
                s.theme = theme;
            });
            set_tables(
                &mut harness,
                track,
                "frametables 1 pulse:o7,s4,l1,r3:=4095,+2047*255,-24*40,-1",
            );
            controller_mut(&mut harness).report_live_sound(track, sound());
            frames(&mut harness, 3);
            let area = panel(&harness);
            let rects = if page == 0 {
                control_rects(&harness, track)
            } else {
                vec![control(&harness, "Table moves")]
            };
            let low = rects.iter().map(|rect| rect.bottom()).fold(0.0, f32::max);
            assert!(
                low > 0.0 && low <= area.bottom(),
                "{zoom} {page}: {low}, {area:?}"
            );
            let first = rects_of(&harness, if page == 0 { "Osc 1" } else { "Wave table" })[0];
            let page_area = Rect::from_min_max(first.min - Vec2::splat(4.0), area.max);
            let texts = texts_in(&harness, page_area);
            assert_eq!(overlaps(&texts), [], "{zoom} {theme:?} {page}");
            if zoom == 1.0 {
                let right = texts.iter().map(|(_, rect)| rect.right());
                assert!(right.fold(0.0, f32::max) < area.right());
            }
        }
    }
}

/// The time of the pages with a sound. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_mdrc_pages() {
    for (page, name) in [(0, "Sound"), (TABLES, "Tables")] {
        let (mut harness, track) = mdrc(page, |_| {});
        let line = "frametables 1 pitch:o7,s1,l0,r-:+0,+4,+7,+12,+16,+19,+24,+12";
        set_tables(&mut harness, track, line);
        controller_mut(&mut harness).report_live_sound(track, sound());
        let with = mean_ui_ms(&mut harness);
        controller_mut(&mut harness).remove_track(track).unwrap();
        frames(&mut harness, 4);
        let without = mean_ui_ms(&mut harness);
        println!("{name}: {:.2} ms of {with:.2} ms", with - without);
        assert!(with - without < 2.0);
    }
}
