//! Tests of the plugin windows in the controller (phase 146): the values from
//! the window of a plugin, and which windows open and close.

use clack_host::prelude::PluginEntry;
use sounder_model::TrackId;
use sounder_plugin::{Catalog, ParamChange};
use sounder_test_plugins::window_plugin::WINDOW_ID;
use sounder_test_plugins::{GAIN_ID, TestEntry};

use super::*;
use crate::controller::{DeviceChoice, NewTrack, offline_controller};

const GAIN: usize = 0;

/// A controller with the test plugins and the effect `plugin` on an audio track.
fn with_effect(plugin: &str) -> (Controller, TrackId, DeviceId) {
    let path = std::path::Path::new("/sounder-tests/sounder-test.clap");
    let entry = PluginEntry::load_from_clack::<TestEntry>(c"/sounder-tests/sounder-test.clap")
        .expect("the test entry loads");
    let plugins = catalog::describe_entry(&entry, path).expect("the entry has plugins");
    let mut c = offline_controller();
    c.plugins.set_catalog(Catalog::from_plugins(plugins));
    c.plugins.insert_entry(path, entry);
    let track = c.add_track(NewTrack::Audio, None).unwrap();
    let choice = DeviceChoice::Plugin(plugin.into());
    let device = c
        .insert_device(ChannelTarget::Track(track), None, &choice)
        .unwrap();
    // No audio output runs: the graph starts the plugin.
    drop(c.compile_graph(48_000));
    (c, track, device)
}

/// Give the edits of a plugin window to the controller.
fn edit(c: &mut Controller, device: DeviceId, edits: &[ParamEdit]) {
    for &edit in edits {
        c.keep_plugin_change(OwnerChange {
            owner: Owner::Device(device),
            change: ParamChange { index: GAIN, edit },
        });
    }
}

fn gain(c: &Controller, device: DeviceId) -> f32 {
    c.project().device(device).unwrap().params[GAIN]
}

#[test]
fn one_drag_in_a_plugin_window_is_one_undo_step() {
    use ParamEdit::{Begin, End, Value};
    let (mut c, _, device) = with_effect(GAIN_ID);
    let steps = c.history_depth();
    edit(
        &mut c,
        device,
        &[Begin, Value(-3.0), Value(-6.0), Value(-9.0), End],
    );
    assert_eq!(gain(&c, device), -9.0);
    assert_eq!(c.history_depth(), steps + 1);
    assert_eq!(c.undo_label(), Some(PLUGIN_EDIT));
    edit(&mut c, device, &[Begin, Value(-1.0), End]);
    assert_eq!(c.history_depth(), steps + 2);

    c.undo().unwrap();
    assert_eq!(gain(&c, device), -9.0);
    c.undo().unwrap();
    assert_eq!(gain(&c, device), 0.0);
    c.redo().unwrap();
    assert_eq!(gain(&c, device), -9.0);
}

#[test]
fn a_click_without_a_new_value_is_no_step() {
    let (mut c, _, device) = with_effect(GAIN_ID);
    let steps = c.history_depth();
    let edits = [ParamEdit::Begin, ParamEdit::Value(0.0), ParamEdit::End];
    edit(&mut c, device, &edits);
    assert_eq!(c.history_depth(), steps);
}

/// A plugin can move its own value, for example after it loads its state.
/// The project keeps the value, but the user did nothing to undo.
#[test]
fn a_change_of_the_plugin_itself_makes_no_step() {
    let (mut c, _, device) = with_effect(GAIN_ID);
    let steps = c.history_depth();
    edit(&mut c, device, &[ParamEdit::Value(-4.0)]);
    assert_eq!(gain(&c, device), -4.0);
    assert_eq!(c.history_depth(), steps);
}

