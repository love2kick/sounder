//! The MCP server: AI agents use Sounder through the Model Context Protocol.
//!
//! Two modes:
//!
//! - `sounder --mcp`: no window. The server reads and writes MCP messages on
//!   the standard input and output ([`stdio`]).
//! - In the window: Settings → Agents → "Allow MCP connections" starts a
//!   Streamable HTTP server on `127.0.0.1` with a bearer token ([`server::HttpServer`]).
//!
//! The server runs on its own thread with a Tokio runtime. It never touches
//! the project: it sends each tool call as a [`Call`] through a channel to
//! the thread that owns the [`crate::controller::Controller`] (the window or
//! the loop of [`stdio`]). That thread runs [`agent::Agent::handle`], which
//! makes the same controller calls as the window and the console. A tool
//! call is one undo step with the name "Agent: <tool>".
//!
//! See the section "Use Sounder with an AI agent" in `docs/user-guide.md`.

pub mod agent;
pub mod analysis;
mod args;
pub mod audit;
pub mod checks;
pub mod companion;
#[cfg(test)]
mod describe;
pub mod ears;
pub mod harmony;
pub mod hearing;
mod limits;
pub mod music;
mod numbers;
pub mod paths;
pub mod pictures;
pub mod profile;
pub mod repetition;
pub mod rhythm;
pub mod server;
pub mod stdio;
pub mod synth;
pub mod timbre;
pub mod tools;
pub mod variants;

use std::sync::Arc;

use serde_json::{Map, Value};
use tokio::sync::oneshot;

use crate::project_io::ExportProgress;

/// One tool call from an agent.
#[derive(Debug)]
pub struct Call {
    /// The tool name.
    pub tool: String,
    /// The tool input.
    pub args: Map<String, Value>,
    /// The name of the agent program from the MCP handshake, or `None`.
    pub client: Option<String>,
    /// The channel for the answer. A dropped sender gives the agent an error.
    pub reply: oneshot::Sender<Answer>,
    /// The progress of a long call (`render`). The server reads it for the
    /// progress messages and cancels it when the agent cancels the call.
    pub progress: Arc<ExportProgress>,
}

/// The answer of a tool call.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// A JSON result, with the messages of Sounder during the call.
    Json(Value),
    /// A PNG picture.
    Image(Vec<u8>),
    /// A JSON result with PNG pictures after it.
    Pictures(Value, Vec<Vec<u8>>),
    /// An error text for the agent.
    Error(String),
}

impl Answer {
    /// Give the answer of a result.
    pub fn of(result: Result<Value, String>) -> Self {
        result.map_or_else(Self::Error, Self::Json)
    }

    /// Give the answer in the one shape of all tools (see [`envelope`]),
    /// with `messages` added. A picture alone gets a text with its summary.
    /// An error stays an error.
    #[must_use]
    pub fn in_envelope(self, tool: &str, messages: &[String]) -> Self {
        match self {
            Self::Json(value) => Self::Json(envelope(tool, value, messages)),
            Self::Pictures(value, pictures) => {
                Self::Pictures(envelope(tool, value, messages), pictures)
            }
            Self::Image(png) => Self::Pictures(
                envelope(
                    tool,
                    Value::String("A PNG picture of the window.".into()),
                    messages,
                ),
                vec![png],
            ),
            Self::Error(message) => Self::Error(message),
        }
    }
}

/// The keys of an answer envelope, in their order.
const ENVELOPE_KEYS: [&str; 3] = ["summary", "result", "messages"];

/// Tell if `value` is an answer envelope: an object with only a text
/// `summary`, an object `result` and a list `messages`.
pub fn is_envelope(value: &Value) -> bool {
    value.as_object().is_some_and(|map| {
        map.len() == 3
            && map.get("summary").is_some_and(Value::is_string)
            && map.get("result").is_some_and(Value::is_object)
            && map.get("messages").is_some_and(Value::is_array)
    })
}

