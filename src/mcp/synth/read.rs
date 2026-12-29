//! The tool `synth_patch_read`: the state of a synth as JSON.

use serde_json::{Map, Value, json};
use sounder_core::route::{Link, RoutePatch};
use sounder_core::wave::{FRAME_SIZE, OSCILLATORS, WavePatch};
use sounder_dsp::param::{ParamInfo, Unit};
use sounder_dsp::synth2 as s2;
use sounder_modkit::{MAX_ROUTES, ModPatch, Route, Target};
use sounder_patch::{Graph, Patch};

use super::frame_tables::{frame_tables_json, frame_tables_text};
use super::{Synth, owner_of, plugin_parts, synth_of};
use crate::controller::Controller;
use crate::controller::mods::{ModOwner, SynthKit, describe_route};
use crate::controller::synth_edit::SynthOwner;
use crate::mcp::tools::synths::SynthReadArgs;

/// The keys of a read that a write ignores: they tell, they do not set.
pub(super) const INFO_KEYS: [&str; 9] = [
    "summary",
    "synth",
    "track",
    "device",
    "kit",
    "patch_errors",
    "patch_warnings",
    "note",
    "label",
];

/// Give the values with the defaults of the parameters after them.
pub(super) fn padded(infos: &[ParamInfo], values: &[f32]) -> Vec<f32> {
    let mut values = values.to_vec();
    values.extend(infos.iter().skip(values.len()).map(|info| info.default));
    values
}

/// Give the unit of the `value` of a parameter for people, empty for a
/// plain number.
fn unit_text(info: &ParamInfo) -> &'static str {
    if !info.steps.is_empty() {
        return "step";
    }
    match info.unit {
        Unit::None | Unit::Integer => "",
        Unit::Hertz => "Hz",
        Unit::Seconds => "s",
        Unit::Decibels => "dB",
        Unit::Cents => "ct",
        Unit::Octaves => "oct",
        Unit::Note => "MIDI note",
        Unit::Semitones => "st",
        Unit::Percent => "1 is 100 %",
        Unit::Suffix(suffix) => suffix,
    }
}

/// Give the answer of `synth_patch_read`.
///
/// # Errors
///
/// Gives a message if the owner is not a synth of Sounder.
pub fn read(c: &Controller, args: &SynthReadArgs) -> Result<Value, String> {
    let owner = owner_of(args.track, args.device)?;
    let synth = synth_of(c, owner)?;
    let mut parts = StateParts::default();
    parts.add("synth", json!(synth.name));
    match owner {
        SynthOwner::Track(track) => parts.add("track", json!(track.0)),
        SynthOwner::Device(id) => parts.add("device", json!(id.0)),
    }
    parts.params(&synth, args.only_changed.unwrap_or(false));
    parts.modulation_and_waves(&synth, args.samples.unwrap_or(false));
    parts.own_parts(c, owner, &synth)?;
    if let Some(patch) = &synth.patch {
        parts.patch(c, owner, patch)?;
    }
    Ok(parts.answer(&synth, owner))
}

/// The parts of the state of a synth.
#[derive(Default)]
struct StateParts {
    answer: Map<String, Value>,
    /// The parts of the summary.
    words: Vec<String>,
}

impl StateParts {
    fn add(&mut self, key: &str, value: Value) {
        self.answer.insert(key.into(), value);
    }

    /// Add the parameters: all, or only those that are not at the default.
    fn params(&mut self, synth: &Synth<'_>, only_changed: bool) {
        let changed: Vec<bool> = synth
            .infos
            .iter()
            .enumerate()
            .map(|(i, info)| info.format(synth.value(i)) != info.format(info.default))
            .collect();
        let params: Vec<Value> = synth
            .infos
            .iter()
            .enumerate()
            .filter(|(i, _)| !only_changed || changed[*i])
            .map(|(i, info)| {
                json!({
                    "param": i + 1,
                    "name": info.name,
                    "section": info.group,
                    "value": synth.value(i),
                    "text": info.format(synth.value(i)),
                    "unit": unit_text(info),
                })
            })
            .collect();
        let changed = changed.iter().filter(|c| **c).count();
        self.add("params", json!(params));
        self.words.push(format!(
            "{} parameters ({changed} not at the default)",
            synth.infos.len()
        ));
    }

