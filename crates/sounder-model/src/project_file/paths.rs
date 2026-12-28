//! The paths of the audio files in a project file.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use crate::device::DeviceModel;
use crate::plugin::PluginRef;
use crate::rack::RackModel;

/// Give the path of `file` for a project file in the folder `base`.
///
/// A file in `base` (or in a folder below it) gets a relative path. A file
/// that shares a folder under the root with `base` (on Windows: the same
/// drive and a folder) gets a relative path with `..`: the project and its
/// files can move together to another computer (D96). A relative path has the
/// separator `/` on each system. Other files get an absolute path. Without `base`, all paths are absolute.
pub fn relative_path(file: &Path, base: Option<&Path>) -> PathBuf {
    let file = normalize(&std::path::absolute(file).unwrap_or_else(|_| file.to_owned()));
    let Some(base) = base else {
        return file;
    };
    let base = normalize(&std::path::absolute(base).unwrap_or_else(|_| base.to_owned()));
    let (file_parts, base_parts): (Vec<_>, Vec<_>) =
        (file.components().collect(), base.components().collect());
    let shared = file_parts
        .iter()
        .zip(&base_parts)
        .take_while(|(a, b)| a == b)
        .count();
    // The root alone (or a drive alone) is no shared folder.
    let folders = file_parts[..shared]
        .iter()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if folders == 0 {
        return file;
    }
    // With `/` on each system: Windows reads it too, but Linux and macOS do
    // not read the `\` of Windows.
    let parents = base_parts[shared..].iter().map(|_| Component::ParentDir);
    let parts: Vec<_> = parents
        .chain(file_parts[shared..].iter().copied())
        .map(Component::as_os_str)
        .collect();
    parts.join(OsStr::new("/")).into()
}

/// Give `plugin` with the sample file paths of its state (the zones of
/// Workstation, see [`sounder_core::zones`]) changed by `change`.
pub(super) fn plugin_paths(
    plugin: Option<PluginRef>,
    change: impl Fn(&Path) -> PathBuf,
) -> Option<PluginRef> {
    plugin.map(|mut plugin| {
        if let Some(state) = plugin
            .state
            .as_deref()
            .and_then(|state| sounder_core::zones::map_state_paths(state, &change))
        {
            plugin.state = Some(state);
        }
        plugin
    })
}

/// Give `rack` with the sample file paths of the plugin states of its chain
/// instruments changed by `change` (see [`plugin_paths`]), also in the other
/// side of an A/B compare.
pub(super) fn rack_paths(
    rack: Option<Box<RackModel>>,
    change: impl Fn(&Path) -> PathBuf,
) -> Option<Box<RackModel>> {
    rack.map(|mut rack| {
        change_sample_files(&mut rack, &change);
        rack
    })
}

/// Change the sample file paths of the chain instruments of `rack`.
fn change_sample_files(rack: &mut RackModel, change: &dyn Fn(&Path) -> PathBuf) {
    for instrument in rack.chains.iter_mut().filter_map(|c| c.instrument.as_mut()) {
        instrument.plugin = plugin_paths(instrument.plugin.take(), change);
        instrument.compare = (instrument.compare.take()).map(|c| c.with_paths(change));
    }
}

/// Change all file paths in `rack` by `change`: the sample files of the chain instruments and
/// the impulse files of the devices.
pub fn change_rack_files(rack: &mut RackModel, change: &dyn Fn(&Path) -> PathBuf) {
    change_sample_files(rack, change);
    for chain in &mut rack.chains {
        change_impulse_files(&mut chain.devices, change);
    }
}

/// Change the impulse files of the convolution reverbs in `list` and in the racks in it.
pub(super) fn change_impulse_files(list: &mut [DeviceModel], change: &dyn Fn(&Path) -> PathBuf) {
    for device in list {
        if let Some(file) = &mut device.impulse {
            *file = change(file);
        }
        for chain in device.rack.iter_mut().flat_map(|rack| &mut rack.chains) {
            change_impulse_files(&mut chain.devices, change);
        }
    }
}

/// Give the full path of a path from a project file in the folder `base`,
/// without `.` and `..` parts.
pub fn resolve_path(file: &Path, base: Option<&Path>) -> PathBuf {
    match base {
        Some(base) if file.is_relative() => normalize(&base.join(file)),
        _ => file.to_owned(),
    }
}

/// Remove the `.` parts of a path and each `..` part with the folder before
/// it, without a look at the disk. A `..` at the root stays at the root.
fn normalize(path: &Path) -> PathBuf {
    let mut parts: Vec<Component> = Vec::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(Component::Normal(_)) => {
                    parts.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => parts.push(part),
            },
            _ => parts.push(part),
        }
    }
    parts.iter().collect()
}
