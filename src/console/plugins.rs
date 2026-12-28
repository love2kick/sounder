//! CLAP and VST3 plugins and their presets.

use super::PluginOwner;
use super::args::{parse_device, parse_track};
use crate::controller::Controller;

/// Read a plugin owner: `d<N>` is a device, a track number is the instrument of the track.
pub(super) fn parse_plugin_owner(text: &str) -> Result<PluginOwner, String> {
    if text.starts_with('d') {
        parse_device(text).map(PluginOwner::Device)
    } else {
        parse_track(text).map(PluginOwner::Instrument)
    }
}

/// Open the window of a plugin on the desktop. Only this command opens a window.
pub(crate) fn open_window(
    controller: &mut Controller,
    owner: sounder_plugin::Owner,
) -> Result<(), String> {
    controller.set_plugin_desktop(Some(sounder_plugin::Desktop::default()));
    controller.open_plugin_window(owner)
}

pub(crate) fn plugin_id(controller: &Controller, text: &str) -> Result<String, String> {
    let catalog = controller.plugin_catalog();
    if let Ok(number) = text.parse::<usize>() {
        return number
            .checked_sub(1)
            .and_then(|index| catalog.plugins().get(index))
            .map(|p| p.id.clone())
            .ok_or_else(|| format!("No plugin {number}. Type `plugins` to see the list."));
    }
    catalog
        .find(text)
        .map(|p| p.id.clone())
        .ok_or_else(|| format!("No plugin `{text}`. Type `plugins` to see the list."))
}
