//! Window tests of phase 240: the check for a new version. The answers come from the tests.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::settings::Tab;
use super::settings_tabs::{open_tab, test_dir};
use super::*;
use crate::gui::updates::{Ask, UpdatesUi};
use crate::settings::{Settings, Theme};
use crate::updates::{Release, UpdateChoices, Version, today};

const QUESTION: &str = "Check for a new version of Sounder";
const LINE: &str = "Version 999.0.1 is available";

/// Give a release with the version `text`.
fn release(text: &str) -> Release {
    Release {
        version: Version::parse(text).unwrap(),
        notes: "# Changes\n\n- [A link](https://example.com) stays text".into(),
    }
}

/// Give a request with the answer `answer`, and the number of its calls.
fn asks(answer: Result<Release, String>) -> (Ask, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let ask: Ask = Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        answer.clone()
    });
    (ask, calls)
}

/// Open the window with the choices `choices`, the settings file `file` and the request `ask`.
fn start(
    choices: UpdateChoices,
    file: Option<&Path>,
    ask: Option<Ask>,
) -> Harness<'static, SounderApp> {
    let mut harness = window_with(|s| s.updates = choices);
    let app = harness.state_mut();
    app.settings = SettingsUi::new(app.settings.saved().clone(), file.map(Path::to_owned));
    app.updates = UpdatesUi::new(ask);
    frames(&mut harness, 3);
    harness
}

/// Give the window of a picture an answer with version 9.9.0. With `check`, the check runs.
pub(super) fn offer_new_version(harness: &mut Harness<'static, SounderApp>, check: bool) {
    let app = harness.state_mut();
    app.update_settings(|s| s.updates.allowed = Some(check));
    app.updates = UpdatesUi::new(Some(asks(Ok(release("9.9.0"))).0));
}

/// The choices of a user who said yes, with the last check on an old day.
fn allowed() -> UpdateChoices {
    UpdateChoices {
        allowed: Some(true),
        ..UpdateChoices::default()
    }
}

fn choices(harness: &Harness<'static, SounderApp>) -> UpdateChoices {
    harness.state().settings.saved().updates.clone()
}

/// Press Space, and tell if the engine gets a launch.
fn space_plays(harness: &mut Harness<'static, SounderApp>) -> bool {
    controller_mut(harness).sent.clear();
    press_key(harness, Key::Space, Modifiers::NONE);
    let sent = &controller(harness).sent;
    sent.iter().any(|text| text.starts_with("LaunchScene"))
}

/// Click at `at`, and give the web page that the click opens.
fn page_of_click(harness: &mut Harness<'static, SounderApp>, at: Pos2) -> Option<String> {
    let mut page = None;
    for events in ui_driver::click_events(at, PointerButton::Primary, Modifiers::NONE, 1) {
        harness.input_mut().events.extend(events);
        frames(harness, 1);
        for command in &harness.output().platform_output.commands {
            if let egui::OutputCommand::OpenUrl(open) = command {
                page = Some(open.url.clone());
            }
        }
    }
    page
}

