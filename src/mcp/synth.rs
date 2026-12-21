//! The synth tools for agents: `synth_patch_read`, `synth_patch_write`,
//! `mod_route` and `wavetable_make`.
//!
//! An agent reads the full state of a synth as one JSON object and writes
//! any part of the same shape back. The parts:
//!
//! - `params`: each parameter with its name, unit and text value. The write
//!   takes an object `{"Filter 1 cutoff": "800 Hz"}` or the list of the read.
//! - `fx_chain` (Synth v2): the effects in their order, on or off, with
//!   their knobs.
//! - `mods` (Synth v2, Supernova, Mono): the Mod kit routes by names
//!   (`"LFO 3"` → `"Filter 1 cutoff"`) and the kit LFOs, envelopes and lanes.
//! - `waves` (Synth v2, Supernova): the user wavetable and the remap curve
//!   of each oscillator (Supernova: one oscillator, its wavetable oscillator).
//! - `fm_routing` (FM6): the routing (an algorithm of the reference or the
//!   matrix of eight operators), the matrix links by operator numbers and
//!   the output levels.
//! - `route` (Synth v2): the links of the voice route by node names and the
//!   drawn filter responses.
//! - `patch` and `patch_params` (Sounder Patch): the patch (modules, cables,
//!   Core code, panel) and the module parameters by names.
//! - `sequencer` (Mono): the note sequencer, the steps of the first note
//!   lane of the Mod kit ([`plugin_parts`]).
//! - `zones` (Workstation): the sample zones ([`plugin_parts`]).
//!
//! The write reads the whole JSON first and gives each error with its path.
//! Then it applies the parts with the setters of the controller in one undo
//! step (see [`Controller::apply_synth_edit`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use sounder_core::route::{FILTERS, Link, MAX_LINKS, Node, RoutePatch};
use sounder_core::wave::{FRAME_SIZE, MAX_REMAP_POINTS, OSCILLATORS, TableData, WavePatch};
use sounder_dsp::param::{ParamInfo, Unit};
use sounder_dsp::synth2::{self as s2, FX_SLOT1, Fx};
use sounder_dsp::wavebank::TableForm;
use sounder_dsp::wavedit::{self, FormulaFrames, MorphMode, WaveEdit};
use sounder_engine::{DeviceKind, InstrumentKind, TrackId};
use sounder_model::{ClipId, InstrumentModel};
use sounder_modkit::{EnvDef, LaneDef, LfoDef, MAX_ROUTES, ModPatch, Route, Source, Target};
use sounder_patch::{Graph, Module, ModuleId, Patch};

use super::agent::{param_index, param_value};
use super::tools::{
    ModAction, ModRouteArgs, MorphArg, SynthReadArgs, SynthWriteArgs, WavetableArgs,
};
use crate::controller::Controller;
use crate::controller::mods::{ModOwner, Modulator, SynthKit, describe_route, parse_target};
use crate::controller::synth_edit::{SynthEdit, SynthOwner};
use sounder_core::zones::ZoneMap;

mod plugin_parts;

/// The plugins whose full state the tools read and write.
const SYNTH_PLUGINS: [&str; 5] = [
    sounder_supernova::ID,
    sounder_mono::ID,
    sounder_sketch::ID,
    sounder_fm6::ID,
    sounder_workstation::ID,
];

/// The keys of a read that a write ignores: they tell, they do not set.
const INFO_KEYS: [&str; 9] = [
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

/// The most harmonics of one frame of `wavetable_make`.
const MAX_HARMONICS: usize = 256;

/// The frames of a formula table or a morph without `frames`.
const DEFAULT_FRAMES: usize = 64;

/// The undo label of a write.
const WRITE_LABEL: &str = "Synth patch";

/// A synth as the tools see it.
struct Synth<'a> {
    /// The name for people: `Synth v2`, the plugin name or `Sounder Patch`.
    name: String,
    infos: &'static [ParamInfo],
    /// The parameter values, with the defaults of missing parameters.
    values: Vec<f32>,
    /// The instrument model, or `None` for an effect device.
    instrument: Option<&'a InstrumentModel>,
    /// The Mod kit of the synth and its patch, or `None` without a kit.
    kit: Option<(&'static SynthKit, ModPatch)>,
    /// The patch of a Sounder Patch, or `None`.
    patch: Option<Patch>,
    /// The wavetables and the number of oscillators with a user table, or
    /// `None` for a synth without wavetables.
    waves: Option<(WavePatch, usize)>,
    /// The sample zones of a Workstation, or `None`.
    zones: Option<ZoneMap>,
}

impl Synth<'_> {
    /// Tell if the synth is a Synth v2: it has the effect chain, the
    /// wavetables and the voice route.
    fn is_synth2(&self) -> bool {
        self.instrument
            .is_some_and(|i| i.kind == InstrumentKind::Synth2 && i.plugin.is_none())
    }

    /// Give the value of parameter `index`.
    fn value(&self, index: usize) -> f32 {
        self.values.get(index).copied().unwrap_or_default()
    }

    /// Tell if the synth is the plugin FM6: it has the routing part.
    fn is_fm6(&self) -> bool {
        self.is_plugin(sounder_fm6::ID)
    }

    /// Tell if the synth is the plugin Mono: it has the sequencer part.
    fn is_mono(&self) -> bool {
        self.is_plugin(sounder_mono::ID)
    }

    /// Tell if the synth is the plugin with the ID `id`.
    fn is_plugin(&self, id: &str) -> bool {
        self.instrument
            .and_then(|i| i.plugin.as_ref())
            .is_some_and(|p| p.id == id)
    }
}

/// Give the owner of the input: `track` for its instrument, or `device`.
///
/// # Errors
///
/// Gives a message if the input has none or both.
pub fn owner_of(track: Option<u32>, device: Option<u32>) -> Result<SynthOwner, String> {
    match (track, device) {
        (Some(track), None) => Ok(SynthOwner::Track(TrackId(track))),
        (None, Some(device)) => Ok(SynthOwner::Device(sounder_engine::DeviceId(device))),
        _ => Err(
            "Give `track` for the instrument of a track, or `device` for a Sounder Patch effect."
                .into(),
        ),
    }
}

/// Give the synth of `owner`.
fn synth_of(c: &Controller, owner: SynthOwner) -> Result<Synth<'_>, String> {
    match owner {
        SynthOwner::Track(track) => {
            let instrument = c
                .project()
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
            let name = match (&instrument.plugin, instrument.kind) {
                (None, InstrumentKind::Synth2) => "Synth v2".to_owned(),
                (None, InstrumentKind::Patch) => "Sounder Patch".to_owned(),
                (Some(plugin), _) if SYNTH_PLUGINS.contains(&plugin.id.as_str()) => {
                    plugin.name.clone()
                }
                _ => {
                    return Err(format!(
                        "The instrument of track {track} is not a synth of Sounder. The synth tools \
                         read Synth v2, Supernova, Mono, Sketch, FM6, Workstation and Sounder Patch. \
                         Use params_read."
                    ));
                }
            };
            let infos = sounder_engine::instrument_model_params(instrument);
            let kit = c
                .mods(ModOwner::Track(track))
                .ok()
                .map(|place| (place.kit, place.mods.into_owned()));
            let patch = (instrument.kind == InstrumentKind::Patch)
                .then(|| c.patch(crate::controller::PatchOwner::Track(track)))
                .transpose()?;
            let owner = ModOwner::Track(track);
            let waves = c
                .waves(owner)
                .ok()
                .map(std::borrow::Cow::into_owned)
                .zip(c.wave_oscillators(owner).ok());
            Ok(Synth {
                name,
                infos,
                values: padded(infos, &instrument.params),
                instrument: Some(instrument),
                kit,
                patch,
                waves,
                zones: c.zones(owner).ok(),
            })
        }
        SynthOwner::Device(id) => {
            let device = c
                .project()
                .device(id)
                .filter(|d| d.kind == DeviceKind::Patch)
                .ok_or_else(|| format!("Device {id} is not a Sounder Patch effect."))?;
            let infos = sounder_engine::model_params(device);
            Ok(Synth {
                name: "Sounder Patch".to_owned(),
                infos,
                values: padded(infos, &device.params),
                instrument: None,
                kit: None,
                patch: Some(c.patch(crate::controller::PatchOwner::Device(id))?),
                waves: None,
                zones: None,
            })
        }
    }
}

