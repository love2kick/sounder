//! Window tests of the hot-swap of a sample (phase 192): the walk through the browser
//! tries each file on a drum pad or in the Sampler, Enter keeps it, Esc goes back.

use std::path::PathBuf;

use sounder_engine::ChannelTarget;
use sounder_test_dir::TestDir;

use super::browser_walk::{click_row, hits, list, marks, row, row_name, starts};
use super::mixer::Window;
use super::*;
use crate::controller::{InstrumentChoice, NewTrack};
use crate::settings::Settings;

/// The files of one test. The folder goes away at the end, also after a panic.
pub(super) struct Files {
    name: &'static str,
    dir: TestDir,
}

impl Files {
    pub(super) fn path(&self, n: usize) -> PathBuf {
        self.dir.join(row_name(self.name, n) + ".wav")
    }
}

/// Open a window with a track of `kind` whose first sample is the first of four files.
/// The browser lists the files, and "Preview" is on. The files come first:
/// the window ends before them.
pub(super) fn swap_window(
    name: &'static str,
    kind: InstrumentKind,
    change: impl FnOnce(&mut Settings),
) -> (Files, Window, TrackId) {
    let files = Files {
        name,
        dir: hits(name, 4),
    };
    let dir = files.dir.to_path_buf();
    let mut harness = window_with(move |saved| {
        saved.user_folders = vec![dir];
        saved.browser_search = format!("{name}_hit");
        saved.browser_preview = true;
        change(saved);
    });
    let choice = InstrumentChoice::Builtin(kind);
    let c = controller_mut(&mut harness);
    let track = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
    c.load_sample(track, 0, files.path(0)).unwrap();
    assert!(c.wait_for_imports(WAIT_TIME));
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Track(track));
    wait_for(&mut harness, "the rows", |h| {
        row(h, &row_name(name, 3)).is_some()
    });
    frames(&mut harness, 2);
    (files, harness, track)
}

/// Click the button "⇄" next to the name of the pad in its editor.
pub(super) fn click_swap(harness: &mut Window) {
    let panel = pad_editor::panel(harness);
    let mut titles = texts_in(harness, panel).into_iter();
    let title = titles.rfind(|(t, _)| t.starts_with("Pad 1 · "));
    let title = title.expect("the name of the pad").1;
    let swap = rects_of(harness, "⇄").into_iter();
    let swap = swap.filter(|r| (r.center().y - title.center().y).abs() < 8.0);
    let at = swap.min_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
    assert!(at.left() > title.right() - 1.0);
    click_at(harness, at.center(), Modifiers::NONE);
    frames(harness, 3);
}

fn text(harness: &Window) -> String {
    controller(harness).project_file_text()
}

/// The number of the tried file, or `None`.
pub(super) fn tried(harness: &Window, files: &Files) -> Option<usize> {
    let name = &controller(harness).trying()?.request().name;
    (0..4).find(|&n| *name == row_name(files.name, n))
}

pub(super) fn wait_try(harness: &mut Window, files: &Files, n: usize) {
    wait_for(harness, "the try", |h| tried(h, files) == Some(n));
    frames(harness, 2);
}

pub(super) fn key(harness: &mut Window, key: Key) {
    press_key(harness, key, Modifiers::NONE);
    frames(harness, 2);
}

/// Tell if the browser has a text that starts with `prefix`.
pub(super) fn tells(harness: &Window, prefix: &str) -> bool {
    let texts = texts_in(harness, list(harness));
    texts.iter().any(|(t, _)| t.starts_with(prefix))
}

