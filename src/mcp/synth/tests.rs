use serde_json::{Value, json};
use sounder_engine::InstrumentKind;

use crate::controller::{Controller, InstrumentChoice, NewTrack, offline_controller};
use crate::mcp::Answer;
use crate::mcp::agent::Agent;
use crate::mcp::agent::tests::{call, json_of};
use crate::mcp::paths::Roots;

/// Add a MIDI track with the instrument `instrument` and give its number.
fn track(agent: &mut Agent, c: &mut Controller, instrument: &str) -> u32 {
    let added = json_of(call(
        agent,
        c,
        "track_add",
        json!({ "kind": "midi", "instrument": instrument }),
    ));
    added["track"].as_u64().unwrap() as u32
}

/// Give the error text of an answer.
pub(super) fn error_of(answer: Answer) -> String {
    match answer {
        Answer::Error(text) => text,
        other => panic!("{other:?}"),
    }
}

/// Give the text of parameter `name` in a read.
fn text_of<'a>(read: &'a Value, name: &str) -> &'a str {
    read["params"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .and_then(|p| p["text"].as_str())
        .unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn a_synth_v2_patch_is_read_and_written_in_one_undo_step() {
    let mut c = offline_controller();
    let mut agent = Agent::new(Roots::default());
    let t = track(&mut agent, &mut c, "synth");
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": t }),
    ));
    assert_eq!(read["synth"], "Synth v2", "{read}");
    assert!(read["params"].as_array().unwrap().len() > 100);
    assert_eq!(read["fx_chain"].as_array().unwrap().len(), 10);
    assert_eq!(read["waves"]["oscillators"].as_array().unwrap().len(), 3);
    assert!(read["mods"]["routes"].as_array().unwrap().is_empty());
    assert!(!text_of(&read, "Filter 1 cutoff").is_empty());
    let depth = c.history_depth();
    let patch = json!({
        "params": { "Filter 1 cutoff": "800 Hz", "Unison voices": "4" },
        "fx_chain": [{ "fx": "distortion", "on": true }],
        "mods": { "routes": [{ "source": "LFO 3", "target": "Filter 1 cutoff", "amount": 0.3 }] },
        "waves": { "oscillators": [{ "osc": 1, "table": { "factory": true, "name": "Basic Shapes" } }] },
        "route": { "links": [
            { "from": "Osc 1", "to": "Filter 1" },
            { "from": "Filter 1", "to": "Out", "level": 0.8 },
        ] },
    });
    // A dry run checks and changes nothing.
    let dry = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": t, "patch": patch, "dry_run": true }),
    ));
    assert!(dry["changes"].as_array().unwrap().len() >= 6, "{dry}");
    assert_eq!(c.history_depth(), depth);
    let written = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": t, "patch": patch }),
    ));
    assert!(
        written["summary"]
            .as_str()
            .unwrap()
            .contains("one undo step"),
        "{written}"
    );
    assert_eq!(c.history_depth(), depth + 1);
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": t }),
    ));
    assert_eq!(text_of(&read, "Filter 1 cutoff"), "800 Hz");
    assert_eq!(text_of(&read, "Unison voices"), "4");
    assert_eq!(text_of(&read, "Osc 1 table"), "User");
    assert_eq!(read["fx_chain"][0]["fx"], "Distortion", "{read}");
    assert_eq!(read["fx_chain"][0]["on"], true);
    let route = &read["mods"]["routes"][0];
    assert_eq!(
        (&route["source"], &route["target"]),
        (&json!("LFO 3"), &json!("Filter 1 cutoff"))
    );
    assert_eq!(read["mods"]["lfos"][0]["name"], "LFO 3");
    let table = &read["waves"]["oscillators"][0]["table"];
    assert_eq!(
        (&table["name"], &table["factory"]),
        (&json!("Basic Shapes"), &json!(true))
    );
    assert_eq!(read["route"]["links"].as_array().unwrap().len(), 2);
    // The read is a correct write: it changes nothing.
    let same = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": t, "patch": read }),
    ));
    assert!(
        same["summary"].as_str().unwrap().starts_with("No change"),
        "{same}"
    );
    assert_eq!(c.history_depth(), depth + 1);
    // The list form of `params` works as the object form.
    json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": t, "patch": { "params": [{ "name": "Filter 1 cutoff", "text": "2 kHz" }] } }),
    ));
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": t }),
    ));
    assert_eq!(text_of(&read, "Filter 1 cutoff"), "2.00 kHz");
    call(&mut agent, &mut c, "undo", json!({}));
    call(&mut agent, &mut c, "undo", json!({}));
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": t, "only_changed": true }),
    ));
    assert!(
        read["mods"]["routes"].as_array().unwrap().is_empty(),
        "{read}"
    );
    assert!(read["params"].as_array().unwrap().is_empty(), "{read}");
}

