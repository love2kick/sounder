//! CLAP and VST3 plugins and their presets.

use std::path::PathBuf;

use sounder_engine::{ChannelTarget, DeviceId, TrackId};
use sounder_plugin::Owner as PluginOwner;

use super::args::{
    joined_path, parse_after, parse_device, parse_list_number, parse_on_off, parse_target,
    parse_track,
};
use super::{Access, Line, Subject};
use crate::controller::{Controller, DeviceChoice, InstrumentChoice, NewTrack};
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
CLAP and VST3 plugins (PLUGIN is a number from `plugins` or a plugin ID):
  plugins             Show the found plugins.
  pluginfolders       Show the VST3 folders and the CLAP folders with the number of plugins. Settings → Plugins changes them.
  rescan              Search the plugin folders again (see `pluginfolders`).
  addplugin <CHANNEL> <PLUGIN>  Add a plugin effect at the end of the chain of a channel.
  plugintrack <PLUGIN> [after <TRACK>]
                      Add a MIDI track with a plugin instrument. The keys play it.
  window <DEVICE>|<TRACK>  Open the window of a plugin effect or of a plugin instrument.
  presets <DEVICE>|<TRACK>  Show the presets of an effect or of an instrument.
  isolate <DEVICE>|<TRACK> on|off  Run a plugin in its own process (a crash does not stop Sounder).
  restartplugin <DEVICE>|<TRACK> [defaults]  Start a crashed plugin process again with the last state, or with the default values.
  dropouts <DEVICE>|<TRACK>  Show the late blocks (dropouts) of a plugin in its own process.
  preset <DEVICE>|<TRACK> <N>  Load preset N of the list.
  savepreset <DEVICE>|<TRACK> <NAME>  Save the device state as a user preset.
  importsyx <TRACK> <FILE>  Import a SysEx voice or bank as FM6 presets and load the first voice.
  exportsyx <TRACK> <FILE>  Save the voice of an FM6 track as a SysEx file.
  vstpreset <DEVICE>|<TRACK> load|save <FILE>  Load or save a .vstpreset file of a VST3 plugin.
";

/// A command of the plugins.
#[derive(Debug, Clone, PartialEq)]
pub enum PluginCommand {
    /// Show the found plugins.
    Plugins,
    /// Show the plugin folders of the settings.
    PluginFolders,
    /// Search the plugin folders again.
    Rescan,
    /// Add a plugin effect to a channel (plugin number or ID).
    AddPlugin(ChannelTarget, String),
    /// Add a MIDI track with a plugin instrument (plugin number or ID).
    PluginTrack(String, Option<TrackId>),
    /// Open the window of the plugin of a device.
    DeviceWindow(DeviceId),
    /// Open the window of the plugin instrument of a track.
    InstrumentWindow(TrackId),
    /// Show the presets of a device or an instrument.
    Presets(PluginOwner),
    /// Run a plugin in its own process or in the Sounder process.
    Isolate(PluginOwner, bool),
    /// Start a crashed plugin process again.
    RestartPlugin(PluginOwner),
    /// Start a plugin again with the default values and no state.
    RestartPluginDefaults(PluginOwner),
    /// Show the dropouts of a plugin in its own process.
    Dropouts(PluginOwner),
    /// Load a preset (a number from 1 in the preset list) into a plugin.
    Preset(PluginOwner, usize),
    /// Save the state of a plugin as a user preset with a name.
    SavePreset(PluginOwner, String),
    /// Import the voices of a SysEx file as FM6 presets and load the first voice.
    ImportSysex(PluginOwner, PathBuf),
    /// Export the voice of an FM6 plugin as a SysEx file.
    ExportSysex(PluginOwner, PathBuf),
    /// Load (`true`) or save (`false`) a `.vstpreset` file of a VST3 plugin.
    VstPreset(PluginOwner, bool, PathBuf),
}

