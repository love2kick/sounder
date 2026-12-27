//! The views, the main tabs, the clip tabs and the help.

use super::*;

#[test]
fn window_opens_with_the_demo_and_tab_changes_the_view() {
    let mut harness = window();
    assert!(!rects_of(&harness, "Browser").is_empty());
    assert_eq!(harness.state().view, View::Session);
    press_key(&mut harness, Key::Tab, Modifiers::NONE);
    assert_eq!(harness.state().view, View::Arrangement);
}

/// The "What's new" window fits in the window: its OK button is on the
/// screen, and Escape closes it.
#[test]
fn whats_new_fits_in_the_window_and_escape_closes_it() {
    let mut harness = window();
    harness.state_mut().show_whats_new = true;
    frames(&mut harness, 3);
    let screen = Rect::from_min_size(Pos2::ZERO, SIZE);
    let ok = rects_of(&harness, "OK");
    assert_eq!(ok.len(), 1, "{ok:?}");
    assert!(
        screen.contains_rect(ok[0]),
        "the OK button is at {:?}",
        ok[0]
    );
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(!harness.state().show_whats_new);
}

/// K-002: Tab goes through the three views.
#[test]
fn tab_goes_through_all_views() {
    let mut harness = window();
    for view in [View::Arrangement, View::Mixer, View::Session] {
        press_key(&mut harness, Key::Tab, Modifiers::NONE);
        assert_eq!(harness.state().view, view);
    }
}

/// K-002 and W-020: F1 opens the help, Ctrl+Shift+P the command palette.
#[test]
fn f1_opens_the_help_and_ctrl_shift_p_the_palette() {
    let mut harness = window();
    press_key(&mut harness, Key::F1, Modifiers::NONE);
    assert!(harness.state().help.open);
    // D70: Escape closes the Help window.
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(!harness.state().help.open);
    assert!(!harness.state().palette.is_open());
    let mut harness = window();
    press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    assert!(harness.state().palette.is_open());
}

/// W-021: no text is on top of another text in the three views at 1400 × 860 points.
#[test]
fn views_show_no_text_over_text_at_1400_by_860() {
    let mut harness = window();
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    for view in [View::Session, View::Arrangement, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 3);
        assert_eq!(overlaps(&texts_in(&harness, all)), [], "{view:?}");
    }
}

/// D18: the Tab key of an agent goes through the views as the Tab of a person does.
#[test]
fn agent_tab_goes_through_all_views() {
    let mut harness = window();
    for view in [View::Arrangement, View::Mixer, View::Session] {
        agent_call(&mut harness, "ui_key", serde_json::json!({ "key": "Tab" }));
        assert_eq!(harness.state().view, view);
    }
}

/// Phase 102: a click on each main tab shows its view. The tabs are one row
/// at the top of the view, with "☰ Browser" and "?" at the right end.
#[test]
fn a_click_on_each_main_tab_shows_its_view() {
    let mut harness = window();
    for (label, view) in [
        ("Arrangement", View::Arrangement),
        ("Mixer", View::Mixer),
        ("Session", View::Session),
    ] {
        click_exact(&mut harness, label);
        assert_eq!(harness.state().view, view, "{label}");
        assert_eq!(harness.state().tabs.extra(), None);
    }
    let tabs: Vec<Rect> = ["Session", "Arrangement", "Mixer"]
        .iter()
        .map(|label| rects_of(&harness, label)[0])
        .collect();
    assert!(tabs.windows(2).all(|pair| pair[0].right() < pair[1].left()));
    assert!(
        tabs.iter()
            .all(|rect| (rect.top() - tabs[0].top()).abs() < 1.0)
    );
    let browser = rects_of(&harness, "☰ Browser")[0];
    let help = rects_of(&harness, "?")[0];
    assert!(tabs[2].right() < browser.left() && browser.right() < help.left());
    let view = harness.state().layout_rects.0;
    assert!(
        (tabs[0].bottom() - view.top()).abs() < 2.0,
        "the tabs join the view: {tabs:?} {view:?}"
    );
}

