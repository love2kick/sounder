//! Window tests of the repeats of a clip in its line (phase 233): the ways of a sample into a
//! slot, the button on the slot, the menu and the selected slots.

use super::cells::{cell, cell_texts, cells_window, menu, put_clip};
use super::*;
use sounder_model::ClipRepeat;

/// A demo sample in the folder of the program.
fn sample(name: &str) -> PathBuf {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    root.join("demo/audio").join(name)
}

/// A file that the user drags from the file manager.
#[derive(Debug)]
struct ManagerFile(PathBuf);

impl egui::DroppedFile for ManagerFile {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Drop a file of the file manager on a slot and wait for the clip.
fn drop_file(
    harness: &mut Harness<'static, SounderApp>,
    name: &str,
    (track, row): (TrackId, usize),
) {
    let at = cell(harness, track, row).center();
    hover(harness, at);
    let file = std::sync::Arc::new(ManagerFile(sample(name)));
    harness.input_mut().dropped_files.push(file);
    frames(harness, 2);
    wait_for(harness, "the clip", |h| {
        controller(h).project().slot(track, row).is_some()
    });
    frames(harness, 2);
}

fn repeat(harness: &Harness<'static, SounderApp>, track: TrackId, row: usize) -> ClipRepeat {
    let slot = controller(harness).project().slot(track, row);
    slot.expect("a clip").repeat()
}

/// Give the rectangle of the button on a slot. Its text is "Repeat: …".
fn button(harness: &Harness<'static, SounderApp>, track: TrackId, row: usize) -> Rect {
    let at = cell(harness, track, row);
    let buttons = labels_with(harness, "Repeat: ").into_iter();
    let mut buttons = buttons.flat_map(|label| rects_of(harness, &label));
    buttons
        .find(|rect| at.contains(rect.center()))
        .expect("the button")
}

fn click_button(harness: &mut Harness<'static, SounderApp>, track: TrackId, row: usize) {
    let to = button(harness, track, row).center();
    click_at(harness, to, Modifiers::NONE);
    frames(harness, 2);
}

/// Each way of a sample into a slot gives a clip that fills its line.
#[test]
fn each_new_sample_in_a_slot_fills_its_line() {
    let (mut harness, [_, _, audio]) = cells_window();
    for (row, name) in ["drums/kick.wav", "drums_main_120.wav"].iter().enumerate() {
        drop_file(&mut harness, name, (audio, row));
        assert_eq!(repeat(&harness, audio, row), ClipRepeat::Fill, "{name}");
    }
    // From the browser, by a drag.
    let from = sample_row(&mut harness, "vocal_word_up");
    let to = cell(&harness, audio, 2).center();
    drag(&mut harness, from, to);
    wait_for(&mut harness, "the clip", |h| {
        controller(h).project().slot(audio, 2).is_some()
    });
    assert_eq!(repeat(&harness, audio, 2), ClipRepeat::Fill);
    // "Load another file…" and "+ file…" end in the same action.
    let ctx = harness.ctx.clone();
    let mut actions = Vec::new();
    let state = harness.state_mut();
    let mut live = state.controller.take().expect("the window runs");
    let files = Some(vec![sample("drums/crash.wav")]);
    let target = DialogTarget::Slot(audio, 0);
    state.dialog_done(&ctx, &mut live, (files, target), &mut actions);
    state.controller = Some(live);
    assert!(
        matches!(&actions[..], [Action::LoadSlot(_, track, 0)] if *track == audio),
        "{actions:?}"
    );
}

/// One click on the button of a slot changes between "repeats" and "one time". The slot tells
/// which one it is, launches nothing, stays closed, and nothing moves. One undo step for each click.
#[test]
fn one_click_on_the_slot_changes_the_repeat() {
    for (theme, scale) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.25),
    ] {
        let (mut harness, [_, synth, audio]) = cells_window();
        settings::apply_theme(&harness.ctx, theme);
        harness.ctx.set_zoom_factor(scale);
        put_clip(controller_mut(&mut harness), synth, 0);
        frames(&mut harness, 3);
        drop_file(&mut harness, "vocal_word_up.wav", (audio, 0));
        controller_mut(&mut harness)
            .set_scene_bars(0, Some(4))
            .unwrap();
        frames(&mut harness, 2);
        let place = |h: &Harness<'static, SounderApp>| {
            [synth, audio].map(|t| (cell(h, t, 0), button(h, t, 0)))
        };
        let before = place(&harness);
        let texts = |h: &Harness<'static, SounderApp>, track| cell_texts(h, cell(h, track, 0));
        assert!(texts(&harness, audio).contains(&"1 bar ×4".to_owned()));
        controller_mut(&mut harness).sent.clear();
        for (track, on) in [(audio, ClipRepeat::Fill), (synth, ClipRepeat::Loop)] {
            assert_eq!(repeat(&harness, track, 0), on);
            click_button(&mut harness, track, 0);
            assert_eq!(repeat(&harness, track, 0), ClipRepeat::Once);
            assert!(
                texts(&harness, track)
                    .iter()
                    .any(|t| t.contains("once") || t.contains('…'))
            );
            click_button(&mut harness, track, 0);
            assert_eq!(repeat(&harness, track, 0), on);
            press_key(&mut harness, Key::Z, Modifiers::COMMAND);
            frames(&mut harness, 2);
            assert_eq!(repeat(&harness, track, 0), ClipRepeat::Once, "one step");
        }
        assert_eq!(place(&harness), before, "nothing moves, scale {scale}");
        let sent = controller(&harness).sent.join("\n");
        assert!(!sent.contains("PressSlot"), "{sent}");
    }
}

