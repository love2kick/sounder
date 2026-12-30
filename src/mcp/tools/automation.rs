//! The tools of the modulation and the automation.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_engine::DeviceId;
use sounder_model::{AutomationOwner, AutomationTarget};

use super::MAX_NOTES;
use crate::console;
use crate::controller::{AutomationShape, Controller, ShapeEdit};
use crate::mcp::args::{beats, param_value, ticks};
use crate::mcp::limits::tell_limits;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, SUMMARY_ONLY, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "modulation_set",
            about: "Make a parameter a target of a modulator, change its amount, or remove it. Add a modulator first with `device_add` and the key `effect:lfo`, `effect:follower`, `effect:steps` or `effect:randommod`. The envelope follower follows its input, or the side-chain of the device.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: ModulationArgs| modulation_set(c, args)),
        },
        Tool {
            name: "automation_read",
            about: "Give the target name, its value without automation (the fader or the knob) and the points of an automation lane in beats.",
            answer: "`target`, `value`, `value_text`, `points` (list of `beat`, `value`)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Reads,
            body: Body::now(|_, c, args: AutomationArgs| automation_read(c, &args)),
        },
        Tool {
            name: "automation_write",
            about: "Add points to an automation lane, or replace its points. `shape` writes a ramp, saw, triangle, sine, square or pump (side-chain pumping) into a beat range as normal points.",
            answer: "`target`, `value`, `value_text`, `points`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: AutomationArgs| automation_write(c, args)),
        },
    ]
}

/// One automation point.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PointArgs {
    /// The time in beats from the song start (or the clip start for a slot or a clip owner).
    pub beat: f64,
    /// The value in the unit of the target: a gain for volume (or a text `-6db`),
    /// -1 to 1 for pan, 0 or 1 for mute, the parameter unit for a device or
    /// instrument parameter (or the texts of `param_set`: `200 Hz`, a step name).
    pub value: serde_json::Value,
}

/// The input of `automation_read` and `automation_write`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutomationArgs {
    /// The owner: a track number (`3`), a session slot (`3:2`), the clip envelopes of a
    /// timeline clip (`3:c5`), a return track (`r1`) or `master`.
    pub owner: String,
    /// The target: `volume`, `pan`, `mute`, `xfade`, `send:r1`, `d3:2` (device 3, parameter 2)
    /// or `inst:4` (instrument parameter 4).
    pub target: String,
    /// For `automation_write`: the points to add.
    #[serde(default)]
    pub points: Vec<PointArgs>,
    /// For `automation_write`: remove the old points first.
    #[serde(default)]
    pub replace: bool,
    /// For `automation_write`: write a shape into a range, in place of `points`.
    pub shape: Option<ShapeArgs>,
}

/// A shape for `automation_write`. It replaces the points of its range. The
/// values outside the range do not change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShapeArgs {
    /// The kind of the shape.
    pub kind: ShapeKind,
    /// The start of the range in beats (0 is the start of the song or the clip).
    pub from: f64,
    /// The end of the range in beats.
    pub to: f64,
    /// The length of one cycle in beats, for example 1 for one cycle on each
    /// beat (the default). A ramp has no cycle.
    pub cycle: Option<f64>,
    /// The low value: a number, or a text as in `points`. Without it: the lowest
    /// value of the lane in the range, or the bottom of the scale on a flat lane.
    pub low: Option<serde_json::Value>,
    /// The high value. Without it: the highest value of the lane in the range.
    pub high: Option<serde_json::Value>,
}

/// The kind of an automation shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    /// One line from low to high over the range.
    RampUp,
    /// One line from high to low over the range.
    RampDown,
    /// Up in each cycle, then a jump back.
    Saw,
    /// Up in the first half of each cycle, down in the second half.
    Triangle,
    /// A sine that starts in the middle.
    Sine,
    /// High in the first half of each cycle, low in the second half.
    Square,
    /// Low at the start of each cycle, back to high after three quarters: side-chain pumping.
    Pump,
}