/// Acceptance test 3: the pad menu, Down, Down, Enter or Esc.
#[test]
fn the_pad_menu_down_and_enter_keep_a_sample_and_esc_goes_back() {
    let (files, mut harness, track) = swap_window("swapmenu", InstrumentKind::Drums, |_| {});
    let (before, depth) = (text(&harness), controller(&harness).history_depth());
    let place = format!("pad 1 of {track} ");
    let swap = |harness: &mut Window| {
        let pad = drums::pad_rect(&harness.ctx, track, 0).unwrap().center();
        let menu = ui_driver::click_events(pad, PointerButton::Secondary, Modifiers::NONE, 1);
        play(harness, menu);
        frames(harness, 2);
        click_exact(harness, "Hot-swap sample");
        frames(harness, 3);
        assert!(tells(harness, &format!("Hot-swap: {place}")));
        assert!(tells(harness, "Up, Down: try"));
    };
    // The walk starts at the sample of the pad.
    swap(&mut harness);
    for n in 1..3 {
        key(&mut harness, Key::ArrowDown);
        wait_try(&mut harness, &files, n);
        assert!(tells(
            &harness,
            &format!("Trying {} on {place}", row_name("swapmenu", n))
        ));
        let louder = [
            "14.8 dB louder than swapmenu",
            "20.0 dB louder than swapmenu",
        ];
        assert!(tells(&harness, louder[n - 1]));
        assert_eq!(marks(&harness).len(), n);
        assert_eq!(controller(&harness).history_depth(), depth);
    }
    assert_eq!(starts(&harness), 0, "no preview over the try");
    // Esc: the old file, and the hot-swap stays for another walk.
    key(&mut harness, Key::Escape);
    assert_eq!(text(&harness), before);
    assert!(controller(&harness).trying().is_none());
    assert!(tells(&harness, "Hot-swap: ") && !tells(&harness, "Trying "));
    // The second Esc ends the hot-swap, the third one gives the keys back.
    key(&mut harness, Key::Escape);
    assert!(!tells(&harness, "Hot-swap: "));
    assert!(harness.state().browser.takes_keys());
    key(&mut harness, Key::Escape);
    assert!(!harness.state().browser.takes_keys());

    // The walk goes on at the selected row.
    swap(&mut harness);
    key(&mut harness, Key::ArrowDown);
    wait_try(&mut harness, &files, 3);
    key(&mut harness, Key::Enter);
    let c = controller(&harness);
    assert!(c.trying().is_none());
    assert_eq!(c.sample_file(track, 0), Some(files.path(3).as_path()));
    assert_eq!(c.history_depth(), depth + 1);
    assert!(!tells(&harness, "Hot-swap: ") && !tells(&harness, "Trying "));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(text(&harness), before);
}

/// Acceptance test 4: the transport goes on during the tries, from the button "⇄".
#[test]
fn the_transport_goes_on_during_the_tries() {
    let (files, mut harness, _) = swap_window("swapplay", InstrumentKind::Drums, |_| {});
    click_swap(&mut harness);
    let c = controller_mut(&mut harness);
    c.report_source_for_tests(sounder_engine::Source::Arrangement, true, 960.0);
    c.sent.clear();
    for n in 1..4 {
        key(&mut harness, Key::ArrowDown);
        wait_try(&mut harness, &files, n);
    }
    key(&mut harness, Key::Escape);
    let sent = &controller(&harness).sent;
    let transport = [
        "Play",
        "Stop",
        "Locate",
        "Seek",
        "TrackNote",
        "PadNote",
        "Preview(Some",
    ];
    let found = sent
        .iter()
        .find(|s| transport.iter().any(|t| s.starts_with(t)));
    assert_eq!(found, None);
    assert!(controller(&harness).settings().playing);
}

/// Without "Preview" only Space tries a row. The buttons do the same as the keys, and
/// "Cancel" ends all.
#[test]
fn space_and_the_buttons_try_keep_and_go_back() {
    let (files, mut harness, track) = swap_window("swapspace", InstrumentKind::Sampler, |s| {
        s.browser_preview = false
    });
    let before = text(&harness);
    let swap = |harness: &mut Window| {
        // The button is in the title bar of the instrument.
        let panel = pad_editor::panel(harness);
        let swaps = rects_of(harness, "⇄").into_iter();
        let at = swaps.filter(|r| panel.contains(r.center()));
        let at = at.min_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
        click_at(harness, at.center(), Modifiers::NONE);
        frames(harness, 3);
    };
    swap(&mut harness);
    assert!(tells(&harness, "Hot-swap: Sampler") && tells(&harness, "Space: try"));
    key(&mut harness, Key::ArrowDown);
    frames(&mut harness, 20);
    assert!(controller(&harness).trying().is_none());
    key(&mut harness, Key::Space);
    wait_try(&mut harness, &files, 1);
    assert!(tells(
        &harness,
        "Trying swapspace_hit_00001 on the Sampler of"
    ));
    click_exact(&mut harness, "Back");
    frames(&mut harness, 2);
    assert_eq!(text(&harness), before);
    assert!(tells(&harness, "Hot-swap: Sampler"));
    key(&mut harness, Key::Space);
    wait_try(&mut harness, &files, 1);
    click_exact(&mut harness, "Cancel");
    frames(&mut harness, 2);
    assert_eq!(text(&harness), before);
    assert!(!tells(&harness, "Hot-swap: "));
    swap(&mut harness);
    key(&mut harness, Key::Space);
    wait_try(&mut harness, &files, 1);
    click_exact(&mut harness, "Keep");
    frames(&mut harness, 2);
    let file = controller(&harness).sample_file(track, 0);
    assert_eq!(file, Some(files.path(1).as_path()));
    assert!(!tells(&harness, "Hot-swap: "));
}