/// Give the values with the defaults of the parameters after them.
fn padded(infos: &[ParamInfo], values: &[f32]) -> Vec<f32> {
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
        Unit::Percent => "0 to 1",
        Unit::Suffix(suffix) => suffix,
    }
}

// ---------------------------------------------------------------------------
// Read
// ---------------------------------------------------------------------------

/// Give the answer of `synth_patch_read`.
///
/// # Errors
///
/// Gives a message if the owner is not a synth of Sounder.
pub fn read(c: &Controller, args: &SynthReadArgs) -> Result<Value, String> {
    let owner = owner_of(args.track, args.device)?;
    let synth = synth_of(c, owner)?;
    let only_changed = args.only_changed.unwrap_or(false);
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
    let mut answer = Map::new();
    answer.insert("synth".into(), json!(synth.name));
    match owner {
        SynthOwner::Track(track) => answer.insert("track".into(), json!(track.0)),
        SynthOwner::Device(id) => answer.insert("device".into(), json!(id.0)),
    };
    answer.insert("params".into(), json!(params));
    let mut parts = vec![format!(
        "{} parameters ({changed} not at the default)",
        synth.infos.len()
    )];
    if synth.is_synth2() {
        answer.insert("fx_chain".into(), fx_chain_json(&synth));
    }
    if let Some((kit, mods)) = &synth.kit {
        answer.insert("mods".into(), mods_json(kit, synth.infos, mods));
        answer.insert("kit".into(), kit_json(kit));
        parts.push(format!("{} modulation routes", mods.routes.len()));
    }
    if let Some((waves, oscillators)) = &synth.waves {
        let samples = args.samples.unwrap_or(false);
        answer.insert("waves".into(), waves_json(waves, *oscillators, samples));
        let tables = waves.tables.iter().flatten().count();
        parts.push(format!("{tables} user wavetables"));
    }
    if let Some((_, mods)) = synth.kit.as_ref().filter(|_| synth.is_mono()) {
        let sequencer = plugin_parts::sequencer_json(&synth.values, mods);
        if let Some(steps) = sequencer["steps"].as_array() {
            parts.push(format!("a sequence of {} steps", steps.len()));
        }
        answer.insert("sequencer".into(), sequencer);
    }
    if let Some(zones) = &synth.zones {
        parts.push(format!("{} sample zones", zones.zones.len()));
        answer.insert("zones".into(), plugin_parts::zones_json(zones));
    }
    if synth.is_fm6() {
        let routing = fm_routing_json(&synth);
        parts.push(format!(
            "the routing {}",
            routing["routing"].as_str().unwrap_or_default()
        ));
        answer.insert("fm_routing".into(), routing);
    }
    if let Some(instrument) = synth.instrument.filter(|_| synth.is_synth2()) {
        answer.insert("route".into(), route_json(c, owner, &instrument.route)?);
        if !instrument.route.links.is_empty() {
            parts.push(format!(
                "a drawn route with {} links",
                instrument.route.links.len()
            ));
        }
    }
    if let Some(patch) = &synth.patch {
        answer.insert(
            "patch".into(),
            serde_json::to_value(patch).map_err(|e| format!("Cannot give the patch: {e}."))?,
        );
        answer.insert("patch_params".into(), patch_params_json(&patch.graph, ""));
        let errors = sounder_patch::compile(patch)
            .err()
            .map(|e| e.lines)
            .unwrap_or_default();
        parts.push(format!(
            "{} modules, {} errors",
            patch.graph.module_count(),
            errors.len()
        ));
        answer.insert("patch_errors".into(), json!(errors));
        if let SynthOwner::Track(track) = owner {
            let warnings = c.grain_warnings(track);
            if !warnings.is_empty() {
                parts.push(format!("{} warnings", warnings.len()));
                answer.insert("patch_warnings".into(), json!(warnings));
            }
        }
    }
    answer.insert(
        "summary".into(),
        json!(format!(
            "{} on {}: {}.",
            synth.name,
            owner,
            parts.join(", ")
        )),
    );
    answer.insert(
        "note".into(),
        json!(
            "Give any part of this shape to synth_patch_write: a write changes only the parts and \
             the parameters that it names. `params` there can be an object {\"<name>\": value}. \
             A value is a number in the unit of the parameter or a text such as \"800 Hz\" or a step name."
        ),
    );
    Ok(Value::Object(answer))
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
fn mods_json(kit: &SynthKit, infos: &[ParamInfo], mods: &ModPatch) -> Value {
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
fn to_json<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or_default()
}

/// Give one route with the names of its source, target and aux.
fn route_value(kit: &SynthKit, infos: &[ParamInfo], route: &Route, text: Option<String>) -> Value {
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

// ---------------------------------------------------------------------------
// Write
// ---------------------------------------------------------------------------

/// The errors of a write, each with its path.
#[derive(Default)]
struct Errors(Vec<String>);

impl Errors {
    /// Add an error at `path`.
    fn add(&mut self, path: &str, message: impl std::fmt::Display) {
        self.0.push(format!("{path}: {message}"));
    }

    /// Give the value of a result, or add its error at `path`.
    fn take<T>(&mut self, path: &str, result: Result<T, String>) -> Option<T> {
        result.map_err(|e| self.add(path, e)).ok()
    }
}

/// A checked write: the edit and its changes for people.
struct Plan {
    /// The edit for the controller.
    edit: SynthEdit,
    /// The changes for people, one line each.
    changes: Vec<String>,
}

/// Read a write of `patch` for the synth of `owner` and check it all.
///
/// # Errors
///
/// Gives each error with its path, for example `params.Filter cutoff: No parameter`.
fn plan(c: &Controller, owner: SynthOwner, patch: &Value) -> Result<Plan, Vec<String>> {
    let synth = synth_of(c, owner).map_err(|e| vec![e])?;
    let Value::Object(parts) = patch else {
        return Err(vec!["patch: give an object with the parts of the synth, for example {\"params\": {\"Filter 1 cutoff\": \"800 Hz\"}}.".into()]);
    };
    let mut errors = Errors::default();
    let mut params: BTreeMap<usize, f32> = BTreeMap::new();
    let mut edit = SynthEdit::default();
    let mut changes = Vec::new();
    // The parts in a fixed order: a wavetable sets the oscillator wave, and
    // `params` can set it again after.
    for key in parts.keys() {
        let known = [
            "params",
            "fx_chain",
            "mods",
            "waves",
            "fm_routing",
            "route",
            "patch",
            "patch_params",
            "sequencer",
            "zones",
        ];
        if !known.contains(&key.as_str()) && !INFO_KEYS.contains(&key.as_str()) {
            errors.add(
                key,
                format!("not a part of a synth patch. Use {}.", known.join(", ")),
            );
        }
    }
    if let Some(value) = parts.get("waves") {
        match (&synth.waves, owner) {
            (Some((old, oscillators)), SynthOwner::Track(track)) => {
                let table_params = |osc| {
                    c.user_table_changes(ModOwner::Track(track), osc)
                        .unwrap_or_default()
                };
                let place = WavePlace {
                    old,
                    oscillators: *oscillators,
                    table_params: &table_params,
                };
                if let Some((waves, table_params)) =
                    plan_waves(&place, value, &mut errors, &mut changes)
                {
                    params.extend(table_params);
                    if waves != *old {
                        edit.waves = Some(waves);
                    }
                }
            }
            _ => errors.add(
                "waves",
                format!(
                    "{} has no user wavetables. Synth v2 and Supernova have them.",
                    synth.name
                ),
            ),
        }
    }
    if let Some(value) = parts.get("fm_routing") {
        if synth.is_fm6() {
            plan_fm_routing(&synth, value, &mut params, &mut errors);
        } else {
            errors.add(
                "fm_routing",
                format!("{} has no operator routing. FM6 has one.", synth.name),
            );
        }
    }
    if let Some(value) = parts.get("params") {
        plan_params(&synth, value, &mut params, &mut errors);
    }
    if let Some(value) = parts.get("fx_chain") {
        if synth.is_synth2() {
            plan_fx(&synth, value, &mut params, &mut errors);
        } else {
            errors.add(
                "fx_chain",
                format!("{} has no effect chain. Synth v2 has one.", synth.name),
            );
        }
    }
    if let Some(value) = parts.get("mods") {
        match &synth.kit {
            Some((kit, mods)) => {
                if let Some(new) = plan_mods(kit, synth.infos, mods, value, &mut errors)
                    && new != *mods
                {
                    changes.push(format!(
                        "Mod kit: {} routes, {} kit LFOs, {} kit envelopes, {} lanes",
                        new.routes.len(),
                        new.lfos.len(),
                        new.envelopes.len(),
                        new.lanes.len()
                    ));
                    edit.mods = Some(new);
                }
            }
            None => errors.add(
                "mods",
                format!(
                    "{} has no Mod kit. Synth v2, Supernova, Mono, FM6 and Workstation have it.",
                    synth.name
                ),
            ),
        }
    }
    if let Some(value) = parts.get("sequencer") {
        match synth.kit.as_ref().filter(|_| synth.is_mono()) {
            Some((_, mods)) => {
                let base = edit.mods.clone().unwrap_or_else(|| mods.clone());
                let mut switches = Vec::new();
                if let Some(new) =
                    plugin_parts::plan_sequencer(&base, value, &mut switches, &mut errors)
                    && new != *mods
                {
                    changes.push("Sequencer: the note lane".to_owned());
                    edit.mods = Some(new);
                }
                params.extend(switches);
            }
            None => errors.add(
                "sequencer",
                format!("{} has no note sequencer. Mono has one.", synth.name),
            ),
        }
    }
    if let Some(value) = parts.get("zones") {
        match &synth.zones {
            Some(old) => {
                if let Some(map) = plugin_parts::plan_zones(old, value, &mut errors)
                    && map != *old
                {
                    changes.push(format!("Sample zones: {} zones", map.zones.len()));
                    edit.zones = Some(map);
                }
            }
            None => errors.add(
                "zones",
                format!("{} has no sample zones. Workstation has them.", synth.name),
            ),
        }
    }
    if let Some(value) = parts.get("route") {
        match synth.instrument.filter(|_| synth.is_synth2()) {
            Some(instrument) => {
                if let Some(route) = plan_route(&instrument.route, value, &mut errors)
                    && route != instrument.route
                {
                    changes.push(if route.links.is_empty() {
                        "Voice route: the fixed flow".to_owned()
                    } else {
                        format!("Voice route: {} links", route.links.len())
                    });
                    edit.route = Some(route);
                }
            }
            None => errors.add(
                "route",
                format!("{} has no voice route. Synth v2 has one.", synth.name),
            ),
        }
    }
    if parts.contains_key("patch") || parts.contains_key("patch_params") {
        match &synth.patch {
            Some(old) => {
                if let Some(new) = plan_patch(old, parts, &mut errors)
                    && new != *old
                {
                    changes.push(format!(
                        "Patch '{}': {} modules, {} cables",
                        new.name,
                        new.graph.module_count(),
                        new.graph.cables.len()
                    ));
                    edit.patch = Some(new);
                }
            }
            None => errors.add("patch", format!("{} is not a Sounder Patch.", synth.name)),
        }
    }
    if !errors.0.is_empty() {
        return Err(errors.0);
    }
    for (index, value) in params {
        let info = &synth.infos[index];
        let old = synth.value(index);
        if (value - old).abs() > 1e-6 * (info.max - info.min).abs().max(1.0) {
            changes.push(format!(
                "{} {} → {}",
                info.name,
                info.format(old),
                info.format(value)
            ));
            edit.params.push((index, value));
        }
    }
    Ok(Plan { edit, changes })
}

/// Read one parameter change at `path` into `params`.
fn plan_param(
    synth: &Synth<'_>,
    path: &str,
    name: &str,
    value: &Value,
    params: &mut BTreeMap<usize, f32>,
    errors: &mut Errors,
) {
    let Some(index) = errors.take(path, param_index(synth.infos, name)) else {
        return;
    };
    let info = &synth.infos[index];
    // The text of the read is rounded: the same text keeps the exact value.
    if value.as_str().map(str::trim) == Some(info.format(synth.value(index)).as_str()) {
        return;
    }
    if let Some(value) = errors.take(path, param_value(info, value)) {
        params.insert(index, value);
    }
}

/// Read `params`: an object `{"<name>": value}` or the list of the read
/// (each item with `param` or `name`, and `value` or `text`).
fn plan_params(
    synth: &Synth<'_>,
    value: &Value,
    params: &mut BTreeMap<usize, f32>,
    errors: &mut Errors,
) {
    match value {
        Value::Object(map) => {
            for (name, value) in map {
                plan_param(
                    synth,
                    &format!("params.{name}"),
                    name,
                    value,
                    params,
                    errors,
                );
            }
        }
        Value::Array(list) => {
            for (i, item) in list.iter().enumerate() {
                let path = format!("params[{i}]");
                let name = match (item.get("param"), item.get("name")) {
                    (Some(Value::Number(n)), _) => n.to_string(),
                    (_, Some(Value::String(name))) => name.clone(),
                    _ => {
                        errors.add(&path, "give `param` (the number) or `name`.");
                        continue;
                    }
                };
                let Some(value) = item.get("value").or_else(|| item.get("text")) else {
                    errors.add(&path, "give `value` or `text`.");
                    continue;
                };
                plan_param(synth, &path, &name, value, params, errors);
            }
        }
        _ => errors.add("params", "give an object {\"<name>\": value} or a list."),
    }
}

/// Read `fx_chain` of a Synth v2: the effects in the new order (the others
/// follow in their order), each with `on` and `params`.
fn plan_fx(
    synth: &Synth<'_>,
    value: &Value,
    params: &mut BTreeMap<usize, f32>,
    errors: &mut Errors,
) {
    let Some(list) = value.as_array() else {
        errors.add(
            "fx_chain",
            "give a list of {\"fx\": \"<name>\", \"on\": true}.",
        );
        return;
    };
    let mut first: Vec<Fx> = Vec::new();
    for (i, item) in list.iter().enumerate() {
        let path = format!("fx_chain[{i}]");
        let Some(fx) = item.get("fx").and_then(Value::as_str).and_then(|name| {
            errors.take(&format!("{path}.fx"), crate::console::parse_synth_fx(name))
        }) else {
            if item.get("fx").and_then(Value::as_str).is_none() {
                errors.add(&path, "give `fx`: the name of the effect.");
            }
            continue;
        };
        if first.contains(&fx) {
            errors.add(&path, format!("{} is in the list two times.", fx.name()));
            continue;
        }
        first.push(fx);
        match item.get("on") {
            Some(Value::Bool(on)) => {
                params.insert(fx.on_param(), f32::from(u8::from(*on)));
            }
            None => {}
            Some(_) => errors.add(&format!("{path}.on"), "give true or false."),
        }
        match item.get("params") {
            Some(Value::Object(map)) => {
                for (name, value) in map {
                    plan_param(
                        synth,
                        &format!("{path}.params.{name}"),
                        name,
                        value,
                        params,
                        errors,
                    );
                }
            }
            None => {}
            Some(_) => errors.add(
                &format!("{path}.params"),
                "give an object {\"<name>\": value}.",
            ),
        }
    }
    let order = s2::chain_order(&synth.values);
    let rest = order.iter().filter(|fx| !first.contains(fx)).copied();
    let new: Vec<Fx> = first.iter().copied().chain(rest).collect();
    if new != order {
        for (place, fx) in new.into_iter().enumerate() {
            params.insert(FX_SLOT1 + place, fx as usize as f32);
        }
    }
}

/// Read a JSON value at `path` into a type.
fn from_json<T: DeserializeOwned>(path: &str, value: &Value, errors: &mut Errors) -> Option<T> {
    errors.take(
        path,
        serde_json::from_value(value.clone()).map_err(|e| e.to_string()),
    )
}

/// Read a list of a part of the kit at `path`.
fn kit_list<T: DeserializeOwned>(path: &str, value: &Value, errors: &mut Errors) -> Option<Vec<T>> {
    let Some(list) = value.as_array() else {
        errors.add(path, "give a list.");
        return None;
    };
    let items: Vec<Option<T>> = list
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let mut item = item.clone();
            if let Value::Object(map) = &mut item {
                // The read names each modulator: the name is not a setting.
                map.remove("name");
            }
            from_json(&format!("{path}[{i}]"), &item, errors)
        })
        .collect();
    items.into_iter().collect()
}

