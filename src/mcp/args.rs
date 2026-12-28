//! The common parts of the tools: the reading of an input, clips and parameters by their
//! numbers, times in beats and levels in dB.

use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use sounder_core::level::gain_to_db;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::param::ParamInfo;
use sounder_engine::{DeviceId, TrackId};
use sounder_model::ClipId;

use crate::controller::{ClipRef, Controller};

/// No input.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

/// Read the input of a tool.
pub(super) fn input<T: DeserializeOwned>(args: Map<String, Value>) -> Result<T, String> {
    serde_json::from_value(Value::Object(args)).map_err(|e| format!("Incorrect input: {e}"))
}

/// Give ticks in beats, rounded to 1/1000 beat.
pub(super) fn beats(ticks: f64) -> f64 {
    (ticks / f64::from(TICKS_PER_QUARTER) * 1000.0).round() / 1000.0
}

/// Give beats in ticks.
pub(super) fn ticks(beats: f64) -> f64 {
    beats * f64::from(TICKS_PER_QUARTER)
}

/// Give a gain in dB, rounded to 0.1 dB, with -inf as `None`.
pub(super) fn db(gain: f32) -> Option<f32> {
    let db = gain_to_db(gain);
    db.is_finite().then(|| (db * 10.0).round() / 10.0)
}

/// Give a clip reference from the input: a timeline clip, or a track and a scene.
///
/// A timeline clip with its track (as `project_info` shows them) is the clip
/// when the track has it.
pub(super) fn clip_ref(
    c: &Controller,
    clip: Option<u32>,
    track: Option<u32>,
    scene: Option<usize>,
) -> Result<ClipRef, String> {
    match (clip, track, scene) {
        (Some(id), None, None) => Ok(ClipRef::Timeline(ClipId(id))),
        (Some(id), Some(track), None) => match c.project().clip(ClipId(id)) {
            Some((owner, _)) if owner == TrackId(track) => Ok(ClipRef::Timeline(ClipId(id))),
            Some((owner, _)) => Err(format!(
                "Clip {id} is on track {owner}, not on track {track}."
            )),
            None => Err(format!(
                "Clip {id} is gone. Read project_info for the clips."
            )),
        },
        (None, Some(track), Some(scene)) if scene >= 1 => {
            Ok(ClipRef::Slot(TrackId(track), scene - 1))
        }
        _ => Err(
            "Give `clip` (a timeline clip), or `track` and `scene` (1 or more) for a slot.".into(),
        ),
    }
}

/// Give a clip reference as JSON.
pub(super) fn clip_json(clip: ClipRef) -> Value {
    match clip {
        ClipRef::Timeline(id) => json!({ "clip": id.0 }),
        ClipRef::Slot(track, scene) => json!({ "track": track.0, "scene": scene + 1 }),
    }
}

/// Check that `value` is in `range`, or give an error that names `what`.
pub(super) fn in_range<T: PartialOrd + std::fmt::Display>(
    what: &str,
    value: T,
    range: std::ops::RangeInclusive<T>,
) -> Result<T, String> {
    if range.contains(&value) {
        Ok(value)
    } else {
        Err(format!(
            "`{what}` must be {} to {}.",
            range.start(),
            range.end()
        ))
    }
}

/// The owner of parameters.
/// The owner of the parameters of `params_read` and `param_set`.
#[derive(Debug, Clone, Copy)]
pub(super) enum ParamOwner {
    /// A device.
    Device(DeviceId),
    /// The instrument of a track.
    Instrument(TrackId),
}

/// Give the owner of the input: `device`, or `track` for its instrument.
pub(super) fn param_owner(device: Option<u32>, track: Option<u32>) -> Result<ParamOwner, String> {
    match (device, track) {
        (Some(device), None) => Ok(ParamOwner::Device(DeviceId(device))),
        (None, Some(track)) => Ok(ParamOwner::Instrument(TrackId(track))),
        _ => Err("Give `device`, or `track` for the instrument of a track.".into()),
    }
}

/// Give the parameter descriptions and the values of an owner.
/// Give the parameter infos of an owner and its values. A device of an older
/// project has fewer values than its kind has parameters now: the new
/// parameters get their defaults.
pub(super) fn params_of(
    c: &Controller,
    owner: ParamOwner,
) -> Result<(&'static [ParamInfo], Vec<f32>), String> {
    let (infos, mut values) = stored_params(c, owner)?;
    values.extend(infos.iter().skip(values.len()).map(|info| info.default));
    Ok((infos, values))
}

fn stored_params(
    c: &Controller,
    owner: ParamOwner,
) -> Result<(&'static [ParamInfo], Vec<f32>), String> {
    match owner {
        ParamOwner::Device(id) => {
            let params = c.device_param_list(id).zip(c.device_param_values(id));
            params
                .map(|(infos, values)| (infos, values.to_vec()))
                .ok_or_else(|| format!("Device {id} is gone. Select another device."))
        }
        ParamOwner::Instrument(track) => {
            let instrument = c
                .project()
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .ok_or_else(|| format!("Track {track} has no instrument."))?;
            Ok((
                sounder_engine::instrument_model_params(instrument),
                instrument.params.clone(),
            ))
        }
    }
}

/// Read a value of parameter `info`: a number in its unit, a text with
/// the unit (`800 Hz`) or a step name, or a bool.
pub(super) fn param_value(info: &ParamInfo, value: &Value) -> Result<f32, String> {
    match value {
        Value::Number(n) => n
            .as_f64()
            .map(|v| info.clamp(v as f32))
            .ok_or_else(|| "The value is not a number.".to_owned()),
        Value::String(text) => info.parse(text).ok_or_else(|| {
            if info.steps.is_empty() {
                format!("`{text}` is not a value of {}.", info.name)
            } else {
                format!(
                    "`{text}` is not a value of {}. Use one of: {}.",
                    info.name,
                    info.steps.join(", ")
                )
            }
        }),
        Value::Bool(on) => Ok(f32::from(u8::from(*on))),
        _ => Err("The value must be a number or a text.".into()),
    }
}

/// Find a parameter by number (1 is the first) or by name (case is ignored).
pub(super) fn param_index(infos: &[ParamInfo], param: &str) -> Result<usize, String> {
    let param = param.trim();
    if let Ok(number) = param.parse::<usize>() {
        return (1..=infos.len())
            .contains(&number)
            .then(|| number - 1)
            .ok_or_else(|| format!("The parameter number must be 1 to {}.", infos.len()));
    }
    if let Some(index) = infos
        .iter()
        .position(|i| i.name.eq_ignore_ascii_case(param))
        .or_else(|| sounder_dsp::effects::eq::old_name(infos, param))
    {
        return Ok(index);
    }
    let lower = param.to_lowercase();
    let matches: Vec<usize> = (0..infos.len())
        .filter(|i| infos[*i].name.to_lowercase().contains(&lower))
        .collect();
    match matches.as_slice() {
        [index] => Ok(*index),
        [] => Err(format!("No parameter `{param}`. Use params_read.")),
        _ => Err(format!(
            "`{param}` fits more than one parameter: {}. Give the number.",
            matches
                .iter()
                .map(|i| infos[*i].name)
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}
