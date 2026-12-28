//! Tests of the loads of the sample zones: the project and the plugin have the same zones.

use std::path::Path;

use super::*;
use crate::controller::mods::ModOwner;
use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

/// A Workstation that runs and has a zone.
fn workstation() -> (Controller, ModOwner, Owner) {
    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::catalog::Scanner::InProcess,
        None,
        false,
    ));
    let choice = InstrumentChoice::Plugin(sounder_workstation::ID.into());
    let track = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
    drop(c.compile_graph(48_000));
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums/kick.wav");
    let owner = ModOwner::Track(track);
    c.add_zone_files(owner, &[file], 60).unwrap();
    (c, owner, Owner::Instrument(track))
}

/// The tune of the zone in the running plugin.
fn live_tune(c: &mut Controller, plugin: Owner) -> f32 {
    let live = c.plugins.live_state(plugin).unwrap();
    decode_zones(&String::from_utf8_lossy(&live)).zones[0].tune
}

/// Move the tune to `tune` as a step of a drag.
fn drag(c: &mut Controller, owner: ModOwner, tune: f32) {
    let mut map = c.zones(owner).unwrap();
    map.zones[0].tune = tune;
    c.drag_zones(owner, map, "0 tune").unwrap();
    assert_eq!(c.zones(owner).unwrap().zones[0].tune, tune);
}

/// Let the zones wait for a time that does not come in a test.
fn hold(c: &mut Controller) {
    c.zone_loads.next = Some(Instant::now() + Duration::from_secs(1_000));
}

#[test]
fn a_drag_is_one_undo_step_and_its_last_zones_go_into_the_plugin() {
    let (mut c, owner, plugin) = workstation();
    let depth = c.history_depth();
    hold(&mut c);
    for step in 1..=300 {
        drag(&mut c, owner, step as f32);
    }
    assert_eq!(c.history_depth(), depth + 1);
    assert_eq!(live_tune(&mut c, plugin), 0.0);
    let due = c.next_due().unwrap();
    c.zones_tick(due - Duration::from_millis(1));
    assert_eq!(live_tune(&mut c, plugin), 0.0);
    c.zones_tick(due);
    assert_eq!(live_tune(&mut c, plugin), 300.0);
    assert_eq!(c.zone_loads.due(), None);
    // After the pause the first step of a drag loads at once.
    c.zone_loads.next = Some(Instant::now());
    drag(&mut c, owner, 7.0);
    assert_eq!(live_tune(&mut c, plugin), 7.0);
    // Another value is another step.
    let mut map = c.zones(owner).unwrap();
    map.zones[0].gain = -3.0;
    c.drag_zones(owner, map, "0 gain").unwrap();
    assert_eq!(c.history_depth(), depth + 2);
}

#[test]
fn an_undo_and_a_redo_change_the_zones_of_the_plugin() {
    let (mut c, owner, plugin) = workstation();
    for hold_first in [true, false] {
        c.end_edit();
        if hold_first {
            hold(&mut c);
        } else {
            c.zone_loads.next = None;
        }
        drag(&mut c, owner, 50.0);
        c.undo().unwrap();
        assert_eq!(live_tune(&mut c, plugin), 0.0);
        c.store_plugin_states();
        assert_eq!(c.zones(owner).unwrap().zones[0].tune, 0.0);
        c.redo().unwrap();
        assert_eq!(live_tune(&mut c, plugin), 50.0);
        c.undo().unwrap();
    }
}

/// A read or another edit of the state comes after the zones that wait.
#[test]
fn a_save_and_a_kit_edit_have_the_zones_that_wait() {
    let (mut c, owner, plugin) = workstation();
    hold(&mut c);
    drag(&mut c, owner, 20.0);
    let waiting = c.plugin_ref(plugin).unwrap().state.clone();
    c.store_plugin_states();
    assert_eq!(live_tune(&mut c, plugin), 20.0);
    // The state of the step was the one of the save, bit for bit.
    assert_eq!(c.plugin_ref(plugin).unwrap().state, waiting);

    hold(&mut c);
    drag(&mut c, owner, 30.0);
    let mut mods = sounder_modkit::ModPatch::default();
    let source = sounder_modkit::Source::Lfo(2);
    mods.routes.push(sounder_modkit::Route::new(source, 3, 0.4));
    c.set_mods(owner, mods).unwrap();
    assert_eq!(live_tune(&mut c, plugin), 30.0);
    assert_eq!(c.zones(owner).unwrap().zones[0].tune, 30.0);
}