/// Read `mods`: each given part replaces the part of the current patch.
fn plan_mods(
    kit: &SynthKit,
    infos: &[ParamInfo],
    mods: &ModPatch,
    value: &Value,
    errors: &mut Errors,
) -> Option<ModPatch> {
    let Value::Object(map) = value else {
        errors.add(
            "mods",
            "give an object with `routes`, `lfos`, `envelopes`, `lanes` or `follower`.",
        );
        return None;
    };
    let mut new = mods.clone();
    let count = errors.0.len();
    for (key, value) in map {
        let path = format!("mods.{key}");
        match key.as_str() {
            "routes" => {
                let Some(list) = value.as_array() else {
                    errors.add(&path, "give a list of routes.");
                    continue;
                };
                if list.len() > MAX_ROUTES {
                    errors.add(&path, format!("a synth has at most {MAX_ROUTES} routes."));
                    continue;
                }
                new.routes = list
                    .iter()
                    .enumerate()
                    .filter_map(|(i, item)| {
                        plan_route_item(
                            kit,
                            infos,
                            &format!("{path}[{i}]"),
                            item,
                            list.len(),
                            errors,
                        )
                    })
                    .collect();
            }
            "lfos" => {
                if let Some(list) = kit_list::<LfoDef>(&path, value, errors) {
                    new.lfos = list;
                }
            }
            "envelopes" => {
                if let Some(list) = kit_list::<EnvDef>(&path, value, errors) {
                    new.envelopes = list;
                }
            }
            "lanes" => {
                if let Some(list) = kit_list::<LaneDef>(&path, value, errors) {
                    new.lanes = list;
                }
            }
            "follower" => {
                if let Some(follower) = from_json(&path, value, errors) {
                    new.follower = follower;
                }
            }
            _ => errors.add(
                &path,
                "not a part of the Mod kit. Use routes, lfos, envelopes, lanes or follower.",
            ),
        }
    }
    let routes = new.routes.clone();
    for route in routes {
        kit.add_modulators(&mut new, route.source);
        kit.add_modulators(&mut new, route.aux);
    }
    (errors.0.len() == count).then(|| new.normalized())
}