#[test]
fn a_wrong_patch_gives_each_error_with_its_path_and_changes_nothing() {
    let mut c = offline_controller();
    let mut agent = Agent::new(Roots::default());
    let t = track(&mut agent, &mut c, "synth");
    let depth = c.history_depth();
    let error = error_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": t, "patch": {
            "params": { "Filter 1 cutoff": "900 Hz", "Nothing": 1 },
            "mods": { "routes": [{ "source": "LFO 99", "target": "Filter 1 cutoff" },
                                 { "source": "LFO 3", "target": "Nowhere" }] },
            "waves": { "oscillators": [{ "osc": 5 }] },
            "route": { "links": [{ "from": "Out", "to": "Filter 1" }] },
            "patch": { "name": "No" },
            "colour": "red",
        } }),
    ));
    for path in [
        "params.Nothing:",
        "mods.routes[0].source:",
        "mods.routes[1].target:",
        "waves.oscillators[0].osc:",
        "route.links[0]:",
        "patch:",
        "colour:",
    ] {
        assert!(error.contains(path), "{path} in {error}");
    }
    assert!(
        error.starts_with("The patch has 7 errors. Nothing changed."),
        "{error}"
    );
    assert_eq!(c.history_depth(), depth);
    // A drum machine is not a synth of the tools.
    let drums = track(&mut agent, &mut c, "drums");
    let error = error_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": drums }),
    ));
    assert!(error.contains("Use params_read"), "{error}");
}

