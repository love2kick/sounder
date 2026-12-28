//! The start, the settings, the export and the project files.

use super::*;

/// W-027: Escape closes the floating window that opened last, and after a
/// click into another window, that window.
#[test]
fn escape_closes_the_floating_window_with_the_focus() {
    let mut harness = window();
    press_key(&mut harness, Key::F1, Modifiers::NONE);
    harness.state_mut().windows.history = true;
    frames(&mut harness, 3);
    assert!(harness.state().help.open && harness.state().windows.history);
    // The history opened last: Escape closes it.
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(!harness.state().windows.history);
    assert!(harness.state().help.open);
    // A click outside the floating windows: Escape does not close the Help.
    click_at(&mut harness, egui::pos2(450.0, 400.0), Modifiers::NONE);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(harness.state().help.open);
    // A click into the Help gives it the focus again.
    let help = shows_text(&harness, "Sounder ");
    assert!(help);
    let version = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .find(|(text, _)| text.starts_with("Sounder ") && text.contains('.'))
        .expect("the Help shows the version");
    click_at(&mut harness, version.1.center(), Modifiers::NONE);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(!harness.state().help.open);
}

/// W-027: a toast shows in the view: above the detail area, the info view and the status bar.
#[test]
fn a_toast_shows_above_the_status_bar() {
    let mut harness = window();
    harness.state_mut().add_notice(Notice {
        kind: NoticeKind::Info,
        text: "A test notice with some words".into(),
    });
    frames(&mut harness, 3);
    // The status bar also shows the last message: the toast is the other text.
    let texts: Vec<Rect> = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .filter(|(text, _)| text.contains("A test notice"))
        .map(|(_, rect)| rect)
        .collect();
    let bottom = harness.state().layout_rects.0.bottom();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(
        texts.iter().any(|rect| rect.bottom() <= bottom),
        "{texts:?} under the view at {bottom}"
    );
}

/// W-027: a change in the Settings window applies at once, without "Apply".
#[test]
fn a_settings_change_applies_at_once() {
    let mut harness = window();
    click_label(&mut harness, "Settings");
    frames(&mut harness, 2);
    assert!(rects_of(&harness, "Apply").is_empty(), "no Apply button");
    click_exact(&mut harness, "Appearance");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Light");
    frames(&mut harness, 2);
    assert_eq!(
        harness.state().settings.saved().theme,
        crate::settings::Theme::Light
    );
    assert_eq!(harness.ctx.theme(), egui::Theme::Light);
    // U-8: the high contrast theme is egui's dark theme with wide lines.
    click_exact(&mut harness, "High contrast");
    frames(&mut harness, 2);
    assert_eq!(
        harness.state().settings.saved().theme,
        crate::settings::Theme::HighContrast
    );
    assert_eq!(
        super::super::theme::theme_of(&harness.ctx.global_style().visuals),
        crate::settings::Theme::HighContrast
    );
}

/// A-011: Settings → Controllers adds a surface. Without its ports it
/// does not open, and "Test" tells why.
#[test]
fn settings_add_a_controller_without_ports() {
    let mut harness = window();
    click_label(&mut harness, "Settings");
    frames(&mut harness, 2);
    click_exact(&mut harness, "MIDI");
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "No controllers.").is_empty());
    click_label(&mut harness, "+ Add a controller");
    frames(&mut harness, 2);
    let surfaces = &harness.state().settings.saved().surfaces;
    assert_eq!(surfaces.len(), 1);
    assert_eq!(
        surfaces[0].kind,
        crate::settings::SurfaceKind::MackieControl
    );
    assert!(!rects_of(&harness, "Test").is_empty());
    let controller = harness.state().controller.as_ref().unwrap();
    assert!(controller.surfaces().is_empty(), "no ports, no surface");
}