/// Read one route of `mods.routes`. `count` is the number of routes, for a
/// target `route N`.
fn plan_route_item(
    kit: &SynthKit,
    infos: &[ParamInfo],
    path: &str,
    item: &Value,
    count: usize,
    errors: &mut Errors,
) -> Option<Route> {
    let text = |key: &str| item.get(key).and_then(Value::as_str);
    let source = match text("source") {
        Some(name) => errors.take(&format!("{path}.source"), kit.parse_source(name))?,
        None => {
            errors.add(path, "give `source`, for example \"LFO 3\".");
            return None;
        }
    };
    let target = match text("target") {
        Some(name) => errors.take(
            &format!("{path}.target"),
            parse_route_target(infos, name, count),
        )?,
        None => {
            errors.add(
                path,
                "give `target`, a parameter name such as \"Filter 1 cutoff\".",
            );
            return None;
        }
    };
    errors.take(&format!("{path}.target"), kit.check_target(infos, target))?;
    let aux = match text("aux") {
        Some(name) if !name.eq_ignore_ascii_case("off") => {
            errors.take(&format!("{path}.aux"), kit.parse_source(name))?
        }
        _ => Source::Off,
    };
    let number = |key: &str, default: f32| -> Option<f32> {
        match item.get(key) {
            None => Some(default),
            Some(value) => value.as_f64().map(|v| v as f32).filter(|v| v.is_finite()),
        }
    };
    let flag = |key: &str, default: bool| item.get(key).map_or(Some(default), Value::as_bool);
    let defaults = Route::default();
    let (Some(amount), Some(curve), Some(bipolar), Some(on)) = (
        number("amount", 0.5),
        number("curve", defaults.curve),
        flag("bipolar", defaults.bipolar),
        flag("on", defaults.on),
    ) else {
        errors.add(
            path,
            "`amount` and `curve` are numbers (-1 to 1), `bipolar` and `on` are true or false.",
        );
        return None;
    };
    Some(Route {
        source,
        target,
        amount,
        bipolar,
        curve,
        aux,
        on,
    })
}

/// Read the target of a route: a parameter name or number, or `route N`
/// (the amount of route N of `count` routes).
fn parse_route_target(infos: &[ParamInfo], name: &str, count: usize) -> Result<Target, String> {
    if let Some(number) = name.trim().to_ascii_lowercase().strip_prefix("route ") {
        let number: usize = number
            .trim()
            .parse()
            .map_err(|_| format!("`{name}` is not a route number."))?;
        return (1..=count.max(1))
            .contains(&number)
            .then(|| Target::Route((number - 1) as u16))
            .ok_or_else(|| format!("Route {number} does not exist."));
    }
    parse_target(infos, name).map(Target::Param)
}

