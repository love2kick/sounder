//! The files and the plugins that a project uses, in one place.
//!
//! [`Project::change_files`] goes over each part of a project that keeps the path of an audio
//! file. The list ([`Project::files`]), "Collect and save", the packed project and the check of
//! a version all use it. A new kind of part with a path needs a line here.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::device::DeviceModel;
use crate::midi::InstrumentModel;
use crate::plugin::PluginRef;
use crate::project_file::{change_impulse_files, change_rack_files, plugin_paths};
use crate::takes::TakeLane;

use super::{Project, TrackModel};

impl Project {
    /// Give the full path of each audio file that the project uses, one time: the clips, the
    /// take lanes, the clip slots, the samples, the impulse files and the sample zones, also of
    /// the originals of the frozen tracks.
    pub fn files(&self) -> Vec<PathBuf> {
        let found = RefCell::new((HashSet::new(), Vec::new()));
        // The copy shares its audio, so it is cheap.
        self.clone().change_files(&|file| {
            let (seen, files) = &mut *found.borrow_mut();
            if seen.insert(file.to_owned()) {
                files.push(file.to_owned());
            }
            file.to_owned()
        });
        found.into_inner().1
    }

    /// Change the path of each file of [`Self::files`] by `change`. The loaded audio stays.
    pub fn change_files(&mut self, change: &dyn Fn(&Path) -> PathBuf) {
        self.touch();
        for track in self.tracks.iter_mut().chain(&mut self.frozen) {
            change_track(track, change);
        }
        for item in &mut self.returns {
            change_impulse_files(&mut item.devices, change);
        }
        change_impulse_files(&mut self.master_devices, change);
    }

    /// Give the plugins of all instruments and devices, also in racks and in the originals of
    /// the frozen tracks. A plugin that the project uses two times is there two times.
    pub fn plugins(&self) -> Vec<&PluginRef> {
        let mut found = Vec::new();
        for track in self.tracks.iter().chain(&self.frozen) {
            add_plugins(&track.devices, &mut found);
            if let Some(instrument) = &track.instrument {
                found.extend(&instrument.plugin);
                let chains = instrument.rack.iter().flat_map(|rack| &rack.chains);
                let instruments = chains.filter_map(|chain| chain.instrument.as_ref());
                found.extend(instruments.filter_map(|i| i.plugin.as_ref()));
                for devices in instrument.device_lists() {
                    add_plugins(devices, &mut found);
                }
            }
        }
        for item in &self.returns {
            add_plugins(&item.devices, &mut found);
        }
        add_plugins(&self.master_devices, &mut found);
        found
    }
}

/// Add the plugins of `devices` and of the racks in it to `found`.
fn add_plugins<'a>(devices: &'a [DeviceModel], found: &mut Vec<&'a PluginRef>) {
    for device in devices {
        found.extend(&device.plugin);
        for chain in device.rack.iter().flat_map(|rack| &rack.chains) {
            add_plugins(&chain.devices, found);
        }
    }
}

fn change_track(track: &mut TrackModel, change: &dyn Fn(&Path) -> PathBuf) {
    let takes = track.takes.iter_mut();
    let takes = takes.flat_map(|TakeLane { clips, .. }| clips);
    let clips = track.clips.iter_mut().chain(takes).map(|c| &mut c.file);
    let slots = track.slots.iter_mut().flatten().map(|s| &mut s.file);
    for file in clips.chain(slots).flatten() {
        *file = change(file);
    }
    change_impulse_files(&mut track.devices, change);
    if let Some(instrument) = &mut track.instrument {
        change_instrument(instrument, change);
    }
}

fn change_instrument(instrument: &mut InstrumentModel, change: &dyn Fn(&Path) -> PathBuf) {
    let samples = instrument.samples.iter_mut().flatten();
    for file in samples.filter_map(|sample| sample.file.as_mut()) {
        *file = change(file);
    }
    instrument.plugin = plugin_paths(instrument.plugin.take(), change);
    instrument.compare = (instrument.compare.take()).map(|c| c.with_paths(change));
    if let Some(rack) = &mut instrument.rack {
        change_rack_files(rack, change);
    }
    for devices in &mut instrument.pad_chains {
        change_impulse_files(devices, change);
    }
}

#[cfg(test)]
mod tests;
