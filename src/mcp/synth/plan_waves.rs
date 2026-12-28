//! The plan of the wavetables and of the FM routing.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Map, Value};
use sounder_core::wave::{FRAME_SIZE, MAX_REMAP_POINTS, TableData, WavePatch};
use sounder_fm6::algorithms::OPERATORS;
use sounder_fm6::index;

use super::Synth;
use super::plan::{Errors, from_json};
use super::plan_mods::points;

/// The wavetables of a synth for [`plan_waves`].
pub(super) struct WavePlace<'a> {
    /// The tables now.
    pub(super) old: &'a WavePatch,
    /// The number of oscillators with a user table.
    pub(super) oscillators: usize,
    /// The parameter changes that make an oscillator play its user table.
    pub(super) table_params: &'a dyn Fn(usize) -> Vec<(usize, f32)>,
}

/// The keys of `fm_routing`. A read gives the first and the last one, a write uses the others.
const ROUTING_KEYS: [&str; 6] = [
    "routing",
    "algorithm",
    "links",
    "outputs",
    "copy_algorithm",
    "help",
];

/// Read `fm_routing` of an FM6 into `params`: `links` and `outputs` (the
/// full matrix, the routing "Matrix"), `algorithm` (1 to 32, the routing
/// "Algorithm") or `copy_algorithm`.
pub(super) fn plan_fm_routing(
    synth: &Synth<'_>,
    value: &Value,
    params: &mut BTreeMap<usize, f32>,
    errors: &mut Errors,
) {
    let Value::Object(map) = value else {
        errors.add(
            "fm_routing",
            "give an object with `links` and `outputs`, `algorithm` or `copy_algorithm`.",
        );
        return;
    };
    for key in map.keys() {
        if !ROUTING_KEYS.contains(&key.as_str()) {
            errors.add(
                &format!("fm_routing.{key}"),
                format!(
                    "not a part of the routing. Use {}.",
                    ROUTING_KEYS[1..5].join(", ")
                ),
            );
        }
    }
    if map.get("copy_algorithm").and_then(Value::as_bool) == Some(true) {
        let algorithm = synth.value(index::ALGORITHM);
        params.extend(sounder_fm6::matrix_values(
            algorithm,
            synth.value(index::FEEDBACK),
        ));
    }
    if let Some(algorithm) = map.get("algorithm").filter(|v| !v.is_string()) {
        match algorithm.as_u64() {
            Some(number @ 1..=32) => {
                params.insert(index::ALGORITHM, number as f32 - 1.0);
                params.insert(index::ROUTING, 0.0);
            }
            _ => errors.add("fm_routing.algorithm", "give an algorithm 1 to 32."),
        }
    }
    if map.contains_key("links") || map.contains_key("outputs") {
        FmMatrix::read(map, errors).write(params);
    }
}

/// The matrix of the FM6: the levels between the operators and of the outputs.
#[derive(Default)]
struct FmMatrix {
    /// `cells[to][from]`.
    cells: [[f32; OPERATORS]; OPERATORS],
    outs: [f32; OPERATORS],
}

impl FmMatrix {
    /// Read `links` and `outputs`. A part that is not given is silent.
    fn read(map: &Map<String, Value>, errors: &mut Errors) -> Self {
        let mut matrix = Self::default();
        for (key, list) in [("links", map.get("links")), ("outputs", map.get("outputs"))] {
            let Some(list) = list else { continue };
            let Some(items) = list.as_array() else {
                errors.add(&format!("fm_routing.{key}"), "give a list.");
                continue;
            };
            for (i, item) in items.iter().enumerate() {
                let path = format!("fm_routing.{key}[{i}]");
                let level = level_of(&path, item, errors);
                if key == "links" {
                    let from = operator_of(&path, item, "from", errors);
                    let to = operator_of(&path, item, "to", errors);
                    if let (Some(from), Some(to), Some(level)) = (from, to, level) {
                        matrix.cells[to - 1][from - 1] = level;
                    }
                } else if let (Some(op), Some(level)) =
                    (operator_of(&path, item, "op", errors), level)
                {
                    matrix.outs[op - 1] = level;
                }
            }
        }
        matrix
    }

    /// Give the matrix as parameter values.
    fn write(&self, params: &mut BTreeMap<usize, f32>) {
        params.insert(index::ROUTING, 1.0);
        for (to, (row, out)) in self.cells.iter().zip(self.outs).enumerate() {
            for (from, level) in row.iter().enumerate() {
                params.insert(index::fm(from + 1, to + 1), *level);
            }
            params.insert(index::OUT1 + to, out);
        }
    }
}