#[test]
fn supernova_and_sounder_patch_states_are_read_and_written() {
    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::catalog::Scanner::InProcess,
        None,
        false,
    ));
    let mut agent = Agent::new(Roots::default());
    let nova = track(
        &mut agent,
        &mut c,
        &format!("plugin:{}", sounder_supernova::ID),
    );
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": nova }),
    ));
    assert_eq!(read["synth"], "Supernova", "{read}");
    assert!(read.get("route").is_none() && read.get("fx_chain").is_none());
    assert_eq!(read["waves"]["oscillators"].as_array().unwrap().len(), 1);
    let cutoff = sounder_engine::instrument_model_params(
        c.project()
            .track(sounder_engine::TrackId(nova))
            .unwrap()
            .instrument
            .as_ref()
            .unwrap(),
    )[sounder_supernova::index::CUTOFF]
        .name;
    json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": nova, "patch": {
            "params": { cutoff: 1200 },
            "mods": { "routes": [{ "source": "LFO 3", "target": cutoff, "amount": -0.25, "bipolar": true }] },
        } }),
    ));
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": nova }),
    ));
    assert_eq!(read["mods"]["routes"][0]["bipolar"], true, "{read}");
    assert_eq!(read["mods"]["routes"][0]["amount"], -0.25);
    assert_eq!(read["mods"]["lfos"].as_array().unwrap().len(), 1);
    // Supernova has one user wavetable: its wavetable oscillator plays it.
    json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": nova, "patch": { "waves": { "oscillators": [
            { "osc": 1, "table": { "factory": true, "name": "Vowels AEIOU" } }
        ] } } }),
    ));
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": nova }),
    ));
    assert_eq!(
        read["waves"]["oscillators"][0]["table"]["name"],
        "Vowels AEIOU"
    );
    assert_eq!(text_of(&read, "Table"), "User");
    assert_eq!(text_of(&read, "Table mix"), "100 %");
    let error = error_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": nova, "patch": { "waves": { "oscillators": [{ "osc": 2 }] } } }),
    ));
    assert!(
        error.contains("waves.oscillators[0].osc: give the oscillator 1 to 1."),
        "{error}"
    );

    let patch_track = c
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Patch))),
            None,
        )
        .unwrap()
        .0;
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": patch_track }),
    ));
    assert_eq!(read["synth"], "Sounder Patch");
    assert_eq!(read["patch_errors"], json!([]), "{read}");
    let (module, params) = read["patch_params"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, p)| {
            p.as_object()
                .is_some_and(|p| p.values().any(Value::is_number))
        })
        .map(|(m, p)| (m.clone(), p.clone()))
        .unwrap();
    let (param, value) = params
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, v)| v.is_number())
        .map(|(p, v)| (p.clone(), v.as_f64().unwrap()))
        .unwrap();
    let new = if value > 0.0 {
        value / 2.0
    } else {
        value + 0.1
    };
    json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": patch_track, "patch": {
            "patch": { "name": "Mine", "voices": 4 },
            "patch_params": { module.clone(): { param.clone(): new } },
        } }),
    ));
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": patch_track }),
    ));
    assert_eq!(
        (&read["patch"]["name"], &read["patch"]["voices"]),
        (&json!("Mine"), &json!(4))
    );
    let now = read["patch_params"][&module][&param].as_f64().unwrap();
    assert!((now - new).abs() < 1e-4, "{now} {new}");
    // A cable to a module that does not exist does not compile.
    let mut graph = read["patch"]["graph"].clone();
    graph["cables"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "from": 999, "output": 0, "to": 1, "input": 0 }));
    let error = error_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": patch_track, "patch": { "patch": { "graph": graph } } }),
    ));
    assert!(error.contains("patch: "), "{error}");
}

#[test]
fn mod_route_adds_changes_and_removes_a_route_by_names() {
    let mut c = offline_controller();
    let mut agent = Agent::new(Roots::default());
    let t = track(&mut agent, &mut c, "synth");
    let depth = c.history_depth();
    let added = json_of(call(
        &mut agent,
        &mut c,
        "mod_route",
        json!({ "track": t, "source": "LFO 3", "target": "Filter 1 cutoff", "amount": 0.4,
                "settings": { "rate": 0.25, "shape": "sine" } }),
    ));
    assert_eq!(added["route"], 1, "{added}");
    assert_eq!(added["mods"]["lfos"][0]["settings"]["rate"], 0.25);
    assert_eq!(c.history_depth(), depth + 1);
    let changed = json_of(call(
        &mut agent,
        &mut c,
        "mod_route",
        json!({ "track": t, "action": "change", "source": "LFO 3", "target": "Filter 1 cutoff",
                "amount": -0.2, "bipolar": true }),
    ));
    let text = changed["routes"][0].as_str().unwrap();
    assert!(
        text.contains("LFO 3 → Filter 1 cutoff -20 %, bipolar"),
        "{text}"
    );
    // An unknown source changes nothing, also not its settings.
    let error = error_of(call(
        &mut agent,
        &mut c,
        "mod_route",
        json!({ "track": t, "source": "LFO 77", "target": "Filter 1 cutoff" }),
    ));
    assert!(error.contains("is not a source"), "{error}");
    let error = error_of(call(
        &mut agent,
        &mut c,
        "mod_route",
        json!({ "track": t, "source": "Env 4", "target": "Filter 1 cutoff",
                "settings": { "colour": 1 } }),
    ));
    assert!(error.contains("Unknown envelope setting"), "{error}");
    assert_eq!(c.history_depth(), depth + 2);
    let removed = json_of(call(
        &mut agent,
        &mut c,
        "mod_route",
        json!({ "track": t, "action": "remove", "route": 1 }),
    ));
    assert_eq!(removed["routes"], json!([]), "{removed}");
}