/// A held key loads only the last row. A file without a sound tells why, and the
/// last tried sample stays. Another project ends the hot-swap.
#[test]
fn a_held_key_a_bad_file_and_another_project() {
    let (files, mut harness, track) = swap_window("swapbad", InstrumentKind::Drums, |_| {});
    std::fs::write(files.path(3), "no audio").unwrap();
    click_swap(&mut harness);
    let presses = (0..2).flat_map(|_| ui_driver::key_events(Key::ArrowDown, Modifiers::NONE));
    play(&mut harness, VecDeque::from([presses.flatten().collect()]));
    wait_try(&mut harness, &files, 2);
    assert_eq!(marks(&harness).len(), 1);
    key(&mut harness, Key::ArrowDown);
    wait_for(&mut harness, "the reason", |h| tells(h, "Cannot load"));
    assert_eq!(tried(&harness, &files), Some(2));
    let toast = harness.state().toasts.shown().is_none();
    assert!(toast, "the reason is only in the browser");
    // Another selected track leaves the hot-swap and the try.
    harness.state_mut().selection.put_track(Some(TrackId(1)));
    frames(&mut harness, 3);
    assert!(tells(&harness, "Hot-swap: pad 1"));
    assert_eq!(tried(&harness, &files), Some(2));
    assert_eq!(
        controller(&harness).sample_file(track, 0),
        Some(files.path(2).as_path())
    );
    controller_mut(&mut harness).new_project();
    frames(&mut harness, 3);
    assert!(!tells(&harness, "Hot-swap: ") && !tells(&harness, "Trying "));
}

/// A double-click on a row is one undo step and ends the hot-swap.
#[test]
fn a_double_click_keeps_the_row_in_one_step() {
    let (files, mut harness, track) = swap_window("swapdouble", InstrumentKind::Drums, |_| {});
    let depth = controller(&harness).history_depth();
    click_swap(&mut harness);
    click_row(&mut harness, &row_name("swapdouble", 1));
    wait_try(&mut harness, &files, 1);
    frames(&mut harness, 5);
    for n in [1, 2] {
        // A row that the person hears, then a row that is new.
        let at = row(&harness, &row_name("swapdouble", n)).unwrap().center();
        space::double_click(&mut harness, at);
        wait_for(&mut harness, "the file", |h| {
            let c = controller(h);
            c.trying().is_none() && c.sample_file(track, 0) == Some(files.path(n).as_path())
        });
        frames(&mut harness, 5);
        assert_eq!(controller(&harness).history_depth(), depth + n);
        assert!(!tells(&harness, "Hot-swap: ") && !tells(&harness, "Trying "));
        click_swap(&mut harness);
    }
}

/// The strict grid: a try moves no control of the pad editor, and no text is over
/// another one in the browser, in all themes and at 125 %.
#[test]
fn a_try_moves_no_control() {
    for zoom in [1.0, 1.25] {
        let (files, mut harness, track) = swap_window("swapgrid", InstrumentKind::Drums, |s| {
            s.zoom = zoom;
        });
        let panel = pad_editor::panel(&harness);
        click_swap(&mut harness);
        wait_for(&mut harness, "the picture", |h| {
            controller(h).pad_picture_ready(track, 0)
        });
        frames(&mut harness, 2);
        let controls = control_rects(&harness, panel);
        key(&mut harness, Key::ArrowDown);
        wait_try(&mut harness, &files, 1);
        assert_same_rects(&harness, panel, &controls, "a try");
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            settings::apply_theme(&harness.ctx, theme);
            frames(&mut harness, 2);
            let texts = texts_in(&harness, list(&harness));
            let in_box = texts.iter().filter(|(t, _)| {
                ["Trying", "Keep", "Back", "Enter:"]
                    .iter()
                    .any(|p| t.starts_with(p))
                    || t.contains(" dB ")
            });
            assert!(in_box.count() >= 4, "{texts:?}");
            assert_eq!(overlaps(&texts), [], "{theme:?} {zoom}");
        }
    }
}
