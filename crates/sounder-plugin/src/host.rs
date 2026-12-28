//! The plugin host: plugin instances on the UI thread and their callbacks.
//!
//! The UI thread owns each plugin instance (the CLAP "main thread"). The
//! render graph owns the [`PluginProcessor`] of the instance. An instance is
//! freed only after its processor is dropped: the processor sets its "alive"
//! flag to `false`, and [`PluginHost::collect`] then deactivates and frees the
//! instance.
//!
//! A plugin with [`PluginRef::isolated`] runs in a plugin process instead
//! (see [`crate::isolation`]). Its record keeps the process, and the render
//! graph gets a [`RemoteProcessor`].

mod clap_calls;
mod clap_handlers;
mod record;
mod start;
mod state;
mod windows;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use clack_host::prelude::*;
use sounder_model::{DeviceId, PluginParam, TrackId};

use crate::catalog::Catalog;
use crate::isolation::{self, HostProgram, WindowMessage};
use crate::processor::ParamChange;
use crate::vst3;
use crate::window::Desktop;
use clap_calls::{clap_live_step, is_new_latency, service_clap, takes_restart};
use record::{Backend, Record};

pub(crate) use clap_calls::{extensions, unit_of};
pub use clap_handlers::SounderHost;
pub use windows::PumpResult;

/// The longest time that a plugin process can wait for one block before
/// Sounder stops it as hung.
const HANG_TIMEOUT: Duration = Duration::from_secs(2);

/// The time between two copies of the state of an isolated plugin. A restart
/// after a crash uses the last copy.
const STATE_COPY_PERIOD: Duration = Duration::from_secs(5);

/// The audio callback size that the host expects before the output starts, in frames.
const DEFAULT_AUDIO_BLOCK: u32 = 512;

/// The longest time for a state request to a plugin process.
const STATE_TIMEOUT: Duration = Duration::from_secs(2);

/// The longest time for a state request with the values of the project: the
/// plugin process can load the plugin a second time for it.
const BASE_STATE_TIMEOUT: Duration = Duration::from_secs(10);

/// The owner of a plugin instance in the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Owner {
    /// A plugin device in a device chain.
    Device(DeviceId),
    /// The plugin instrument of a MIDI track.
    Instrument(TrackId),
    /// The plugin instrument of a chain of an instrument rack, by its plugin ID
    /// ([`sounder_model::ChainInstrument::id`]).
    Chain(DeviceId),
}

/// The state of a plugin in the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginStatus {
    /// The plugin runs.
    Running,
    /// The plugin is not installed or did not load. The text tells why.
    Missing(String),
    /// The plugin process stopped (a crash or a hang). The text tells why.
    /// The project keeps the last state, and [`PluginHost::restart`] starts it again.
    Crashed(String),
}

/// The plugin host. It lives on the UI thread.
pub struct PluginHost {
    catalog: Catalog,
    /// Goes up with each other catalog.
    catalog_revision: u64,
    entries: HashMap<PathBuf, PluginEntry>,
    vst3_modules: HashMap<PathBuf, Arc<vst3::Module>>,
    records: HashMap<Owner, Record>,
    /// Instances without an owner that wait until their processor is dropped.
    retired: Vec<Record>,
    missing: HashMap<Owner, String>,
    /// The number of crashes of the plugin process of each owner.
    crashes: HashMap<Owner, u32>,
    next_key: u64,
    host_info: HostInfo,
    messages: Vec<String>,
    /// New descriptions of parameter lists that the project has in an older form.
    param_updates: Vec<(Owner, Vec<PluginParam>)>,
    /// The program of plugin processes, or `None` if no isolation is possible.
    host_program: Option<HostProgram>,
    hang_timeout: Duration,
    /// The lag of plugin processes in plugin blocks (see [`isolation::lag_blocks`]).
    lag: u32,
    /// Tells if a plugin scan runs: a plugin that is not in the catalog then
    /// waits for the scan without a message.
    scan_running: bool,
    /// Where the windows of the plugins open, or `None` for no windows.
    desktop: Option<Desktop>,
    /// The last place of the window of each owner on the screen.
    places: HashMap<Owner, (i32, i32)>,
    /// The windows of instances that start again (owner, plugin ID, title):
    /// they open again with the new instance.
    reopen: HashMap<Owner, (String, String)>,
    /// The title of the last window of each owner.
    titles: HashMap<Owner, String>,
    /// The user pressed Space in a plugin window.
    space: bool,
    /// Tells for each known VST3 plugin ID if the plugin has a window. The
    /// question makes a view of the plugin, so the host asks one time.
    vst3_windows: HashMap<String, bool>,
}

