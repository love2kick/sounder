//! Window tests of phase 186: the envelopes of FM6, the filter curve of Sketch,
//! the step of Mono that plays, and the waveforms in the zones of Workstation.

use egui::accesskit::Role;
use sounder_fm6::index::{LEVEL1, RATE1, op as fm_param};
use sounder_sketch::index::{CUTOFF, RESONANCE};

use super::pad_editor::panel;
use super::reverb_panel::{Window, control, depth, double_click, drag_by, hover, near, undo};
use super::synth_times::drum_files;
use super::*;
use crate::controller::mods::ModOwner;

/// The names of the pictures and of the handles.
const ENVELOPES: &str = "Operator envelopes";
const STAGES: [&str; 4] = [
    "Stage 1 handle",
    "Stage 2 handle",
    "Stage 3 handle",
    "Release handle",
];
const FILTER: &str = "Filter picture";
const FILTER_HANDLE: &str = "Filter handle";

/// The looks of the fit tests: the interface size and the theme.
const LOOKS: [(f32, Theme); 4] = [
    (1.0, Theme::Dark),
    (1.0, Theme::HighContrast),
    (1.25, Theme::Light),
    (1.25, Theme::HighContrast),
];

/// Set parameters of the instrument of `track`.
fn set(harness: &mut Window, track: TrackId, changes: &[(usize, f32)]) {
    controller_mut(harness)
        .set_instrument_params(track, changes)
        .unwrap();
    frames(harness, 2);
}

/// Open the page "Ops" of a new FM6 with an envelope that uses the full picture.
fn fm6(change: impl FnOnce(&mut crate::settings::Settings)) -> (Window, TrackId) {
    let mut harness = window_with(change);
    let track = plugin_track(&mut harness, sounder_fm6::ID);
    synth_ui::set_plugin_page(&harness.ctx, track, 1);
    let values = [70.0, 50.0, 30.0, 60.0, 95.0, 70.0, 45.0, 0.0];
    let changes: Vec<_> = (0..8).map(|n| (fm_param(1, n), values[n])).collect();
    set(&mut harness, track, &changes);
    (harness, track)
}

/// The places of the knobs and the menus of the device panel.
fn controls(harness: &Window, track: TrackId) -> Vec<Rect> {
    let menus = step_menus(harness, track).into_iter().map(|(_, rect)| rect);
    panel_knobs(harness).into_iter().chain(menus).collect()
}

/// Tell if the texts in `area` have a text with `part`.
fn has_text(harness: &Window, area: Rect, part: &str) -> bool {
    texts_in(harness, area)
        .iter()
        .any(|(t, _)| t.contains(part))
}

/// The number of lines in `area` with the color `color`.
fn lines(harness: &Window, area: Rect, color: egui::Color32) -> usize {
    let is_line = |shape: &egui::Shape| match shape {
        egui::Shape::Path(path) => {
            let wanted = egui::epaint::ColorMode::Solid(color);
            path.points.len() > 20 && path.stroke.color == wanted && area.contains(path.points[0])
        }
        _ => false,
    };
    let shapes = harness.output().shapes.iter();
    shapes.filter(|clipped| is_line(&clipped.shape)).count()
}

#[test]
fn a_drag_of_an_fm6_stage_sets_its_rate_and_level_in_one_undo_step() {
    let (mut harness, track) = fm6(|_| {});
    let (rate, level) = (fm_param(1, RATE1 + 1), fm_param(1, LEVEL1 + 1));
    let (before, steps) = (instrument_values(&harness, track), depth(&harness));
    let places = controls(&harness, track);
    // Up and to the right: a higher level, a slower rate.
    drag_by(
        &mut harness,
        STAGES[1],
        Vec2::new(20.0, -20.0),
        Modifiers::NONE,
    );
    let after = instrument_values(&harness, track);
    assert!(after[rate] < before[rate] - 10.0, "{}", after[rate]);
    assert!(after[level] > before[level] + 5.0, "{}", after[level]);
    let others = (0..after.len()).filter(|n| ![rate, level].contains(n));
    assert!(others.clone().all(|n| after[n] == before[n]));
    assert_eq!(depth(&harness), steps + 1);
    assert_eq!(controls(&harness, track), places, "no knob moves");
    undo(&mut harness);
    assert_eq!(instrument_values(&harness, track), before);

    // Shift: a small part of the way. A level drag keeps the rate.
    let way = |to: &[f32]| to[level] - before[level];
    drag_by(
        &mut harness,
        STAGES[1],
        Vec2::new(0.0, -20.0),
        Modifiers::NONE,
    );
    let full = instrument_values(&harness, track);
    assert_eq!(full[rate], before[rate]);
    undo(&mut harness);
    drag_by(
        &mut harness,
        STAGES[1],
        Vec2::new(0.0, -20.0),
        Modifiers::SHIFT,
    );
    let fine = instrument_values(&harness, track);
    assert!(
        way(&fine) > 0.0 && way(&fine) < way(&full) * 0.5,
        "{}",
        way(&fine)
    );

    double_click(&mut harness, STAGES[1]);
    let values = instrument_values(&harness, track);
    assert_eq!((values[rate], values[level]), (99.0, 99.0));
}