/// Give the answer of tool `tool` in the one shape of all tools:
/// `{"summary": "<one line>", "result": {...}, "messages": [...]}`.
///
/// - The `summary` of an object result moves out of it. An object without
///   one gets a summary from its first plain fields.
/// - A text result becomes the summary, with an empty `result`.
/// - A list result goes into `result.items`, another value into `result.value`.
/// - An envelope gets `messages` added.
pub fn envelope(tool: &str, value: Value, messages: &[String]) -> Value {
    let (summary, result, mut old) = match value {
        value if is_envelope(&value) => {
            let Value::Object(mut map) = value else {
                unreachable!("an envelope is an object");
            };
            let text = |v: Option<Value>| v.and_then(|v| v.as_str().map(str::to_owned));
            let summary = text(map.remove("summary")).unwrap_or_default();
            let result = map.remove("result").unwrap_or_default();
            let old = match map.remove("messages") {
                Some(Value::Array(list)) => list,
                _ => Vec::new(),
            };
            (summary, result, old)
        }
        Value::Object(mut map) => {
            let summary = match map.remove("summary") {
                Some(Value::String(text)) if !text.is_empty() => text,
                Some(other) if !other.is_null() => {
                    map.insert("summary_detail".into(), other);
                    auto_summary(tool, &map)
                }
                _ => auto_summary(tool, &map),
            };
            (summary, Value::Object(map), Vec::new())
        }
        Value::String(text) => (text, Value::Object(Map::new()), Vec::new()),
        Value::Array(items) => {
            let summary = format!("{tool}: {} items", items.len());
            let mut map = Map::new();
            map.insert("items".into(), Value::Array(items));
            (summary, Value::Object(map), Vec::new())
        }
        other => {
            let summary = format!("{tool}: {other}");
            let mut map = Map::new();
            map.insert("value".into(), other);
            (summary, Value::Object(map), Vec::new())
        }
    };
    old.extend(messages.iter().cloned().map(Value::String));
    let summary = if summary.is_empty() {
        format!("{tool}: done")
    } else {
        summary
    };
    let mut map = Map::new();
    map.insert("summary".into(), Value::String(summary));
    map.insert("result".into(), result);
    map.insert("messages".into(), Value::Array(old));
    Value::Object(map)
}

/// Give a one-line summary of an object result without one: its `message`
/// or `text`, or its first plain fields.
fn auto_summary(tool: &str, map: &Map<String, Value>) -> String {
    for key in ["message", "text", "note"] {
        if let Some(Value::String(text)) = map.get(key)
            && !text.is_empty()
        {
            return text.clone();
        }
    }
    let parts: Vec<String> = map
        .iter()
        .filter_map(|(key, value)| match value {
            Value::String(text) if text.len() <= 60 => Some(format!("{key} {text}")),
            Value::Number(number) => Some(format!("{key} {number}")),
            Value::Bool(on) => Some(format!("{key} {on}")),
            Value::Array(list) => Some(format!("{key}: {} items", list.len())),
            _ => None,
        })
        .take(4)
        .collect();
    if parts.is_empty() {
        format!("{tool}: done")
    } else {
        format!("{tool}: {}", parts.join(", "))
    }
}

/// Give the text of an answer envelope with its keys in the order of
/// [`ENVELOPE_KEYS`]: the JSON object of `serde_json` sorts its keys.
pub fn envelope_text(value: &Value) -> String {
    if !is_envelope(value) {
        return serde_json::to_string_pretty(value).unwrap_or_default();
    }
    let parts: Vec<String> = ENVELOPE_KEYS
        .iter()
        .map(|key| {
            let inner = serde_json::to_string_pretty(&value[*key]).unwrap_or_default();
            format!("  \"{key}\": {}", inner.replace('\n', "\n  "))
        })
        .collect();
    format!("{{\n{}\n}}", parts.join(",\n"))
}