/// A parameter change that a plugin made itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OwnerChange {
    /// The owner of the plugin.
    pub owner: Owner,
    /// The change.
    pub change: ParamChange,
}

impl PluginHost {
    /// Make a host for the plugins of `catalog`.
    pub fn new(catalog: Catalog) -> Self {
        let host_info = HostInfo::new("Sounder", "Sounder", "", env!("CARGO_PKG_VERSION"))
            .expect("the host information has no zero byte");
        Self {
            catalog,
            catalog_revision: 0,
            entries: HashMap::new(),
            vst3_modules: HashMap::new(),
            records: HashMap::new(),
            retired: Vec::new(),
            missing: HashMap::new(),
            crashes: HashMap::new(),
            next_key: 1,
            host_info,
            messages: Vec::new(),
            scan_running: false,
            desktop: None,
            places: HashMap::new(),
            reopen: HashMap::new(),
            titles: HashMap::new(),
            space: false,
            vst3_windows: HashMap::new(),
            param_updates: Vec::new(),
            host_program: HostProgram::current(),
            hang_timeout: HANG_TIMEOUT,
            lag: isolation::lag_blocks(DEFAULT_AUDIO_BLOCK),
        }
    }

    /// Tell the host the size of the audio callbacks in frames. Plugin
    /// processes need a lag that covers one callback. Give `true` if plugin
    /// processes must start again with a new lag: then compile a new graph.
    pub fn set_audio_block(&mut self, frames: u32) -> bool {
        let lag = isolation::lag_blocks(frames);
        if lag == self.lag {
            return false;
        }
        self.lag = lag;
        let isolated: Vec<Owner> = self
            .records
            .iter()
            .filter(|(_, record)| record.isolated())
            .map(|(owner, _)| *owner)
            .collect();
        for owner in &isolated {
            self.retire(*owner);
        }
        !isolated.is_empty()
    }

    /// Use `program` for plugin processes. `None` runs isolated plugins in
    /// the Sounder process. Tests use a test program here.
    pub fn set_host_program(&mut self, program: Option<HostProgram>) {
        self.host_program = program;
    }

    /// Set the longest time that a plugin process can wait for one block.
    pub fn set_hang_timeout(&mut self, timeout: Duration) {
        self.hang_timeout = timeout;
    }

    /// Tell if the plugin of `owner` runs in a plugin process.
    pub fn is_isolated(&self, owner: Owner) -> bool {
        self.records.get(&owner).is_some_and(Record::isolated)
    }

    /// The number of blocks of the plugin process of `owner` that had no
    /// result in time, or `None` for a plugin in the Sounder process.
    pub fn dropouts(&self, owner: Owner) -> Option<u64> {
        match &self.records.get(&owner)?.backend {
            Backend::Remote(remote) => Some(remote.dropouts()),
            Backend::Local { .. } | Backend::Vst3 { .. } => None,
        }
    }

    /// Give the step that the sequencer of the Sounder synth of `owner` plays
    /// now (from 0), or `None` if no step plays or the plugin has no sequencer.
    pub fn live_step(&self, owner: Owner) -> Option<usize> {
        match &self.records.get(&owner)?.backend {
            Backend::Local { instance, .. } => clap_live_step(instance),
            Backend::Remote(remote) => remote.live_step(),
            Backend::Vst3 { .. } => None,
        }
    }

    /// Give a VST3 controller the new value of parameter `index` of `owner`
    /// (a plain value of the device). Sounder sends the value to the
    /// processor through the render graph. Other formats need no call.
    pub fn sync_param(&mut self, owner: Owner, index: usize, value: f32) {
        if let Some(Record {
            backend: Backend::Vst3 { instance, .. },
            params,
            ..
        }) = self.records.get_mut(&owner)
            && let Some(param) = params.get(index)
        {
            instance.set_controller_value(param, value);
        }
    }

    /// The values that the VST3 controller of `owner` has (plain values of
    /// the device), or `None` for a plugin in another format or process.
    pub fn controller_values(&self, owner: Owner) -> Option<Vec<f32>> {
        let record = self.records.get(&owner)?;
        match &record.backend {
            Backend::Vst3 { instance, .. } => Some(instance.values(&record.params)),
            Backend::Local { .. } | Backend::Remote(_) => None,
        }
    }