/// The input of `modulation_set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModulationArgs {
    /// The modulator: the number of a device of the kind LFO, envelope follower,
    /// step modulator or random modulator.
    pub device: u32,
    /// The target on the channel of the modulator: `volume`, `pan`, `send:r1`,
    /// `d3:2` (device 3, parameter 2, also a rack macro) or `inst:4` (instrument parameter 4).
    pub target: String,
    /// The amount from -1 to 1: the part of the knob range that the full output
    /// moves. Leave it out to remove the target.
    pub amount: Option<f64>,
    /// `true`: the parameter moves to both sides of its value. `false`: only to the side of the
    /// amount. Leave it out to keep the directions of the target (a new target has the
    /// ones of the modulator).
    pub bipolar: Option<bool>,
}

pub(in crate::mcp) fn modulation_set(
    c: &mut Controller,
    args: ModulationArgs,
) -> Result<Value, String> {
    let target = AutomationTarget::parse(&args.target).ok_or_else(|| {
        format!(
            "`{}` is not a modulation target. Use volume, pan, send:r1, d3:2 or inst:4.",
            args.target
        )
    })?;
    let amount = match args.amount {
        Some(amount) if !amount.is_finite() || !(-1.0..=1.0).contains(&amount) => {
            return Err("The amount must be from -1 to 1.".into());
        }
        amount => amount.map(|a| a as f32),
    };
    if amount.is_none() && args.bipolar.is_some() {
        return Err(
            "Give the amount with `bipolar`: a call without an amount removes the target.".into(),
        );
    }
    let device = DeviceId(args.device);
    c.set_modulation(device, target, amount)?;
    if let Some(bipolar) = args.bipolar {
        c.set_modulation_polarity(device, target, bipolar)?;
    }
    let name = c
        .modulation_target_name(device, target)
        .unwrap_or_else(|| target.to_string());
    let modulator = c.device_label(device);
    Ok(json!(match amount {
        Some(amount) => format!("{modulator} moves {name} by {:.0} %.", amount * 100.0),
        None => format!("{modulator} does not move {name} now."),
    }))
}

/// Read the owner and the target of an automation tool.
fn automation_owner(args: &AutomationArgs) -> Result<(AutomationOwner, AutomationTarget), String> {
    let owner = console::parse_owner(&args.owner)?;
    let target = AutomationTarget::parse(&args.target).ok_or_else(|| {
        format!(
            "`{}` is not an automation target. Use volume, pan, mute, xfade, send:r1, d3:2 or inst:4.",
            args.target
        )
    })?;
    Ok((owner, target))
}

pub(in crate::mcp) fn automation_read(
    c: &Controller,
    args: &AutomationArgs,
) -> Result<Value, String> {
    let (owner, target) = automation_owner(args)?;
    let lanes = c
        .project()
        .lanes(owner)
        .ok_or("The owner does not exist.")?;
    let points: Vec<Value> = sounder_model::automation::lane(lanes, target)
        .map(|lane| {
            lane.envelope
                .points()
                .iter()
                .map(|p| json!({ "beat": beats(p.tick), "value": p.value }))
                .collect()
        })
        .unwrap_or_default();
    // D14: the name of the target and its value without automation (the fader or the knob).
    let info = c
        .target_info(owner.channel(), target)
        .ok_or_else(|| format!("The {} has no {target}.", owner.channel()))?;
    let value = c.target_value(owner.channel(), target);
    // The name for people has no ID, but the agent finds its device by the ID.
    let name = match target {
        AutomationTarget::Device(id, _) => format!("{id} {}", info.name()),
        _ => info.name(),
    };
    Ok(json!({
        "target": name,
        "value": value,
        "value_text": value.map(|v| info.scale.format(v)),
        "points": points,
    }))
}

