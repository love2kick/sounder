//! Window tests of the form "Ask the agent" (phase 169b): it is only in the
//! agent panel, for the whole project. No menu and no palette entry opens it.

use super::cells::{cells_window, menu, put_clip};
use super::mixer::{Window, control, name_rect, small_mixer};
use super::*;
use crate::gui::shortcuts::system_keys;

/// Make sure that the open menu has the item `item` and no item for the agent.
fn check_menu(harness: &Window, item: &str) {
    assert!(!labels_with(harness, item).is_empty(), "no {item}");
    let asks = harness
        .query_all_by(|node| node.label().is_some_and(|l| l.contains("Ask the agent")))
        .count();
    assert_eq!(asks, 0, "the menu with {item} asks the agent");
}

/// Right-click at `at`, check the menu (see [`check_menu`]) and close it.
fn check_menu_at(harness: &mut Window, at: Pos2, item: &str) {
    right_click(harness, at);
    check_menu(harness, item);
    press_key(harness, Key::Escape, Modifiers::NONE);
    frames(harness, 3);
}

/// Ctrl+Shift+G opens the panel with the form, and "Ask" puts a task for the
/// whole project in the queue.
#[test]
fn the_agent_panel_puts_a_task_for_the_project_in_the_queue() {
    let mut harness = window();
    press_key(&mut harness, Key::G, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "Ask the agent"));
    assert!(shows_text(&harness, "The project"));
    // "Ask" waits for a text.
    click_exact(&mut harness, "Ask");
    assert!(harness.state().agents.companion().tasks().is_empty());
    let field = rects_of(&harness, "What to do");
    let field = field.last().expect("the text field").center();
    click_at(&mut harness, field, Modifiers::NONE);
    type_text(&mut harness, "Make the bass darker");
    click_exact(&mut harness, "Ask");
    let tasks = harness.state().agents.companion().tasks();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].text, "Make the bass darker");
    assert_eq!(tasks[0].scope, crate::mcp::companion::Scope::project());
    // Without a server the panel says how to start one.
    assert!(shows_text(&harness, "The MCP server is off."));
}

/// The palette has no entry "Ask the agent". Its entry for the agent panel
/// leads to the form, also without a server.
#[test]
fn the_palette_opens_only_the_agent_panel() {
    let mut harness = window();
    press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    type_text(&mut harness, "agent");
    frames(&mut harness, 2);
    check_menu(&harness, "Show or hide the agent panel");
    type_text(&mut harness, " panel");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(harness.state().agents.show_panel);
    assert!(shows_text(&harness, "Ask the agent"));
}

/// The menus of a track, the master and a device have no "Ask the agent".
#[test]
fn the_mixer_menus_do_not_ask_the_agent() {
    let (mut harness, [_, snare, ..], _) = small_mixer();
    let snare = ChannelTarget::Track(snare);
    let track = name_rect(&harness, snare).center();
    check_menu_at(&mut harness, track, "Delete the track Delete");
    let master = name_rect(&harness, ChannelTarget::Master).center();
    check_menu_at(
        &mut harness,
        master,
        &system_keys("Add return track Ctrl+Shift+B"),
    );
    let eq = control(&harness, snare, "EQ").center();
    check_menu_at(&mut harness, eq, "Remove Delete");
}

/// The menu of a clip slot has no "Ask the agent", also under "More".
#[test]
fn the_slot_menu_does_not_ask_the_agent() {
    let (mut harness, [_, synth, _]) = cells_window();
    put_clip(controller_mut(&mut harness), synth, 0);
    frames(&mut harness, 2);
    menu(&mut harness, (synth, 0), &["More"]);
    check_menu(&harness, "Launch settings…");
}

/// The menus of a clip, the ruler and a track header of the Arrangement view
/// have no "Ask the agent".
#[test]
fn the_arrangement_menus_do_not_ask_the_agent() {
    let (mut harness, [track, _]) = midi_window();
    let clip = controller(&harness).project().track(track).unwrap().clips[0].id;
    let at = timeline_clip(&harness, clip).center();
    check_menu_at(&mut harness, at, "Split here");
    let ruler = harness.state().arrangement.view.timeline.top() - 4.0;
    check_menu_at(&mut harness, Pos2::new(at.x, ruler), "Add locator here");
    let row = harness.state().arrangement.row_rect(track).unwrap();
    let header = row.left_top() + egui::vec2(14.0, row.height() - 8.0);
    check_menu_at(&mut harness, header, "Delete the track Delete");
}

/// The menu of a sample in the browser has no "Ask the agent".
#[test]
fn the_sample_menu_does_not_ask_the_agent() {
    let mut harness = window();
    open_samples(&mut harness);
    click_label(&mut harness, "audio (");
    let name = labels_with(&harness, "bass_sounder_120").remove(0);
    let at = rects_of(&harness, &name)[0].center();
    check_menu_at(&mut harness, at, "Add to a new track");
}
