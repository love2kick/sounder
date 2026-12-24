//! Window tests of the target of a clip envelope (phase 160).

use sounder_model::{AutomationOwner, AutomationTarget};

use super::automation_chooser::{big_plugin_window, chooser, chooser_open, row, synth_window};
use super::mixer::Window;
use super::*;

/// Open the first timeline clip of `track` in the clip editor with its envelopes.
fn open_pane(harness: &mut Window, track: TrackId) {
    let clip = controller(harness).project().track(track).unwrap().clips[0].id;
    harness.state_mut().editor.open(ClipRef::Timeline(clip));
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(harness, 3);
    click_label(harness, "Envelope");
    frames(harness, 2);
    assert!(shows_text(harness, "Clip envelope"));
}

/// The button with the name of the parameter: the first one after "Clip envelope".
fn target_button(harness: &Window) -> (String, Rect) {
    let title = rects_of(harness, "Clip envelope")[0];
    let nodes = harness.query_all_by(|node| node.role() == egui::accesskit::Role::Button);
    let mut buttons: Vec<(String, Rect)> = nodes
        .filter(|node| {
            title.y_range().contains(node.rect().center().y) && node.rect().left() >= title.right()
        })
        .map(|node| {
            (
                node.accesskit_node().label().unwrap_or_default(),
                node.rect(),
            )
        })
        .collect();
    buttons.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    buttons.swap_remove(0)
}

fn open_chooser(harness: &mut Window) {
    let at = target_button(harness).1.center();
    click_at(harness, at, Modifiers::NONE);
    frames(harness, 2);
    assert!(chooser_open(harness));
}

fn clip_of(harness: &Window, track: TrackId) -> AutomationOwner {
    let model = controller(harness).project().track(track).unwrap();
    AutomationOwner::Clip(track, model.clips[0].id)
}

/// B-3: the button opens the search. "cut" and Enter show the cutoff envelope of the
/// clip: no lane, no undo step, no note. A point then goes into the clip.
#[test]
fn the_search_finds_the_envelope_of_a_clip() {
    let (mut harness, [a, _]) = synth_window();
    open_pane(&mut harness, a);
    let steps = controller(&harness).history_depth();
    let (name, button) = target_button(&harness);
    assert!(name.starts_with("Volume"), "{name}");
    open_chooser(&mut harness);
    assert!(shows_text(&harness, "Clip envelope · "));
    assert!(!shows_text(&harness, "Add automation · "));
    assert!(!shows_text(&harness, "In this clip"), "no points yet");
    type_text(&mut harness, "cut");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!chooser_open(&harness));
    let (name, now) = target_button(&harness);
    assert!(name.to_lowercase().contains("cutoff"), "{name}");
    assert_eq!(now, button, "the button stays in its place");
    assert_eq!(controller(&harness).history_depth(), steps);
    let project = controller(&harness).project();
    assert_eq!(project.lanes(AutomationOwner::Track(a)).unwrap().len(), 0);
    assert!(harness.state().keyboard.held_notes().is_empty());

    let owner = clip_of(&harness, a);
    let lane = Pos2::new(button.right() + 200.0, button.bottom() + 40.0);
    super::automation_chooser::double_click(&mut harness, lane);
    frames(&mut harness, 2);
    let lanes = controller(&harness).project().lanes(owner).unwrap();
    assert_eq!(lanes.len(), 1);
    let info = controller(&harness).target_info(a, lanes[0].target);
    assert_eq!(info.unwrap().name(), name.trim_end_matches('⏷').trim());

    // The parameter with a point is the first row, with its mark.
    open_chooser(&mut harness);
    assert!(shows_text(&harness, "In this clip"));
    let area = chooser(&harness);
    let marks = texts_in(&harness, area);
    assert!(marks.iter().any(|(text, _)| text == "●"));
    let volume = row(&harness, "Volume");
    click_at(&mut harness, volume.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(target_button(&harness).0.starts_with("Volume"));
    open_chooser(&mut harness);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(target_button(&harness).0.contains("utoff"));
    // Esc changes nothing.
    open_chooser(&mut harness);
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!chooser_open(&harness) && target_button(&harness).0.contains("utoff"));
}

