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

/// Run a tool and give its result and its messages.
fn with_messages(agent: &mut Agent, c: &mut Controller, tool: &str, args: Value) -> (Value, Value) {
    let (reply, answer) = tokio::sync::oneshot::channel();
    let Value::Object(args) = args else {
        panic!("the input is an object");
    };
    let call = Call {
        tool: tool.into(),
        args,
        client: None,
        reply,
        progress: Arc::default(),
    };
    agent.handle(c, call);
    match raw_answer(answer) {
        Answer::Json(value) | Answer::Pictures(value, _) => {
            (value["result"].clone(), value["messages"].clone())
        }
        other => panic!("{other:?}"),
    }
}

/// D240: a value outside the range goes to the limit, and one message tells it.
#[test]
fn a_value_outside_the_range_goes_to_the_limit_with_one_message() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    let limiter = crate::controller::DeviceChoice::Builtin(sounder_engine::DeviceKind::Limiter);
    let device = c
        .insert_device(ChannelTarget::Master, None, &limiter)
        .unwrap();
    let set = |value| json!({ "device": device.0, "param": "Gain", "value": value });
    for value in [json!(-8), json!("-8 dB")] {
        let (result, messages) = with_messages(&mut agent, &mut c, "param_set", set(value));
        assert_eq!(result["value"], 0.0);
        let text = messages[0].as_str().unwrap();
        assert!(text.starts_with("Gain: -8.0 dB is outside"), "{text}");
        assert!(text.contains("Sounder used 0.0 dB."), "{text}");
        assert_eq!(messages.as_array().unwrap().len(), 1);
    }
    let (_, messages) = with_messages(&mut agent, &mut c, "param_set", set(json!(3)));
    assert_eq!(messages, json!([]));

    let points = |values: &[f64]| -> Vec<Value> {
        let points = values.iter().enumerate();
        points
            .map(|(beat, value)| json!({ "beat": beat, "value": value }))
            .collect()
    };
    let target = format!("d{}:1", device.0);
    let write = |values: &[f64]| json!({ "owner": "master", "target": target, "points": points(values), "replace": true });
    let args = write(&[-8.0, 3.0, -2.0]);
    let (result, messages) = with_messages(&mut agent, &mut c, "automation_write", args);
    assert_eq!(result["points"][0]["value"], 0.0);
    assert_eq!(messages.as_array().unwrap().len(), 1, "{messages}");
    let text = messages[0].as_str().unwrap();
    assert!(text.contains("2 of 3 values are outside"), "{text}");
    let (_, messages) = with_messages(&mut agent, &mut c, "automation_write", write(&[1.0]));
    assert_eq!(messages, json!([]));

    // The low and the high value of a shape, and a level in dB as a number.
    let shape = json!({ "kind": "pump", "from": 0, "to": 4, "low": -12, "high": 1 });
    let args = json!({ "owner": "master", "target": "volume", "shape": shape });
    let (_, messages) = with_messages(&mut agent, &mut c, "automation_write", args);
    let text = messages[0].as_str().unwrap();
    assert!(text.contains("-12 is outside"), "{text}");
    assert!(text.contains("`-6db`"), "{text}");
}

#[test]
fn a_synth_patch_tells_the_values_that_it_put_to_the_limit() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    let synth = crate::controller::InstrumentChoice::Builtin(InstrumentKind::Synth2);
    let track = c
        .add_track(crate::controller::NewTrack::Midi(Some(synth)), None)
        .unwrap();
    let patch = json!({ "params": { "Filter 1 cutoff": 90000 } });
    let args = json!({ "track": track.0, "patch": patch });
    let (_, messages) = with_messages(&mut agent, &mut c, "synth_patch_write", args);
    let text = messages[0].as_str().unwrap();
    assert!(
        text.starts_with("Filter 1 cutoff: 90.00 kHz is outside"),
        "{text}"
    );
}

/// A tool that renders on a worker thread gives the messages of its start too.
#[test]
fn render_variants_tells_the_values_that_it_put_to_the_limit() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let limiter = crate::controller::DeviceChoice::Builtin(sounder_engine::DeviceKind::Limiter);
    let device = c
        .insert_device(ChannelTarget::Master, None, &limiter)
        .unwrap();
    let args = json!({
        "change": "param", "device": device.0, "param": "Gain", "values": [-8, 6],
        "range": "1-1", "images": false,
    });
    let (_, messages) = with_messages(&mut agent, &mut c, "render_variants", args);
    assert_eq!(messages.as_array().unwrap().len(), 1, "{messages}");
    let text = messages[0].as_str().unwrap();
    assert!(text.starts_with("Gain: -8.0 dB is outside"), "{text}");
}
