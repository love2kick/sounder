//! Devices, presets and parameters.

use super::*;
use crate::browser;
use crate::browser::Category;
use crate::controller::Place;
use crate::mcp::args::param_index;
use crate::mcp::tools::browser::in_category;
use crate::mcp::tools::devices::{DeviceAddArgs, device_place};
use sounder_engine::{ChannelTarget, ReturnId};

#[test]
fn a_preset_on_an_instrument_names_the_device_and_the_changes() {
    // An agent cannot hear a preset: before, `device_add` gave an empty
    // list for a preset that went into the instrument of a track.
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    let path = crate::presets::factory_root()
        .expect("the factory presets")
        .join("builtin.synth2")
        .join("Kick.sounderpreset");
    let key = format!("preset:{}", path.display());
    let answer = call(
        &mut agent,
        &mut c,
        "device_add",
        json!({ "key": key, "track": 1 }),
    );
    let Answer::Json(answer) = answer else {
        panic!("device_add gives JSON: {answer:?}");
    };
    let preset = &answer.get("result").unwrap_or(&answer)["preset"];
    assert_eq!(preset["name"], "Kick", "{answer}");
    assert_eq!(preset["track"], 1, "{answer}");
    assert_eq!(preset["device"], "Synth", "{answer}");
    let changed = preset["changed"].as_array().expect("a list of changes");
    assert!(!changed.is_empty() && changed.len() <= 20, "{answer}");
    assert!(
        changed
            .iter()
            .all(|p| p["param"].is_string() && p["old"] != p["new"])
    );
    assert!(preset["changed_count"].as_u64().unwrap() >= changed.len() as u64);
}

#[test]
fn params_read_gives_the_used_knobs_of_a_patch_with_their_names() {
    // D113: a Sounder Patch effect gave "Knob 1" to "Knob 16".
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    call(
        &mut agent,
        &mut c,
        "device_add",
        json!({ "key": "effect:patchfx", "track": 1 }),
    );
    let device = c.project().track(TrackId(1)).unwrap().devices[0].id;
    let owner = crate::controller::PatchOwner::Device(device);
    c.load_patch(owner, "factory:Spectral smear").unwrap();
    let Answer::Json(read) = call(
        &mut agent,
        &mut c,
        "params_read",
        json!({ "device": device.0 }),
    ) else {
        panic!("params_read gives JSON");
    };
    let read = read.get("result").unwrap_or(&read);
    let names: Vec<&str> = read
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(|p| p["name"].as_str())
        .collect();
    assert_eq!(
        names,
        ["Blur", "Shift", "Freeze", "Whisper", "Mix"],
        "{read}"
    );
    // param_set takes the knob names.
    let Answer::Json(set) = call(
        &mut agent,
        &mut c,
        "param_set",
        json!({ "device": device.0, "param": "Mix", "value": 0.25 }),
    ) else {
        panic!("param_set gives JSON");
    };
    let set = set.get("result").unwrap_or(&set);
    assert_eq!(set["param"], 5, "{set}");
}

/// RP-2: the texts of an amount. A number stays the stored value.
#[test]
fn param_set_reads_percent_and_stored_values() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    let mut ask = |tool: &str, args: Value| json_of(call(&mut agent, &mut c, tool, args));
    ask("track_add", json!({ "kind": "midi" }));
    ask("device_add", json!({ "key": "effect:reverb", "track": 1 }));
    for (value, wanted, text) in [
        (json!("50 %"), 0.5, "50 %"),
        (json!("0.8"), 0.8, "80 %"),
        (json!("50"), 0.5, "50 %"),
        (json!("30%"), 0.3, "30 %"),
        (json!("0.5"), 0.5, "50 %"),
        (json!("1"), 1.0, "100 %"),
        (json!("1 %"), 0.01, "1 %"),
        (json!(0.5), 0.5, "50 %"),
        (json!(50), 1.0, "100 %"),
    ] {
        let set = ask(
            "param_set",
            json!({ "device": 1, "param": "Mix", "value": value }),
        );
        assert_eq!(set["text"], text, "{value}: {set}");
        let got = set["value"].as_f64().unwrap();
        assert!((got - wanted).abs() < 1e-6, "{value}: {set}");
    }
    // The same texts are points of a lane.
    let index = sounder_engine::device_params(sounder_engine::DeviceKind::Reverb)
        .iter()
        .position(|info| info.name == "Mix")
        .unwrap();
    let written = ask(
        "automation_write",
        json!({ "owner": "1", "target": format!("d1:{}", index + 1),
            "points": [{ "beat": 0, "value": "40 %" }, { "beat": 4, "value": "0.7" }] }),
    );
    let points = written["points"].as_array().unwrap();
    let values: Vec<f64> = points.iter().filter_map(|p| p["value"].as_f64()).collect();
    assert!(
        (values[0] - 0.4).abs() < 1e-6 && (values[1] - 0.7).abs() < 1e-6,
        "{written}"
    );
}