/// Phase 102: Ctrl+Tab and Ctrl+Shift+Tab go through the tabs, Ctrl+1 to
/// Ctrl+9 go to a tab by number, and Tab still switches the main views.
#[test]
fn ctrl_tab_cycles_the_tabs_and_ctrl_numbers_pick_one() {
    let mut harness = window();
    for view in [View::Arrangement, View::Mixer, View::Session] {
        press_key(&mut harness, Key::Tab, Modifiers::COMMAND);
        assert_eq!(harness.state().view, view);
    }
    press_key(
        &mut harness,
        Key::Tab,
        Modifiers::COMMAND | Modifiers::SHIFT,
    );
    assert_eq!(harness.state().view, View::Mixer);
    press_key(&mut harness, Key::Num2, Modifiers::COMMAND);
    assert_eq!(harness.state().view, View::Arrangement);
    press_key(&mut harness, Key::Num9, Modifiers::COMMAND);
    assert_eq!(harness.state().view, View::Mixer);
    press_key(&mut harness, Key::Num1, Modifiers::COMMAND);
    assert_eq!(harness.state().view, View::Session);
    press_key(&mut harness, Key::Tab, Modifiers::NONE);
    assert_eq!(harness.state().view, View::Arrangement);
    // Alt+4 and Alt+5 have the old keys of the bottom area.
    press_key(&mut harness, Key::Num4, Modifiers::ALT);
    assert_eq!(harness.state().settings.saved().detail_tab, DetailTab::Clip);
    press_key(&mut harness, Key::Num5, Modifiers::ALT);
    assert_eq!(
        harness.state().settings.saved().detail_tab,
        DetailTab::Devices
    );
}

/// Phase 102: a clip editor tab opens from the detail area and shows the
/// editor in the central area. The detail area shows the devices then.
/// Ctrl+W and a middle-click close the tab, the main view comes back.
#[test]
fn a_clip_editor_tab_opens_and_closes() {
    let (mut harness, _) = midi_window();
    let tab = open_clip_tab(&mut harness, ClipRef::Timeline(ClipId(1)));
    assert_eq!(harness.state().tabs.extra(), Some(tab));
    assert_eq!(labels_with(&harness, "✎ "), ["✎ MIDI clip"]);
    let editor = harness.state().editor_rect.expect("the editor shows");
    assert!(harness.state().layout_rects.0.contains_rect(editor));
    // The clip tab uses the full window: only the bar of the devices shows.
    assert!(shows_text(&harness, "Devices hidden"));
    harness.state_mut().set_detail_hidden(false);
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "The clip editor is in its tab"));
    // A text field gets Ctrl+W: the tab stays.
    find_in_browser(&mut harness, "x");
    press_key(&mut harness, Key::F, Modifiers::COMMAND);
    press_key(&mut harness, Key::W, Modifiers::COMMAND);
    assert!(harness.state().tabs.contains(tab));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    click_exact(&mut harness, "✎ MIDI clip");
    press_key(&mut harness, Key::W, Modifiers::COMMAND);
    assert!(!harness.state().tabs.contains(tab));
    assert_eq!(harness.state().tabs.extra(), None);
    assert_eq!(harness.state().view, View::Arrangement);

    let tab = open_clip_tab(&mut harness, ClipRef::Timeline(ClipId(1)));
    let rect = rects_of(&harness, "✎ MIDI clip")[0];
    play(
        &mut harness,
        ui_driver::click_events(rect.center(), PointerButton::Middle, Modifiers::NONE, 1),
    );
    assert!(!harness.state().tabs.contains(tab));
    let tab = open_clip_tab(&mut harness, ClipRef::Timeline(ClipId(1)));
    click_exact(&mut harness, "Close ✎ MIDI clip");
    assert!(!harness.state().tabs.contains(tab));
}