#[test]
fn mod_route_takes_the_lfo_shape_of_synth_patch_read() {
    // D111: `mode: "Free"` and `points` as a list of objects (the read
    // shape) failed. Only the `x:y` text worked.
    let mut c = offline_controller();
    let mut agent = Agent::new(Roots::default());
    let t = track(&mut agent, &mut c, "synth");
    let added = json_of(call(
        &mut agent,
        &mut c,
        "mod_route",
        json!({ "track": t, "source": "LFO 3", "target": "Filter 1 cutoff", "amount": 0.4,
                "settings": { "mode": "Free", "rate": 0.5,
                              "points": [{ "x": 0.0, "y": 0.0 }, { "x": 0.25, "y": 1.0, "curve": 0.5 },
                                         { "x": 0.5, "y": 0.0, "step": true }] } }),
    ));
    let lfo = &added["mods"]["lfos"][0];
    assert_eq!(lfo["settings"]["mode"], "Free", "{added}");
    assert_eq!(lfo["points"][1]["curve"], 0.5, "{added}");
    assert_eq!(lfo["points"][2]["step"], true, "{added}");
    // The full read object of the LFO goes back in unchanged.
    let again = json_of(call(
        &mut agent,
        &mut c,
        "mod_route",
        json!({ "track": t, "action": "change", "source": "LFO 3", "target": "Filter 1 cutoff",
                "settings": lfo }),
    ));
    assert_eq!(&again["mods"]["lfos"][0], lfo, "{again}");
}

#[test]
fn wavetable_make_makes_tables_from_formulas_harmonics_and_factory_names() {
    let mut c = offline_controller();
    let mut agent = Agent::new(Roots::default());
    let t = track(&mut agent, &mut c, "synth");
    let formula = json_of(call(
        &mut agent,
        &mut c,
        "wavetable_make",
        json!({ "track": t, "osc": 1, "formula": "sin(2*pi*x)*(1-y)+(2*x-1)*y", "frames": 16,
                "name": "Sine to saw" }),
    ));
    assert_eq!(formula["table"]["frames"], 16, "{formula}");
    assert_eq!(formula["table"]["name"], "Sine to saw");
    assert_eq!(formula["wave"], "Table");
    let morph = json_of(call(
        &mut agent,
        &mut c,
        "wavetable_make",
        json!({ "track": t, "osc": 2, "harmonics": [[1.0], [1.0, 0.5, 0.33, 0.25, 0.2]],
                "morph": "spectral", "frames": 32 }),
    ));
    assert_eq!(morph["table"]["frames"], 32, "{morph}");
    let frames = json_of(call(
        &mut agent,
        &mut c,
        "wavetable_make",
        json!({ "track": t, "osc": 3, "harmonics": [[1.0, 0.0, 0.3], [0.0, 1.0]] }),
    ));
    assert_eq!(frames["table"]["frames"], 2, "{frames}");
    // Formula and harmonic tables keep their recipe: the files keep no samples (D130).
    let owner = crate::controller::mods::ModOwner::Track(sounder_engine::TrackId(t));
    let waves = c.waves(owner).unwrap().into_owned();
    let recipes: Vec<bool> = (waves.tables.iter())
        .map(|table| table.as_ref().unwrap().recipe().is_some())
        .collect();
    assert_eq!(recipes, [true, true, true]);
    let factory = json_of(call(
        &mut agent,
        &mut c,
        "wavetable_make",
        json!({ "track": t, "osc": 3, "factory": "Basic Shapes" }),
    ));
    assert_eq!(factory["table"]["factory"], true, "{factory}");
    for (args, part) in [
        (
            json!({ "track": t, "osc": 1, "factory": "Basic Shapes", "formula": "x" }),
            "Give one source",
        ),
        (
            json!({ "track": t, "osc": 4, "factory": "Basic Shapes" }),
            "`osc` must be",
        ),
        (
            json!({ "track": t, "osc": 1, "factory": "Nothing" }),
            "Basic Shapes",
        ),
        (
            json!({ "track": t, "osc": 1, "formula": "sin(" }),
            "The formula has an error",
        ),
        (
            json!({ "track": t, "osc": 1, "harmonics": [[0.0]] }),
            "silence",
        ),
    ] {
        let error = error_of(call(&mut agent, &mut c, "wavetable_make", args));
        assert!(error.contains(part), "{part} in {error}");
    }
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": t }),
    ));
    let names: Vec<&Value> = read["waves"]["oscillators"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| &o["table"]["name"])
        .collect();
    assert_eq!(
        names,
        [
            &json!("Sine to saw"),
            &json!("Harmonics"),
            &json!("Basic Shapes")
        ]
    );
}