    /// Tell if the running plugin of `owner` has a side-chain input. Only a
    /// VST3 effect in the Sounder process has one now.
    pub fn takes_sidechain(&self, owner: Owner) -> bool {
        self.records.get(&owner).is_some_and(|r| r.sidechain)
    }

    /// The number of crashes and hangs of the plugin process of `owner` since
    /// Sounder started.
    pub fn crash_count(&self, owner: Owner) -> u32 {
        self.crashes.get(&owner).copied().unwrap_or(0)
    }

    /// Stop the instance of `owner` so that the next compile starts it again.
    /// Give the last state of the plugin with the parameter values `base` of
    /// the project (see [`Self::base_state`]): put it into the project first.
    pub fn restart(&mut self, owner: Owner, base: &[f32]) -> Option<Vec<u8>> {
        let state = self.base_state(owner, base);
        self.retire(owner);
        state
    }

    /// Wait until the plugin process of `owner` processed all sent blocks,
    /// at most `timeout`. Gives `false` on a timeout. For tests.
    pub fn wait_idle(&self, owner: Owner, timeout: Duration) -> bool {
        match self.records.get(&owner).map(|r| &r.backend) {
            Some(Backend::Remote(remote)) => remote.wait_idle(timeout),
            _ => true,
        }
    }

    /// The known plugins.
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// Replace the known plugins after a scan.
    ///
    /// The plugins that were missing get a new try at the next compile.
    pub fn set_catalog(&mut self, catalog: Catalog) {
        if self.catalog != catalog {
            self.catalog = catalog;
            self.catalog_revision += 1;
        }
        self.missing.clear();
    }

    /// The number of times that the known plugins changed.
    pub fn catalog_revision(&self) -> u64 {
        self.catalog_revision
    }

    /// Tell if the plugin `id` is a built-in Sounder synth.
    fn is_builtin(&self, id: &str) -> bool {
        self.catalog
            .find(id)
            .is_some_and(|info| crate::builtin::is_builtin(&info.path))
    }

    /// Tell the host that a plugin scan runs (`true`) or ended. While a scan
    /// runs, a plugin that is not in the catalog is missing without a
    /// message: the scan can find it. Set the new catalog after the end.
    pub fn set_scan_running(&mut self, running: bool) {
        self.scan_running = running;
    }

    /// Tell if a plugin of the project did not run at the last compile.
    pub fn has_missing(&self) -> bool {
        !self.missing.is_empty()
    }

    /// Use `entry` for the plugin file `path` instead of a load from disk. For tests.
    pub fn insert_entry(&mut self, path: &Path, entry: PluginEntry) {
        self.entries.insert(path.to_owned(), entry);
    }

    /// The state of the plugin of `owner`, or `None` if `owner` has no plugin.
    pub fn status(&self, owner: Owner) -> Option<PluginStatus> {
        if let Some(reason) = self.missing.get(&owner) {
            return Some(PluginStatus::Missing(reason.clone()));
        }
        self.records
            .get(&owner)
            .map(|record| match &record.backend {
                Backend::Remote(remote) => remote.crashed().map_or(PluginStatus::Running, |r| {
                    PluginStatus::Crashed(r.to_owned())
                }),
                Backend::Local { .. } | Backend::Vst3 { .. } => PluginStatus::Running,
            })
    }

    /// Give the parameter lists that the running plugins describe in a new way
    /// since the last call: other units, sections or step names, with the same
    /// IDs. A project saved by an older Sounder gets the new descriptions.
    pub fn take_param_updates(&mut self) -> Vec<(Owner, Vec<PluginParam>)> {
        std::mem::take(&mut self.param_updates)
    }