/// Read a remap or response curve: points `[x, y]` from 0 to 1.
fn points(path: &str, value: &Value, most: usize, errors: &mut Errors) -> Option<Vec<[f32; 2]>> {
    let points: Vec<[f32; 2]> = from_json(path, value, errors)?;
    if points.len() > most {
        errors.add(path, format!("a curve has at most {most} points."));
        return None;
    }
    if points.iter().flatten().any(|v| !(0.0..=1.0).contains(v)) {
        errors.add(path, "each point is [x, y] with values from 0 to 1.");
        return None;
    }
    Some(points)
}

/// The wavetables of a synth for [`plan_waves`].
struct WavePlace<'a> {
    /// The tables now.
    old: &'a WavePatch,
    /// The number of oscillators with a user table.
    oscillators: usize,
    /// The parameter changes that make an oscillator play its user table.
    table_params: &'a dyn Fn(usize) -> Vec<(usize, f32)>,
}

/// Read `fm_routing` of an FM6 into `params`: `links` and `outputs` (the
/// full matrix, the routing "Matrix"), `algorithm` (1 to 32, the routing
/// "Algorithm") or `copy_algorithm`.
fn plan_fm_routing(
    synth: &Synth<'_>,
    value: &Value,
    params: &mut BTreeMap<usize, f32>,
    errors: &mut Errors,
) {
    use sounder_fm6::algorithms::OPERATORS;
    use sounder_fm6::index;

    let Value::Object(map) = value else {
        errors.add(
            "fm_routing",
            "give an object with `links` and `outputs`, `algorithm` or `copy_algorithm`.",
        );
        return;
    };
    let operator = |path: &str, item: &Value, key: &str, errors: &mut Errors| match item
        .get(key)
        .and_then(Value::as_u64)
    {
        Some(op @ 1..=8) => Some(op as usize),
        _ => {
            errors.add(
                &format!("{path}.{key}"),
                format!("give an operator 1 to {OPERATORS}."),
            );
            None
        }
    };
    let level = |path: &str, item: &Value, errors: &mut Errors| match item
        .get("level")
        .and_then(Value::as_f64)
    {
        Some(level) if (0.0..=1.0).contains(&level) => Some(level as f32),
        _ => {
            errors.add(&format!("{path}.level"), "give a level from 0 to 1.");
            None
        }
    };
    for key in map.keys() {
        let known = [
            "routing",
            "algorithm",
            "links",
            "outputs",
            "copy_algorithm",
            "help",
        ];
        if !known.contains(&key.as_str()) {
            errors.add(
                &format!("fm_routing.{key}"),
                format!("not a part of the routing. Use {}.", known[1..5].join(", ")),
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
    if !map.contains_key("links") && !map.contains_key("outputs") {
        return;
    }
    let mut cells = [[0.0_f32; OPERATORS]; OPERATORS];
    let mut outs = [0.0_f32; OPERATORS];
    for (key, list) in [("links", map.get("links")), ("outputs", map.get("outputs"))] {
        let Some(list) = list else { continue };
        let Some(items) = list.as_array() else {
            errors.add(&format!("fm_routing.{key}"), "give a list.");
            continue;
        };
        for (i, item) in items.iter().enumerate() {
            let path = format!("fm_routing.{key}[{i}]");
            let level = level(&path, item, errors);
            if key == "links" {
                let from = operator(&path, item, "from", errors);
                let to = operator(&path, item, "to", errors);
                if let (Some(from), Some(to), Some(level)) = (from, to, level) {
                    cells[to - 1][from - 1] = level;
                }
            } else if let (Some(op), Some(level)) = (operator(&path, item, "op", errors), level) {
                outs[op - 1] = level;
            }
        }
    }
    params.insert(index::ROUTING, 1.0);
    for (to, (row, out)) in cells.iter().zip(outs).enumerate() {
        for (from, level) in row.iter().enumerate() {
            params.insert(index::fm(from + 1, to + 1), *level);
        }
        params.insert(index::OUT1 + to, out);
    }
}

/// Read `waves`: `{"oscillators": [{"osc": 1, "table": ..., "remap": [...]}]}`.
/// Give the new patch and the parameter changes that make an oscillator
/// with a new table play it.
fn plan_waves(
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

/// Read `route`: `{"links": [{"from": "Osc 1", "to": "Filter 1", "level": 1}],
/// "responses": [[...], [...]]}`. Empty links give the fixed flow.
fn plan_route(route: &RoutePatch, value: &Value, errors: &mut Errors) -> Option<RoutePatch> {
    let Value::Object(map) = value else {
        errors.add("route", "give an object with `links` and `responses`.");
        return None;
    };
    let count = errors.0.len();
    let mut new = route.clone();
    if let Some(links) = map.get("links") {
        match links.as_array() {
            Some(list) if list.len() <= MAX_LINKS => {
                new.links = list
                    .iter()
                    .enumerate()
                    .filter_map(|(i, item)| plan_link(&format!("route.links[{i}]"), item, errors))
                    .collect();
            }
            Some(_) => errors.add(
                "route.links",
                format!("a route has at most {MAX_LINKS} links."),
            ),
            None => errors.add(
                "route.links",
                "give a list of {\"from\", \"to\", \"level\"}.",
            ),
        }
    }
    if let Some(responses) = map.get("responses") {
        match responses.as_array() {
            Some(list) if list.len() <= FILTERS => {
                for (filter, curve) in list.iter().enumerate() {
                    if let Some(points) = points(
                        &format!("route.responses[{filter}]"),
                        curve,
                        sounder_core::route::MAX_RESPONSE_POINTS,
                        errors,
                    ) {
                        new.responses[filter] = points;
                    }
                }
            }
            _ => errors.add(
                "route.responses",
                format!("give {FILTERS} lists of points."),
            ),
        }
    }
    (errors.0.len() == count).then(|| new.normalized())
}

/// Read one link of a route.
fn plan_link(path: &str, item: &Value, errors: &mut Errors) -> Option<Link> {
    let node = |key: &str, errors: &mut Errors| {
        let word = item.get(key).and_then(Value::as_str).unwrap_or_default();
        let node = Node::parse(word);
        if node.is_none() {
            errors.add(
                &format!("{path}.{key}"),
                format!("`{word}` is not a node. Use Osc 1 to 3, Sub, Noise, Ring, Filter 1 or 2, FX 1 to 4 or Out."),
            );
        }
        node
    };
    let (from, to) = (node("from", errors), node("to", errors));
    let Some(level) = item.get("level").map_or(Some(1.0), Value::as_f64) else {
        errors.add(&format!("{path}.level"), "give a number from -2 to 2.");
        return None;
    };
    let link = Link {
        from: from?,
        to: to?,
        level: level as f32,
    };
    if !link.is_valid() {
        errors.add(path, format!("no link from {} to {}: the sub, the noise and the ring take no input, the output gives none.", link.from, link.to));
        return None;
    }
    Some(link)
}

/// Read `patch` (the given keys replace the keys of the current patch) and
/// `patch_params` (`{"<module title or path>": {"<param>": value}}`).
fn plan_patch(old: &Patch, parts: &Map<String, Value>, errors: &mut Errors) -> Option<Patch> {
    let count = errors.0.len();
    let mut patch = match parts.get("patch") {
        Some(Value::Object(given)) => {
            let Value::Object(mut map) = to_json(old) else {
                return None;
            };
            map.extend(given.clone());
            let patch: Patch = from_json("patch", &Value::Object(map), errors)?;
            if patch.kind != old.kind {
                errors.add(
                    "patch.kind",
                    format!("the device takes an {} patch.", old.kind.label()),
                );
                return None;
            }
            patch
        }
        Some(_) => {
            errors.add("patch", "give an object with the keys of the patch.");
            return None;
        }
        None => old.clone(),
    };
    if let Some(value) = parts.get("patch_params") {
        let Value::Object(modules) = value else {
            errors.add(
                "patch_params",
                "give an object {\"<module>\": {\"<param>\": value}}.",
            );
            return None;
        };
        for (key, params) in modules {
            let path = format!("patch_params.{key}");
            let Some(module) = find_module(&mut patch.graph, key) else {
                errors.add(&path, "no module with this title or ID.");
                continue;
            };
            let Value::Object(params) = params else {
                errors.add(&path, "give an object {\"<param>\": value}.");
                continue;
            };
            for (name, value) in params {
                let result = match value {
                    Value::Number(n) => {
                        module.set_param(key, name, n.as_f64().unwrap_or_default() as f32)
                    }
                    Value::String(text) => module.set_param_text(key, name, text),
                    _ => {
                        errors.add(&format!("{path}.{name}"), "give a number or a step name.");
                        continue;
                    }
                };
                if let Err(error) = result {
                    errors.add(&format!("{path}.{name}"), error);
                }
            }
        }
    }
    if errors.0.len() > count {
        return None;
    }
    if let Err(error) = sounder_patch::compile(&patch) {
        for line in error.lines {
            errors.add("patch", line);
        }
        return None;
    }
    Some(patch.normalized())
}

/// Give the module of `key`: a title or an ID, `/` between the levels of sub-patches.
fn find_module<'a>(graph: &'a mut Graph, key: &str) -> Option<&'a mut Module> {
    let (first, rest) = key
        .split_once('/')
        .map_or((key, None), |(a, b)| (a, Some(b)));
    let first = first.trim();
    let module = graph.modules.iter_mut().find(|m| {
        m.title().eq_ignore_ascii_case(first) || first.parse().is_ok_and(|id| m.id == ModuleId(id))
    })?;
    match rest {
        None => Some(module),
        Some(rest) => find_module(module.sub.as_deref_mut()?, rest),
    }
}

/// Give the answer of `synth_patch_write`.
///
/// # Errors
///
/// Gives all errors of the input with their paths, or the error of a part
/// that the controller refused. Then nothing changed.
pub fn write(c: &mut Controller, args: &SynthWriteArgs) -> Result<Value, String> {
    let owner = owner_of(args.track, args.device)?;
    let plan = plan(c, owner, &args.patch).map_err(|errors| {
        format!(
            "The patch has {} errors. Nothing changed.\n{}",
            errors.len(),
            errors.join("\n")
        )
    })?;
    let dry = args.dry_run.unwrap_or(false);
    let count = plan.changes.len();
    let summary = match (count, dry) {
        (0, _) => format!("No change: the {owner} has this state."),
        (_, true) => format!("Dry run: {count} changes are correct. Nothing changed."),
        (_, false) => format!("{count} changes on the {owner} in one undo step."),
    };
    if !dry && !plan.edit.is_empty() {
        c.apply_synth_edit(owner, plan.edit, WRITE_LABEL)?;
    }
    Ok(json!({ "summary": summary, "changes": plan.changes, "dry_run": dry }))
}

/// Give the edits of the patches `values` (2 to 6 JSON patches) for
/// `render_variants`: a label and the edit of each. A patch can have a
/// `label` for people.
///
/// # Errors
///
/// Gives the errors of each patch with the variant number.
pub fn variant_edits(
    c: &Controller,
    owner: SynthOwner,
    values: &[Value],
) -> Result<Vec<(String, SynthEdit)>, String> {
    values
        .iter()
        .enumerate()
        .map(|(i, value)| {
            let plan = plan(c, owner, value)
                .map_err(|errors| format!("Variant {}: {}", i + 1, errors.join("; ")))?;
            let label = value
                .get("label")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| match plan.changes.as_slice() {
                    [] => "no change".to_owned(),
                    [one] => one.clone(),
                    [one, rest @ ..] => format!("{one} and {} more", rest.len()),
                });
            Ok((label, plan.edit))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// mod_route
// ---------------------------------------------------------------------------

/// Give the answer of `mod_route`: add, change or remove a route by names.
///
/// # Errors
///
/// Gives a message for an unknown name, a missing route or a synth without the kit.
pub fn mod_route(c: &mut Controller, args: &ModRouteArgs) -> Result<Value, String> {
    let owner = ModOwner::Track(TrackId(args.track));
    let place = c.mods(owner)?;
    let (kit, infos) = (place.kit, place.infos);
    let routes = place.mods.into_owned().routes;
    let source = args
        .source
        .as_deref()
        .map(|s| kit.parse_source(s))
        .transpose()?;
    let target = args
        .target
        .as_deref()
        .map(|t| parse_route_target(infos, t, routes.len()))
        .transpose()?;
    let aux = match args.aux.as_deref() {
        Some(name) if name.eq_ignore_ascii_case("off") => Some(Source::Off),
        Some(name) => Some(kit.parse_source(name)?),
        None => None,
    };
    for (name, value) in [("amount", args.amount), ("curve", args.curve)] {
        if value.is_some_and(|v| !(-1.0..=1.0).contains(&v)) {
            return Err(format!("`{name}` must be from -1 to 1."));
        }
    }
    let change = |route: &mut Route| {
        if let Some(source) = source {
            route.source = source;
        }
        if let Some(target) = target {
            route.target = target;
        }
        if let Some(aux) = aux {
            route.aux = aux;
        }
        if let Some(amount) = args.amount {
            route.amount = amount as f32;
        }
        if let Some(curve) = args.curve {
            route.curve = curve as f32;
        }
        if let Some(bipolar) = args.bipolar {
            route.bipolar = bipolar;
        }
        if let Some(on) = args.on {
            route.on = on;
        }
    };
    let action = args.action.unwrap_or(ModAction::Add);
    let found = || -> Result<usize, String> {
        match (args.route, source, target) {
            (Some(number), _, _) => (1..=routes.len())
                .contains(&(number as usize))
                .then(|| number as usize - 1)
                .ok_or_else(|| {
                    format!(
                        "Route {number} does not exist. The synth has {} routes.",
                        routes.len()
                    )
                }),
            (None, Some(source), Some(target)) => routes
                .iter()
                .position(|r| r.source == source && r.target == target)
                .ok_or_else(|| "No route has this source and target.".to_owned()),
            _ => Err("Give `route` (the number), or `source` and `target` of the route.".into()),
        }
    };
    let index = c.in_one_step("Modulation", |c| match action {
        ModAction::Add => {
            let (Some(source), Some(target)) = (source, target) else {
                return Err("Give `source` and `target` of the new route.".into());
            };
            let mut route = Route {
                source,
                target,
                amount: 0.5,
                ..Route::default()
            };
            change(&mut route);
            let index = c.add_mod_route(owner, route)?;
            modulator_settings(c, owner, source, args.settings.as_ref())?;
            Ok(Some(index))
        }
        ModAction::Change => {
            let index = found()?;
            c.change_mod_route(owner, index, change)?;
            let source = source.unwrap_or(routes[index].source);
            modulator_settings(c, owner, source, args.settings.as_ref())?;
            Ok(Some(index))
        }
        ModAction::Remove => {
            c.remove_mod_route(owner, found()?)?;
            Ok(None)
        }
    })?;
    let place = c.mods(owner)?;
    let mods = place.mods.into_owned();
    let lines: Vec<String> = (0..mods.routes.len())
        .map(|i| describe_route(kit, infos, &mods.routes, i))
        .collect();
    let summary = match index {
        Some(index) => format!("Route {}", lines[index]),
        None => format!("The route is removed. {} routes stay.", lines.len()),
    };
    Ok(json!({
        "summary": summary,
        "route": index.map(|i| i + 1),
        "routes": lines,
        "mods": mods_json(kit, infos, &mods),
    }))
}

/// Set the settings of the kit modulator of `source` (an LFO, an envelope
/// or a lane of the kit) with the pairs of `settings`.
fn modulator_settings(
    c: &mut Controller,
    owner: ModOwner,
    source: Source,
    settings: Option<&Map<String, Value>>,
) -> Result<(), String> {
    let Some(settings) = settings.filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let (modulator, number) = match source {
        Source::Lfo(n) => (Modulator::Lfo, usize::from(n) + 1),
        Source::Env(n) => (Modulator::Env, usize::from(n) + 1),
        Source::Lane(n) => (Modulator::Lane, usize::from(n) + 1),
        _ => {
            return Err(format!(
                "{} has no settings: only the kit LFOs, envelopes and lanes have them.",
                source.name()
            ));
        }
    };
    let mut pairs = Vec::new();
    setting_pairs(settings, &mut pairs)?;
    c.set_mod_modulator(owner, modulator, number, &pairs)
}

/// Make the `key=value` pairs of the settings of a modulator. The shape of
/// `synth_patch_read` is also correct (D111): a nested `settings` object,
/// `points` and `steps` as lists of objects, and the `name` (not used).
fn setting_pairs(
    settings: &Map<String, Value>,
    pairs: &mut Vec<(String, String)>,
) -> Result<(), String> {
    for (key, value) in settings {
        let text = match (key.as_str(), value) {
            ("name", _) => continue,
            ("settings", Value::Object(inner)) => {
                setting_pairs(inner, pairs)?;
                continue;
            }
            ("points", Value::Array(points)) => points
                .iter()
                .map(point_text)
                .collect::<Result<Vec<_>, _>>()?
                .join(","),
            ("steps", Value::Array(steps)) => steps
                .iter()
                .map(|step| match step.get("value").unwrap_or(step) {
                    Value::Number(n) => Ok(n.to_string()),
                    _ => Err(format!("Step `{step}` has no `value` number.")),
                })
                .collect::<Result<Vec<_>, _>>()?
                .join(","),
            (_, Value::String(text)) => text.clone(),
            (_, Value::Bool(on)) => if *on { "on" } else { "off" }.to_owned(),
            (_, other) => other.to_string(),
        };
        pairs.push((key.clone(), text));
    }
    Ok(())
}

/// Give the `x:y`, `x:y:curve` or `x:y:step` text of a point of an LFO
/// shape: an object `{x, y, curve, step}` or a list `[x, y]`.
fn point_text(point: &Value) -> Result<String, String> {
    let field = |key: &str, index: usize| point.get(key).or_else(|| point.get(index));
    let (Some(x), Some(y)) = (
        field("x", 0).and_then(Value::as_f64),
        field("y", 1).and_then(Value::as_f64),
    ) else {
        return Err(format!("Point `{point}` needs the numbers x and y."));
    };
    if point.get("step").and_then(Value::as_bool) == Some(true) {
        return Ok(format!("{x}:{y}:step"));
    }
    match field("curve", 2).and_then(Value::as_f64) {
        Some(curve) if curve != 0.0 => Ok(format!("{x}:{y}:{curve}")),
        _ => Ok(format!("{x}:{y}")),
    }
}

// ---------------------------------------------------------------------------
// wavetable_make
// ---------------------------------------------------------------------------

/// Give the answer of `wavetable_make`. `file` is the checked path of `path`.
///
/// # Errors
///
/// Gives a message for no source or more than one, an error of the formula,
/// a file or clip that gives no frames, or a synth that is not a Synth v2.
pub fn wavetable_make(
    c: &mut Controller,
    args: &WavetableArgs,
    file: Option<std::path::PathBuf>,
) -> Result<Value, String> {
    let owner = ModOwner::Track(TrackId(args.track));
    let osc = match args.osc {
        osc @ 1..=3 => usize::from(osc) - 1,
        _ => return Err(format!("`osc` must be 1 to {OSCILLATORS}.")),
    };
    let sources = [
        args.formula.is_some(),
        args.harmonics.is_some(),
        args.factory.is_some(),
        args.clip.is_some(),
        file.is_some(),
    ];
    if sources.iter().filter(|s| **s).count() != 1 {
        return Err("Give one source: `formula`, `harmonics`, `factory`, `clip` or `path`.".into());
    }
    let frames = args.frames.map(|f| f as usize);
    let form = match (args.frame_size, args.cut) {
        (None, None) => TableForm::Auto,
        (Some(size), None) => TableForm::Frames(size as usize),
        (None, Some(cut)) => TableForm::Cut(cut as usize),
        _ => return Err("Give `frame_size` or `cut`, not both.".into()),
    };
    if let Some(text) = &args.formula {
        let expr =
            wavedit::Expr::parse(text).map_err(|e| format!("The formula has an error: {e}."))?;
        let count = frames.unwrap_or(if expr.uses_y() { DEFAULT_FRAMES } else { 1 });
        let mut table = wavedit::apply(
            None,
            &WaveEdit::Formula {
                text: text.clone(),
                frames: FormulaFrames::Table(count),
            },
        )?;
        table.name = args.name.clone().unwrap_or_else(|| "Formula".into());
        c.set_wavetable(owner, osc, Some(table))?;
    } else if let Some(harmonics) = &args.harmonics {
        let table = harmonic_table(harmonics, frames, args.morph, args.name.as_deref())?;
        c.set_wavetable(owner, osc, Some(table))?;
    } else if let Some(name) = &args.factory {
        if sounder_dsp::wavefactory::table(name).is_none() {
            let names: Vec<&str> = sounder_dsp::wavefactory::names().map(|(n, _)| n).collect();
            return Err(format!(
                "No factory wavetable '{name}'. Use one of: {}.",
                names.join(", ")
            ));
        }
        c.factory_wavetable(owner, osc, name)?;
    } else if let Some(clip) = args.clip {
        let part = match (args.start_seconds, args.seconds) {
            (None, None) => None,
            (start, length) => Some((start.unwrap_or(0.0), length.unwrap_or(20.0))),
        };
        c.wavetable_from_clip_part(owner, osc, ClipId(clip), part, form)?;
    } else if let Some(file) = file {
        c.import_wavetable(owner, osc, &file, form)?;
    }
    let table = c.waves(owner)?.tables[osc]
        .clone()
        .ok_or("The oscillator has no table.")?;
    let instrument = c
        .project()
        .track(TrackId(args.track))
        .and_then(|t| t.instrument.as_ref())
        .ok_or("The track has no instrument.")?;
    let wave = s2::osc_param(osc, s2::WAVE);
    let wave_text = s2::PARAMS[wave].format(padded(&s2::PARAMS, &instrument.params)[wave]);
    Ok(json!({
        "summary": format!(
            "Osc {} plays the table '{}' with {} frames.",
            osc + 1,
            table.name,
            table.frame_count()
        ),
        "osc": osc + 1,
        "table": { "name": table.name, "factory": table.is_factory(), "frames": table.frame_count() },
        "wave": wave_text,
        "note": format!(
            "`Osc {} shape` is the position in the table: a Mod kit route to it sweeps the frames.",
            osc + 1
        ),
    }))
}

/// Make a table from harmonic levels: one list for each frame, the level of
/// harmonic 1, 2, 3 and so on. With `morph` or more `frames` than lists, the
/// lists are key frames and the frames between them come from a morph. The
/// loudest frame gets a peak of 1.
fn harmonic_table(
    harmonics: &[Vec<f32>],
    frames: Option<usize>,
    morph: Option<MorphArg>,
    name: Option<&str>,
) -> Result<TableData, String> {
    if harmonics.is_empty() || harmonics.len() > sounder_core::wave::MAX_FRAMES {
        return Err("Give 1 to 256 lists of harmonic levels.".into());
    }
    let mut samples = Vec::with_capacity(harmonics.len() * FRAME_SIZE);
    for (i, levels) in harmonics.iter().enumerate() {
        if levels.is_empty()
            || levels.len() > MAX_HARMONICS
            || levels.iter().any(|l| !l.is_finite())
        {
            return Err(format!(
                "List {} needs 1 to {MAX_HARMONICS} levels (numbers).",
                i + 1
            ));
        }
        samples.extend((0..FRAME_SIZE).map(|n| {
            let phase = std::f32::consts::TAU * n as f32 / FRAME_SIZE as f32;
            levels
                .iter()
                .enumerate()
                .map(|(h, level)| level * (phase * (h + 1) as f32).sin())
                .sum::<f32>()
        }));
    }
    let peak = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    if peak < 1e-6 {
        return Err("The harmonics give silence.".into());
    }
    samples.iter_mut().for_each(|s| *s /= peak);
    let name = name.unwrap_or("Harmonics");
    let table = TableData::new(name, samples).ok_or("The harmonics give no frame.")?;
    let keys = harmonics.len();
    let count = frames.unwrap_or(if morph.is_some() && keys > 1 {
        DEFAULT_FRAMES
    } else {
        keys
    });
    if count == keys && morph.is_none() {
        return Ok(table);
    }
    let mode = match morph.unwrap_or(MorphArg::Spectral) {
        MorphArg::Crossfade => MorphMode::Crossfade,
        MorphArg::Spectral => MorphMode::Spectral,
    };
    let mut table = wavedit::apply(
        Some(&table),
        &WaveEdit::Morph {
            keys: (0..keys).collect(),
            frames: count,
            mode,
        },
    )?;
    table.name = name.to_owned();
    Ok(table)
}

// ---------------------------------------------------------------------------
// Moves for timbre_compare
// ---------------------------------------------------------------------------

/// The state of the synth of a track that the moves of `timbre_compare` change.
pub struct MoveBase {
    /// The track.
    pub track: u32,
    /// The parameters and their values.
    pub infos: &'static [ParamInfo],
    values: Vec<f32>,
    /// Tells if the synth is a Synth v2 (it has the effect chain).
    synth2: bool,
    /// The Mod kit and its patch, or `None`.
    kit: Option<(&'static SynthKit, ModPatch)>,
}

/// Give the base of the moves for the synth of `track`, or `None` if the
/// track has no synth of Sounder.
pub fn move_base(c: &Controller, track: TrackId) -> Option<MoveBase> {
    let synth = synth_of(c, SynthOwner::Track(track)).ok()?;
    Some(MoveBase {
        track: track.0,
        infos: synth.infos,
        synth2: synth.is_synth2(),
        values: synth.values.clone(),
        kit: synth.kit.clone(),
    })
}

impl MoveBase {
    /// Give the value of parameter `index`.
    pub fn value(&self, index: usize) -> f32 {
        self.values.get(index).copied().unwrap_or_default()
    }

    /// Give a move that sets parameter `index` to `value`.
    pub fn param_move(&self, index: usize, value: f32, reason: &str) -> Value {
        let info = &self.infos[index];
        let what = format!(
            "{} {} (now {})",
            info.name,
            info.format(value),
            info.format(self.value(index))
        );
        let patch = json!({ "params": { info.name: value } });
        self.synth_move(&what, reason, patch)
    }

    /// Give a move that turns effect `fx` of the chain of a Synth v2 on or
    /// off, or `None` for another synth or an effect in that state.
    pub fn fx_move(&self, fx: Fx, on: bool, reason: &str) -> Option<Value> {
        let now = self.value(fx.on_param()) > 0.5;
        (self.synth2 && now != on).then(|| {
            let what = format!(
                "{} of the effect chain {}",
                fx.name(),
                if on { "on" } else { "off" }
            );
            let patch = json!({ "fx_chain": [{ "fx": fx.name(), "on": on }] });
            self.synth_move(&what, reason, patch)
        })
    }

    /// Give a move that adds a route from a new kit envelope with the
    /// settings `env` to parameter `index`, or `None` without the kit, a
    /// free envelope or a free route.
    pub fn envelope_move(
        &self,
        index: usize,
        amount: f32,
        env: EnvDef,
        reason: &str,
    ) -> Option<Value> {
        let (kit, mods) = self.kit.as_ref()?;
        let number = kit.first_envelope + mods.envelopes.len();
        if !kit.is_target(index)
            || number >= sounder_modkit::source::MAX_ENVELOPES
            || mods.routes.len() >= MAX_ROUTES
        {
            return None;
        }
        let source = Source::Env(number as u8);
        let route = Route::new(source, index as u16, amount);
        let mut routes: Vec<Value> = mods
            .routes
            .iter()
            .map(|r| route_value(kit, self.infos, r, None))
            .collect();
        routes.push(route_value(kit, self.infos, &route, None));
        let mut envelopes: Vec<Value> = mods.envelopes.iter().map(to_json).collect();
        envelopes.push(to_json(&env));
        let target = self.infos[index].name;
        let source_name = kit.source_name(source);
        let what = format!(
            "{source_name} → {target} {:+.0} % (attack {} s, decay {} s)",
            amount * 100.0,
            env.attack,
            env.decay
        );
        let patch = json!({ "label": what, "mods": { "routes": routes, "envelopes": envelopes } });
        let settings = json!({
            "attack": env.attack, "decay": env.decay, "sustain": env.sustain, "release": env.release,
        });
        Some(json!({
            "what": what,
            "reason": reason,
            "tool": "mod_route",
            "args": {
                "track": self.track, "action": "add", "source": source_name, "target": target,
                "amount": amount, "settings": settings,
            },
            "patch": patch,
        }))
    }

    /// Give a move of `synth_patch_write` with the patch `patch`.
    fn synth_move(&self, what: &str, reason: &str, mut patch: Value) -> Value {
        let args = json!({ "track": self.track, "patch": patch.clone() });
        patch["label"] = json!(what);
        json!({ "what": what, "reason": reason, "tool": "synth_patch_write", "args": args, "patch": patch })
    }
}

#[cfg(test)]
mod tests;
