//! Window tests of phase 220: the window "Versions" and the message about a damaged file.

use std::path::Path;

use sounder_test_dir::TestDir;

use super::support::*;
use super::*;
use crate::controller::NewTrack;
use crate::project_io::archive::{Archive, Facts, Reason, Version, unix_now};

/// Open a window with a saved project, its archive in `dir` and the versions of `names`.
fn song_window(dir: &Path, names: &[&str]) -> Harness<'static, SounderApp> {
    let (mut harness, _) = midi_window();
    let live = controller_mut(&mut harness);
    live.use_archive(dir, false);
    live.save_project(Some(dir.join("song"))).unwrap();
    for name in names {
        live.name_version(name).unwrap();
    }
    harness
}

fn versions(harness: &Harness<'static, SounderApp>) -> Vec<Version> {
    controller(harness).versions(None).unwrap()
}

/// Open the window from the File menu and wait for its list.
fn open_versions(harness: &mut Harness<'static, SounderApp>, reason: &str) {
    click_exact(harness, "File");
    frames(harness, 3);
    click_label(harness, "Versions…");
    wait_for(harness, "the list", |h| !rows(h, reason).is_empty());
}

/// Give the labels of the rows with the reason `reason`.
fn rows(harness: &Harness<'static, SounderApp>, reason: &str) -> Vec<String> {
    let mut rows = labels_with(harness, "");
    rows.retain(|label| label.ends_with(&format!(", {reason}")));
    rows
}

/// Click the first row with the reason `reason` and wait for its facts.
fn select(harness: &mut Harness<'static, SounderApp>, reason: &str) {
    let row = rows(harness, reason).remove(0);
    let at = rects_of(harness, &row)[0].center();
    click_at(harness, at, Modifiers::NONE);
    wait_for(harness, "the facts", |h| shows_text(h, "The version is"));
}

#[test]
fn the_window_keeps_names_and_deletes_versions() {
    let dir = TestDir::new("window-versions");
    let mut harness = song_window(&dir, &["first"]);
    open_versions(&mut harness, "By hand");
    // "Keep a version now" needs a name.
    click_exact(&mut harness, "Keep a version now");
    frames(&mut harness, 2);
    assert_eq!(versions(&harness).len(), 2);
    let field = rects_of(&harness, "Keep a version now")[0];
    let field = field.left_center() - egui::vec2(60.0, 0.0);
    click_at(&mut harness, field, Modifiers::NONE);
    type_text(&mut harness, "before the mix");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Keep a version now");
    wait_for(&mut harness, "the new row", |h| {
        rows(h, "By hand").len() == 2
    });
    assert_eq!(versions(&harness)[0].name(), "before the mix");

    // An empty name takes the name of the selected version away.
    select(&mut harness, "By hand");
    let field = rects_of(&harness, "Set the name")[0].left_center() - egui::vec2(60.0, 0.0);
    click_at(&mut harness, field, Modifiers::NONE);
    press_key(&mut harness, Key::A, Modifiers::COMMAND);
    press_key(&mut harness, Key::Backspace, Modifiers::NONE);
    click_exact(&mut harness, "Set the name");
    frames(&mut harness, 3);
    let gone = versions(&harness)[0].clone();
    assert_eq!(gone.name(), "");

    // The delete asks, "Cancel" keeps the version.
    for (answer, count) in [("Cancel", 3), ("Delete the version", 2)] {
        click_exact(&mut harness, "Delete…");
        frames(&mut harness, 3);
        assert!(shows_text(&harness, "Delete the version?"));
        click_exact(&mut harness, answer);
        frames(&mut harness, 3);
        assert_eq!(versions(&harness).len(), count);
    }
    assert!(!gone.path.exists());

    click_exact(&mut harness, "Empty…");
    frames(&mut harness, 3);
    click_exact(&mut harness, "Delete all versions");
    wait_for(&mut harness, "the empty list", |h| {
        shows_text(h, "No versions yet")
    });
    assert!(versions(&harness).is_empty());
    // A click into the window gives it the Escape key.
    click_exact(&mut harness, "This project");
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!harness.state().file.versions.open);
}