/// The loop of an agent: `timbre_compare` gives moves, `render_variants`
/// measures them against the sample, the best goes in with
/// `synth_patch_write`, and the distance to the sample goes down.
#[test]
fn a_measured_loop_brings_a_dark_lead_closer_to_a_bright_sample() {
    let mut c = offline_controller();
    let dir = sounder_test_dir::TestDir::new("synth-loop");
    let mut agent = Agent::new(Roots {
        allowed: vec![dir.to_path_buf()],
    });
    let t = track(&mut agent, &mut c, "synth");
    let clip = json_of(call(
        &mut agent,
        &mut c,
        "clip_create",
        json!({ "track": t, "bar": 1, "bars": 1 }),
    ));
    call(
        &mut agent,
        &mut c,
        "notes_write",
        json!({ "clip": clip["clip"], "notes": [{ "pitch": 57, "start": 0.0, "length": 3.5 }] }),
    );
    let write = |agent: &mut Agent, c: &mut Controller, patch: Value| {
        json_of(call(
            agent,
            c,
            "synth_patch_write",
            json!({ "track": t, "patch": patch }),
        ))
    };
    write(
        &mut agent,
        &mut c,
        json!({ "params": { "Filter 1 cutoff": "6 kHz" } }),
    );
    let render = json_of(call(
        &mut agent,
        &mut c,
        "render",
        json!({ "range": "1-1", "track": t, "tail_seconds": 0 }),
    ));
    let sample = dir.join("bright lead.wav");
    std::fs::copy(render["files"][0]["file"].as_str().unwrap(), &sample).unwrap();
    write(
        &mut agent,
        &mut c,
        json!({ "params": { "Filter 1 cutoff": "250 Hz" } }),
    );
    let compare = |agent: &mut Agent, c: &mut Controller| {
        json_of(call(
            agent,
            c,
            "timbre_compare",
            json!({ "path": sample, "track": t, "range": "1-1", "image": false }),
        ))
    };
    let before = compare(&mut agent, &mut c);
    let far = before["difference"]["mfcc_distance"].as_f64().unwrap();
    let moves = before["moves"].as_array().unwrap();
    assert!(moves.len() >= 2, "{before}");
    assert!(
        moves
            .iter()
            .any(|m| m["what"].as_str().unwrap().starts_with("Filter 1 cutoff")),
        "{before}"
    );
    assert!(moves.iter().any(|m| m["tool"] == "mod_route"), "{before}");
    let mut args = before["try"]["args"].clone();
    args["images"] = json!(false);
    let variants = json_of(call(&mut agent, &mut c, "render_variants", args.clone()));
    let best = variants["closest"]["variant"].as_u64().unwrap() as usize;
    let best_distance = variants["closest"]["mfcc_distance"].as_f64().unwrap();
    let now = variants["now"]["reference_distance"]["mfcc"]
        .as_f64()
        .unwrap();
    assert!(best_distance < now, "{variants}");
    write(&mut agent, &mut c, args["values"][best - 1].clone());
    let after = compare(&mut agent, &mut c);
    let near = after["difference"]["mfcc_distance"].as_f64().unwrap();
    assert!(near < far, "{far} -> {near}: {after}");
}