#[test]
fn the_fm6_handles_belong_to_the_selected_operator() {
    let (mut harness, track) = fm6(|_| {});
    let area = control(&harness, ENVELOPES);
    synth_hero::set_operator(&harness.ctx, track, 3);
    frames(&mut harness, 3);
    let before = instrument_values(&harness, track);
    drag_by(
        &mut harness,
        STAGES[2],
        Vec2::new(12.0, 15.0),
        Modifiers::NONE,
    );
    let after = instrument_values(&harness, track);
    let changed: Vec<usize> = (0..after.len())
        .filter(|&n| after[n] != before[n])
        .collect();
    assert_eq!(changed, [fm_param(3, RATE1 + 2), fm_param(3, LEVEL1 + 2)]);
    // The seven other operators are weak.
    let weak = sounder_ui::widgets::dim_color(&harness.ctx.global_style().visuals);
    assert_eq!(lines(&harness, area, weak), 7);
}

#[test]
fn an_fm6_handle_tells_the_rate_the_level_and_the_time() {
    let (mut harness, _) = fm6(|_| {});
    let area = control(&harness, ENVELOPES);
    assert!(!has_text(&harness, area, "Rate "));
    let at = control(&harness, STAGES[2]).center();
    hover(&mut harness, at);
    assert!(
        has_text(&harness, area, "Rate 30.0 · Lvl 45.0"),
        "{:?}",
        texts_in(&harness, area)
    );
    assert!(has_text(&harness, area, " s"));
}

#[test]
fn the_fm6_picture_fits_in_each_look() {
    for (zoom, theme) in LOOKS {
        let (mut harness, track) = fm6(|s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        for slow in [false, true] {
            let value = if slow { 0.0 } else { 99.0 };
            let changes: Vec<_> = (0..4).map(|n| (fm_param(1, RATE1 + n), value)).collect();
            set(&mut harness, track, &changes);
            let area = control(&harness, ENVELOPES);
            assert!(panel(&harness).contains_rect(area), "{zoom}: {area:?}");
            let handles = STAGES.map(|name| control(&harness, name));
            for (n, rect) in handles.iter().enumerate() {
                assert!(
                    area.expand(3.0).contains_rect(*rect),
                    "{zoom} {n}: {rect:?}"
                );
                assert!(n == 0 || rect.center().x > handles[n - 1].center().x + 12.0);
            }
            for knob in controls(&harness, track) {
                assert!(!knob.intersects(area), "{knob:?} on the picture {area:?}");
            }
        }
    }
}

#[test]
fn a_drag_on_the_sketch_filter_sets_the_cutoff_and_the_resonance() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_sketch::ID);
    let (before, steps) = (instrument_values(&harness, track), depth(&harness));
    let places = controls(&harness, track);
    let area = control(&harness, FILTER);
    // An octave is a tenth of the width (20 Hz to 20 kHz are 9.97 octaves).
    let octave = area.width() / 1_000_f32.log2();
    drag_by(
        &mut harness,
        FILTER_HANDLE,
        Vec2::new(-2.0 * octave, -20.0),
        Modifiers::NONE,
    );
    let after = instrument_values(&harness, track);
    near(after[CUTOFF], before[CUTOFF] / 4.0, 0.05);
    assert!(
        after[RESONANCE] > before[RESONANCE] + 0.1,
        "{}",
        after[RESONANCE]
    );
    assert_eq!(depth(&harness), steps + 1);
    assert_eq!(controls(&harness, track), places, "no knob moves");
    undo(&mut harness);
    assert_eq!(instrument_values(&harness, track), before);

    let by = Vec2::new(-2.0 * octave, 0.0);
    drag_by(&mut harness, FILTER_HANDLE, by, Modifiers::SHIFT);
    let fine = instrument_values(&harness, track);
    let part = fine[CUTOFF] / before[CUTOFF];
    assert!(part < 0.99 && part > 0.6, "{part}");
    assert_eq!(fine[RESONANCE], before[RESONANCE]);

    set(&mut harness, track, &[(CUTOFF, 300.0), (RESONANCE, 0.9)]);
    double_click(&mut harness, FILTER_HANDLE);
    let values = instrument_values(&harness, track);
    assert_eq!(
        (values[CUTOFF], values[RESONANCE]),
        (before[CUTOFF], before[RESONANCE])
    );
}

