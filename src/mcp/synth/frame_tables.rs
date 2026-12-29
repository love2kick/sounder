//! The part `frame_tables` of a synth patch: the wave, pitch, pulse and cutoff tables of MDRC.

use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use sounder_mdrc::FrameTables;

use super::plan::Errors;
use crate::controller::table_edit::{TableEdit, TableName};

/// Give the part: each table with its steps and settings. The steps count from 1.
pub(super) fn frame_tables_json(tables: &FrameTables) -> Value {
    let table = |name: TableName| {
        let table = name.read(tables);
        let mut part = json!({
            "steps": table.steps,
            "speed": table.speed,
            "loop": table.loop_step,
            "release": table.release,
        });
        if let Some(oscillators) = table.oscillators {
            part["oscillators"] = json!(oscillators);
        }
        (name.name().to_owned(), part)
    };
    Value::Object(TableName::ALL.into_iter().map(table).collect::<Map<_, _>>())
}

/// One table in a write.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TableArg {
    steps: Option<Vec<Value>>,
    speed: Option<usize>,
    #[serde(rename = "loop", default, deserialize_with = "given")]
    loop_step: Option<Option<usize>>,
    #[serde(default, deserialize_with = "given")]
    release: Option<Option<usize>>,
    oscillators: Option<Vec<usize>>,
}

/// Read a field that is there: `null` is a value (`Some(None)`).
fn given<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Option<usize>>, D::Error> {
    Option::deserialize(value).map(Some)
}

/// Give the text of a step. A number in the pitch table is an offset in semitones.
fn step_text(name: TableName, step: &Value) -> String {
    match (step.as_i64(), step.as_str()) {
        (Some(semitones), _) if name == TableName::Pitch => format!("{semitones:+}"),
        (_, Some(text)) => text.to_owned(),
        _ => step.to_string(),
    }
}

/// Read a write of the part: `old` with the named tables and fields of `value`.
pub(super) fn plan_frame_tables(
    old: &FrameTables,
    value: &Value,
    errors: &mut Errors,
) -> Option<FrameTables> {
    const EXAMPLE: &str = "{\"pitch\": {\"steps\": [\"+0\", \"+4\", \"+7\"], \"loop\": 1}}";
    let Some(parts) = value.as_object() else {
        errors.add(
            "frame_tables",
            format!("give an object with tables, for example {EXAMPLE}."),
        );
        return None;
    };
    let count = errors.0.len();
    let mut tables = *old;
    for (key, value) in parts {
        let path = format!("frame_tables.{key}");
        let Some(name) = TableName::parse(key) else {
            errors.add(
                &path,
                "not a frame table. Use wave, pitch, pulse or cutoff.",
            );
            continue;
        };
        let arg: TableArg = match serde_json::from_value(value.clone()) {
            Ok(arg) => arg,
            Err(e) => {
                errors.add(&path, e);
                continue;
            }
        };
        let edit = TableEdit {
            steps: arg
                .steps
                .map(|steps| steps.iter().map(|step| step_text(name, step)).collect()),
            speed: arg.speed,
            loop_step: arg.loop_step,
            release: arg.release,
            oscillators: arg.oscillators,
        };
        if let Err(list) = edit.apply(name, &mut tables) {
            for (field, message) in list {
                errors.add(&format!("{path}.{field}"), message);
            }
        }
    }
    (errors.0.len() == count).then_some(tables)
}

/// Give the tables that are on in words, for example `pitch 4 steps, cutoff 2 steps`.
pub(super) fn frame_tables_text(tables: &FrameTables) -> String {
    let on: Vec<String> = TableName::ALL
        .into_iter()
        .filter_map(|name| {
            let count = name.read(tables).steps?.len();
            (count > 0).then(|| format!("{} {count} steps", name.name()))
        })
        .collect();
    if on.is_empty() {
        "off".to_owned()
    } else {
        on.join(", ")
    }
}
