//! Tests of the agent tools and the console with a Sounder Patch in a rack chain.

use serde_json::json;
use sounder_engine::{InstrumentKind, TrackId};
use sounder_model::RackOwner;

use crate::console_app::run_window_line;
use crate::controller::{InstrumentChoice, NewTrack, PatchOwner, offline_controller};
use crate::mcp::agent::Agent;
use crate::mcp::agent::tests::{call, json_of};
use crate::mcp::paths::Roots;

/// The tools that exist put a Sounder Patch into a chain, and read and change it
/// by its device number.
#[test]
fn the_tools_read_and_change_a_patch_in_a_chain() {
    let mut c = offline_controller();
    let mut agent = Agent::new(Roots::default());
    let rack = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Rack)));
    let track = c.add_track(rack, None).unwrap().0;
    let args = json!({ "track": track, "chain": 1, "instrument": "patch" });
    json_of(call(&mut agent, &mut c, "chain_instrument", args));
    let model = c.project().rack(RackOwner::Instrument(TrackId(track)));
    let id = model.unwrap().chain_patch_id(0).unwrap();
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "device": id.0 }),
    ));
    assert_eq!(read["synth"], "Sounder Patch", "{read}");
    assert!(read["patch"]["graph"]["modules"].is_array(), "{read}");
    let depth = c.history_depth();
    let write = json!({ "device": id.0, "patch": { "patch": { "voices": 3 } } });
    json_of(call(&mut agent, &mut c, "synth_patch_write", write));
    assert_eq!(c.patch(PatchOwner::Device(id)).unwrap().voices, 3);
    assert_eq!(c.history_depth(), depth + 1);
    let params = json!({ "device": id.0 });
    let read = json_of(call(&mut agent, &mut c, "params_read", params));
    let name = c.patch(PatchOwner::Device(id)).unwrap().knob_name(0);
    assert!(read.to_string().contains(&name), "{read}");
}

/// The console shows the number of the patch in `rack`, and the `patch` and
/// `fxparam` commands take it.
#[test]
fn the_console_edits_a_patch_in_a_chain() {
    let mut c = offline_controller();
    let mut run = |line: String| run_window_line(&mut c, &line);
    run("miditrack rack".into()).unwrap();
    run("chaininst 1 1 patch".into()).unwrap();
    let shown = run("rack 1".into()).unwrap();
    let id = shown
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
        .find(|word| {
            word.strip_prefix('d')
                .is_some_and(|n| n.parse::<u32>().is_ok())
        })
        .unwrap_or_else(|| panic!("{shown}"))
        .to_owned();
    run(format!("patch {id} load factory:Granular cloud")).unwrap();
    let file =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/vocal_word_up.wav");
    let answer = run(format!("patch {id} sample 1 {}", file.display())).unwrap();
    assert!(
        answer.contains("Sample 1 is ready: vocal_word_up.wav"),
        "{answer}"
    );
    assert!(
        answer.contains("Warning: \"Grains\" reads sample 1"),
        "{answer}"
    );
    run(format!("patch {id} sample 1 clear")).unwrap();
    // An effect has no samples: the answer tells who has them.
    run("addfx 1 patchfx".into()).unwrap();
    let effect = c.project().tracks()[0].devices[0].id;
    let line = format!("patch d{} sample 1 {}", effect.0, file.display());
    let error = run_window_line(&mut c, &line).unwrap_err();
    assert!(error.contains("rack chain"), "{error}");
}
