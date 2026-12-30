//! The tools of the parameters of devices and instruments.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_engine::idle_param;

use crate::controller::{Controller, ValueScale};
use crate::mcp::args::{ParamOwner, param_index, param_owner, param_value, params_of};
use crate::mcp::limits::tell_limits;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "params_read",
            about: "Give the parameters of a device or of the instrument of a track: number, name, value, text with unit, range and steps. `idle` tells why a parameter does nothing now (a band of a Distortion or a point of an EQ that is not there).",
            answer: "`items` (list of `param`, `name`, `value`, `text`, `idle`)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Reads,
            body: Body::now(|_, c, args: ParamsArgs| {
                params_read(c, param_owner(args.device, args.track)?)
            }),
        },
        Tool {
            name: "param_set",
            about: "Set a parameter of a device or of the instrument of a track, by name or number, with a number or a text with the unit.",
            answer: "`param`, `name`, `value`, `text`, `idle`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: ParamSetArgs| param_set(c, args)),
        },
    ]
}

/// The owner of parameters: a device, or the instrument of a track.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParamsArgs {
    /// The device number.
    pub device: Option<u32>,
    /// The track of the instrument (when `device` is not given).
    pub track: Option<u32>,
}

/// The input of `param_set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParamSetArgs {
    /// The device number.
    pub device: Option<u32>,
    /// The track of the instrument (when `device` is not given).
    pub track: Option<u32>,
    /// The parameter name (for example `Cutoff`) or number (1 is the first).
    pub param: String,
    /// The value: a number in the unit of the parameter, or a text with the unit,
    /// for example `800 Hz`, `-6 dB` or `Saw`. An amount such as `Mix` is 0 to 1 as
    /// a number (0.5). As a text, `50 %`, `50` and `0.5` are 50 %, and `1` is 100 %.
    pub value: serde_json::Value,
}

pub(in crate::mcp) fn params_read(c: &Controller, owner: ParamOwner) -> Result<Value, String> {
    let (infos, values) = params_of(c, owner)?;
    let knobs = patch_knobs(c, owner);
    let kind = match owner {
        ParamOwner::Device(id) => c.project().device(id).map(|device| device.kind),
        ParamOwner::Instrument(_) => None,
    };
    let list: Vec<Value> = infos
        .iter()
        .zip(values.iter().copied())
        .enumerate()
        .filter_map(|(i, (info, value))| {
            // A Sounder Patch shows only the knobs that it uses, with their names.
            let name = match knobs.as_ref().zip(knob_number(info.name)) {
                Some((knobs, k)) => knobs.get(k)?.clone()?,
                None => info.name.to_owned(),
            };
            let mut param = json!({
                "param": i + 1,
                "name": name,
                "section": info.group,
                "value": value,
                "text": info.format(value),
                "min": info.min,
                "max": info.max,
                "default": info.default,
                "unit": format!("{:?}", info.unit),
                "steps": info.steps,
            });
            if let Some(idle) = kind.and_then(|kind| idle_param(kind, &values, i)) {
                param["idle"] = json!(idle.reason);
            }
            Some(param)
        })
        .collect();
    Ok(json!(list))
}

/// Give the index of a panel knob parameter of a Sounder Patch (`Knob 3`
/// gives 2), or `None`.
fn knob_number(name: &str) -> Option<usize> {
    name.strip_prefix("Knob ")?
        .parse::<usize>()
        .ok()?
        .checked_sub(1)
}

/// Give the names of the panel knobs of a Sounder Patch owner, `None` for
/// a knob that the patch does not use and has no name (D113). Gives `None`
/// for other owners.
fn patch_knobs(c: &Controller, owner: ParamOwner) -> Option<Vec<Option<String>>> {
    let patch_owner = match owner {
        ParamOwner::Device(id) => crate::controller::PatchOwner::Device(id),
        ParamOwner::Instrument(track) => crate::controller::PatchOwner::Track(track),
    };
    let patch = c.patch(patch_owner).ok()?;
    let used = sounder_patch::panel::used_knobs(&patch);
    Some(
        used.iter()
            .enumerate()
            .map(|(k, used)| {
                let named = patch.knobs.get(k).is_some_and(|n| !n.is_empty());
                (*used || named).then(|| patch.knob_name(k))
            })
            .collect(),
    )
}

/// Give the `Knob N` parameter name of a knob name of a Sounder Patch
/// owner, so `param_set` takes the names of `params_read`.
fn patch_param_name(c: &Controller, owner: ParamOwner, param: &str) -> Option<String> {
    let knobs = patch_knobs(c, owner)?;
    let k = knobs.iter().position(|name| {
        name.as_deref()
            .is_some_and(|n| n.eq_ignore_ascii_case(param.trim()))
    })?;
    Some(format!("Knob {}", k + 1))
}

pub(in crate::mcp) fn param_set(c: &mut Controller, args: ParamSetArgs) -> Result<Value, String> {
    let owner = param_owner(args.device, args.track)?;
    let (infos, _) = params_of(c, owner)?;
    let param = patch_param_name(c, owner, &args.param).unwrap_or_else(|| args.param.clone());
    let index = param_index(infos, &param)?;
    let info = &infos[index];
    let given = param_value(info, &args.value)?;
    let value = info.clamp(given);
    let set = match owner {
        ParamOwner::Device(id) => c.set_device_param(id, index, value)?,
        ParamOwner::Instrument(track) => c.set_instrument_param(track, index, value)?,
    };
    tell_limits(c, info.name, ValueScale::Param(info), &[given]);
    let mut answer =
        json!({ "param": index + 1, "name": info.name, "value": set, "text": info.format(set) });
    if let ParamOwner::Device(id) = owner
        && let Some(device) = c.project().device(id)
        && let Some(idle) = idle_param(device.kind, &device.params, index)
    {
        answer["idle"] = json!(idle.reason);
    }
    Ok(answer)
}