/// W-030 step 8: "Export" writes the file of the project name in the project
/// folder without a file dialog, and "Show in folder" comes after it.
#[test]
fn export_writes_the_default_file_in_the_project_folder() {
    // A small project and a short bar: a bar of the demo takes 7 seconds in the
    // debug build, and more than `WAIT_TIME` while all other tests run.
    let (mut harness, _) = midi_window();
    controller_mut(&mut harness).set_tempo(480.0);
    let folder = sounder_test_dir::TestDir::new("export-test");
    let project = folder.join("beat.sounder");
    controller_mut(&mut harness)
        .save_project(Some(project.clone()))
        .expect("the project saves");
    {
        let form = &mut harness.state_mut().file.export;
        form.open = true;
        form.range = file::export_window::RangeChoice::Bars;
        form.bars = (1, 1);
        form.tail_seconds = 0.0;
    }
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "File: beat.wav"));
    // P-1: the window tells the thread count of the export.
    let threads = crate::controller::threads_text(crate::project_io::export_threads());
    assert!(shows_text(&harness, &format!("The export uses {threads}.")));
    click_button(&mut harness, "Export");
    wait_for(&mut harness, "the finished export", |h| {
        controller(h).last_export_file().is_some()
    });
    frames(&mut harness, 2);
    assert!(folder.join("beat.wav").is_file());
    assert!(!rects_of(&harness, "Show in folder").is_empty());
}

/// P-2: the plugin scan runs in the background, and the status bar shows it.
#[cfg(unix)]
#[test]
fn the_status_bar_shows_the_plugin_scan() {
    use std::os::unix::fs::PermissionsExt;

    let mut harness = window();
    let dir = sounder_test_dir::TestDir::new("scan-bar");
    let plugins = dir.join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::write(plugins.join("slow.clap"), "x").unwrap();
    let program = dir.join("slow-scan.sh");
    std::fs::write(&program, "#!/bin/sh\nsleep 1\necho 'Ok([])'\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let live = controller_mut(&mut harness);
    live.set_plugin_scan_source(
        vec![plugins],
        sounder_plugin::catalog::Scanner::Isolated {
            program,
            timeout: Duration::from_secs(10),
        },
    );
    live.start_scan(crate::controller::Rescan::Changed);
    wait_for(&mut harness, "the scan progress", |h| {
        shows_text(h, "Plugins: 0 of 1 scanned")
    });
    wait_for(&mut harness, "the end of the scan", |h| {
        !controller(h).plugin_scan_running()
    });
    frames(&mut harness, 2);
    assert!(!shows_text(&harness, "Plugins: "));
}

/// W-030: the very first start (no settings) shows no "What's new". A new
/// version shows five lines and "More…".
#[test]
fn whats_new_waits_for_the_second_start_and_is_short() {
    let mut harness = window_with(|s| s.whats_new_seen.clear());
    frames(&mut harness, 2);
    assert!(!harness.state().whats_new.open);
    assert_eq!(
        harness.state().settings.saved().whats_new_seen,
        whats_new_title()
    );
    let mut harness = window_with(|s| s.whats_new_seen = "Sounder 0.1.0".into());
    frames(&mut harness, 2);
    assert!(harness.state().whats_new.open);
    assert!(!rects_of(&harness, "More…").is_empty());
    let bullets = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .filter(|(text, _)| text == "•")
        .count();
    assert_eq!(bullets, WHATS_NEW_SHORT);
}

/// U-6: an empty project shows the recent projects as buttons, and a click
/// opens the project.
#[test]
fn a_recent_project_button_opens_the_project() {
    let dir = sounder_test_dir::TestDir::new("recent");
    let path = dir.join("Recent song.sounder");
    let mut source = offline_controller();
    source.stop_autosave();
    source.add_track(NewTrack::Midi(None), None).unwrap();
    source.save_project(Some(path.clone())).unwrap();
    drop(source);

    let mut empty = offline_controller();
    empty.stop_autosave();
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(empty, saved, View::Session);
    harness.state_mut().session.recent_projects = vec![path.clone()];
    frames(&mut harness, 3);
    assert!(controller(&harness).project().tracks().is_empty());
    click_exact(&mut harness, "Recent song");
    // The new project of the test has changes: the window asks first.
    if harness.state().file.pending.is_some() {
        click_exact(&mut harness, "Do not save");
    }
    assert_eq!(controller(&harness).project_path(), Some(path.as_path()));
    assert_eq!(controller(&harness).project().tracks().len(), 1);
}