pub(in crate::mcp) fn automation_write(
    c: &mut Controller,
    args: AutomationArgs,
) -> Result<Value, String> {
    let (owner, target) = automation_owner(&args)?;
    if args.points.len() > MAX_NOTES {
        return Err(format!("At most {MAX_NOTES} points in one call."));
    }
    // A device or instrument parameter takes the texts of param_set (D115).
    let param = match c.target_info(owner.channel(), target).map(|i| i.scale) {
        Some(crate::controller::ValueScale::Param(info)) => Some(info),
        _ => None,
    };
    let read_value = |value: &Value| match value {
        Value::Number(n) => n
            .as_f64()
            .map(|v| v as f32)
            .ok_or_else(|| "The value is not a number.".to_owned()),
        Value::String(text) => match param {
            Some(info) => param_value(info, value),
            None => console::parse_automation_value(text),
        },
        Value::Bool(on) => Ok(f32::from(u8::from(*on))),
        _ => Err("A value must be a number or a text.".to_owned()),
    };
    if let Some(shape) = &args.shape {
        if !args.points.is_empty() || args.replace {
            return Err("Give `shape`, or `points` with `replace`, not both.".to_owned());
        }
        return automation_shape(c, &args, (owner, target), shape, read_value);
    }
    let points = args
        .points
        .iter()
        .map(|p| {
            let value = read_value(&p.value)?;
            if !p.beat.is_finite() || p.beat < 0.0 {
                return Err("A beat must be 0 or more.".to_owned());
            }
            Ok((ticks(p.beat), value))
        })
        .collect::<Result<Vec<_>, String>>()?;
    if args.replace
        && c.project()
            .lanes(owner)
            .is_some_and(|l| sounder_model::automation::lane(l, target).is_some())
    {
        c.clear_automation(owner, Some(target))?;
    }
    for &(tick, value) in &points {
        c.add_automation_point(owner, target, tick, value)?;
    }
    let given: Vec<f32> = points.iter().map(|(_, value)| *value).collect();
    tell_target_limits(c, owner, target, &given);
    automation_read(c, &args)
}

/// Tell the agent which of the `given` values of a target went to the limit of its range.
fn tell_target_limits(
    c: &mut Controller,
    owner: AutomationOwner,
    target: AutomationTarget,
    given: &[f32],
) {
    if let Some(info) = c.target_info(owner.channel(), target) {
        tell_limits(c, &info.name(), info.scale, given);
    }
}

/// Write the shape of `automation_write`.
fn automation_shape(
    c: &mut Controller,
    args: &AutomationArgs,
    (owner, target): (AutomationOwner, AutomationTarget),
    shape: &ShapeArgs,
    read_value: impl Fn(&Value) -> Result<f32, String>,
) -> Result<Value, String> {
    let range = (ticks(shape.from), ticks(shape.to));
    let (low, high) = c
        .shape_values(owner, target, range)
        .ok_or_else(|| format!("The {} has no {target}.", owner.channel()))?;
    let value = |given: &Option<Value>, default| given.as_ref().map_or(Ok(default), &read_value);
    let values = (value(&shape.low, low)?, value(&shape.high, high)?);
    let edit = ShapeEdit {
        shape: match shape.kind {
            ShapeKind::RampUp => AutomationShape::RampUp,
            ShapeKind::RampDown => AutomationShape::RampDown,
            ShapeKind::Saw => AutomationShape::Saw,
            ShapeKind::Triangle => AutomationShape::Triangle,
            ShapeKind::Sine => AutomationShape::Sine,
            ShapeKind::Square => AutomationShape::Square,
            ShapeKind::Pump => AutomationShape::Pump,
        },
        range,
        cycle: ticks(shape.cycle.unwrap_or(1.0)),
        values: Some(values),
    };
    c.write_automation_shape(owner, target, edit)?;
    tell_target_limits(c, owner, target, &[values.0, values.1]);
    automation_read(c, args)
}
