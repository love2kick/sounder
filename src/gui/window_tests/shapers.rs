//! Window tests of phase 135: the panels of the clipper and the time shaper,
//! and the loudness target of the export window.

use super::*;
use crate::project_io::LoudnessTarget;
use sounder_dsp::effects::{clipper, time_shaper};
use sounder_model::{DeviceId, DeviceKind};

/// Make a window with a device of `kind` on an audio track in the device panel.
fn device_window(kind: DeviceKind) -> (Harness<'static, SounderApp>, DeviceId) {
    let mut harness = window();
    let live = controller_mut(&mut harness);
    let track = live
        .add_track(crate::controller::NewTrack::Audio, None)
        .unwrap();
    let target = ChannelTarget::Track(track);
    let device = live
        .insert_device(
            target,
            None,
            &crate::controller::DeviceChoice::Builtin(kind),
        )
        .unwrap();
    harness.state_mut().devices.show_channel(target);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 4);
    (harness, device)
}

/// Give the value of parameter `index` of `device`.
fn param(harness: &Harness<'static, SounderApp>, device: DeviceId, index: usize) -> f32 {
    controller(harness).project().device(device).unwrap().params[index]
}

/// The text cells and controls stay in the window in all themes and at 125 %.
fn check_themes(harness: &mut Harness<'static, SounderApp>, label: &str) {
    use crate::settings::Theme;
    for theme in [Theme::Light, Theme::HighContrast, Theme::Dark] {
        settings::apply_theme(&harness.ctx, theme);
        frames(harness, 3);
        assert!(!rects_of(harness, label).is_empty(), "{theme:?}");
        let panel = harness.state().layout_rects.1;
        assert_eq!(overlaps(&texts_in(harness, panel)), [], "{theme:?}");
    }
    harness.ctx.set_zoom_factor(1.25);
    frames(harness, 5);
    let panel = harness.state().layout_rects.1;
    let control = rects_of(harness, label)[0];
    assert!(panel.contains_rect(control), "{panel:?} {control:?}");
    assert_eq!(overlaps(&texts_in(harness, panel)), []);
    harness.ctx.set_zoom_factor(1.0);
    frames(harness, 5);
}

/// B4: a knob drag changes the clipper. The clip meter and the curve keep
/// their place.
#[test]
fn the_clipper_panel_keeps_its_place_while_values_change() {
    let (mut harness, device) = device_window(DeviceKind::Clipper);
    let panel = harness.state().layout_rects.1;
    assert!(shows_text(&harness, "Clip"));
    let before = control_rects(&harness, panel);
    let gain = rects_of(&harness, "Gain")[0];
    drag(
        &mut harness,
        gain.center(),
        gain.center() - egui::vec2(0.0, 60.0),
    );
    frames(&mut harness, 3);
    assert!(param(&harness, device, clipper::GAIN) > 1.0);
    let ceiling = rects_of(&harness, "Ceiling")[0];
    drag(
        &mut harness,
        ceiling.center(),
        ceiling.center() + egui::vec2(0.0, 60.0),
    );
    frames(&mut harness, 3);
    assert!(param(&harness, device, clipper::CEILING) < -1.0);
    assert_same_rects(&harness, panel, &before, "the knob drags");
    controller_mut(&mut harness).play();
    frames(&mut harness, 5);
    assert_same_rects(&harness, panel, &before, "playback");
    controller_mut(&mut harness).stop();
    check_themes(&mut harness, "Ceiling");
}

