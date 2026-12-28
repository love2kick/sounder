//! Automation: the lanes, their points and the recording.

use sounder_model::{AutomationOwner, AutomationTarget};

use super::args::{
    BarPosition, parse_automation_target, parse_automation_value, parse_bar_position, parse_on_off,
    parse_owner, parse_param_value, parse_position,
};
use super::{Access, Line, Subject};
use crate::controller::{self, Controller};
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Automation (OWNER is a track like 3, a slot TRACK:SCENE for clip envelopes, a return
track like r1 or master; TARGET is volume, pan, mute, xfade (master), send:r1, d3:2
(device d3, parameter 2) or inst:4;
POS is on the timeline for a track, from the clip start for a slot):
  auto <OWNER>        Show the automation lanes and their points.
  autopoint <OWNER> <TARGET> <POS> <VALUE>  Add a point. A gain can be in dB (`-6db`).
  autodel <OWNER> <TARGET> <N>  Remove point N.
  autoclear <OWNER> [TARGET]    Remove the points of one lane or of all lanes.
  autorec on|off      Write automation from manual changes while the transport plays.
  reenable            Turn on again the lanes that a manual change turned off.
";

/// A command of the automation.
#[derive(Debug, Clone, PartialEq)]
pub enum AutomationCommand {
    /// Show the automation lanes of a track or a slot.
    Automation(AutomationOwner),
    /// Add an automation point.
    AutoPoint(AutomationOwner, AutomationTarget, BarPosition, String),
    /// Remove an automation point (index from 0).
    AutoDelete(AutomationOwner, AutomationTarget, usize),
    /// Remove the points of one lane or of all lanes.
    AutoClear(AutomationOwner, Option<AutomationTarget>),
    /// Turn the automation recording on or off.
    AutoRecord(bool),
    /// Turn on again the overridden lanes.
    Reenable,
}

impl Subject for AutomationCommand {
    const WORDS: &'static [&'static str] = &[
        "auto",
        "autopoint",
        "autodel",
        "autoclear",
        "autorec",
        "reenable",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("auto", [owner]) => Self::Automation(parse_owner(owner)?),
            ("autopoint", [owner, target, position, value @ ..]) if !value.is_empty() => {
                Self::AutoPoint(
                    parse_owner(owner)?,
                    parse_automation_target(target)?,
                    parse_bar_position(position)?,
                    value.join(" "),
                )
            }
            ("autodel", [owner, target, number]) => Self::AutoDelete(
                parse_owner(owner)?,
                parse_automation_target(target)?,
                parse_position(number)?,
            ),
            ("autoclear", [owner]) => Self::AutoClear(parse_owner(owner)?, None),
            ("autoclear", [owner, target]) => {
                Self::AutoClear(parse_owner(owner)?, Some(parse_automation_target(target)?))
            }
            ("autorec", [state]) => Self::AutoRecord(parse_on_off(state)?),
            ("reenable", []) => Self::Reenable,
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Automation(owner) => views::print_automation(controller, owner),
            Self::AutoPoint(owner, target, position, value) => {
                add_point(controller, owner, target, position, value)
            }
            Self::AutoDelete(owner, target, index) => {
                controller.remove_automation_point(owner, target, index)
            }
            Self::AutoClear(owner, target) => controller.clear_automation(owner, target),
            Self::AutoRecord(on) => {
                controller.set_automation_write(on);
                Ok(())
            }
            Self::Reenable => {
                controller.reenable_automation();
                Ok(())
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Automation(_)
            | Self::AutoPoint(..)
            | Self::AutoDelete(..)
            | Self::AutoClear(..)
            | Self::AutoRecord(_)
            | Self::Reenable => Access::Free,
        }
    }
}

/// Add an automation point. The value has the unit of the parameter, or is a plain number.
fn add_point(
    controller: &mut Controller,
    owner: AutomationOwner,
    target: AutomationTarget,
    position: BarPosition,
    value: String,
) -> Result<(), String> {
    let tick = position.ticks(controller.settings().time_signature);
    let info = controller.target_info(owner.channel(), target);
    let value = match info.map(|info| info.scale) {
        Some(controller::ValueScale::Param(info)) => {
            parse_param_value(info, &value).or_else(|_| parse_automation_value(&value))
        }
        _ => parse_automation_value(&value),
    };
    value.and_then(|value| {
        controller
            .add_automation_point(owner, target, tick, value)
            .map(|_| ())
    })
}