#[test]
fn the_fm6_routing_is_read_and_written_by_operator_numbers() {
    use sounder_fm6::index;

    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::catalog::Scanner::InProcess,
        None,
        false,
    ));
    let mut agent = Agent::new(Roots::default());
    let fm = track(&mut agent, &mut c, &format!("plugin:{}", sounder_fm6::ID));
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": fm }),
    ));
    assert_eq!(read["fm_routing"]["routing"], "Algorithm", "{read}");
    assert!(read["kit"].is_object(), "{read}");
    // The matrix: operator 8 into 1, feedback on 8, two carriers.
    json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": fm, "patch": { "fm_routing": {
            "links": [{ "from": 8, "to": 1, "level": 0.5 }, { "from": 8, "to": 8, "level": 0.25 }],
            "outputs": [{ "op": 1, "level": 1 }, { "op": 7, "level": 0.5 }],
        } } }),
    ));
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": fm }),
    ));
    let routing = &read["fm_routing"];
    assert_eq!(routing["routing"], "Matrix");
    assert_eq!(routing["links"].as_array().unwrap().len(), 2, "{routing}");
    assert_eq!(routing["outputs"][1], json!({ "op": 7, "level": 0.5 }));
    // An algorithm, then its copy into the matrix in one write.
    json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": fm, "patch": { "fm_routing": { "algorithm": 5 } } }),
    ));
    let params = |c: &Controller| {
        c.project()
            .track(sounder_engine::TrackId(fm))
            .unwrap()
            .instrument
            .as_ref()
            .unwrap()
            .params
            .clone()
    };
    assert_eq!(params(&c)[index::ROUTING], 0.0);
    assert_eq!(params(&c)[index::ALGORITHM], 4.0);
    json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": fm, "patch": { "fm_routing": { "copy_algorithm": true } } }),
    ));
    let values = params(&c);
    assert_eq!(values[index::ROUTING], 1.0);
    assert_eq!(values[index::fm(2, 1)], 1.0);
    assert_eq!(values[index::OUT1 + 4], 1.0);
    let error = error_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": fm, "patch": { "fm_routing": { "links": [{ "from": 9, "to": 1, "level": 2 }] } } }),
    ));
    assert!(error.contains("fm_routing.links[0].level"), "{error}");
    assert!(error.contains("fm_routing.links[0].from"), "{error}");
}

/// D98: "Voice mode" Legato through `param_set` keeps the track sounding.
#[test]
fn supernova_plays_in_legato_after_param_set() {
    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::catalog::Scanner::InProcess,
        None,
        false,
    ));
    let mut agent = Agent::new(Roots::default());
    let nova = track(
        &mut agent,
        &mut c,
        &format!("plugin:{}", sounder_supernova::ID),
    );
    let clip = json_of(call(
        &mut agent,
        &mut c,
        "clip_create",
        json!({ "track": nova, "bar": 1, "bars": 1 }),
    ));
    call(
        &mut agent,
        &mut c,
        "notes_write",
        json!({ "clip": clip["clip"], "notes": [
            { "pitch": 57, "start": 0.0, "length": 2.0 },
            { "pitch": 60, "start": 1.5, "length": 2.0 },
        ] }),
    );
    let mut levels = Vec::new();
    for mode in ["Poly", "Mono", "Legato"] {
        let set = json_of(call(
            &mut agent,
            &mut c,
            "param_set",
            json!({ "track": nova, "param": "Voice mode", "value": mode }),
        ));
        assert_eq!(set["text"], mode, "{set}");
        let render = json_of(call(
            &mut agent,
            &mut c,
            "render",
            json!({ "range": "1-1", "track": nova, "tail_seconds": 0 }),
        ));
        let lufs = render["files"][0]["analysis"]["loudness_lufs"]
            .as_f64()
            .unwrap_or_else(|| panic!("a loudness: {render}"));
        levels.push(lufs);
    }
    // The three modes play the same notes: the loudness stays within a few dB.
    for lufs in &levels {
        assert!(
            (lufs - levels[0]).abs() < 4.0 && *lufs > -40.0,
            "{levels:?}"
        );
    }
}