    /// Give the messages for the user since the last call.
    pub fn take_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.messages)
    }

    /// Give the parameter changes that the plugins made since the last call,
    /// for example in their windows. Call it before a save: the values of the
    /// project win over the state of the plugin.
    pub fn take_changes(&mut self) -> Vec<OwnerChange> {
        let mut changes = Vec::new();
        for (owner, record) in &mut self.records {
            let mut add = |change| {
                changes.push(OwnerChange {
                    owner: *owner,
                    change,
                });
            };
            match &mut record.backend {
                Backend::Local { changes: queue, .. } => {
                    while let Ok(change) = queue.pop() {
                        add(change);
                    }
                }
                Backend::Vst3 {
                    instance,
                    changes: queue,
                    ..
                } => {
                    instance.take_changes().into_iter().for_each(&mut add);
                    while let Ok(change) = queue.pop() {
                        add(change);
                    }
                }
                Backend::Remote(remote) => remote.take_changes().into_iter().for_each(add),
            }
        }
        changes
    }

    /// Do the regular work of the UI thread: plugin callbacks, timers and window
    /// state. Give the parameter changes that the plugins made, and the owners
    /// of plugins that asked for a restart.
    pub fn poll(&mut self) -> (Vec<OwnerChange>, Vec<Owner>) {
        self.reopen_windows();
        let mut restarts = Vec::new();
        for (owner, record) in &mut self.records {
            match &mut record.backend {
                Backend::Local {
                    instance, window, ..
                } => {
                    let news = service_clap(instance, window);
                    self.space |= news.space;
                    if news.closed
                        && let Some(place) = record.close_window()
                    {
                        self.places.insert(*owner, place);
                    }
                    if let Backend::Local {
                        instance, started, ..
                    } = &mut record.backend
                        && takes_restart(instance, started.elapsed(), record.latency)
                    {
                        restarts.push(*owner);
                    }
                }
                Backend::Vst3 {
                    instance, started, ..
                } => {
                    let news = instance.service();
                    self.space |= news.space;
                    let (age, latency) = (started.elapsed(), record.latency);
                    if instance.take_restart(|now| is_new_latency(age, now, latency)) {
                        restarts.push(*owner);
                    }
                    if news.closed
                        && let Some(place) = instance.close_window()
                    {
                        self.places.insert(*owner, place);
                    }
                }
                Backend::Remote(remote) => {
                    if remote.check(self.hang_timeout, STATE_COPY_PERIOD)
                        && let Some(reason) = remote.crashed()
                    {
                        self.messages
                            .push(format!("Plugin {}: {reason}", record.plugin_id));
                        *self.crashes.entry(*owner).or_default() += 1;
                    }
                    if remote.take_restart() {
                        restarts.push(*owner);
                    }
                    for message in remote.take_window_messages() {
                        match message {
                            WindowMessage::Opened => {}
                            WindowMessage::Exists(exists) => {
                                record.has_window = exists;
                                self.vst3_windows.insert(record.plugin_id.clone(), exists);
                            }
                            WindowMessage::Closed(place) => {
                                if let Some(place) = place {
                                    self.places.insert(*owner, place);
                                }
                            }
                            WindowMessage::Failed(reason) => self
                                .messages
                                .push(format!("Cannot open the plugin window: {reason}.")),
                            WindowMessage::Space => self.space = true,
                        }
                    }
                }
            }
        }
        (self.take_changes(), restarts)
    }

    /// Stop using the instance of `owner`. A new graph gets a new instance. An
    /// open window closes, and opens again if the new instance has the same plugin.
    pub fn retire(&mut self, owner: Owner) {
        if let Some(mut record) = self.records.remove(&owner) {
            if record.window_open()
                && let Some(title) = self.titles.get(&owner)
            {
                self.reopen
                    .insert(owner, (record.plugin_id.clone(), title.clone()));
            }
            if let Some(place) = record.close_window() {
                self.places.insert(owner, place);
            }
            self.retired.push(record);
        }
        self.missing.remove(&owner);
    }

    /// Stop using all instances, for example before the engine restarts.
    pub fn retire_all(&mut self) {
        let owners: Vec<Owner> = self.records.keys().copied().collect();
        for owner in owners {
            self.retire(owner);
        }
        self.missing.clear();
    }

    /// Free the instances whose processors are dropped, and forget the owners
    /// that are not in `in_use`.
    pub fn collect(&mut self, in_use: &[Owner]) {
        let unused: Vec<Owner> = self
            .records
            .keys()
            .filter(|owner| !in_use.contains(owner))
            .copied()
            .collect();
        for owner in unused {
            self.retire(owner);
        }
        self.missing.retain(|owner, _| in_use.contains(owner));
        self.reopen.retain(|owner, _| in_use.contains(owner));
        self.retired.retain_mut(|record| {
            if record.alive.load(Ordering::Acquire) {
                return true;
            }
            // The processor is gone: now the instance can deactivate and go.
            // Dropping a remote record stops its process.
            match &mut record.backend {
                Backend::Local { instance, .. } => {
                    instance.try_deactivate().is_err() && instance.is_active()
                }
                Backend::Vst3 { instance, .. } => {
                    instance.deactivate();
                    false
                }
                Backend::Remote(_) => false,
            }
        });
    }
}

impl Drop for PluginHost {
    fn drop(&mut self) {
        for record in self.records.values_mut() {
            record.close_window();
        }
    }
}

#[cfg(test)]
mod tests;