    /// Add the effects, the Mod kit and the user wavetables.
    fn modulation_and_waves(&mut self, synth: &Synth<'_>, samples: bool) {
        if synth.is_synth2() {
            self.add("fx_chain", fx_chain_json(synth));
        }
        if let Some((kit, mods)) = &synth.kit {
            self.add("mods", mods_json(kit, synth.infos, mods));
            self.add("kit", kit_json(kit));
            self.words
                .push(format!("{} modulation routes", mods.routes.len()));
        }
        if let Some((waves, oscillators)) = &synth.waves {
            self.add("waves", waves_json(waves, *oscillators, samples));
            let tables = waves.tables.iter().flatten().count();
            self.words.push(format!("{tables} user wavetables"));
        }
    }

    /// Add the parts that only one synth has: the sequencer, the zones, the frame tables,
    /// the FM routing and the voice route.
    fn own_parts(
        &mut self,
        c: &Controller,
        owner: SynthOwner,
        synth: &Synth<'_>,
    ) -> Result<(), String> {
        if let Some((_, mods)) = synth.kit.as_ref().filter(|_| synth.is_mono()) {
            let sequencer = plugin_parts::sequencer_json(&synth.values, mods);
            if let Some(steps) = sequencer["steps"].as_array() {
                self.words
                    .push(format!("a sequence of {} steps", steps.len()));
            }
            self.add("sequencer", sequencer);
        }
        if let Some(zones) = &synth.zones {
            self.words
                .push(format!("{} sample zones", zones.zones.len()));
            self.add("zones", plugin_parts::zones_json(zones));
        }
        if let Some(tables) = &synth.frame_tables {
            self.words
                .push(format!("the frame tables {}", frame_tables_text(tables)));
            self.add("frame_tables", frame_tables_json(tables));
        }
        if synth.is_fm6() {
            let routing = fm_routing_json(synth);
            self.words.push(format!(
                "the routing {}",
                routing["routing"].as_str().unwrap_or_default()
            ));
            self.add("fm_routing", routing);
        }
        if let Some(instrument) = synth.instrument.filter(|_| synth.is_synth2()) {
            let links = instrument.route.links.len();
            self.add("route", route_json(c, owner, &instrument.route)?);
            if links > 0 {
                self.words.push(format!("a drawn route with {links} links"));
            }
        }
        Ok(())
    }

    /// Add the patch of Sounder Patch with its errors and warnings.
    fn patch(&mut self, c: &Controller, owner: SynthOwner, patch: &Patch) -> Result<(), String> {
        let value = serde_json::to_value(patch);
        self.add(
            "patch",
            value.map_err(|e| format!("Cannot give the patch: {e}."))?,
        );
        self.add("patch_params", patch_params_json(&patch.graph, ""));
        let errors = sounder_patch::compile(patch)
            .err()
            .map(|e| e.lines)
            .unwrap_or_default();
        self.words.push(format!(
            "{} modules, {} errors",
            patch.graph.module_count(),
            errors.len()
        ));
        self.add("patch_errors", json!(errors));
        if let SynthOwner::Track(track) = owner {
            let warnings = c.grain_warnings(track);
            if !warnings.is_empty() {
                self.words.push(format!("{} warnings", warnings.len()));
                self.add("patch_warnings", json!(warnings));
            }
        }
        Ok(())
    }