#[test]
fn the_sketch_picture_fits_in_each_look() {
    for (zoom, theme) in LOOKS {
        let mut harness = window_with(|s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let track = plugin_track(&mut harness, sounder_sketch::ID);
        for (cutoff, resonance) in [(20.0, 0.0), (20_000.0, 1.0)] {
            set(
                &mut harness,
                track,
                &[(CUTOFF, cutoff), (RESONANCE, resonance)],
            );
            let area = control(&harness, FILTER);
            assert!(panel(&harness).contains_rect(area), "{zoom}: {area:?}");
            let handle = control(&harness, FILTER_HANDLE);
            assert!(area.expand(3.0).contains_rect(handle), "{zoom}: {handle:?}");
            for knob in controls(&harness, track) {
                assert!(!knob.intersects(area), "{knob:?} on the picture {area:?}");
            }
        }
    }
}

/// The step box or the step column that has the frame of the play position.
fn playing_boxes(harness: &Window) -> Vec<Rect> {
    let color = harness.ctx.global_style().visuals.strong_text_color();
    let panel = panel(harness);
    let shapes = harness.output().shapes.iter();
    shapes
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(shape)
                if shape.stroke.color == color
                    && shape.stroke.width >= 2.0
                    && shape.fill == egui::Color32::TRANSPARENT =>
            {
                Some(shape.rect)
            }
            _ => None,
        })
        .filter(|rect| panel.contains(rect.center()))
        .collect()
}

#[test]
fn the_step_that_plays_has_a_frame_and_nothing_moves() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_mono::ID);
    click_label(&mut harness, "SEQ ▸");
    click_label(&mut harness, "Add a note lane");
    click_label(&mut harness, "SEQ ▾");
    assert_eq!(playing_boxes(&harness), []);
    let steps: Vec<Rect> = (1..=16)
        .map(|n| panel_node(&harness, &format!("Step {n}"), Role::Button).unwrap())
        .collect();
    for step in [0, 4, 15] {
        controller_mut(&mut harness).report_live_step(track, Some(step));
        frames(&mut harness, 1);
        let found = playing_boxes(&harness);
        assert_eq!(found.len(), 1, "step {step}: {found:?}");
        assert_eq!(found[0].center(), steps[step].center());
        let now = panel_node(&harness, "Step 16", Role::Button).unwrap();
        assert_eq!(now, steps[15]);
    }
    // The open sequencer has the same mark, in a column of a step.
    click_label(&mut harness, "SEQ ▸");
    frames(&mut harness, 2);
    let found = playing_boxes(&harness);
    assert!(found.iter().any(|rect| rect.height() > 100.0), "{found:?}");
    controller_mut(&mut harness).report_live_step(track, None);
    frames(&mut harness, 1);
    assert_eq!(playing_boxes(&harness), []);
}

/// Click the button `label` of the device panel.
fn click_label(harness: &mut Window, label: &str) {
    let panel = panel(harness);
    let at = rects_of(harness, label)
        .into_iter()
        .find(|rect| panel.contains(rect.center()))
        .unwrap_or_else(|| panic!("no {label}"));
    click_at(harness, at.center(), Modifiers::NONE);
    frames(harness, 3);
}

/// The waveforms on the zone map: meshes with many triangles.
fn waves(harness: &Window) -> usize {
    let panel = panel(harness);
    let shapes = harness.output().shapes.iter();
    shapes
        .filter(|clipped| match &clipped.shape {
            egui::Shape::Mesh(mesh) => {
                panel.contains(mesh.calc_bounds().center()) && mesh.vertices.len() >= 40
            }
            _ => false,
        })
        .count()
}

#[test]
fn the_zones_show_the_waveforms_of_their_samples() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_workstation::ID);
    let owner = ModOwner::Track(track);
    let files = &drum_files()[..2];
    let live = controller_mut(&mut harness);
    live.add_zone_files(owner, files, 40).unwrap();
    let mut map = live.zones(owner).unwrap();
    map.zones[0].keys = (30, 50);
    map.zones[1].keys = (60, 90);
    live.set_zones(owner, map.clone()).unwrap();
    wait_for(&mut harness, "the waveforms", |h| waves(h) == 2);
    assert_eq!(controller(&harness).zone_picture_jobs(), 2);

    // A window at rest and a change of the keys read no sample again.
    frames(&mut harness, 5);
    map.zones[1].keys = (65, 90);
    controller_mut(&mut harness)
        .set_zones(owner, map.clone())
        .unwrap();
    frames(&mut harness, 3);
    assert_eq!(waves(&harness), 2);
    assert_eq!(controller(&harness).zone_picture_jobs(), 2);

    // Of two zones in one place only the upper one shows its waveform.
    map.zones[1].keys = map.zones[0].keys;
    map.zones[1].group = 1;
    controller_mut(&mut harness).set_zones(owner, map).unwrap();
    frames(&mut harness, 3);
    assert_eq!(waves(&harness), 1);
}