/// B7: the pattern "Drawn" shows the editor in the place of the curve. A
/// click adds a point on the grid, a drag moves it, a right-click removes it.
/// Each edit is one undo step.
#[test]
fn the_time_curve_is_drawn_with_the_mouse() {
    let (mut harness, device) = device_window(DeviceKind::TimeShaper);
    let panel = harness.state().layout_rects.1;
    let editor_of = |h: &Harness<'static, SounderApp>| rects_of(h, "Time curve editor");
    assert!(editor_of(&harness).is_empty());
    // The points have no knobs.
    assert!(rects_of(&harness, "Point 1 time").is_empty());
    let knob = |h: &Harness<'static, SounderApp>| rects_of(h, "Smooth")[0];
    let before = knob(&harness);
    controller_mut(&mut harness)
        .set_device_param(device, time_shaper::PATTERN, time_shaper::DRAWN as f32)
        .unwrap();
    frames(&mut harness, 3);
    assert_eq!(
        knob(&harness),
        before,
        "the editor has the size of the curve"
    );
    let editor = editor_of(&harness)[0];
    assert!(panel.contains_rect(editor));

    let points = |h: &Harness<'static, SounderApp>| {
        time_shaper::points(&controller(h).project().device(device).unwrap().params)
    };
    let start = points(&harness);
    let place = |x: f32, back: f32| {
        egui::pos2(
            editor.left() + editor.width() * x,
            editor.top() + editor.height() * back,
        )
    };
    // Near 5/16 and 11/16: the point goes to the grid.
    drag(&mut harness, place(0.32, 0.45), place(0.32, 0.70));
    frames(&mut harness, 3);
    let drawn = points(&harness);
    assert_eq!(drawn.len(), start.len() + 1, "{drawn:?}");
    assert!(drawn.contains(&[0.3125, 0.6875]), "{drawn:?}");
    let at = place(0.3125, 0.6875);
    let click = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
    play(&mut harness, click);
    frames(&mut harness, 3);
    assert_eq!(points(&harness), start);
    controller_mut(&mut harness).undo().unwrap();
    assert_eq!(points(&harness), drawn);
    controller_mut(&mut harness).undo().unwrap();
    assert_eq!(points(&harness), start);
    frames(&mut harness, 2);
    check_themes(&mut harness, "Time curve editor");
}

/// B7: the menu of the pattern works with clicks, and no control moves.
#[test]
fn a_pattern_from_the_menu_moves_no_control() {
    let (mut harness, device) = device_window(DeviceKind::TimeShaper);
    let panel = harness.state().layout_rects.1;
    let before = control_rects(&harness, panel);
    click_label(&mut harness, "Pattern: ");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Half-time");
    frames(&mut harness, 3);
    let half = time_shaper::PATTERNS
        .iter()
        .position(|p| *p == "Half-time")
        .unwrap();
    assert_eq!(param(&harness, device, time_shaper::PATTERN), half as f32);
    assert_same_rects(&harness, panel, &before, "a new pattern");
    controller_mut(&mut harness).play();
    frames(&mut harness, 5);
    assert_same_rects(&harness, panel, &before, "playback");
}

/// B6: the export window sets a loudness target with the mouse, and tells
/// after the export how much is missing.
#[test]
fn the_export_window_has_a_loudness_target() {
    let (mut harness, _) = midi_window();
    controller_mut(&mut harness).set_tempo(480.0);
    let folder = std::env::temp_dir().join(format!("sounder-lufs-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    controller_mut(&mut harness)
        .save_project(Some(folder.join("beat.sounder")))
        .expect("the project saves");
    {
        let form = &mut harness.state_mut().file.export;
        form.open = true;
        form.range = file::RangeChoice::Bars;
        form.bars = (1, 2);
        form.tail_seconds = 0.0;
    }
    frames(&mut harness, 3);
    assert_eq!(harness.state().file.export.target(), None);
    click_exact(&mut harness, "Target");
    frames(&mut harness, 2);
    let form = &harness.state().file.export;
    assert_eq!(form.target(), Some(LoudnessTarget::default()));
    let value = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .find(|(text, _)| text == "-9.0")
        .expect("the value of the target")
        .1;
    drag(
        &mut harness,
        value.center(),
        value.center() + egui::vec2(60.0, 0.0),
    );
    frames(&mut harness, 2);
    let target = harness.state().file.export.target().unwrap();
    assert!(target.lufs > -8.0 && target.lufs <= -3.0, "{target:?}");
    click_button(&mut harness, "Export");
    wait_for(&mut harness, "the finished export", |h| {
        controller(h).last_export_file().is_some()
    });
    frames(&mut harness, 2);
    let text = controller(&harness)
        .last_export_target()
        .unwrap()
        .to_owned();
    assert!(text.starts_with("Loudness target"), "{text}");
    assert!(shows_text(&harness, "Loudness target"));
    // Session clips have no target.
    harness.state_mut().file.export.content = crate::project_io::ExportContent::SessionClips;
    assert_eq!(harness.state().file.export.target(), None);
    let _ = std::fs::remove_dir_all(&folder);
}