/// The menu has all choices. The button then shows the number, and its text tells the choice.
#[test]
fn the_menu_sets_a_number_of_times() {
    let (mut harness, [_, _, audio]) = cells_window();
    drop_file(&mut harness, "vocal_word_up.wav", (audio, 0));
    for (item, choice) in [
        ("×3", ClipRepeat::Times(3)),
        ("Own length, until a stop", ClipRepeat::Loop),
        ("One time after a launch", ClipRepeat::Once),
        ("Fill the line", ClipRepeat::Fill),
        ("×1", ClipRepeat::Times(1)),
    ] {
        menu(&mut harness, (audio, 0), &["Loop", item]);
        assert_eq!(repeat(&harness, audio, 0), choice, "{item}");
    }
    let at = cell(&harness, audio, 0);
    assert!(cell_texts(&harness, at).contains(&"×1".to_owned()));
    assert!(!labels_with(&harness, "Repeat: Plays one time in each pass").is_empty());
}

/// The button and the menu of a selected slot change all selected slots, in one undo step. The
/// selection stays.
#[test]
fn the_selected_slots_change_together() {
    let (mut harness, [_, synth, audio]) = cells_window();
    for row in 0..2 {
        put_clip(controller_mut(&mut harness), synth, row);
        frames(&mut harness, 2);
        drop_file(&mut harness, "vocal_word_up.wav", (audio, row));
    }
    let all = |h: &Harness<'static, SounderApp>| {
        [(synth, 0), (synth, 1), (audio, 0), (audio, 1)].map(|(t, row)| repeat(h, t, row))
    };
    let old = all(&harness);
    let first = cell(&harness, synth, 0).center();
    click_at(&mut harness, first, Modifiers::NONE);
    frames(&mut harness, 2);
    let last = cell(&harness, audio, 1).center();
    click_at(&mut harness, last, Modifiers::SHIFT);
    frames(&mut harness, 2);
    click_button(&mut harness, audio, 0);
    assert_eq!(all(&harness), [ClipRepeat::Once; 4]);
    menu(&mut harness, (audio, 1), &["Loop", "×2"]);
    assert_eq!(all(&harness), [ClipRepeat::Times(2); 4]);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(all(&harness), old);
}