/// Phase 102: a deleted clip closes its tab.
#[test]
fn a_deleted_clip_closes_its_tab() {
    let (mut harness, _) = midi_window();
    let tab = open_clip_tab(&mut harness, ClipRef::Timeline(ClipId(2)));
    harness
        .state_mut()
        .controller
        .as_mut()
        .unwrap()
        .delete_clip(ClipId(2))
        .unwrap();
    frames(&mut harness, 2);
    assert!(!harness.state().tabs.contains(tab));
    assert_eq!(harness.state().view, View::Arrangement);
}

/// Phase 102: a drag moves a tab, and the tab order survives a restart of
/// the window with the saved window layout.
#[test]
fn the_tab_order_survives_a_restart_of_the_window_layout() {
    let mut harness = window();
    let target = ChannelTarget::Master;
    harness.state_mut().devices.show_channel(target);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 2);
    click_exact(&mut harness, "Open as a tab");
    let tab = ViewTab::Devices(target);
    assert_eq!(harness.state().tabs.extra(), Some(tab));
    assert!(shows_text(&harness, "The devices are in their tab"));
    let from = rects_of(&harness, "Master devices")[0].center();
    let to = rects_of(&harness, "Session")[0].left_center() + Vec2::new(6.0, 0.0);
    drag(&mut harness, from, to);
    let order: Vec<ViewTab> = harness.state().tabs.list().collect();
    assert_eq!(
        order,
        [tab, ViewTab::Session, ViewTab::Arrangement, ViewTab::Mixer]
    );
    let saved = harness.state().settings.saved().clone();
    assert_eq!(saved.view_tabs, order);
    let harness = window_with(move |settings| {
        settings.view_tabs = saved.view_tabs;
        settings.view_tabs_project = saved.view_tabs_project;
    });
    assert_eq!(harness.state().tabs.list().collect::<Vec<_>>(), order);
    assert_eq!(harness.state().view, View::Session);
    assert_eq!(harness.state().tabs.extra(), None);
}

/// Phase 102: the tab menu moves and closes tabs, and a tab that an agent
/// opens with the window tools has the agent mark.
#[test]
fn the_tab_menu_moves_and_closes_tabs_and_agent_tabs_have_the_mark() {
    use serde_json::json;
    let mut harness = window();
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Master);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 2);
    agent_call(
        &mut harness,
        "ui_click",
        json!({ "target": { "label": "Open as a tab" } }),
    );
    let tab = ViewTab::Devices(ChannelTarget::Master);
    assert!(harness.state().tabs.agent_mark(tab));
    let rect = rects_of(&harness, "Master devices")[0];
    play(
        &mut harness,
        ui_driver::click_events(rect.center(), PointerButton::Secondary, Modifiers::NONE, 1),
    );
    click_exact(&mut harness, "Move to the left");
    assert_eq!(harness.state().tabs.list().nth(2), Some(tab));
    assert!(harness.state().tabs.agent_mark(tab));
    click_exact(&mut harness, "Master devices");
    assert!(!harness.state().tabs.agent_mark(tab), "the person saw it");
    let rect = rects_of(&harness, "Session")[0];
    play(
        &mut harness,
        ui_driver::click_events(rect.center(), PointerButton::Secondary, Modifiers::NONE, 1),
    );
    click_exact(&mut harness, "Close other tabs");
    assert!(!harness.state().tabs.contains(tab));
    assert_eq!(harness.state().view, View::Session);
}

