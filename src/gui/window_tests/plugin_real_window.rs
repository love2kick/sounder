//! Window tests of the real plugin windows on Windows. They open on a hidden desktop.

use sounder_engine::ChannelTarget;
use sounder_plugin::{Desktop, Owner, Scanner};
use sounder_test_plugins::VST3_WINDOW_CID;
use sounder_test_plugins::slider_window::hidden_desktop;
use sounder_test_plugins::window_plugin::WINDOW_ID;

use super::settings_tabs::{add_clap, add_vst3, test_dir, wait_scan};
use super::*;
use crate::controller::{DeviceChoice, NewTrack};

/// A plugin that the user adds shows its own window at once, and the button in its box
/// opens it again. Before, Windows had only the knobs.
#[test]
fn an_added_plugin_opens_its_window_and_the_button_opens_it_again() {
    let dir = test_dir("real-window");
    add_clap(&dir);
    add_vst3(&dir);
    let mut live = offline_controller();
    live.stop_autosave();
    let track = live.add_track(NewTrack::Audio, None).unwrap();
    live.set_plugin_scan_source(vec![dir.to_path_buf()], Scanner::InProcess);
    live.start_plugin_scan(false);
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(live, saved, View::Session);
    wait_scan(&mut harness);
    let (display, _) = hidden_desktop();
    controller_mut(&mut harness).set_plugin_desktop(Some(Desktop {
        display: Some(display),
        main_window: None,
    }));
    for plugin in [WINDOW_ID, VST3_WINDOW_CID] {
        let live = controller_mut(&mut harness);
        let before = live.plugin_list();
        let choice = DeviceChoice::Plugin(plugin.into());
        let device = live
            .insert_device(ChannelTarget::Track(track), None, &choice)
            .unwrap();
        let owner = Owner::Device(device);
        live.open_new_plugin_window(&before);
        drop(live.compile_graph(48_000));
        wait_for(&mut harness, "the window of the new plugin", |h| {
            controller(h).plugin_window_open(owner)
        });
        assert_eq!(rects_of(&harness, "Open window").len(), 1);
        controller_mut(&mut harness).close_plugin_window(owner);
        frames(&mut harness, 2);
        assert!(!controller(&harness).plugin_window_open(owner));
        click_exact(&mut harness, "Open window");
        wait_for(&mut harness, "the window after the click", |h| {
            controller(h).plugin_window_open(owner)
        });
        let toast = harness.state_mut().toasts.take();
        assert!(toast.is_none(), "{:?}", toast.map(|t| t.text));
        // The next plugin is alone in the device panel.
        controller_mut(&mut harness).remove_device(device).unwrap();
        frames(&mut harness, 2);
        assert!(!controller(&harness).plugin_window_open(owner));
    }
    drop(harness);
}
