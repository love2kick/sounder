//! Tests of the part `frame_tables` of a synth patch.

use serde_json::{Value, json};
use sounder_engine::InstrumentKind;

use super::tests::error_of;
use crate::controller::{Controller, InstrumentChoice, NewTrack, offline_controller};
use crate::mcp::agent::Agent;
use crate::mcp::agent::tests::{call, json_of};
use crate::mcp::paths::Roots;

/// Give a controller with an MDRC track, and the number of the track.
fn with_mdrc() -> (Controller, Agent, u32) {
    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::catalog::Scanner::InProcess,
        None,
        false,
    ));
    let choice = InstrumentChoice::Plugin(sounder_mdrc::ID.to_owned());
    let track = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap().0;
    (c, Agent::new(Roots::default()), track)
}

fn read(agent: &mut Agent, c: &mut Controller, track: u32) -> Value {
    let args = json!({ "track": track, "only_changed": true });
    json_of(call(agent, c, "synth_patch_read", args))["frame_tables"].clone()
}

#[test]
fn an_agent_reads_and_writes_the_frame_tables() {
    let (mut c, mut agent, track) = with_mdrc();
    let off = read(&mut agent, &mut c, track);
    assert_eq!(off["wave"]["steps"], json!([]), "{off}");
    let depth = c.history_depth();
    let write = json!({ "track": track, "patch": {
        "params": { "Cutoff": 0.5 },
        "mods": { "routes": [{ "source": "LFO 1", "target": "Cutoff", "amount": 0.2 }] },
        "frame_tables": {
            "pitch": { "steps": [0, "+7", -12, "k1"], "loop": 1, "speed": 2, "oscillators": [1, 3] },
            "cutoff": { "steps": ["=1900", "-60*8"] }
        }
    } });
    json_of(call(&mut agent, &mut c, "synth_patch_write", write));
    assert_eq!(c.history_depth(), depth + 1, "one undo step");
    let on = read(&mut agent, &mut c, track);
    assert_eq!(
        on["pitch"],
        json!({ "steps": ["+0", "+7", "-12", "k1"], "speed": 2, "loop": 1, "release": null, "oscillators": [1, 3] })
    );
    assert_eq!(on["cutoff"]["steps"], json!(["=1900", "-60*8"]), "{on}");
    assert!(on["cutoff"].get("oscillators").is_none(), "{on}");

    // The shape of the read is a write, and it changes nothing.
    let depth = c.history_depth();
    let same = json!({ "track": track, "patch": { "frame_tables": on } });
    json_of(call(&mut agent, &mut c, "synth_patch_write", same));
    assert_eq!(c.history_depth(), depth);

    // Only the named fields change: `null` takes the loop away, no steps turn a table off.
    let write = json!({ "track": track, "patch": { "frame_tables": {
        "pitch": { "loop": null }, "cutoff": { "steps": [] }
    } } });
    json_of(call(&mut agent, &mut c, "synth_patch_write", write));
    let now = read(&mut agent, &mut c, track);
    assert_eq!(now["pitch"]["loop"], Value::Null);
    assert_eq!(now["pitch"]["speed"], 2);
    assert_eq!(now["cutoff"]["steps"], json!([]));
    c.undo().unwrap();
    c.undo().unwrap();
    assert_eq!(read(&mut agent, &mut c, track), off);
}

#[test]
fn a_wrong_table_gives_its_path_and_changes_nothing() {
    let (mut c, mut agent, track) = with_mdrc();
    let write = json!({ "track": track, "patch": { "frame_tables": {
        "wave": { "steps": ["N", "TP", "Q"] },
        "pitch": { "steps": ["+7"], "loop": 2 },
        "pulse": { "steps": [7] },
        "cutoff": { "stepz": [] },
        "lamp": {}
    } } });
    let error = error_of(call(&mut agent, &mut c, "synth_patch_write", write));
    for path in [
        "frame_tables.wave.steps[2]: `Q`",
        "frame_tables.pitch.loop: no step 2",
        "frame_tables.pulse.steps[0]: `7`",
        "frame_tables.cutoff: unknown field",
        "frame_tables.lamp: not a frame table",
    ] {
        assert!(error.contains(path), "{path} in {error}");
    }
    assert_eq!(read(&mut agent, &mut c, track)["wave"]["steps"], json!([]));

    let choice = InstrumentChoice::Builtin(InstrumentKind::Synth2);
    let other = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap().0;
    let write = json!({ "track": other, "patch": { "frame_tables": {} } });
    let error = error_of(call(&mut agent, &mut c, "synth_patch_write", write));
    assert!(error.contains("has no frame tables"), "{error}");
}
