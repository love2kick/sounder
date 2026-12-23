//! Window tests of phases 146 and 147: the controls that open the window of a plugin.
//!
//! The tests give no desktop to the plugin host, so no window opens. The
//! request then shows an error text: the tests look for it.

use sounder_engine::ChannelTarget;
use sounder_model::DeviceId;
use sounder_plugin::{Desktop, Owner, Scanner};
use sounder_test_plugins::window_plugin::WINDOW_ID;
use sounder_test_plugins::{GAIN_ID, VST3_GAIN_CID, VST3_WINDOW_CID};

use super::settings::Tab;
use super::settings_tabs::{add_clap, add_vst3, open_tab, test_dir, wait_scan};
use super::*;
use crate::controller::{DeviceChoice, NewTrack};

type Window = Harness<'static, SounderApp>;

const REQUEST: &str = "Cannot open the window of Bus · Sounder Test Window";

/// Open a window that knows the test plugins, with one empty audio track "Bus".
fn window_with_plugins(name: &str, view: View) -> (Window, TrackId, std::path::PathBuf) {
    let dir = test_dir(name);
    add_clap(&dir);
    add_vst3(&dir);
    let mut live = offline_controller();
    live.stop_autosave();
    let track = live.add_track(NewTrack::Audio, None).unwrap();
    live.rename_track(track, "Bus").unwrap();
    live.set_plugin_scan_source(vec![dir.clone()], Scanner::InProcess);
    live.start_plugin_scan(false);
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(live, saved, view);
    wait_scan(&mut harness);
    (harness, track, dir)
}

/// Add the effect `plugin` and start it. The offline tests have no audio
/// output, so the test compiles the graph.
fn add(harness: &mut Window, track: TrackId, plugin: &str) -> DeviceId {
    let choice = DeviceChoice::Plugin(plugin.into());
    let device = controller_mut(harness)
        .insert_device(ChannelTarget::Track(track), None, &choice)
        .unwrap();
    start(harness);
    device
}

fn start(harness: &mut Window) {
    drop(controller_mut(harness).compile_graph(48_000));
    frames(harness, 3);
}

/// Tell if a request for the window came, and remove its message.
fn takes_request(harness: &mut Window) -> bool {
    let toast = harness.state_mut().toast.take();
    toast.is_some_and(|toast| toast.text.starts_with(REQUEST))
}

/// P-3: a plugin with a window has the button in its box and in its menu, a
/// plugin without a window has none.
#[test]
fn the_box_of_a_plugin_with_a_window_has_the_button() {
    let (mut harness, track, dir) = window_with_plugins("box", View::Session);
    add(&mut harness, track, GAIN_ID);
    assert!(rects_of(&harness, "Open window").is_empty());
    let device = add(&mut harness, track, WINDOW_ID);
    assert!(controller(&harness).plugin_can_open_window(Owner::Device(device)));
    assert!(
        !takes_request(&mut harness),
        "an insert of an agent is quiet"
    );
    assert_eq!(rects_of(&harness, "Open window").len(), 1);
    click_exact(&mut harness, "Open window");
    frames(&mut harness, 2);
    assert!(takes_request(&mut harness));
    drop(harness);
    let _ = std::fs::remove_dir_all(dir);
}

/// V3-4: a VST3 plugin has the button if it makes a view.
#[test]
fn the_box_of_a_vst3_plugin_with_a_view_has_the_button() {
    let (mut harness, track, dir) = window_with_plugins("vst3-box", View::Session);
    // No X server has this address: the plugin tells that it has a view, but
    // no window opens.
    controller_mut(&mut harness).set_plugin_desktop(Some(Desktop {
        display: Some("/no/such/socket:0".into()),
        main_window: None,
    }));
    add(&mut harness, track, VST3_GAIN_CID);
    assert!(rects_of(&harness, "Open window").is_empty());
    let device = add(&mut harness, track, VST3_WINDOW_CID);
    assert!(controller(&harness).plugin_can_open_window(Owner::Device(device)));
    assert_eq!(rects_of(&harness, "Open window").len(), 1);
    click_exact(&mut harness, "Open window");
    frames(&mut harness, 2);
    let toast = harness.state_mut().toast.take().expect("a message");
    let request = "Cannot open the window of Bus · Sounder Test VST3 Window";
    assert!(toast.text.starts_with(request), "{}", toast.text);
    drop(harness);
    let _ = std::fs::remove_dir_all(dir);
}

/// P-3: the line of the effect in the mixer has an icon that opens the window.
/// The rest of the line shows the effect as before.
#[test]
fn the_effect_list_of_the_mixer_opens_the_window() {
    let (mut harness, track, dir) = window_with_plugins("mixer", View::Mixer);
    add(&mut harness, track, GAIN_ID);
    let device = add(&mut harness, track, WINDOW_ID);
    harness.state_mut().set_detail_hidden(true);
    frames(&mut harness, 3);
    let icons = labels_with(&harness, "Open window of");
    assert_eq!(icons, ["Open window of Sounder Test Window"]);
    click_exact(&mut harness, &icons[0]);
    frames(&mut harness, 2);
    assert!(takes_request(&mut harness));
    click_exact(&mut harness, "Sounder Test Window");
    frames(&mut harness, 2);
    assert!(!takes_request(&mut harness));
    assert_eq!(
        harness.state().devices.selected_device(),
        Some((ChannelTarget::Track(track), device))
    );
    drop(harness);
    let _ = std::fs::remove_dir_all(dir);
}

/// P-3: a plugin that the user adds opens its window. The check box in
/// Settings → Plugins turns this off.
#[test]
fn a_plugin_from_the_browser_opens_its_window_if_the_setting_is_on() {
    const SETTING: &str = "Open the window of a new plugin";
    let (mut harness, track, dir) = window_with_plugins("new", View::Session);
    for on in [true, false] {
        if !on {
            open_tab(&mut harness, Tab::Plugins);
            click_exact(&mut harness, SETTING);
            frames(&mut harness, 3);
            harness.state_mut().settings.open = false;
            frames(&mut harness, 2);
        }
        assert_eq!(harness.state().settings.saved().open_plugin_windows, on);
        let count = |h: &Window| controller(h).project().track(track).unwrap().devices.len();
        let before = count(&harness);
        harness.state_mut().browser.set_search("Test Window");
        let browser_item = |h: &Window| {
            let mut items = rects_of(h, "Sounder Test Window");
            items.retain(|rect| rect.center().x < 300.0);
            items.first().copied()
        };
        wait_for(&mut harness, "the plugin", |h| browser_item(h).is_some());
        let at = browser_item(&harness).unwrap().center();
        super::space::double_click(&mut harness, at);
        frames(&mut harness, 2);
        assert_eq!(count(&harness), before + 1);
        start(&mut harness);
        assert_eq!(takes_request(&mut harness), on, "setting: {on}");
    }
    drop(harness);
    let _ = std::fs::remove_dir_all(dir);
}