/// Phase 102: the agent panel opens as a tab, and Ctrl+Shift+G then goes to it.
#[test]
fn the_agent_panel_opens_as_a_tab() {
    let mut harness = window();
    press_key(&mut harness, Key::G, Modifiers::COMMAND | Modifiers::SHIFT);
    assert!(harness.state().agents.show_panel);
    // The agent panel is above the detail area, which has its own button.
    let rects = rects_of(&harness, "Open as a tab");
    let top = rects
        .iter()
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    click_at(&mut harness, top.center(), Modifiers::NONE);
    assert_eq!(harness.state().tabs.extra(), Some(ViewTab::Agent));
    assert!(!harness.state().agents.show_panel);
    assert!(shows_text(&harness, "Pause agent"));
    press_key(&mut harness, Key::Num1, Modifiers::COMMAND);
    assert_eq!(harness.state().tabs.extra(), None);
    press_key(&mut harness, Key::G, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(harness.state().tabs.extra(), Some(ViewTab::Agent));
}

/// Phase 102: a narrow window makes the tabs narrower, then the "»" menu
/// lists the tabs that do not fit.
#[test]
fn a_narrow_window_puts_the_last_tabs_into_the_overflow_menu() {
    let (mut harness, tracks) = midi_window();
    let state = harness.state_mut();
    for tab in [
        ViewTab::TimelineClip(ClipId(1)),
        ViewTab::TimelineClip(ClipId(2)),
        ViewTab::Devices(ChannelTarget::Track(tracks[0])),
        ViewTab::Devices(ChannelTarget::Track(tracks[1])),
        ViewTab::Devices(ChannelTarget::Master),
        ViewTab::Agent,
    ] {
        state.tabs.open(tab, false);
    }
    harness.set_size(Vec2::new(900.0, 700.0));
    frames(&mut harness, 3);
    assert!(
        rects_of(&harness, "»").len() == 1,
        "the overflow menu shows"
    );
    let shown = harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
        .count();
    assert!((3..9).contains(&shown), "{shown} tabs show");
    click_exact(&mut harness, "»");
    click_exact(&mut harness, "Agent");
    assert_eq!(harness.state().tabs.extra(), Some(ViewTab::Agent));
    assert!(
        !rects_of(&harness, "Agent").is_empty(),
        "the active tab shows"
    );
}

/// U-1: Ctrl+Alt+= and Ctrl+Alt+- change the interface size in steps of
/// 10 %, Ctrl+Alt+0 sets 100 %. Ctrl+= stays the timeline zoom.
#[test]
fn interface_size_keys_change_the_zoom_and_keep_the_timeline_keys() {
    let mut harness = window();
    let ctrl_alt = Modifiers::COMMAND | Modifiers::ALT;
    press_key(&mut harness, Key::Equals, ctrl_alt);
    press_key(&mut harness, Key::Equals, ctrl_alt);
    let zoom = harness.state().settings.saved().zoom;
    assert!((zoom - 1.2).abs() < 1e-6, "zoom {zoom}");
    assert!((harness.ctx.zoom_factor() - 1.2).abs() < 1e-6);
    press_key(&mut harness, Key::Minus, ctrl_alt);
    assert!((harness.state().settings.saved().zoom - 1.1).abs() < 1e-6);
    press_key(&mut harness, Key::Num0, ctrl_alt);
    assert_eq!(harness.state().settings.saved().zoom, 1.0);
    press_key(&mut harness, Key::Equals, Modifiers::COMMAND);
    assert_eq!(harness.state().settings.saved().zoom, 1.0);
    assert_eq!(harness.ctx.zoom_factor(), 1.0);
}

/// U-2: F11 sends the full screen command, and the View menu has the item.
#[test]
fn f11_sends_the_full_screen_command() {
    let mut harness = window();
    // Play the events frame by frame: tell if a frame asked for full screen.
    let asks_fullscreen = |harness: &mut Harness<'static, SounderApp>,
                           events: VecDeque<Vec<Event>>| {
        let mut asked = false;
        for list in events {
            harness.input_mut().events.extend(list);
            frames(harness, 1);
            asked |= harness.output().viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::Fullscreen(true));
        }
        asked
    };
    let keys = ui_driver::key_events(Key::F11, Modifiers::NONE);
    assert!(asks_fullscreen(&mut harness, keys), "F11");
    click_exact(&mut harness, "View");
    let item = *rects_of(&harness, "Full screen F11")
        .first()
        .expect("the menu item");
    let click = ui_driver::click_events(item.center(), PointerButton::Primary, Modifiers::NONE, 1);
    assert!(asks_fullscreen(&mut harness, click), "View → Full screen");
}