/// Run some frames with time for a thread.
fn settle(harness: &mut Harness<'static, SounderApp>) {
    for _ in 0..10 {
        frames(harness, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn no_request_goes_out_before_a_yes_and_the_answer_stays() {
    for (button, allowed, count) in [("No", false, 0), ("Yes", true, 1)] {
        let dir = test_dir("updates-question");
        let file = dir.join("settings.ron");
        let (ask, calls) = asks(Ok(release("999.0.1")));
        let mut harness = start(UpdateChoices::default(), Some(&file), Some(ask.clone()));
        settle(&mut harness);
        assert!(shows_text(&harness, QUESTION));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "no answer, no request");

        click_exact(&mut harness, button);
        settle(&mut harness);
        assert!(!shows_text(&harness, QUESTION));
        assert_eq!(calls.load(Ordering::SeqCst), count);
        assert_eq!(shows_text(&harness, LINE), allowed);
        let saved = Settings::load(&file).unwrap().updates;
        assert_eq!(saved.allowed, Some(allowed));

        // The next start on the same day: no question and no request.
        let mut harness = start(saved, Some(&file), Some(ask));
        settle(&mut harness);
        assert!(!shows_text(&harness, QUESTION));
        assert_eq!(calls.load(Ordering::SeqCst), count);
    }
}

#[test]
fn the_question_moves_no_control_and_takes_no_keys() {
    let mut without = start(UpdateChoices::default(), None, None);
    let (ask, _) = asks(Ok(release("999.0.1")));
    let mut with = start(UpdateChoices::default(), None, Some(ask));
    settle(&mut without);
    settle(&mut with);
    assert!(!shows_text(&without, QUESTION), "no request, no question");
    let shown = controls(&with);
    for control in controls(&without) {
        assert!(shown.contains(&control), "{control:?} moved");
    }
    assert!(space_plays(&mut with));
    assert!(shows_text(&with, QUESTION));
}

#[test]
fn a_new_version_shows_a_line_with_its_text_and_its_page() {
    let (ask, _) = asks(Ok(release("999.0.1")));
    let mut harness = start(allowed(), None, Some(ask));
    wait_for(&mut harness, "the line", |h| shows_text(h, LINE));
    assert_eq!(choices(&harness).last_day, today());

    let line = rects_of(&harness, "Open the download page")[0];
    assert_eq!(
        page_of_click(&mut harness, line.center()).as_deref(),
        Some("https://github.com/love2kick/sounder/releases/tag/v999.0.1")
    );

    let near = rects_of(&harness, "What's new")[0].center();
    click_at(&mut harness, near, Modifiers::NONE);
    frames(&mut harness, 3);
    // The text of the release makes no link.
    assert!(shows_text(
        &harness,
        "# Changes\n\n- [A link](https://example.com)"
    ));
    assert!(harness.state().updates.notes_open);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(!harness.state().updates.notes_open);

    let close = nearest_rect(&harness, "×", line.right_center()).center();
    click_at(&mut harness, close, Modifiers::NONE);
    assert!(!shows_text(&harness, LINE));
    assert_eq!(choices(&harness).skipped, "", "closed, not skipped");
}

#[test]
fn a_skipped_version_shows_no_line_but_the_next_one_does() {
    let (ask, _) = asks(Ok(release("999.0.1")));
    let mut harness = start(allowed(), None, Some(ask.clone()));
    wait_for(&mut harness, "the line", |h| shows_text(h, LINE));
    click_exact(&mut harness, "Skip this version");
    assert!(!shows_text(&harness, LINE));
    let mut skipped = choices(&harness);
    assert_eq!(skipped.skipped, "999.0.1");

    skipped.last_day -= 1;
    let mut harness = start(skipped.clone(), None, Some(ask));
    settle(&mut harness);
    assert_eq!(choices(&harness).last_day, today(), "the check ran");
    assert!(!shows_text(&harness, "Version 999"));

    let (ask, _) = asks(Ok(release("999.0.1.1")));
    let mut harness = start(skipped, None, Some(ask));
    wait_for(&mut harness, "the next version", |h| {
        shows_text(h, "Version 999.0.1.1 is available")
    });
}

#[test]
fn a_check_of_the_start_without_a_network_says_nothing() {
    let (ask, calls) = asks(Err("No connection to GitHub.".into()));
    let mut harness = start(allowed(), None, Some(ask));
    settle(&mut harness);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!shows_text(&harness, "No connection"));
    press_key(&mut harness, Key::F1, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!shows_text(&harness, "No connection"));
}

#[test]
fn check_now_tells_each_result() {
    let old = release("0.0.1");
    for (answer, text) in [
        (
            Err("No connection to GitHub.".to_owned()),
            "No connection to GitHub.",
        ),
        (Ok(old), "Sounder "),
        (Ok(release("999.0.1")), LINE),
    ] {
        let (ask, calls) = asks(answer);
        // "Check now" works also after a "No", and for a skipped version.
        let no = UpdateChoices {
            allowed: Some(false),
            skipped: "999.0.1".into(),
            ..UpdateChoices::default()
        };
        let mut harness = start(no, None, Some(ask));
        press_key(&mut harness, Key::F1, Modifiers::NONE);
        frames(&mut harness, 3);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let before = rects_of(&harness, "Check now")[0];
        click_at(&mut harness, before.center(), Modifiers::NONE);
        wait_for(&mut harness, text, |h| {
            texts_in(h, before.translate(Vec2::new(before.width(), 0.0)))
                .iter()
                .any(|(shown, _)| shown.starts_with(text) && !shown.starts_with("Checking"))
        });
        assert_eq!(
            rects_of(&harness, "Check now")[0],
            before,
            "the button stays"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(choices(&harness).allowed, Some(false));
    }
}

/// Phase 255: the Help menu asks only after the click, and the Help window shows the answer.
#[test]
fn the_help_menu_checks_for_a_version_and_opens_the_guide() {
    let (ask, calls) = asks(Err("No connection to GitHub.".into()));
    let no = UpdateChoices {
        allowed: Some(false),
        ..UpdateChoices::default()
    };
    let mut harness = start(no, None, Some(ask));
    shortcut_sheet::open_menu(&mut harness);
    let guide = rects_of(&harness, "User guide")[0].center();
    let page = page_of_click(&mut harness, guide).expect("a page opens");
    let version = env!("CARGO_PKG_VERSION");
    assert!(page.ends_with(&format!("/blob/v{version}/docs/user-guide.md")));

    shortcut_sheet::open_menu(&mut harness);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    click_exact(&mut harness, "Check for a new version");
    wait_for(&mut harness, "the answer", |h| {
        shows_text(h, "No connection to GitHub.")
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(harness.state().help.open);
    assert_eq!(choices(&harness).allowed, Some(false));
}

#[test]
fn a_slow_check_does_not_stop_the_window() {
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    let ask: Ask = Arc::new(move || {
        let _ = wait.lock().unwrap().recv();
        Ok(release("999.0.1"))
    });
    let mut harness = start(allowed(), None, Some(ask));
    assert!(space_plays(&mut harness));
    assert!(!shows_text(&harness, LINE));
    go.send(()).unwrap();
    wait_for(&mut harness, "the line", |h| shows_text(h, LINE));
}

#[test]
fn the_switch_in_the_settings_changes_the_answer() {
    let (ask, calls) = asks(Ok(release("999.0.1")));
    let mut harness = start(UpdateChoices::default(), None, Some(ask));
    open_tab(&mut harness, Tab::General);
    let switch = "Check for a new version at the start";
    click_exact(&mut harness, switch);
    settle(&mut harness);
    assert_eq!(choices(&harness).allowed, Some(true));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!shows_text(&harness, QUESTION), "the switch is an answer");
    click_exact(&mut harness, "Defaults");
    settle(&mut harness);
    assert_eq!(choices(&harness).allowed, Some(false));
    assert!(!shows_text(&harness, QUESTION));
}

#[test]
fn an_agent_cannot_answer_the_question() {
    let (ask, calls) = asks(Ok(release("999.0.1")));
    let mut harness = start(UpdateChoices::default(), None, Some(ask));
    let yes = rects_of(&harness, "Yes")[0].center();
    let answer = agent_call(
        &mut harness,
        "ui_click",
        serde_json::json!({"x": yes.x, "y": yes.y}),
    );
    assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
    settle(&mut harness);
    assert_eq!(choices(&harness).allowed, None);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn the_question_and_the_line_fit_in_a_small_window_in_each_theme() {
    for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
        for (choices, last) in [(UpdateChoices::default(), "No"), (allowed(), "×")] {
            let (ask, _) = asks(Ok(release("999.0.1")));
            let mut harness = start(choices, None, Some(ask));
            harness.state_mut().update_settings(|s| s.theme = theme);
            settings::apply_look(&harness.ctx, harness.state().settings.saved());
            // A screen of 1366 × 768 pixels at an interface size of 125 %.
            harness.set_size(Vec2::new(1093.0, 614.0));
            settle(&mut harness);
            let area = egui::Id::unique("updates");
            let area = harness.ctx.memory(|m| m.area_rect(area)).unwrap();
            let (view, detail) = harness.state().layout_rects;
            let room = Rect::from_min_max(view.min, Pos2::new(1093.0, detail.top()));
            assert!(room.contains_rect(area), "{area:?} in {room:?}");
            assert!(
                rects_of(&harness, last)
                    .iter()
                    .any(|r| area.contains_rect(*r)),
                "{last} is in the line"
            );
        }
    }
}