    fn answer(mut self, synth: &Synth<'_>, owner: SynthOwner) -> Value {
        let words = self.words.join(", ");
        self.add(
            "summary",
            json!(format!("{} on {}: {words}.", synth.name, owner)),
        );
        self.add(
            "note",
            json!(
                "Give any part of this shape to synth_patch_write: a write changes only the parts and \
                 the parameters that it names. `params` there can be an object {\"<name>\": value}. \
                 A value is a number in the unit of the parameter or a text such as \"800 Hz\" or a step name."
            ),
        );
        Value::Object(self.answer)
    }
}

/// Give the effect chain of a Synth v2: the effects in their order.
fn fx_chain_json(synth: &Synth<'_>) -> Value {
    let list: Vec<Value> = s2::chain_order(&synth.values)
        .into_iter()
        .map(|fx| {
            let (on, knobs) = s2::fx_controls(fx);
            let params: Map<String, Value> = knobs
                .iter()
                .map(|&i| {
                    (
                        s2::PARAMS[i].name.to_owned(),
                        json!(s2::PARAMS[i].format(synth.value(i))),
                    )
                })
                .collect();
            json!({ "fx": fx.name(), "on": synth.value(on) > 0.5, "params": params })
        })
        .collect();
    json!(list)
}

/// Give the Mod kit patch with the names of the sources and the targets.
pub(super) fn mods_json(kit: &SynthKit, infos: &[ParamInfo], mods: &ModPatch) -> Value {
    let routes: Vec<Value> = mods
        .routes
        .iter()
        .enumerate()
        .map(|(i, route)| {
            route_value(
                kit,
                infos,
                route,
                Some(describe_route(kit, infos, &mods.routes, i)),
            )
        })
        .collect();
    let named = |first: usize, prefix: &str, items: Vec<Value>| -> Vec<Value> {
        items
            .into_iter()
            .enumerate()
            .map(|(i, mut item)| {
                item["name"] = json!(format!("{prefix} {}", first + i + 1));
                item
            })
            .collect()
    };
    json!({
        "routes": routes,
        "lfos": named(kit.first_lfo, "LFO", mods.lfos.iter().map(to_json).collect()),
        "envelopes": named(kit.first_envelope, "Env", mods.envelopes.iter().map(to_json).collect()),
        "lanes": named(0, "Lane", mods.lanes.iter().map(to_json).collect()),
        "follower": to_json(&mods.follower),
    })
}

/// Give a value as JSON. The types of the kit always give JSON.
pub(super) fn to_json<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or_default()
}

/// Give one route with the names of its source, target and aux.
pub(super) fn route_value(
    kit: &SynthKit,
    infos: &[ParamInfo],
    route: &Route,
    text: Option<String>,
) -> Value {
    let target = match route.target {
        Target::Param(param) => infos
            .get(usize::from(param))
            .map_or_else(|| format!("{}", param + 1), |i| i.name.to_owned()),
        Target::Route(other) => format!("route {}", other + 1),
    };
    let mut value = json!({
        "source": kit.source_name(route.source),
        "target": target,
        "amount": route.amount,
        "bipolar": route.bipolar,
        "curve": route.curve,
        "aux": kit.source_name(route.aux),
        "on": route.on,
    });
    if let Some(text) = text {
        value["text"] = json!(text);
    }
    value
}

/// Give the sources of the kit and the numbers of its first LFO and envelope.
fn kit_json(kit: &SynthKit) -> Value {
    json!({
        "sources": kit.sources().map(|s| kit.source_name(s)).collect::<Vec<_>>(),
        "first_kit_lfo": format!("LFO {}", kit.first_lfo + 1),
        "first_kit_envelope": format!("Env {}", kit.first_envelope + 1),
        "max_routes": MAX_ROUTES,
    })
}

