//! The plan of a write: each part of a patch is read and checked before the first change.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use sounder_dsp::synth2::{self as s2, FX_SLOT1, Fx};
use sounder_patch::{Graph, Module, ModuleId, Patch};

use super::plan_mods::plan_mods;
use super::plan_route::plan_route;
use super::plan_waves::{WavePlace, plan_fm_routing, plan_waves};
use super::plugin_parts;
use super::read::{INFO_KEYS, to_json};
use super::{Synth, synth_of};
use crate::controller::Controller;
use crate::controller::mods::ModOwner;
use crate::controller::synth_edit::{SynthEdit, SynthOwner};
use crate::mcp::args::{param_index, param_value};

/// The errors of a write, each with its path.
#[derive(Default)]
pub(super) struct Errors(pub(super) Vec<String>);

impl Errors {
    /// Add an error at `path`.
    pub(super) fn add(&mut self, path: &str, message: impl std::fmt::Display) {
        self.0.push(format!("{path}: {message}"));
    }

    /// Give the value of a result, or add its error at `path`.
    pub(super) fn take<T>(&mut self, path: &str, result: Result<T, String>) -> Option<T> {
        result.map_err(|e| self.add(path, e)).ok()
    }
}

/// A checked write: the edit and its changes for people.
pub(super) struct Plan {
    /// The edit for the controller.
    pub(super) edit: SynthEdit,
    /// The changes for people, one line each.
    pub(super) changes: Vec<String>,
}

/// Read a write of `patch` for the synth of `owner` and check it all.
///
/// # Errors
///
/// Gives each error with its path, for example `params.Filter cutoff: No parameter`.
pub(super) fn plan(c: &Controller, owner: SynthOwner, patch: &Value) -> Result<Plan, Vec<String>> {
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
pub(super) fn from_json<T: DeserializeOwned>(
    path: &str,
    value: &Value,
    errors: &mut Errors,
) -> Option<T> {
    errors.take(
        path,
        serde_json::from_value(value.clone()).map_err(|e| e.to_string()),
    )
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
