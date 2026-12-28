//! The tools of the plugin processes.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_engine::{DeviceId, TrackId};
use sounder_plugin::Owner;

use crate::controller::Controller;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, SUMMARY_ONLY, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "plugin_restart",
        about: "Start a crashed plugin process again, with the last state or with the default values.",
        answer: SUMMARY_ONLY,
        transport: Transport::Never,
        paths: NO_PATHS,
        effect: Effect::Edits,
        body: Body::now(|_, c, args: PluginRestartArgs| plugin_restart(c, args)),
    }]
}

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
