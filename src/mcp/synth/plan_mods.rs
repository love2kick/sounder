//! The plan of the Mod kit: routes, LFOs, envelopes and lanes.

use serde::de::DeserializeOwned;
use serde_json::Value;
use sounder_dsp::param::ParamInfo;
use sounder_modkit::{EnvDef, LaneDef, LfoDef, MAX_ROUTES, ModPatch, Route, Source, Target};

use super::plan::{Errors, from_json};
use crate::controller::mods::{SynthKit, parse_target};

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
pub(super) fn plan_mods(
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
pub(super) fn parse_route_target(
    infos: &[ParamInfo],
    name: &str,
    count: usize,
) -> Result<Target, String> {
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
pub(super) fn points(
    path: &str,
    value: &Value,
    most: usize,
    errors: &mut Errors,
) -> Option<Vec<[f32; 2]>> {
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
