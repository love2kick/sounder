//! Tests of the frame tables in the project, the plugin and the undo history.

use sounder_engine::InstrumentKind;
use sounder_modkit::{Route, Source};

use super::*;
use crate::controller::synth_edit::{SynthEdit, SynthOwner};
use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

/// Give a controller with a track with an MDRC.
fn with_mdrc() -> (Controller, ModOwner) {
    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::catalog::Scanner::InProcess,
        None,
        false,
    ));
    let choice = InstrumentChoice::Plugin(sounder_mdrc::ID.to_owned());
    let track = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
    (c, ModOwner::Track(track))
}

fn arpeggio() -> FrameTables {
    decode_frame_tables("frametables 1 pitch:o1,s1,l0,r-:+0,+4,+7")
}

/// Start the plugins as an audio output does.
fn run_plugins(c: &mut Controller) {
    drop(c.compile_graph(48_000));
    c.collect_plugins();
}

/// Give the tables that the running plugin has.
fn live(c: &mut Controller, owner: ModOwner) -> FrameTables {
    let plugin = c.mdrc(owner).unwrap();
    let state = c.plugins.live_state(plugin).unwrap();
    decode_frame_tables(&String::from_utf8_lossy(&state))
}

#[test]
fn a_change_is_one_undo_step_and_goes_to_the_plugin() {
    let (mut c, owner) = with_mdrc();
    run_plugins(&mut c);
    assert!(c.frame_tables(owner).unwrap().is_empty());
    let depth = c.history_depth();
    c.set_frame_tables(owner, &arpeggio()).unwrap();
    assert_eq!(c.history_depth(), depth + 1);
    assert_eq!(c.frame_tables(owner).unwrap(), arpeggio());
    assert_eq!(live(&mut c, owner), arpeggio());
    c.set_frame_tables(owner, &arpeggio()).unwrap();
    assert_eq!(c.history_depth(), depth + 1, "the same tables: no step");
    c.undo().unwrap();
    assert!(c.frame_tables(owner).unwrap().is_empty());
    assert!(live(&mut c, owner).is_empty());
    c.redo().unwrap();
    assert_eq!(live(&mut c, owner), arpeggio());
}

#[test]
fn the_tables_the_routes_and_the_values_keep_each_other() {
    let (mut c, owner) = with_mdrc();
    run_plugins(&mut c);
    let ModOwner::Track(track) = owner else {
        panic!("a track");
    };
    let cutoff = sounder_mdrc::index::CUTOFF;
    c.set_frame_tables(owner, &arpeggio()).unwrap();
    c.add_mod_route(owner, Route::new(Source::Lfo(0), cutoff as u16, 0.3))
        .unwrap();
    c.set_instrument_param(track, cutoff, 0.4).unwrap();
    assert_eq!(c.frame_tables(owner).unwrap(), arpeggio());
    assert_eq!(live(&mut c, owner), arpeggio());
    c.set_frame_tables(owner, &FrameTables::default()).unwrap();
    assert_eq!(c.mods(owner).unwrap().mods.routes.len(), 1);

    // A copy for a variant has the same state as the edit.
    let edit = SynthEdit {
        frame_tables: Some(arpeggio()),
        ..SynthEdit::default()
    };
    c.store_plugin_states();
    let copy = c
        .project_with_synth_edit(SynthOwner::Track(track), &edit)
        .unwrap();
    let instrument = copy.track(track).unwrap().instrument.as_ref().unwrap();
    let state = instrument.plugin.as_ref().unwrap().state.as_ref().unwrap();
    let state = String::from_utf8_lossy(state);
    assert_eq!(decode_frame_tables(&state), arpeggio());
    assert_eq!(sounder_synths::kit::decode_kit(&state).routes.len(), 1);
}

#[test]
fn another_instrument_has_no_tables() {
    let mut c = offline_controller();
    let choice = InstrumentChoice::Builtin(InstrumentKind::Synth2);
    let track = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
    let error = c.frame_tables(ModOwner::Track(track)).unwrap_err();
    assert!(error.contains("no frame tables"), "{error}");
    assert!(
        c.set_frame_tables(ModOwner::Track(track), &arpeggio())
            .is_err()
    );
}

#[test]
fn a_drag_is_one_undo_step() {
    let (mut c, owner) = with_mdrc();
    c.set_frame_tables(owner, &arpeggio()).unwrap();
    let depth = c.history_depth();
    for (stroke, steps) in [("a", ["+1", "+2", "+3"]), ("b", ["+4", "+5", "+6"])] {
        for step in steps {
            let line = format!("frametables 1 pitch:o1,s1,l0,r-:+0,{step}");
            c.set_frame_tables_merged(owner, &decode_frame_tables(&line), Some(stroke))
                .unwrap();
        }
    }
    assert_eq!(c.history_depth(), depth + 2);
    c.undo().unwrap();
    c.undo().unwrap();
    assert_eq!(c.frame_tables(owner).unwrap(), arpeggio());
}