/// Give an offline controller with the synth plugins of Sounder in its catalog.
fn plugin_controller() -> Controller {
    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::catalog::Scanner::InProcess,
        None,
        false,
    ));
    c
}

#[test]
fn the_mono_sequencer_and_filter_2_are_read_and_written() {
    let mut c = plugin_controller();
    let mut agent = Agent::new(Roots::default());
    let mono = track(&mut agent, &mut c, &format!("plugin:{}", sounder_mono::ID));
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": mono }),
    ));
    assert_eq!(read["sequencer"]["on"], false, "{read}");
    assert!(read["sequencer"]["lane"].is_null());
    let depth = c.history_depth();
    json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": mono, "patch": {
            "sequencer": { "on": true, "steps": [
                { "note": 0, "accent": true },
                { "note": 12, "gate": 1.0, "slide": true },
                { "note": 7, "velocity": 0.5 },
                { "gate": 0 },
            ] },
            "params": { "Filter 2 type": "Diode", "Filter routing": "Parallel" },
        } }),
    ));
    assert_eq!(c.history_depth(), depth + 1);
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": mono }),
    ));
    let sequencer = &read["sequencer"];
    assert_eq!(sequencer["on"], true, "{read}");
    assert_eq!(sequencer["lane"], "Lane 1");
    assert_eq!(sequencer["steps"].as_array().unwrap().len(), 4);
    assert_eq!(sequencer["steps"][1]["slide"], true);
    assert_eq!(sequencer["steps"][2]["velocity"], 0.5);
    assert_eq!(sequencer["steps"][3]["gate"], 0.0);
    assert_eq!(text_of(&read, "Filter 2 type"), "Diode");
    assert_eq!(read["mods"]["lanes"][0]["settings"]["mode"], "Notes");
    // A route by names onto the cutoff of filter 2, from the note lane.
    let added = json_of(call(
        &mut agent,
        &mut c,
        "mod_route",
        json!({ "track": mono, "source": "Lane 1", "target": "Filter 2 cutoff", "amount": 0.3 }),
    ));
    assert_eq!(added["route"], 1, "{added}");
    let error = error_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": mono, "patch": { "sequencer": { "steps": [{ "note": 99 }] } } }),
    ));
    assert!(error.contains("sequencer.steps[0].note"), "{error}");
    // D116: the checks read the notes of the steps, not the held key.
    let clip = json_of(call(
        &mut agent,
        &mut c,
        "clip_create",
        json!({ "track": mono, "bar": 1, "bars": 1 }),
    ));
    call(
        &mut agent,
        &mut c,
        "notes_write",
        json!({ "clip": clip["clip"], "notes": [{ "pitch": 48, "start": 0.0, "length": 1.0 }] }),
    );
    let range = crate::mcp::music::range_of(&c, None).unwrap();
    let part = range.parts.iter().find(|p| p.track.0 == mono).unwrap();
    let pitches: Vec<u8> = part.notes.iter().map(|n| n.pitch).collect();
    assert_eq!(pitches, [48, 60, 55], "{:?}", part.notes);
    assert_eq!(range.notices.len(), 1);
    assert!(range.notices[0].1.contains("note sequencer"));
}

#[test]
fn an_mdrc_patch_is_read_and_written_by_names() {
    let mut c = plugin_controller();
    let mut agent = Agent::new(Roots::default());
    let id = format!("plugin:{}", sounder_mdrc::ID);
    let mdrc = track(&mut agent, &mut c, &id);
    json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": mdrc, "patch": { "params": {
            "Osc 1 wave": "Saw+Pulse",
            "Osc 2 attack": "24 ms",
            "Voice mode": "Unison",
            "Chip": "8580",
            "Cutoff": 0.3,
        } } }),
    ));
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": mdrc }),
    ));
    for (name, text) in [
        ("Osc 1 wave", "Saw+Pulse"),
        ("Osc 2 attack", "24 ms"),
        ("Voice mode", "Unison"),
        ("Chip", "8580"),
        ("Cutoff", "30 %"),
    ] {
        assert_eq!(text_of(&read, name), text);
    }
}

