//! The tools of the plugin processes.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_engine::{DeviceId, TrackId};
use sounder_plugin::Owner;

use crate::controller::Controller;

/// The input of `plugin_restart`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginRestartArgs {
    /// The plugin device.
    pub device: Option<u32>,
    /// The track of a plugin instrument (when `device` is not given).
    pub track: Option<u32>,
    /// Start with the default values of the parameters, not with the last state.
    #[serde(default)]
    pub defaults: bool,
}

pub(in crate::mcp) fn plugin_restart(
    c: &mut Controller,
    args: PluginRestartArgs,
) -> Result<Value, String> {
    let owner = match (args.device, args.track) {
        (Some(device), None) => Owner::Device(DeviceId(device)),
        (None, Some(track)) => Owner::Instrument(TrackId(track)),
        _ => return Err("Give `device` or `track`.".into()),
    };
    if args.defaults {
        c.restart_plugin_defaults(owner)?;
    } else {
        c.restart_plugin(owner)?;
    }
    Ok(json!("The plugin starts again."))
}