/// 1000 versions of some projects: the window draws only the rows that show, each frame is
/// fast, and all controls stay in the window at each interface size.
#[test]
fn a_thousand_versions_fit_in_the_window() {
    let dir = TestDir::new("window-thousand");
    let mut harness = song_window(&dir, &[]);
    let archive = Archive::new(dir.join("archive"));
    let id = sounder_model::project_file::ProjectId::new(5);
    let long = "A long name of a project that does not fit into its column of the list";
    for index in 0..1_000_u64 {
        let facts = Facts {
            time: unix_now() - 3_600 - index * 7_000,
            reason: Reason::Timer,
            unsaved: false,
            name: (index % 5 == 0).then(|| long.to_owned()),
            project: long.to_owned(),
            file: None,
            tracks: 100,
            tempo: 174.0,
        };
        archive.write(id, &facts, "x").unwrap();
    }
    open_versions(&mut harness, "Save");
    assert!(
        rows(&harness, "While you work").is_empty(),
        "another project"
    );
    click_exact(&mut harness, "All projects");
    wait_for(&mut harness, "the rows", |h| {
        !rows(h, "While you work").is_empty()
    });
    let shown = rows(&harness, "While you work").len();
    assert!((8..=20).contains(&shown), "{shown} rows");
    let start = std::time::Instant::now();
    frames(&mut harness, 20);
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());

    let buttons = [
        "Open as copy",
        "Delete…",
        "Empty…",
        "Open the folder",
        "Keep a version now",
    ];
    for zoom in [1.0, 1.25] {
        scale_interface(&mut harness, zoom);
        frames(&mut harness, 4);
        let screen = harness.ctx.content_rect();
        for button in buttons {
            let rect = rects_of(&harness, button)[0];
            assert!(
                screen.contains_rect(rect),
                "{button} at {zoom}: {rect:?} in {screen:?}"
            );
        }
    }
    // A selection moves no control.
    let before = buttons.map(|button| rects_of(&harness, button)[0]);
    let row = rows(&harness, "While you work").remove(3);
    let at = rects_of(&harness, &row)[0].center();
    click_at(&mut harness, at, Modifiers::NONE);
    // The text "x" is no project.
    let error = format!("The version {}", dir.join("archive").display());
    wait_for(&mut harness, "the error", |h| shows_text(h, &error));
    assert_eq!(buttons.map(|button| rects_of(&harness, button)[0]), before);
}

/// A damaged project file: the message offers the newest good version, and it opens.
#[test]
fn a_damaged_project_opens_its_newest_good_version() {
    let dir = TestDir::new("window-damaged");
    let mut harness = song_window(&dir, &[]);
    let live = controller_mut(&mut harness);
    let tracks = live.project().tracks().len();
    let path = live.project_path().unwrap().to_owned();
    live.new_project();
    std::fs::write(&path, "cut").unwrap();
    assert!(live.open_project(&path).is_err());
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "The project does not open"));
    assert!(shows_text(&harness, "The newest good version is of"));
    click_exact(&mut harness, "Open the version as copy");
    frames(&mut harness, 3);
    let live = controller_mut(&mut harness);
    assert_eq!(
        (live.project().tracks().len(), live.project_path()),
        (tracks, None)
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "cut");

    // "Show all versions" opens the window with all projects.
    live.add_track(NewTrack::Audio, None).unwrap();
    assert!(live.open_project(&path).is_err());
    frames(&mut harness, 3);
    click_exact(&mut harness, "Show all versions");
    wait_for(&mut harness, "the list", |h| !rows(h, "Save").is_empty());
    assert!(harness.state().file.versions.open);
}

/// An agent sees the window, but its clicks change nothing in the archive.
#[test]
fn an_agent_cannot_delete_versions_in_the_window() {
    let dir = TestDir::new("window-agent");
    let mut harness = song_window(&dir, &["mine"]);
    open_versions(&mut harness, "By hand");
    select(&mut harness, "By hand");
    for button in ["Delete…", "Empty…", "Set the name", "All projects"] {
        let answer = {
            let args = serde_json::json!({ "target": { "label": button } });
            agent_call(&mut harness, "ui_click", args)
        };
        assert!(matches!(answer, Answer::Error(_)), "{button}: {answer:?}");
    }
    assert!(!shows_text(&harness, "Delete the version?"));
    assert!(!shows_text(&harness, "Empty the archive?"));
    assert_eq!(versions(&harness).len(), 2);
}