/// Give the routing of an FM6: the routing step, the algorithm, the
/// matrix links that are not 0 (`from` modulates `to`, the same number is
/// the feedback) and the output levels that are not 0.
fn fm_routing_json(synth: &Synth<'_>) -> Value {
    use sounder_fm6::algorithms::OPERATORS;
    use sounder_fm6::index;

    let matrix = synth.value(index::ROUTING) >= 0.5;
    let mut links = Vec::new();
    let mut outputs = Vec::new();
    for to in 1..=OPERATORS {
        for from in 1..=OPERATORS {
            let level = synth.value(index::fm(from, to));
            if level != 0.0 {
                links.push(json!({ "from": from, "to": to, "level": level }));
            }
        }
        let level = synth.value(index::OUT1 + to - 1);
        if level != 0.0 {
            outputs.push(json!({ "op": to, "level": level }));
        }
    }
    let algorithm = synth.infos[index::ALGORITHM].format(synth.value(index::ALGORITHM));
    json!({
        "routing": if matrix { "Matrix" } else { "Algorithm" },
        "algorithm": algorithm,
        "links": links,
        "outputs": outputs,
        "help": "Write {\"links\": [{\"from\": 2, \"to\": 1, \"level\": 0.5}], \"outputs\": [{\"op\": 1, \"level\": 1}]} for the matrix of 8 operators (a link or output that the write does not name is 0), {\"algorithm\": 5} for an algorithm of the reference, or {\"copy_algorithm\": true} to copy the algorithm into the matrix. The links and outputs play in the routing \"Matrix\" only.",
    })
}

/// Give the wavetables and remap curves of the first `count` oscillators.
/// `samples` adds the samples of each table.
fn waves_json(waves: &WavePatch, count: usize, samples: bool) -> Value {
    let oscillators: Vec<Value> = (0..count.min(OSCILLATORS))
        .map(|osc| {
            let table = waves.tables[osc].as_ref().map(|table| {
                let mut value = json!({
                    "name": table.name,
                    "factory": table.is_factory(),
                    "frames": table.frame_count(),
                });
                if samples {
                    value["samples"] = json!(table.samples());
                }
                value
            });
            json!({ "osc": osc + 1, "table": table, "remap": waves.remaps[osc] })
        })
        .collect();
    json!({ "oscillators": oscillators, "frame_size": FRAME_SIZE })
}

/// Give the voice route: the drawn links (empty for the fixed flow), the
/// drawn responses, and the links that play (only for people).
fn route_json(c: &Controller, owner: SynthOwner, route: &RoutePatch) -> Result<Value, String> {
    let SynthOwner::Track(track) = owner else {
        return Ok(Value::Null);
    };
    let link = |l: &Link| json!({ "from": l.from.name(), "to": l.to.name(), "level": l.level });
    let playing = c.route_links(ModOwner::Track(track))?;
    Ok(json!({
        "links": route.links.iter().map(link).collect::<Vec<_>>(),
        "responses": route.responses,
        "playing": {
            "fixed_flow": route.links.is_empty(),
            "links": playing.iter().map(link).collect::<Vec<_>>(),
        },
    }))
}

/// Give the parameters of the modules of a graph and its sub-patches by
/// their titles: `{"<title>": {"<param>": value}}`, a sub-patch module as
/// `<sub title>/<title>`. A stepped value is its step name.
fn patch_params_json(graph: &Graph, prefix: &str) -> Value {
    let mut map = Map::new();
    for module in &graph.modules {
        let title = format!("{prefix}{}", module.title());
        let specs = module.param_specs();
        if !specs.is_empty() {
            let params: Map<String, Value> = specs
                .iter()
                .enumerate()
                .map(|(i, spec)| {
                    let value = module.params.get(i).copied().unwrap_or(spec.default);
                    let value = spec
                        .steps
                        .get(value.round().max(0.0) as usize)
                        .map_or_else(|| json!(value), |step| json!(step));
                    (spec.name.clone(), value)
                })
                .collect();
            map.insert(title.clone(), Value::Object(params));
        }
        if let Some(sub) = &module.sub
            && let Value::Object(inner) = patch_params_json(sub, &format!("{title}/"))
        {
            map.extend(inner);
        }
    }
    Value::Object(map)
}
