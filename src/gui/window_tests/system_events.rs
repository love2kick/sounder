//! Window tests: the stop at the word of the system, and the files that the system opens.

use super::*;
use crate::controller::NewTrack;
use crate::project_io::autosave_path;

/// Make the window with a saved project in `dir` and one unsaved change. Give its file.
fn unsaved_window(dir: &std::path::Path) -> (Harness<'static, SounderApp>, PathBuf) {
    let mut controller = offline_controller();
    let path = controller.save_project(Some(dir.join("song"))).unwrap();
    controller.add_track(NewTrack::Audio, None).unwrap();
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    (open_window(controller, saved, View::Session), path)
}

/// The end of the session on macOS ends the loop without a question and without a signal.
#[test]
fn an_end_of_the_loop_without_an_answer_keeps_the_autosave() {
    let dir = sounder_test_dir::TestDir::new("loop-end");
    let (mut harness, path) = unsaved_window(&dir);
    eframe::App::on_exit(harness.state_mut());
    assert!(autosave_path(Some(&path)).is_file());
    assert!(crate::project_io::recovery_candidate(Some(&path)).is_some());
}

#[test]
fn an_exit_after_the_answer_do_not_save_leaves_no_autosave() {
    let dir = sounder_test_dir::TestDir::new("loop-discard");
    let (mut harness, path) = unsaved_window(&dir);
    harness.state_mut().file.allow_close = true;
    eframe::App::on_exit(harness.state_mut());
    assert!(!autosave_path(Some(&path)).exists());
}

#[test]
fn a_stop_of_the_system_saves_first_and_asks_nothing() {
    let dir = sounder_test_dir::TestDir::new("system-stop");
    let (mut harness, path) = unsaved_window(&dir);
    let ctx = harness.ctx.clone();
    harness.state_mut().stop_for_system(&ctx);
    // Complete before the window closes: the system can end the program now.
    let text = std::fs::read_to_string(autosave_path(Some(&path))).unwrap();
    assert!(
        text.ends_with(')') || text.ends_with(")\n"),
        "a complete file"
    );
    harness.step();
    assert_eq!(harness.state().file.pending, None);
    eframe::App::on_exit(harness.state_mut());
    assert!(autosave_path(Some(&path)).is_file());
}

/// A double-click on a project on macOS: the same way as File → Open.
#[test]
fn a_file_of_the_system_opens_after_the_question_about_unsaved_changes() {
    let dir = sounder_test_dir::TestDir::new("system-open");
    let mut other = offline_controller();
    let file = other.save_project(Some(dir.join("other"))).unwrap();
    drop(other);
    let (mut harness, path) = unsaved_window(&dir);
    harness.state_mut().system_file = Some(file.clone());
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).project_path(), Some(path.as_path()));
    assert!(harness.state().file.pending.is_some());
    harness.get_by_label("Do not save").click();
    frames(&mut harness, 3);
    assert_eq!(controller(&harness).project_path(), Some(file.as_path()));
    controller_mut(&mut harness).stop_autosave();
}