#[test]
fn the_workstation_zones_are_read_and_written_with_allowed_files() {
    let mut c = plugin_controller();
    let drums = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums");
    let mut agent = Agent::new(Roots {
        allowed: vec![drums.clone()],
    });
    let ws = track(
        &mut agent,
        &mut c,
        &format!("plugin:{}", sounder_workstation::ID),
    );
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": ws }),
    ));
    assert_eq!(read["zones"], json!([]), "{read}");
    let kick = drums.join("kick.wav");
    json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": ws, "patch": { "zones": [
            { "file": kick, "root": 36, "keys": [36, 36] },
            { "file": drums.join("snare.wav"), "root": 38, "keys": [38, 38], "group": 0 },
            { "file": drums.join("snare.wav"), "root": 38, "keys": [38, 38], "group": 1, "tune": 25 },
        ] } }),
    ));
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": ws }),
    ));
    let zones = read["zones"].as_array().unwrap();
    assert_eq!(zones.len(), 3, "{read}");
    assert_eq!(zones[2]["group"], 1);
    assert_eq!(text_of(&read, "Osc 1 sample"), "User");
    // Keep the sample of zone 1 and move it; drop the others.
    json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": ws, "patch": { "zones": [{ "zone": 1, "keys": [35, 36], "gain": -3 }] } }),
    ));
    let read = json_of(call(
        &mut agent,
        &mut c,
        "synth_patch_read",
        json!({ "track": ws }),
    ));
    assert_eq!(read["zones"][0]["keys"], json!([35, 36]), "{read}");
    assert_eq!(read["zones"][0]["file"], kick.to_string_lossy().as_ref());
    // A file outside the allowed folders is refused.
    let error = error_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": ws, "patch": { "zones": [{ "file": "/etc/passwd" }] } }),
    ));
    assert!(!error.is_empty());
    // The Mod kit of Workstation by names.
    let added = json_of(call(
        &mut agent,
        &mut c,
        "mod_route",
        json!({ "track": ws, "source": "LFO 2", "target": "Cutoff", "amount": 0.2 }),
    ));
    assert_eq!(added["route"], 1, "{added}");
    // Another synth has no zones.
    let mono = track(&mut agent, &mut c, &format!("plugin:{}", sounder_mono::ID));
    let error = error_of(call(
        &mut agent,
        &mut c,
        "synth_patch_write",
        json!({ "track": mono, "patch": { "zones": [] } }),
    ));
    assert!(error.contains("has no sample zones"), "{error}");
}

#[test]
fn a_preset_for_another_instrument_names_the_new_track() {
    // D108: a Supernova preset on a Synth v2 track makes a new track, but
    // the answer named the old track and its device with 0 changes.
    let mut c = plugin_controller();
    let mut agent = Agent::new(Roots::default());
    let t = track(&mut agent, &mut c, "synth");
    let path = crate::presets::factory_root()
        .expect("the factory presets")
        .join("org.sounder.supernova")
        .join("Tri Mod Bell.sounderpreset");
    let answer = json_of(call(
        &mut agent,
        &mut c,
        "device_add",
        json!({ "key": format!("preset:{}", path.display()), "track": t }),
    ));
    let new = answer["new_tracks"][0].as_u64().expect("a new track");
    assert_eq!(answer["preset"]["track"], new, "{answer}");
    assert_eq!(answer["preset"]["device"], "Supernova", "{answer}");
    assert!(
        answer["preset"]["changed_count"].as_u64() > Some(0),
        "{answer}"
    );
    assert!(answer["note"].as_str().is_some(), "{answer}");
}