/// Give the value of a tool from its envelope, as the tool gave it: the
/// `result` with the `summary`, the list of `items`, or the summary text.
/// The old tests read the answers in this shape.
#[cfg(test)]
pub fn unwrap_envelope(value: Value) -> Value {
    if !is_envelope(&value) {
        return value;
    }
    let summary = value["summary"].clone();
    let Value::Object(mut result) = value["result"].clone() else {
        return value;
    };
    if result.is_empty() {
        return summary;
    }
    if result.len() == 1
        && let Some(inner) = result.get("items").or_else(|| result.get("value"))
    {
        return inner.clone();
    }
    result.entry("summary").or_insert(summary);
    Value::Object(result)
}

/// Give the answer of [`unwrap_envelope`].
#[cfg(test)]
pub fn unwrap_answer(answer: Answer) -> Answer {
    match answer {
        Answer::Json(value) => Answer::Json(unwrap_envelope(value)),
        Answer::Pictures(value, pictures) => Answer::Pictures(unwrap_envelope(value), pictures),
        other => other,
    }
}

/// The help text for agents, also a resource of the server.
pub const INSTRUCTIONS: &str = "\
Sounder is a DAW (a program to make music). Call `project_info` first.
Make MIDI tracks with `track_add`, clips with `clip_create` and notes with `notes_write`
(times in beats, 1 beat is a quarter note). Change or make notes with `notes_transform` and
`notes_generate` (they use the scale of `scale_set`). Find instruments, effects and presets with
`browser_search` and add them with `device_add`. Change sounds with `params_read` and
`param_set`. You cannot hear: use `render`, which writes a WAV file and gives an analysis
(peak, loudness, frequency bands, transients, tempo, pitch). A long render sends progress
messages and stops when you cancel the call. Use `console` for the other
functions (the resource sounder://console-help lists them). Each tool call is one undo step.
Each tool answers `{\"summary\": \"<one line>\", \"result\": {...}, \"messages\": [...]}`: the
summary is always there, `result` is an object (a list is in `result.items`), `messages` are the
notices of Sounder during the call.";

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn each_answer_shape_becomes_one_envelope() {
        let object = envelope("t", json!({ "summary": "Loud.", "lufs": -9.0 }), &[]);
        assert_eq!(object["summary"], "Loud.");
        assert_eq!(object["result"], json!({ "lufs": -9.0 }));
        assert!(is_envelope(&object));
        let text = envelope("t", json!("Done."), &["A note.".into()]);
        assert_eq!(text["summary"], "Done.");
        assert_eq!(text["result"], json!({}));
        assert_eq!(text["messages"], json!(["A note."]));
        let list = envelope("t", json!([1, 2]), &[]);
        assert_eq!(list["result"]["items"], json!([1, 2]));
        let plain = envelope("track_add", json!({ "track": 3, "name": "Bass" }), &[]);
        assert_eq!(plain["summary"], "track_add: name Bass, track 3");
        // An envelope keeps its shape and gets the new messages.
        let again = envelope("t", text.clone(), &["Two.".into()]);
        assert_eq!(again["messages"], json!(["A note.", "Two."]));
        assert_eq!(again["summary"], "Done.");
        let picture = Answer::Image(vec![1]).in_envelope("screenshot", &[]);
        assert!(matches!(picture, Answer::Pictures(ref v, _) if is_envelope(v)));
        assert!(matches!(
            Answer::Error("No.".into()).in_envelope("t", &[]),
            Answer::Error(_)
        ));
    }

    #[test]
    fn the_envelope_text_has_the_keys_in_order() {
        let value = envelope("t", json!({ "summary": "S", "a": [1] }), &[]);
        let text = envelope_text(&value);
        let at = |key: &str| text.find(&format!("\"{key}\"")).unwrap();
        assert!(
            at("summary") < at("result") && at("result") < at("messages"),
            "{text}"
        );
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), value);
    }
}
