//! Automation and modulation.

use super::*;
use crate::mcp::tools::project_info::project_info;
use sounder_engine::ChannelTarget;

#[test]
fn an_agent_adds_and_reads_mod_kit_routes_with_the_console() {
    let mut c = crate::controller::offline_controller();
    let track = c
        .add_track(
            crate::controller::NewTrack::Midi(Some(crate::controller::InstrumentChoice::Builtin(
                InstrumentKind::Synth2,
            ))),
            None,
        )
        .unwrap();
    let mut agent = Agent::new(Roots::default());
    let line = format!(r#"mod {track} add "LFO 1" "Filter 1 cutoff" 0.4 bipolar"#);
    let answer = call(&mut agent, &mut c, "console", json!({ "line": line }));
    let Answer::Json(Value::String(text)) = answer else {
        panic!("a text: {answer:?}");
    };
    assert_eq!(text, "1: LFO 1 → Filter 1 cutoff +40 %, bipolar");
    let routes = c
        .mods(crate::controller::mods::ModOwner::Track(track))
        .unwrap()
        .mods
        .into_owned()
        .routes;
    assert_eq!(routes.len(), 1);
    assert!(routes[0].bipolar);
}

/// RP-9: the tools and the console give each modulator its own name, which stays.
#[test]
fn the_modulators_have_the_same_names_in_the_tools_and_the_console() {
    let mut c = crate::controller::offline_controller();
    let track = c.add_track(crate::controller::NewTrack::Audio, None);
    let track = track.unwrap();
    let mut agent = Agent::new(Roots::default());
    let mut console = |c: &mut Controller, line: &str| -> String {
        match call(&mut agent, c, "console", json!({ "line": line })) {
            Answer::Json(Value::String(text)) => text,
            other => panic!("a text: {other:?}"),
        }
    };
    let first = c.project().next_device_id();
    assert!(console(&mut c, &format!("addfx {track} lfo")).contains("LFO 1 on"));
    let second = c.project().next_device_id();
    assert!(console(&mut c, &format!("addfx {track} lfo")).contains("LFO 2 on"));
    console(&mut c, &format!("removefx {first}"));
    let list = console(&mut c, &format!("fx {track}"));
    assert!(list.contains(&format!("1. {second} LFO 2")), "{list}");
    assert!(console(&mut c, "mixer").contains(&format!("{second} LFO 2")));

    let info = project_info(&c);
    assert_eq!(info["tracks"][0]["devices"][0]["name"], "LFO 2");
    let args = json!({ "device": second.0, "target": "volume", "amount": 0.4 });
    let mut agent = Agent::new(Roots::default());
    let answer = call(&mut agent, &mut c, "modulation_set", args);
    assert!(format!("{answer:?}").contains("LFO 2 moves"), "{answer:?}");
    let groups = c.automation_groups(ChannelTarget::Track(track));
    assert!(groups.iter().any(|g| g.name == "LFO 2"));
}

/// RP-11: the tool sets the depth and the directions of a target in one undo step.
#[test]
fn the_modulation_tool_sets_the_directions() {
    let mut c = crate::controller::offline_controller();
    let track = c.add_track(crate::controller::NewTrack::Audio, None);
    let mut agent = Agent::new(Roots::default());
    let lfo = c.project().next_device_id().0;
    let line = json!({ "line": format!("addfx {} lfo", track.unwrap()) });
    call(&mut agent, &mut c, "console", line);
    let bipolar = |c: &Controller| {
        project_info(c)["tracks"][0]["devices"][0]["modulation"][0]["bipolar"].clone()
    };
    let mut set = |c: &mut Controller, args: Value| {
        format!("{:?}", call(&mut agent, c, "modulation_set", args))
    };
    set(
        &mut c,
        json!({ "device": lfo, "target": "volume", "amount": 0.4 }),
    );
    assert_eq!(bipolar(&c), json!(true));
    let steps = c.history_labels().0.len();
    let args = json!({ "device": lfo, "target": "volume", "amount": 0.3, "bipolar": false });
    set(&mut c, args);
    assert_eq!(bipolar(&c), json!(false));
    assert_eq!(c.history_labels().0.len(), steps + 1);
    // A call without `bipolar` keeps the directions.
    set(
        &mut c,
        json!({ "device": lfo, "target": "volume", "amount": 0.2 }),
    );
    assert_eq!(bipolar(&c), json!(false));
    let answer = set(
        &mut c,
        json!({ "device": lfo, "target": "volume", "bipolar": true }),
    );
    assert!(answer.contains("Give the amount"), "{answer}");
    assert_eq!(bipolar(&c), json!(false));
}

#[test]
fn automation_write_takes_the_parameter_texts_of_param_set() {
    // D115: `"value": "200 Hz"` on an instrument parameter failed.
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    let Answer::Json(params) = call(&mut agent, &mut c, "params_read", json!({ "track": 1 }))
    else {
        panic!("params_read gives JSON");
    };
    let params = params.get("result").unwrap_or(&params);
    let cutoff = params
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["unit"] == "Hertz")
        .expect("a parameter in Hz");
    let target = format!("inst:{}", cutoff["param"]);
    let args = json!({
        "owner": "1",
        "target": target,
        "points": [{ "beat": 0.0, "value": "200 Hz" }, { "beat": 4.0, "value": 2000 }],
    });
    let Answer::Json(answer) = call(&mut agent, &mut c, "automation_write", args) else {
        panic!("automation_write takes `200 Hz`");
    };
    let answer = answer.get("result").unwrap_or(&answer);
    let first = answer["points"][0]["value"].as_f64().unwrap();
    assert!((first - 200.0).abs() < 0.5, "{answer}");
    // A wrong text names the parameter.
    let args = json!({
        "owner": "1",
        "target": target,
        "points": [{ "beat": 0.0, "value": "loud" }],
    });
    let Answer::Error(error) = call(&mut agent, &mut c, "automation_write", args) else {
        panic!("`loud` is not a frequency");
    };
    assert!(error.contains("is not a value of"), "{error}");
}

#[test]
fn automation_read_names_the_target_and_gives_its_value() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
    let track = c.project().tracks()[0].id;
    c.set_channel(
        sounder_engine::ChannelTarget::Track(track),
        sounder_engine::ChannelParam::Volume(0.5),
    )
    .unwrap();
    let args = json!({ "owner": track.0.to_string(), "target": "volume" });
    let Answer::Json(read) = call(&mut agent, &mut c, "automation_read", args) else {
        panic!("automation_read gives JSON");
    };
    assert_eq!(read["target"], "Volume");
    assert_eq!(read["value"], 0.5);
    assert_eq!(read["value_text"], "-6.0 dB");
    assert_eq!(read["points"], json!([]));
}