/// Read an operator number from the field `key` of `item`.
fn operator_of(path: &str, item: &Value, key: &str, errors: &mut Errors) -> Option<usize> {
    match item.get(key).and_then(Value::as_u64) {
        Some(op @ 1..=8) => Some(op as usize),
        _ => {
            errors.add(
                &format!("{path}.{key}"),
                format!("give an operator 1 to {OPERATORS}."),
            );
            None
        }
    }
}

/// Read the `level` of `item`.
fn level_of(path: &str, item: &Value, errors: &mut Errors) -> Option<f32> {
    match item.get("level").and_then(Value::as_f64) {
        Some(level) if (0.0..=1.0).contains(&level) => Some(level as f32),
        _ => {
            errors.add(&format!("{path}.level"), "give a level from 0 to 1.");
            None
        }
    }
}

/// Read `waves`: `{"oscillators": [{"osc": 1, "table": ..., "remap": [...]}]}`.
/// Give the new patch and the parameter changes that make an oscillator
/// with a new table play it.
pub(super) fn plan_waves(
    place: &WavePlace<'_>,
    value: &Value,
    errors: &mut Errors,
    changes: &mut Vec<String>,
) -> Option<(WavePatch, Vec<(usize, f32)>)> {
    let waves = place.old;
    let Some(list) = value.get("oscillators").and_then(Value::as_array) else {
        errors.add(
            "waves",
            "give `oscillators`: a list of {\"osc\": 1, \"table\": ..., \"remap\": [...]}.",
        );
        return None;
    };
    let count = errors.0.len();
    let mut new = waves.clone();
    let mut params = Vec::new();
    for (i, item) in list.iter().enumerate() {
        let path = format!("waves.oscillators[{i}]");
        let osc = match item.get("osc").and_then(Value::as_u64) {
            Some(osc) if (1..=place.oscillators as u64).contains(&osc) => osc as usize - 1,
            _ => {
                errors.add(
                    &format!("{path}.osc"),
                    format!("give the oscillator 1 to {}.", place.oscillators),
                );
                continue;
            }
        };
        match item.get("table") {
            None => {}
            Some(Value::Null) => {
                if new.tables[osc].take().is_some() {
                    changes.push(format!("Osc {}: no user table", osc + 1));
                }
            }
            Some(table) => {
                let old = waves.tables[osc].as_deref();
                if let Some(table) = plan_table(&format!("{path}.table"), table, old, errors)
                    && Some(&table) != old
                {
                    changes.push(format!(
                        "Osc {}: table '{}' with {} frames",
                        osc + 1,
                        table.name,
                        table.frame_count()
                    ));
                    params.extend((place.table_params)(osc));
                    new.tables[osc] = Some(Arc::new(table));
                }
            }
        }
        if let Some(remap) = item.get("remap")
            && let Some(points) = points(&format!("{path}.remap"), remap, MAX_REMAP_POINTS, errors)
        {
            new.remaps[osc] = points;
        }
    }
    (errors.0.len() == count).then_some((new.normalized(), params))
}

/// Read a table: `{"factory": true, "name": "<factory name>"}`, `{"name":
/// ..., "samples": [...]}`, or the current table by its name.
fn plan_table(
    path: &str,
    value: &Value,
    old: Option<&TableData>,
    errors: &mut Errors,
) -> Option<TableData> {
    let name = value.get("name").and_then(Value::as_str).unwrap_or("Table");
    if let Some(samples) = value.get("samples") {
        let samples: Vec<f32> = from_json(&format!("{path}.samples"), samples, errors)?;
        if samples.is_empty() || !samples.len().is_multiple_of(FRAME_SIZE) {
            errors.add(
                path,
                format!("`samples` has frames of {FRAME_SIZE} samples, one after the other."),
            );
            return None;
        }
        return TableData::new(name, samples).or_else(|| {
            errors.add(path, "the table has no frame.");
            None
        });
    }
    if value.get("factory").and_then(Value::as_bool) == Some(true) {
        return sounder_dsp::wavefactory::table(name).or_else(|| {
            errors.add(path, format!("no factory wavetable '{name}'. Use wavetable_make with `factory` to see the names."));
            None
        });
    }
    match old {
        Some(old) if old.name == name => Some(old.clone()),
        _ => {
            errors.add(
                path,
                "give `samples`, or `factory: true` with a factory name. Use wavetable_make for formulas and harmonics.",
            );
            None
        }
    }
}
