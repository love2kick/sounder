//! Window tests of plugins on Windows, where Sounder makes no window for them yet (RR-8).

use sounder_engine::ChannelTarget;
use sounder_plugin::{Desktop, Owner, Scanner};
use sounder_test_plugins::{FAULT_ID, VST3_WINDOW_CID};

use super::settings_tabs::{add_clap, add_vst3, test_dir, wait_scan};
use super::*;
use crate::controller::{DeviceChoice, NewTrack};

/// RR-8: a plugin with an embedded window gave an error at each insert. Now its box tells
/// that it has no window here, and the knobs show.
#[test]
fn a_plugin_without_a_window_here_gives_no_error() {
    let dir = test_dir("no-window");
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
    controller_mut(&mut harness).set_plugin_desktop(Some(Desktop::default()));
    for (count, plugin) in [FAULT_ID, VST3_WINDOW_CID].into_iter().enumerate() {
        harness.state_mut().toast = None;
        let live = controller_mut(&mut harness);
        let before = live.plugin_list();
        let choice = DeviceChoice::Plugin(plugin.into());
        let device = live
            .insert_device(ChannelTarget::Track(track), None, &choice)
            .unwrap();
        // The user adds the plugin: its window opens if it has one.
        live.open_new_plugin_window(&before);
        drop(live.compile_graph(48_000));
        frames(&mut harness, 10);
        let toast = harness.state_mut().toast.take();
        assert!(toast.is_none(), "{:?}", toast.map(|t| t.text));
        assert!(!controller(&harness).plugin_can_open_window(Owner::Device(device)));
        assert!(rects_of(&harness, "Open window").is_empty());
        assert_eq!(rects_of(&harness, "no window").len(), count + 1);
    }
    drop(harness);
}