/// B-3: the envelope of a session clip uses the same window. An undo that removes the
/// clip closes it.
#[test]
fn a_slot_clip_uses_the_window_too() {
    let (mut harness, [a, _]) = synth_window();
    let live = controller_mut(&mut harness);
    live.add_scene("1");
    live.insert_midi_clip(a, 0, Some(1)).unwrap();
    harness.state_mut().editor.open(ClipRef::Slot(a, 0));
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 3);
    click_label(&mut harness, "Envelope");
    frames(&mut harness, 2);
    open_chooser(&mut harness);
    type_text(&mut harness, "pan");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(target_button(&harness).0.starts_with("Pan"));
    open_chooser(&mut harness);
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);
    assert!(!chooser_open(&harness));
}

/// B-3: the name follows the project: a new name of the device number, and the volume
/// after the device is gone.
#[test]
fn the_target_follows_the_project() {
    let (mut harness, a) = big_plugin_window();
    let device = controller(&harness).project().track(a).unwrap().devices[0].id;
    let owner = clip_of(&harness, a);
    let target = AutomationTarget::Device(device, 639);
    controller_mut(&mut harness)
        .add_automation_point(owner, target, 0.0, 0.5)
        .unwrap();
    open_pane(&mut harness, a);
    let (name, button) = target_button(&harness);
    assert!(name.starts_with("Big: Knob 639"), "{name}");
    controller_mut(&mut harness).remove_device(device).unwrap();
    frames(&mut harness, 2);
    let (name, now) = target_button(&harness);
    assert!(name.starts_with("Volume"), "{name}");
    assert_eq!(now, button);
}

/// The window fits and shows no text over text, also with a larger interface.
#[test]
fn the_window_fits_in_each_theme() {
    for (theme, zoom) in [
        (Theme::Dark, 1.25),
        (Theme::Light, 1.0),
        (Theme::HighContrast, 1.25),
    ] {
        let (mut harness, [a, _]) = synth_window();
        settings::apply_theme(&harness.ctx, theme);
        harness.ctx.set_zoom_factor(zoom);
        frames(&mut harness, 5);
        let owner = clip_of(&harness, a);
        controller_mut(&mut harness)
            .add_automation_point(owner, AutomationTarget::Pan, 0.0, 0.5)
            .unwrap();
        open_pane(&mut harness, a);
        open_chooser(&mut harness);
        let area = chooser(&harness);
        assert!(harness.ctx.content_rect().contains_rect(area));
        let texts = texts_in(&harness, area.shrink(4.0)).into_iter();
        let own: Vec<_> = texts
            .skip_while(|(text, _)| !text.starts_with("Clip envelope ·"))
            .filter(|(_, rect)| area.contains(rect.center()))
            .collect();
        assert!(own.len() > 10);
        assert_eq!(overlaps(&own), [], "{theme:?} {zoom}");
    }
}

/// The open pane and its open list cost little time in a frame, also with 640 parameters.
/// Run: `cargo test --release -- --ignored clip_envelope_frame --nocapture`.
#[test]
#[ignore = "a timing test: cargo test --release -- --ignored clip_envelope_frame"]
fn clip_envelope_frame_time() {
    for plugin_target in [false, true] {
        let (mut harness, a) = big_plugin_window();
        if plugin_target {
            let track = controller(&harness).project().track(a).unwrap();
            let owner = AutomationOwner::Clip(a, track.clips[0].id);
            let target = AutomationTarget::Device(track.devices[0].id, 600);
            controller_mut(&mut harness)
                .add_automation_point(owner, target, 0.0, 0.5)
                .unwrap();
        }
        open_pane(&mut harness, a);
        let open = mean_ui_ms(&mut harness);
        open_chooser(&mut harness);
        let list = mean_ui_ms(&mut harness);
        type_text(&mut harness, "knob");
        let search = mean_ui_ms(&mut harness);
        println!("plugin target {plugin_target}: list {list:.3} ms, search {search:.3} ms");
        assert!(list - open < 0.5 && search - open < 0.5);
        press_key(&mut harness, Key::Escape, Modifiers::NONE);
        frames(&mut harness, 2);
        assert!(!chooser_open(&harness));
        click_label(&mut harness, "Envelope");
        let without = mean_ui_ms(&mut harness);
        println!("plugin target {plugin_target}: pane {open:.3} ms, without {without:.3} ms");
        assert!(open - without < 0.5);
    }
}