/// RP-3: an agent reaches each parameter, and reads why it does nothing now.
#[test]
fn a_band_that_does_not_run_tells_the_reason() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    let mut ask = |tool: &str, args: Value| json_of(call(&mut agent, &mut c, tool, args));
    ask("track_add", json!({ "kind": "midi" }));
    ask(
        "device_add",
        json!({ "key": "effect:distortion", "track": 1 }),
    );
    let mut idle = |name: &str| {
        let read = ask("params_read", json!({ "device": 1 }));
        let list = read.as_array().expect("a list").clone();
        assert_eq!(list.len(), sounder_dsp::effects::distortion::PARAMS.len());
        let param = list.into_iter().find(|p| p["name"] == name).unwrap();
        param.get("idle").cloned()
    };
    assert_eq!(idle("Band 2 drive"), None);
    let reason = json!("Band 3 does not run: `Bands` is 2. Set `Bands` to 3 or more.");
    assert_eq!(idle("Band 3 drive"), Some(reason.clone()));
    let set = ask(
        "param_set",
        json!({ "device": 1, "param": "Band 3 drive", "value": "20 dB" }),
    );
    assert_eq!((&set["text"], &set["idle"]), (&json!("20.0 dB"), &reason));
    ask(
        "param_set",
        json!({ "device": 1, "param": "Bands", "value": "3" }),
    );
    let set = ask(
        "param_set",
        json!({ "device": 1, "param": "Band 3 drive", "value": 10 }),
    );
    assert_eq!(set.get("idle"), None);
}

#[test]
fn the_plugins_category_gives_the_plugin_instruments_too() {
    // D88: the Sounder synths are in the instruments of the browser, so the
    // category `plugins` was empty.
    let entry = browser::Entry {
        name: "Mono".into(),
        detail: String::new(),
        group: "Sounder synths".into(),
        category: Category::Instruments,
        item: browser::BrowserItem::Instrument(crate::controller::InstrumentChoice::Plugin(
            "org.sounder.mono".into(),
        )),
        tags: Vec::new(),
        badge: "",
    };
    assert!(in_category(&entry, Category::Plugins));
    assert!(in_category(&entry, Category::Instruments));
    assert!(!in_category(&entry, Category::AudioEffects));
}

#[test]
fn a_device_of_an_older_project_shows_and_sets_its_new_parameters() {
    // The live companion run of phase 90: the limiter of a project from
    // before phase 87 has 4 values, so `params_read` hid "True peak".
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    let Answer::Json(added) = call(
        &mut agent,
        &mut c,
        "device_add",
        json!({ "key": "effect:limiter", "channel": "master" }),
    ) else {
        panic!("a limiter");
    };
    let added = added.get("result").unwrap_or(&added).clone();
    let id = added["new_devices"][0]["device"].as_u64().unwrap() as u32;
    c.truncate_device_params_for_tests(sounder_model::DeviceId(id), 4);
    let Answer::Json(params) = call(&mut agent, &mut c, "params_read", json!({ "device": id }))
    else {
        panic!("the parameters");
    };
    let params = params.as_array().unwrap();
    assert_eq!(params.len(), 5, "{params:?}");
    assert_eq!(params[4]["name"], "True peak");
    let answer = call(
        &mut agent,
        &mut c,
        "param_set",
        json!({ "device": id, "param": "True peak", "value": "On" }),
    );
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    assert_eq!(
        c.project()
            .device(sounder_model::DeviceId(id))
            .unwrap()
            .params[4],
        1.0
    );
}

#[test]
fn params_by_name_or_number() {
    let infos = sounder_engine::instrument_params(InstrumentKind::Synth);
    assert_eq!(param_index(infos, "cutoff"), Ok(3));
    assert_eq!(param_index(infos, "4"), Ok(3));
    assert!(param_index(infos, "0").is_err());
    assert!(param_index(infos, "nothing").is_err());
    assert!(
        param_index(infos, "e")
            .unwrap_err()
            .contains("more than one")
    );
}

#[test]
fn device_places() {
    let args = |track, channel: Option<&str>, scene, pad| DeviceAddArgs {
        key: String::new(),
        track,
        channel: channel.map(str::to_owned),
        position: None,
        scene,
        pad,
        replace_device: None,
    };
    assert_eq!(
        device_place(&args(Some(2), None, Some(1), None)),
        Ok(Place::Slot(TrackId(2), 0))
    );
    assert_eq!(
        device_place(&args(Some(2), None, None, Some(3))),
        Ok(Place::Pad(TrackId(2), 2))
    );
    assert_eq!(
        device_place(&args(None, Some("master"), None, None)),
        Ok(Place::Chain(ChannelTarget::Master, None))
    );
    assert_eq!(
        device_place(&args(None, Some("r2"), None, None)),
        Ok(Place::Chain(ChannelTarget::Return(ReturnId(2)), None))
    );
    assert!(device_place(&args(None, Some("x"), None, None)).is_err());
    assert!(device_place(&args(Some(1), Some("master"), None, None)).is_err());
}