/// An undo in the middle of a drag ends its step: the next values are a new step.
#[test]
fn an_undo_during_a_drag_starts_a_new_step() {
    let (mut c, _, device) = with_effect(GAIN_ID);
    let steps = c.history_depth();
    edit(&mut c, device, &[ParamEdit::Begin, ParamEdit::Value(-3.0)]);
    c.undo().unwrap();
    assert_eq!(gain(&c, device), 0.0);
    edit(&mut c, device, &[ParamEdit::Value(-5.0), ParamEdit::End]);
    assert_eq!(c.history_depth(), steps + 1);
    c.undo().unwrap();
    assert_eq!(gain(&c, device), 0.0);
}

#[test]
fn a_drag_in_a_plugin_window_writes_automation() {
    let (mut c, track, device) = with_effect(GAIN_ID);
    c.set_automation_write(true);
    c.settings.playing = true;
    c.settings.position = 1920.0;
    let edits = [ParamEdit::Begin, ParamEdit::Value(-6.0), ParamEdit::End];
    edit(&mut c, device, &edits);
    let lanes = c.project().lanes(AutomationOwner::Track(track)).unwrap();
    assert!(
        (lanes.iter()).any(|lane| lane.target == AutomationTarget::Device(device, GAIN)),
        "{} lanes",
        lanes.len()
    );
}

#[test]
fn the_title_names_the_track_and_the_plugin() {
    let (mut c, track, device) = with_effect(WINDOW_ID);
    c.rename_track(track, "Drums").unwrap();
    assert_eq!(
        c.plugin_window_title(Owner::Device(device)),
        "Drums · Sounder Test Window"
    );
}

/// The errors of the last frame. Without a desktop, a request for a window is an error.
fn window_errors(c: &mut Controller) -> usize {
    c.handle_plugins();
    let notices = c.take_notices();
    let texts = notices.iter().map(|notice| notice.text.as_str());
    texts
        .filter(|t| t.contains("Cannot open the window"))
        .count()
}

#[test]
fn only_one_new_plugin_opens_its_window() {
    let (mut c, track, device) = with_effect(WINDOW_ID);
    assert!(c.plugin_can_open_window(Owner::Device(device)));
    assert_eq!(window_errors(&mut c), 0, "an insert alone opens no window");
    // The list of before: the effect is new.
    c.open_new_plugin_window(&[]);
    assert_eq!(window_errors(&mut c), 1);
    assert_eq!(window_errors(&mut c), 0, "one time");
    // Nothing is new.
    let before = c.plugin_list();
    c.open_new_plugin_window(&before);
    assert_eq!(window_errors(&mut c), 0);
    // Two new plugins, like in a rack.
    c.duplicate_device(device).unwrap();
    drop(c.compile_graph(48_000));
    c.open_new_plugin_window(&[]);
    assert_eq!(window_errors(&mut c), 0);
    // A plugin without a window.
    let before = c.plugin_list();
    let choice = DeviceChoice::Plugin(GAIN_ID.into());
    c.insert_device(ChannelTarget::Track(track), None, &choice)
        .unwrap();
    drop(c.compile_graph(48_000));
    c.open_new_plugin_window(&before);
    assert_eq!(window_errors(&mut c), 0);
}

#[test]
fn an_undo_of_the_insert_forgets_the_window() {
    let (mut c, ..) = with_effect(WINDOW_ID);
    c.open_new_plugin_window(&[]);
    c.undo().unwrap();
    assert_eq!(window_errors(&mut c), 0);
    assert!(c.plugin_links.asked_window().is_none());
}

/// A VST3 plugin in its own process tells after its start that it has a window.
#[test]
fn a_new_plugin_without_a_known_window_waits() {
    let (mut c, _, device) = with_effect(GAIN_ID);
    c.open_new_plugin_window(&[]);
    assert_eq!(window_errors(&mut c), 0);
    assert!(
        c.plugin_links
            .asked_window()
            .is_some_and(|(owner, _)| owner == Owner::Device(device))
    );
    let too_early = Instant::now() - 2 * super::super::plugin_links::NEW_WINDOW_WAIT;
    c.plugin_links.ask_window(Owner::Device(device), too_early);
    assert_eq!(window_errors(&mut c), 0);
    assert!(c.plugin_links.asked_window().is_none(), "the wish ends");
}