impl Subject for PluginCommand {
    const WORDS: &'static [&'static str] = &[
        "plugins",
        "pluginfolders",
        "rescan",
        "addplugin",
        "plugintrack",
        "window",
        "presets",
        "isolate",
        "restartplugin",
        "dropouts",
        "preset",
        "savepreset",
        "importsyx",
        "exportsyx",
        "vstpreset",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("plugins", []) => Self::Plugins,
            ("pluginfolders", []) => Self::PluginFolders,
            ("rescan", []) => Self::Rescan,
            ("addplugin", [target, plugin]) => {
                Self::AddPlugin(parse_target(target)?, (*plugin).to_owned())
            }
            ("plugintrack", [plugin, after @ ..]) => {
                Self::PluginTrack((*plugin).to_owned(), parse_after(after)?)
            }
            ("window", [owner]) if owner.starts_with('d') => {
                Self::DeviceWindow(parse_device(owner)?)
            }
            ("window", [track]) => Self::InstrumentWindow(parse_track(track)?),
            ("presets", [owner]) => Self::Presets(parse_plugin_owner(owner)?),
            ("isolate", [owner, on]) => {
                Self::Isolate(parse_plugin_owner(owner)?, parse_on_off(on)?)
            }
            ("restartplugin", [owner]) => Self::RestartPlugin(parse_plugin_owner(owner)?),
            ("restartplugin", [owner, "defaults"]) => {
                Self::RestartPluginDefaults(parse_plugin_owner(owner)?)
            }
            ("dropouts", [owner]) => Self::Dropouts(parse_plugin_owner(owner)?),
            ("preset", [owner, number]) => {
                Self::Preset(parse_plugin_owner(owner)?, parse_list_number(number)?)
            }
            ("savepreset", [owner, name @ ..]) if !name.is_empty() => {
                Self::SavePreset(parse_plugin_owner(owner)?, name.join(" "))
            }
            ("importsyx", [owner, path @ ..]) if !path.is_empty() => {
                Self::ImportSysex(parse_plugin_owner(owner)?, joined_path(path))
            }
            ("exportsyx", [owner, path @ ..]) if !path.is_empty() => {
                Self::ExportSysex(parse_plugin_owner(owner)?, joined_path(path))
            }
            ("vstpreset", [owner, mode @ ("load" | "save"), path @ ..]) if !path.is_empty() => {
                Self::VstPreset(
                    parse_plugin_owner(owner)?,
                    *mode == "load",
                    joined_path(path),
                )
            }
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Plugins => {
                views::print_plugins(controller.plugin_catalog());
                Ok(())
            }
            Self::PluginFolders => {
                views::print_plugin_folders(controller);
                Ok(())
            }
            Self::Rescan => {
                controller.scan_plugins_now(true);
                views::print_plugins(controller.plugin_catalog());
                Ok(())
            }
            Self::AddPlugin(target, plugin) => add_plugin(controller, target, &plugin),
            Self::PluginTrack(plugin, after) => add_plugin_track(controller, &plugin, after),
            Self::DeviceWindow(id) => open_window(controller, sounder_plugin::Owner::Device(id)),
            Self::Isolate(owner, on) => isolate(controller, owner, on),
            Self::RestartPlugin(owner) => controller
                .restart_plugin(owner)
                .map(|()| say!("The plugin starts again.")),
            Self::Dropouts(owner) => show_dropouts(controller, owner),
            Self::RestartPluginDefaults(owner) => controller
                .restart_plugin_defaults(owner)
                .map(|()| say!("The plugin starts again with the default values.")),
            Self::Presets(owner) => show_presets(controller, owner),
            Self::Preset(owner, number) => load_preset(controller, owner, number),
            Self::SavePreset(owner, name) => controller
                .save_preset(owner, &name, Vec::new())
                .map(|path| say!("Saved {}.", path.display())),
            Self::ImportSysex(owner, path) => controller.import_sysex(owner, &path).map(|count| {
                say!("Imported {count} voices as presets. The first voice is loaded.");
            }),
            Self::ExportSysex(owner, path) => controller
                .export_sysex(owner, &path)
                .map(|()| say!("Saved {}.", path.display())),
            Self::VstPreset(owner, true, path) => controller
                .import_vstpreset(owner, &path)
                .map(|()| say!("Loaded {}.", path.display())),
            Self::VstPreset(owner, false, path) => controller
                .export_vstpreset(owner, &path)
                .map(|()| say!("Saved {}.", path.display())),
            Self::InstrumentWindow(track) => {
                open_window(controller, sounder_plugin::Owner::Instrument(track))
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::ImportSysex(_, path)
            | Self::ExportSysex(_, path)
            | Self::VstPreset(_, _, path) => Access::Paths(vec![path]),
            Self::Rescan => Access::Refused("Agents cannot start a plugin scan. Ask the user."),
            Self::Plugins
            | Self::PluginFolders
            | Self::AddPlugin(..)
            | Self::PluginTrack(..)
            | Self::DeviceWindow(_)
            | Self::InstrumentWindow(_)
            | Self::Presets(_)
            | Self::Isolate(..)
            | Self::RestartPlugin(_)
            | Self::RestartPluginDefaults(_)
            | Self::Dropouts(_)
            | Self::Preset(..)
            | Self::SavePreset(..) => Access::Free,
        }
    }
}

