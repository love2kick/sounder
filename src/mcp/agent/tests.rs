use serde_json::json;
use sounder_engine::{DeviceId, TrackId};
use sounder_model::InstrumentKind;

use super::*;

mod analysis;
mod automation;
mod clips;
mod devices;
mod envelope;
mod limits;
mod packed;
mod renders;
mod tracks;
mod versions;

/// Run one tool call and give its answer.
pub(crate) fn call(agent: &mut Agent, c: &mut Controller, tool: &str, args: Value) -> Answer {
    let (reply, answer) = tokio::sync::oneshot::channel();
    let Value::Object(args) = args else {
        panic!("the input is an object");
    };
    agent.handle(
        c,
        Call {
            tool: tool.into(),
            args,
            client: Some("Test agent".into()),
            reply,
            progress: Arc::default(),
        },
    );
    super::super::unwrap_answer(raw_answer(answer))
}

/// Wait for an answer in its envelope.
fn raw_answer(answer: tokio::sync::oneshot::Receiver<Answer>) -> Answer {
    answer.blocking_recv().expect("an answer")
}

/// Make a project with a synth track that plays a chord in bar 1 and a
/// second synth track that plays in bar 2. Give the JSON of a tool.
fn two_bar_song(agent: &mut Agent, c: &mut Controller) {
    for (bar, pitches) in [(1, [57, 64, 69]), (2, [45, 52, 57])] {
        let Answer::Json(track) = call(agent, c, "track_add", json!({ "kind": "midi" })) else {
            panic!("track_add");
        };
        let Answer::Json(clip) = call(
            agent,
            c,
            "clip_create",
            json!({ "track": track["track"], "bar": bar, "bars": 1 }),
        ) else {
            panic!("clip_create");
        };
        let notes: Vec<Value> = pitches
            .iter()
            .map(|p| json!({ "pitch": p, "start": 0.0, "length": 3.5 }))
            .collect();
        call(
            agent,
            c,
            "notes_write",
            json!({ "clip": clip["clip"], "notes": notes }),
        );
    }
}

pub(crate) fn json_of(answer: Answer) -> Value {
    match answer {
        Answer::Json(value) | Answer::Pictures(value, _) => {
            value.get("result").cloned().unwrap_or(value)
        }
        other => panic!("{other:?}"),
    }
}

/// Give the input of a tool call: the required fields with values that
/// exist in the project of [`extreme_numbers_in_each_tool_argument_change_nothing_bad`],
/// and `field` with `value`.
fn extreme_args(tool: &rmcp::model::Tool, ids: &Value, field: &str, value: &Value) -> Value {
    let mut args = Map::new();
    let required = tool
        .input_schema
        .get("required")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for name in required.iter().filter_map(Value::as_str) {
        let base = match name {
            "track" | "device" | "chain" | "clip" => ids[name].clone(),
            "scene" => json!(1),
            "kind" => json!("midi"),
            "key" => json!("effect:eq"),
            "param" => json!("0"),
            "value" => json!(0.5),
            "owner" => json!("master"),
            "target" => json!("volume"),
            "instrument" => json!("instrument:synth"),
            "transform" => json!({ "transpose": { "semitones": 1 } }),
            "generate" => json!({ "euclid": { "steps": 16, "pulses": 5 } }),
            _ => json!(""),
        };
        args.insert(name.to_owned(), base);
    }
    if args.get("track").is_none() && ["notes_read", "notes_write"].contains(&&*tool.name) {
        args.insert("track".into(), ids["track"].clone());
        args.insert("scene".into(), json!(1));
    }
    args.insert(field.to_owned(), value.clone());
    Value::Object(args)
}
