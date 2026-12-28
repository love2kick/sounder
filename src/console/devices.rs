//! The device chain of a channel.

use sounder_engine::{ChannelTarget, DeviceId, DeviceKind};

use super::args::{
    param_of, parse_device, parse_on_off, parse_param_index, parse_param_value, parse_position,
    parse_target,
};
use super::{Access, Line, Subject};
use crate::controller::{Controller, DeviceChoice};
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Effects (DEVICE is a device number such as `d3`; KIND is eq, compressor, delay, reverb, filter or utility):
  fx <CHANNEL>        Show the device chain of a channel with all parameters.
  addfx <CHANNEL> <KIND>   Add a device at the end of the chain of a channel.
  removefx <DEVICE>   Remove a device.
  movefx <DEVICE> <POSITION>  Move a device to a position in its chain (from 1).
  movefxto <DEVICE> <CHANNEL>  Move a device to the end of the chain of another channel.
  dupfx <DEVICE>      Put a copy of a device directly after it.
  copyfx <DEVICE>     Copy a device with its values.
  pastefx <CHANNEL>   Add the copied device at the end of the chain of a channel.
  favorite <DEVICE> <N>  Add parameter N of a plugin device to its favorites, or remove it.
  bypass <DEVICE> on|off   Turn the bypass of a device on or off.
  fxparam <DEVICE> <N> <VALUE>  Set parameter N of a device, for example `fxparam d2 1 -24` or `fxparam d2 5 50 %`.
";

/// A command of the device chains.
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceCommand {
    /// Show the device chain of a channel.
    Fx(ChannelTarget),
    /// Add a device at the end of the chain of a channel.
    AddFx(ChannelTarget, DeviceKind),
    /// Remove a device.
    RemoveFx(DeviceId),
    /// Move a device to a position (from 0) in its chain.
    MoveFx(DeviceId, usize),
    /// Move a device to the end of the chain of a channel.
    MoveFxTo(DeviceId, ChannelTarget),
    /// Put a copy of a device directly after it.
    DupFx(DeviceId),
    /// Copy a device.
    CopyFx(DeviceId),
    /// Add the copied device at the end of the chain of a channel.
    PasteFx(ChannelTarget),
    /// Add a plugin parameter (device, parameter index) to the favorites, or remove it.
    Favorite(DeviceId, usize),
    /// Turn the bypass of a device on or off.
    Bypass(DeviceId, bool),
    /// Set a device parameter (device, parameter index, value).
    FxParam(DeviceId, usize, String),
}

impl Subject for DeviceCommand {
    const WORDS: &'static [&'static str] = &[
        "fx", "addfx", "removefx", "movefx", "movefxto", "dupfx", "copyfx", "pastefx", "favorite",
        "bypass", "fxparam",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
        ("fx", [target]) => Self::Fx(parse_target(target)?),
        ("addfx", [target, kind]) => Self::AddFx(
            parse_target(target)?,
            DeviceKind::parse(kind).ok_or_else(|| {
                format!(
                    "`{kind}` is not a device. Type eq, compressor, delay, reverb, filter or utility."
                )
            })?,
        ),
        ("removefx", [device]) => Self::RemoveFx(parse_device(device)?),
        ("movefx", [device, position]) => {
            Self::MoveFx(parse_device(device)?, parse_position(position)?)
        }
        ("movefxto", [device, target]) => {
            Self::MoveFxTo(parse_device(device)?, parse_target(target)?)
        }
        ("dupfx", [device]) => Self::DupFx(parse_device(device)?),
        ("copyfx", [device]) => Self::CopyFx(parse_device(device)?),
        ("pastefx", [target]) => Self::PasteFx(parse_target(target)?),
        ("favorite", [device, index]) => {
            Self::Favorite(parse_device(device)?, parse_param_index(index)?)
        }
        ("bypass", [device, state]) => {
            Self::Bypass(parse_device(device)?, parse_on_off(state)?)
        }
        ("fxparam", [device, index, value @ ..]) if !value.is_empty() => Self::FxParam(
            parse_device(device)?,
            parse_param_index(index)?,
            value.join(" "),
        ),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Fx(target) => views::print_fx(controller.project(), target),
            Self::AddFx(target, kind) => controller
                .insert_device(target, None, &DeviceChoice::Builtin(kind))
                .map(|id| say!("Device {id}: {} on {target}.", controller.device_label(id))),
            Self::RemoveFx(id) => controller.remove_device(id),
            Self::MoveFx(id, position) => controller.move_device(id, position),
            Self::MoveFxTo(id, target) => controller
                .move_device_to(id, target, None, false)
                .map(|new| say!("Device {new} on {target}.")),
            Self::DupFx(id) => controller
                .duplicate_device(id)
                .map(|new| say!("Device {new}: a copy of {id}.")),
            Self::CopyFx(id) => controller.copy_device(id).map(|()| say!("Copied {id}.")),
            Self::PasteFx(target) => controller
                .paste_device(target, None)
                .map(|new| say!("Device {new} on {target}.")),
            Self::Favorite(id, index) => controller
                .toggle_favorite(sounder_plugin::Owner::Device(id), index)
                .map(|on| {
                    let state = if on { "a favorite" } else { "not a favorite" };
                    say!("Parameter {} of {id} is {state} now.", index + 1);
                }),
            Self::Bypass(id, bypass) => controller.set_device_bypass(id, bypass),
            Self::FxParam(id, index, value) => set_param(controller, id, index, value),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Fx(_)
            | Self::AddFx(..)
            | Self::RemoveFx(_)
            | Self::MoveFx(..)
            | Self::MoveFxTo(..)
            | Self::DupFx(_)
            | Self::CopyFx(_)
            | Self::PasteFx(_)
            | Self::Favorite(..)
            | Self::Bypass(..)
            | Self::FxParam(..) => Access::Free,
        }
    }
}

/// Set a device parameter from a text.
fn set_param(
    controller: &mut Controller,
    id: DeviceId,
    index: usize,
    value: String,
) -> Result<(), String> {
    controller
        .device_param_list(id)
        .ok_or_else(|| format!("Device {id} is gone. Select another device."))
        .and_then(|params| param_of(params, index))
        .and_then(|info| {
            let value = parse_param_value(info, &value)?;
            let value = controller.set_device_param(id, index, value)?;
            say!("{}: {}", info.name, info.format(value));
            Ok(())
        })
}
