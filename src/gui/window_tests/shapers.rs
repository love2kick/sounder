//! Window test of phase 135: the loudness target of the export window.

use super::*;
use crate::project_io::LoudnessTarget;

/// B6: the export window sets a loudness target with the mouse, and tells
/// after the export how much is missing.
#[test]
fn the_export_window_has_a_loudness_target() {
    let (mut harness, _) = midi_window();
    controller_mut(&mut harness).set_tempo(480.0);
    let folder = sounder_test_dir::TestDir::new("lufs-test");
    controller_mut(&mut harness)
        .save_project(Some(folder.join("beat.sounder")))
        .expect("the project saves");
    {
        let form = &mut harness.state_mut().file.export;
        form.open = true;
        form.range = file::export_window::RangeChoice::Bars;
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
}