/// Add a plugin effect to a channel.
fn add_plugin(
    controller: &mut Controller,
    target: ChannelTarget,
    plugin: &str,
) -> Result<(), String> {
    plugin_id(controller, plugin).and_then(|id| {
        controller
            .insert_device(target, None, &DeviceChoice::Plugin(id.clone()))
            .map(|device| say!("Device {device}: {id} on {target}."))
    })
}

/// Add a MIDI track with a plugin instrument.
fn add_plugin_track(
    controller: &mut Controller,
    plugin: &str,
    after: Option<TrackId>,
) -> Result<(), String> {
    plugin_id(controller, plugin).and_then(|id| {
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Plugin(id.clone()))),
                after,
            )
            .map(|track| say!("Track {track}: {id}. The keys play it."))
    })
}

/// Choose the process of a plugin.
fn isolate(controller: &mut Controller, owner: PluginOwner, on: bool) -> Result<(), String> {
    controller.set_plugin_isolated(owner, on).map(|()| {
        let place = if on {
            "its own process"
        } else {
            "the Sounder process"
        };
        say!("The plugin runs in {place}.");
    })
}

/// Show the dropouts of a plugin in its own process.
fn show_dropouts(controller: &Controller, owner: PluginOwner) -> Result<(), String> {
    match controller.plugin_dropouts(owner) {
        Some(count) => {
            say!("The plugin process had {count} dropouts.");
            Ok(())
        }
        None => Err("The plugin does not run in its own process.".into()),
    }
}

/// Show the presets of a device or an instrument.
fn show_presets(controller: &Controller, owner: PluginOwner) -> Result<(), String> {
    let list = controller.presets(owner);
    if list.is_empty() {
        say!("The device has no presets.");
    }
    for (number, entry) in list.iter().enumerate() {
        let kind = if entry.factory { "factory" } else { "user" };
        say!("{:>3}  {} ({kind})", number + 1, entry.name);
    }
    Ok(())
}

/// Load preset `number` (from 1) of the preset list.
fn load_preset(
    controller: &mut Controller,
    owner: PluginOwner,
    number: usize,
) -> Result<(), String> {
    let list = controller.presets(owner);
    match list.get(number - 1) {
        Some(entry) => controller
            .load_preset(owner, &entry.path)
            .map(|()| say!("Loaded the preset {}.", entry.name)),
        None => Err(format!("The device has {} presets.", list.len())),
    }
}

/// Read a plugin owner: `d<N>` is a device, a track number is the instrument of the track.
fn parse_plugin_owner(text: &str) -> Result<PluginOwner, String> {
    if text.starts_with('d') {
        parse_device(text).map(PluginOwner::Device)
    } else {
        parse_track(text).map(PluginOwner::Instrument)
    }
}

/// Open the window of a plugin on the desktop. Only this command opens a window.
fn open_window(controller: &mut Controller, owner: PluginOwner) -> Result<(), String> {
    let project = controller.project();
    match owner {
        PluginOwner::Device(id) | PluginOwner::Chain(id) if project.device(id).is_none() => {
            return Err(format!("There is no device {id}."));
        }
        PluginOwner::Instrument(id) => match project.track(id) {
            None => return Err(format!("There is no track {id}.")),
            Some(track) if track.instrument.is_none() => {
                return Err(format!("Track {id} has no instrument."));
            }
            Some(_) => {}
        },
        _ => {}
    }
    controller.set_plugin_desktop(Some(sounder_plugin::Desktop::default()));
    controller.open_plugin_window(owner)
}

/// Give the plugin ID for a plugin number of the `plugins` list or a plugin ID.
fn plugin_id(controller: &Controller, text: &str) -> Result<String, String> {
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
