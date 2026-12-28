//! The tool `mod_route`: one modulation route by names.

use serde_json::{Map, Value, json};
use sounder_dsp::param::ParamInfo;
use sounder_engine::TrackId;
use sounder_modkit::{Route, Source, Target};

use super::plan_mods::parse_route_target;
use super::read::mods_json;
use crate::controller::Controller;
use crate::controller::mods::{ModOwner, Modulator, SynthKit, describe_route};
use crate::mcp::tools::synths::{ModAction, ModRouteArgs};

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
    let change = RouteChange::new(args, kit, infos, routes.len())?;
    let action = args.action.unwrap_or(ModAction::Add);
    let settings = args.settings.as_ref();
    let index = c.in_one_step("Modulation", |c| match action {
        ModAction::Add => {
            let (source, route) = change.new_route()?;
            let index = c.add_mod_route(owner, route)?;
            modulator_settings(c, owner, source, settings)?;
            Ok(Some(index))
        }
        ModAction::Change => {
            let index = change.find(&routes)?;
            c.change_mod_route(owner, index, |route| change.apply(route))?;
            let source = change.source.unwrap_or(routes[index].source);
            modulator_settings(c, owner, source, settings)?;
            Ok(Some(index))
        }
        ModAction::Remove => {
            c.remove_mod_route(owner, change.find(&routes)?)?;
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

/// The input of `mod_route` with its names read: `None` keeps the value of the route.
struct RouteChange<'a> {
    source: Option<Source>,
    target: Option<Target>,
    aux: Option<Source>,
    args: &'a ModRouteArgs,
}

impl<'a> RouteChange<'a> {
    /// Read the names and check the values. `routes` is the number of routes of the synth.
    fn new(
        args: &'a ModRouteArgs,
        kit: &SynthKit,
        infos: &[ParamInfo],
        routes: usize,
    ) -> Result<Self, String> {
        let source = args
            .source
            .as_deref()
            .map(|s| kit.parse_source(s))
            .transpose()?;
        let target = args
            .target
            .as_deref()
            .map(|t| parse_route_target(infos, t, routes))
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
        Ok(Self {
            source,
            target,
            aux,
            args,
        })
    }

    /// Write the given values into `route`.
    fn apply(&self, route: &mut Route) {
        if let Some(source) = self.source {
            route.source = source;
        }
        if let Some(target) = self.target {
            route.target = target;
        }
        if let Some(aux) = self.aux {
            route.aux = aux;
        }
        if let Some(amount) = self.args.amount {
            route.amount = amount as f32;
        }
        if let Some(curve) = self.args.curve {
            route.curve = curve as f32;
        }
        if let Some(bipolar) = self.args.bipolar {
            route.bipolar = bipolar;
        }
        if let Some(on) = self.args.on {
            route.on = on;
        }
    }

    /// Make a new route from the values. Gives its source too.
    fn new_route(&self) -> Result<(Source, Route), String> {
        let (Some(source), Some(target)) = (self.source, self.target) else {
            return Err("Give `source` and `target` of the new route.".into());
        };
        let mut route = Route {
            source,
            target,
            amount: 0.5,
            ..Route::default()
        };
        self.apply(&mut route);
        Ok((source, route))
    }

    /// Give the place in `routes` of the route that the input names.
    fn find(&self, routes: &[Route]) -> Result<usize, String> {
        match (self.args.route, self.source, self.target) {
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
    }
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
