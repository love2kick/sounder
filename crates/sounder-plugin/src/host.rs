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

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::CString;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use clack_extensions::audio_ports::{AudioPortInfoBuffer, PluginAudioPorts};
use clack_extensions::gui::{
    GuiApiType, GuiConfiguration, GuiSize, HostGui, HostGuiImpl, PluginGui,
};
use clack_extensions::latency::{HostLatency, HostLatencyImpl, PluginLatency};
use clack_extensions::params::{
    HostParams, HostParamsImplMainThread, HostParamsImplShared, ParamClearFlags, ParamInfoBuffer,
    ParamInfoFlags, ParamRescanFlags, PluginParams,
};
use clack_extensions::state::{HostState, HostStateImpl, PluginState};
use clack_extensions::timer::{HostTimer, HostTimerImpl, PluginTimer, TimerId};
use clack_host::prelude::*;
use sounder_dsp::{Device, Instrument};
use sounder_engine::{MissingPlugin, PluginProvider};
use sounder_model::{
    ChainInstrument, DeviceId, DeviceModel, InstrumentModel, PluginFormat, PluginParam, PluginRef,
    TrackId,
};

use crate::catalog::{Catalog, PluginInfo};
use crate::clap_runner::ClapRunner;
use crate::isolation::{self, HostProgram, Remote, RemoteProcessor, Reply, Request, StartPlugin};
use crate::processor::{BLOCK_FRAMES, ParamChange, PluginProcessor, Role};
use crate::vst3::preset::VstPreset;
use crate::vst3::{self, Vst3Instance};
use crate::{PluginError, load_entry};

/// The number of parameter changes from one plugin that wait for the UI thread.
const CHANGE_QUEUE_CAPACITY: usize = 1024;

/// The shortest timer period that a plugin gets, in milliseconds.
const MIN_TIMER_MS: u32 = 10;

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

/// The largest number of steps of a parameter whose step names the host reads.
const MAX_STEP_NAMES: f64 = 32.0;

/// The host type of Sounder for `clack-host`.
pub struct SounderHost;

impl HostHandlers for SounderHost {
    type Shared<'a> = SharedState;
    type MainThread<'a> = MainState<'a>;
    type AudioProcessor<'a> = ();

    fn declare_extensions(builder: &mut HostExtensions<Self>, _shared: &SharedState) {
        builder
            .register::<HostParams>()
            .register::<HostState>()
            .register::<HostLatency>()
            .register::<HostTimer>()
            .register::<HostGui>();
    }
}

/// The plugin extensions that Sounder uses.
#[derive(Clone, Copy)]
pub(crate) struct Extensions {
    params: Option<PluginParams>,
    state: Option<PluginState>,
    latency: Option<PluginLatency>,
    audio_ports: Option<PluginAudioPorts>,
    gui: Option<PluginGui>,
    timer: Option<PluginTimer>,
}

/// The host data that all threads of a plugin share.
pub struct SharedState {
    callback: AtomicBool,
    restart: AtomicBool,
    gui_closed: AtomicBool,
    extensions: OnceLock<Extensions>,
}

impl SharedState {
    fn new() -> Self {
        Self {
            callback: AtomicBool::new(false),
            restart: AtomicBool::new(false),
            gui_closed: AtomicBool::new(false),
            extensions: OnceLock::new(),
        }
    }

    fn extensions(&self) -> Option<Extensions> {
        self.extensions.get().copied()
    }
}

impl<'a> SharedHandler<'a> for SharedState {
    fn initializing(&self, instance: InitializingPluginHandle<'a>) {
        let _ = self.extensions.set(Extensions {
            params: instance.get_extension(),
            state: instance.get_extension(),
            latency: instance.get_extension(),
            audio_ports: instance.get_extension(),
            gui: instance.get_extension(),
            timer: instance.get_extension(),
        });
    }

    fn request_restart(&self) {
        self.restart.store(true, Ordering::Release);
    }

    fn request_process(&self) {}

    fn request_callback(&self) {
        self.callback.store(true, Ordering::Release);
    }
}

impl HostParamsImplShared for SharedState {
    fn request_flush(&self) {}
}

impl HostGuiImpl for SharedState {
    fn resize_hints_changed(&self) {}

    fn request_resize(&self, _new_size: GuiSize) -> Result<(), HostError> {
        // A floating window resizes itself.
        Ok(())
    }

    fn request_show(&self) -> Result<(), HostError> {
        Ok(())
    }

    fn request_hide(&self) -> Result<(), HostError> {
        Ok(())
    }

    fn closed(&self, _was_destroyed: bool) {
        self.gui_closed.store(true, Ordering::Release);
    }
}

/// A timer that a plugin registered.
struct Timer {
    id: TimerId,
    period: Duration,
    next: Instant,
}

/// The host data of the main (UI) thread of a plugin.
pub struct MainState<'a> {
    shared: &'a SharedState,
    timers: RefCell<Vec<Timer>>,
    next_timer: Cell<u32>,
}

impl<'a> MainThreadHandler<'a> for MainState<'a> {}

impl HostParamsImplMainThread for MainState<'_> {
    fn rescan(&self, _flags: ParamRescanFlags) {}

    fn clear(&self, _param_id: ClapId, _flags: ParamClearFlags) {}
}

impl HostStateImpl for MainState<'_> {
    fn mark_dirty(&self) {}
}

impl HostLatencyImpl for MainState<'_> {
    fn changed(&self) {
        // A new latency needs a new render graph: the host restarts the plugin.
        self.shared.restart.store(true, Ordering::Release);
    }
}

impl HostTimerImpl for MainState<'_> {
    fn register_timer(&self, period_ms: u32) -> Result<TimerId, HostError> {
        let id = TimerId(self.next_timer.get());
        self.next_timer.set(id.0 + 1);
        let period = Duration::from_millis(u64::from(period_ms.max(MIN_TIMER_MS)));
        self.timers.borrow_mut().push(Timer {
            id,
            period,
            next: Instant::now() + period,
        });
        Ok(id)
    }

    fn unregister_timer(&self, timer_id: TimerId) -> Result<(), HostError> {
        self.timers.borrow_mut().retain(|t| t.id != timer_id);
        Ok(())
    }
}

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

/// Where a plugin instance runs.
enum Backend {
    /// A CLAP plugin in the Sounder process.
    Local {
        instance: PluginInstance<SounderHost>,
        changes: rtrb::Consumer<ParamChange>,
    },
    /// A VST3 plugin in the Sounder process.
    Vst3 {
        instance: Box<Vst3Instance>,
        changes: rtrb::Consumer<ParamChange>,
        /// The parameters of the device, for the edits of the controller.
        params: Vec<PluginParam>,
    },
    /// In a plugin process.
    Remote(Box<Remote>),
}

/// The processor of a new or running instance.
enum Started {
    Local(PluginProcessor),
    Remote(Box<RemoteProcessor>),
}

/// One plugin instance on the UI thread.
struct Record {
    key: u64,
    plugin_id: String,
    sample_rate: u32,
    /// The total latency of the processor (block and plugin latency).
    latency: u32,
    backend: Backend,
    alive: Arc<AtomicBool>,
    /// Tells if the plugin has a floating window for this system.
    window: bool,
    gui_open: bool,
    /// Tells if the plugin has a side-chain input.
    sidechain: bool,
    /// Tells if the processor takes the audio input of the track (an
    /// instrument with an input port). The stand-in of a swap tells the same.
    takes_input: bool,
}

/// The plugin host. It lives on the UI thread.
pub struct PluginHost {
    catalog: Catalog,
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
}

impl Record {
    fn isolated(&self) -> bool {
        matches!(self.backend, Backend::Remote(_))
    }

    /// Give the plugin state. A crashed plugin process gives its last state.
    fn state(&mut self) -> Option<Vec<u8>> {
        match &mut self.backend {
            Backend::Local { instance, .. } => save_state(instance),
            Backend::Vst3 { instance, .. } => instance.save_state(),
            Backend::Remote(remote) => {
                if remote.crashed().is_none()
                    && let Ok(Reply::State(Some(state))) =
                        remote.request(&Request::SaveState, STATE_TIMEOUT)
                {
                    remote.last_state = Some(state);
                }
                remote.last_state.clone()
            }
        }
    }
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

    /// Give a VST3 controller the new value of parameter `index` of `owner`
    /// (a plain value of the device). Sounder sends the value to the
    /// processor through the render graph. Other formats need no call.
    pub fn sync_param(&self, owner: Owner, index: usize, value: f32) {
        if let Some(Record {
            backend: Backend::Vst3 {
                instance, params, ..
            },
            ..
        }) = self.records.get(&owner)
            && let Some(param) = params.get(index)
        {
            instance.set_controller_value(param, value);
        }
    }

    /// The values that the VST3 controller of `owner` has (plain values of
    /// the device), or `None` for a plugin in another format or process.
    pub fn controller_values(&self, owner: Owner) -> Option<Vec<f32>> {
        match &self.records.get(&owner)?.backend {
            Backend::Vst3 {
                instance, params, ..
            } => Some(instance.values(params)),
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
    /// Give the last state of the plugin: put it into the project first.
    pub fn restart(&mut self, owner: Owner) -> Option<Vec<u8>> {
        let state = self.records.get_mut(&owner)?.state();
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
        self.catalog = catalog;
        self.missing.clear();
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

    /// Load a plugin of the catalog for a short time and describe it: name,
    /// parameters with their current values and the start state.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin is not in the catalog or does not load.
    pub fn describe(&mut self, plugin_id: &str) -> Result<(PluginRef, Vec<f32>), PluginError> {
        self.describe_with(plugin_id, None)
    }

    /// Describe a plugin like [`Self::describe`] after it loads `state` (a
    /// preset): the values and the state are the values of the preset. The
    /// instance is temporary, so a preset can play in an offline project.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin cannot load or does not take the state.
    pub fn describe_state(
        &mut self,
        plugin_id: &str,
        state: &[u8],
    ) -> Result<(PluginRef, Vec<f32>), PluginError> {
        self.describe_with(plugin_id, Some(state))
    }

    fn describe_with(
        &mut self,
        plugin_id: &str,
        preset: Option<&[u8]>,
    ) -> Result<(PluginRef, Vec<f32>), PluginError> {
        let info = self
            .catalog
            .find(plugin_id)
            .cloned()
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_owned()))?;
        let (params, values, state) = if info.format == PluginFormat::Vst3 {
            let instance = self.instantiate_vst3(&info)?;
            if let Some(state) = preset {
                instance.load_state(state)?;
            }
            let params = instance.params();
            let values = instance.values(&params);
            (params, values, instance.save_state())
        } else {
            let mut instance = self.instantiate(&info)?;
            if let Some(state) = preset {
                if extensions(&instance).and_then(|e| e.state).is_none() {
                    return Err(PluginError::Load("the plugin cannot load a state".into()));
                }
                load_state(&mut instance, state);
            }
            let params = read_params(&mut instance);
            let values = params
                .iter()
                .map(|p| param_value(&mut instance, p.id).unwrap_or(p.default))
                .collect();
            let state = save_state(&mut instance);
            (params, values, state)
        };
        let plugin = PluginRef {
            id: info.id.clone(),
            name: info.name.clone(),
            vendor: info.vendor.clone(),
            version: info.version.clone(),
            params,
            state,
            favorites: Vec::new(),
            isolated: false,
            format: info.format,
        };
        Ok((plugin, values))
    }

    /// Save the current state of each running plugin into its project model.
    ///
    /// Call this before a save, an export and an engine restart.
    pub fn store_states(
        &mut self,
        devices: &mut [&mut DeviceModel],
        instruments: &mut [(TrackId, &mut InstrumentModel)],
    ) {
        for device in devices.iter_mut() {
            if let (Some(record), Some(plugin)) = (
                self.records.get_mut(&Owner::Device(device.id)),
                device.plugin.as_mut(),
            ) && let Some(state) = record.state()
            {
                plugin.state = Some(state);
            }
        }
        for (track, instrument) in instruments.iter_mut() {
            if let (Some(record), Some(plugin)) = (
                self.records.get_mut(&Owner::Instrument(*track)),
                instrument.plugin.as_mut(),
            ) && let Some(state) = record.state()
            {
                plugin.state = Some(state);
            }
        }
    }

    /// Give the current state of the running plugin of `owner`, for a preset.
    pub fn current_state(&mut self, owner: Owner) -> Option<Vec<u8>> {
        self.records.get_mut(&owner)?.state()
    }

    /// Load a state (a preset) into the running plugin of `owner`. Give the
    /// parameter values after the load, in the index order of the device.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin does not run or has no state extension.
    pub fn load_preset_state(
        &mut self,
        owner: Owner,
        state: &[u8],
    ) -> Result<Vec<f32>, PluginError> {
        let record = self
            .records
            .get_mut(&owner)
            .ok_or_else(|| PluginError::Load("the plugin does not run".into()))?;
        let instance = match &mut record.backend {
            Backend::Local { instance, .. } => instance,
            Backend::Vst3 {
                instance, params, ..
            } => {
                instance.load_state(state)?;
                return Ok(instance.values(params));
            }
            Backend::Remote(remote) => {
                return match remote.request(&Request::LoadState(state.to_vec()), STATE_TIMEOUT)? {
                    Reply::Values(values) => {
                        remote.last_state = Some(state.to_vec());
                        Ok(values)
                    }
                    Reply::Failed(reason) => Err(PluginError::Load(reason)),
                    other => Err(PluginError::Load(format!("plugin process: {other:?}"))),
                };
            }
        };
        if extensions(instance).and_then(|e| e.state).is_none() {
            return Err(PluginError::Load("the plugin cannot load a state".into()));
        }
        load_state(instance, state);
        let params = read_params(instance);
        Ok(params
            .iter()
            .map(|p| param_value(instance, p.id).unwrap_or(p.default))
            .collect())
    }

    /// Do the regular work of the UI thread: plugin callbacks, timers and window
    /// state. Give the parameter changes that the plugins made, and the owners
    /// of plugins that asked for a restart.
    pub fn poll(&mut self) -> (Vec<OwnerChange>, Vec<Owner>) {
        let mut changes = Vec::new();
        let mut restarts = Vec::new();
        let now = Instant::now();
        for (owner, record) in &mut self.records {
            let (instance, queue) = match &mut record.backend {
                Backend::Local { instance, changes } => (instance, changes),
                Backend::Vst3 {
                    instance,
                    changes: queue,
                    params,
                } => {
                    let (edits, flags) = instance.poll();
                    for (id, normalized) in edits {
                        if let Some(index) = params.iter().position(|p| p.id == id) {
                            let param = &params[index];
                            changes.push(OwnerChange {
                                owner: *owner,
                                change: ParamChange {
                                    index,
                                    value: param.min + normalized as f32 * (param.max - param.min),
                                },
                            });
                        }
                    }
                    // A new latency or new buses need a new render graph.
                    if flags & vst3::RESTART_FLAGS != 0 {
                        restarts.push(*owner);
                    }
                    while let Ok(change) = queue.pop() {
                        changes.push(OwnerChange {
                            owner: *owner,
                            change,
                        });
                    }
                    continue;
                }
                Backend::Remote(remote) => {
                    if remote.check(self.hang_timeout, STATE_COPY_PERIOD)
                        && let Some(reason) = remote.crashed()
                    {
                        self.messages
                            .push(format!("Plugin {}: {reason}", record.plugin_id));
                        *self.crashes.entry(*owner).or_default() += 1;
                    }
                    changes.extend(remote.take_changes().into_iter().map(|change| OwnerChange {
                        owner: *owner,
                        change,
                    }));
                    if remote.take_restart() {
                        restarts.push(*owner);
                    }
                    continue;
                }
            };
            let shared = instance.access_shared_handler(|s| {
                (
                    s.callback.swap(false, Ordering::AcqRel),
                    s.restart.swap(false, Ordering::AcqRel),
                    s.gui_closed.swap(false, Ordering::AcqRel),
                )
            });
            let (callback, restart, gui_closed) = shared;
            if callback {
                instance.call_on_main_thread_callback();
            }
            if restart {
                restarts.push(*owner);
            }
            if gui_closed {
                record.gui_open = false;
            }
            run_timers(instance, now);
            while let Ok(change) = queue.pop() {
                changes.push(OwnerChange {
                    owner: *owner,
                    change,
                });
            }
        }
        (changes, restarts)
    }

    /// Stop using the instance of `owner`. A new graph gets a new instance.
    pub fn retire(&mut self, owner: Owner) {
        if let Some(mut record) = self.records.remove(&owner) {
            close_gui(&mut record);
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

    /// Open the window of the plugin of `owner`.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin has no window or cannot open it.
    pub fn open_window(&mut self, owner: Owner, title: &str) -> Result<(), PluginError> {
        let record = self
            .records
            .get_mut(&owner)
            .ok_or_else(|| PluginError::NotFound("the plugin does not run".into()))?;
        if record.gui_open {
            return Ok(());
        }
        let instance = match &mut record.backend {
            Backend::Local { instance, .. } => instance,
            // The windows of VST3 plugins wait for the plugin window decision.
            Backend::Vst3 { .. } => return Err(PluginError::NoWindow),
            Backend::Remote(remote) => {
                return match remote
                    .request(&Request::OpenWindow(title.to_owned()), STATE_TIMEOUT)?
                {
                    Reply::Done => Ok(()),
                    Reply::Failed(reason) => Err(PluginError::Load(reason)),
                    _ => Err(PluginError::NoWindow),
                };
            }
        };
        let gui = extensions(instance)
            .and_then(|e| e.gui)
            .ok_or(PluginError::NoWindow)?;
        let config = GuiConfiguration {
            api_type: GuiApiType::default_for_current_platform().ok_or(PluginError::NoWindow)?,
            is_floating: true,
        };
        let handle = instance.plugin_handle();
        if !gui.is_api_supported(&handle, config) {
            return Err(PluginError::NoWindow);
        }
        gui.create(&handle, config)
            .map_err(|e| PluginError::Load(e.to_string()))?;
        if let Ok(title) = CString::new(title) {
            gui.suggest_title(&handle, &title);
        }
        gui.show(&handle)
            .map_err(|e| PluginError::Load(e.to_string()))?;
        record.gui_open = true;
        Ok(())
    }

    /// Tell if the plugin of `owner` has a window.
    pub fn has_window(&self, owner: Owner) -> bool {
        self.records.get(&owner).is_some_and(|r| r.window)
    }

    fn entry(&mut self, path: &Path) -> Result<&PluginEntry, PluginError> {
        if !self.entries.contains_key(path) {
            let entry = load_entry(path)?;
            self.entries.insert(path.to_owned(), entry);
        }
        Ok(&self.entries[path])
    }

    fn vst3_module(&mut self, path: &Path) -> Result<Arc<vst3::Module>, PluginError> {
        if let Some(module) = self.vst3_modules.get(path) {
            return Ok(Arc::clone(module));
        }
        let module = Arc::new(vst3::Module::load(path)?);
        self.vst3_modules
            .insert(path.to_owned(), Arc::clone(&module));
        Ok(module)
    }

    fn instantiate_vst3(&mut self, info: &PluginInfo) -> Result<Vst3Instance, PluginError> {
        let cid = vst3::cid_from_text(&info.id)
            .ok_or_else(|| PluginError::Load(format!("bad VST3 class ID {}", info.id)))?;
        let module = self.vst3_module(&info.path)?;
        Vst3Instance::new(module, &cid)
    }

    fn instantiate(
        &mut self,
        info: &PluginInfo,
    ) -> Result<PluginInstance<SounderHost>, PluginError> {
        let id = CString::new(info.id.as_str()).map_err(|e| PluginError::Load(e.to_string()))?;
        let host_info = self.host_info.clone();
        let entry = self.entry(&info.path)?;
        PluginInstance::<SounderHost>::new(
            |_| SharedState::new(),
            |shared| MainState {
                shared,
                timers: RefCell::new(Vec::new()),
                next_timer: Cell::new(1),
            },
            entry,
            &id,
            &host_info,
        )
        .map_err(|e| PluginError::Load(e.to_string()))
    }

    /// Make and start a new instance of `plugin` with the values `params`:
    /// in a plugin process if the plugin is isolated, else in this process.
    fn start(
        &mut self,
        owner: Owner,
        plugin: &PluginRef,
        params: &[f32],
        sample_rate: u32,
        role: Role,
    ) -> Result<Started, PluginError> {
        let Some(program) = self.host_program.clone().filter(|_| plugin.isolated) else {
            return self
                .start_local(owner, plugin, params, sample_rate, role)
                .map(Started::Local);
        };
        let info = self
            .catalog
            .find(&plugin.id)
            .cloned()
            .ok_or_else(|| PluginError::NotFound(plugin.id.clone()))?;
        let key = self.next_key;
        self.next_key += 1;
        let mut start = Remote::start(
            &program,
            key,
            self.lag,
            StartPlugin {
                info,
                plugin: plugin.clone(),
                params: params.to_vec(),
                sample_rate,
                instrument: role == Role::Instrument,
            },
        )?;
        if let Some(params) = start.params.take() {
            self.param_updates.push((owner, params));
        }
        let alive = Arc::new(AtomicBool::new(true));
        start.processor.set_alive(Arc::clone(&alive));
        self.records.insert(
            owner,
            Record {
                key,
                plugin_id: plugin.id.clone(),
                sample_rate,
                latency: start.processor.latency(),
                backend: Backend::Remote(Box::new(start.remote)),
                alive,
                window: start.window,
                gui_open: false,
                sidechain: false,
                takes_input: start.processor.takes_audio_input(),
            },
        );
        self.missing.remove(&owner);
        Ok(Started::Remote(start.processor))
    }

    /// Make and start a new instance of `plugin` in this process, with the values `params`.
    pub(crate) fn start_local(
        &mut self,
        owner: Owner,
        plugin: &PluginRef,
        params: &[f32],
        sample_rate: u32,
        role: Role,
    ) -> Result<PluginProcessor, PluginError> {
        let info = self
            .catalog
            .find(&plugin.id)
            .cloned()
            .ok_or_else(|| PluginError::NotFound(plugin.id.clone()))?;
        if info.format == PluginFormat::Vst3 {
            return self.start_vst3(owner, &info, plugin, params, sample_rate, role);
        }
        let mut instance = self.instantiate(&info)?;
        if let Some(state) = &plugin.state {
            load_state(&mut instance, state);
        }
        let fresh = read_params(&mut instance);
        if fresh != plugin.params && keeps_ids(&plugin.params, &fresh) {
            self.param_updates.push((owner, fresh));
        }
        // The values of the project win over the state: automation and MIDI learn change them.
        let param_ids: Vec<ClapId> = plugin
            .params
            .iter()
            .filter_map(|p| ClapId::from_raw(p.id))
            .collect();
        let channels = audio_channels(&mut instance, role);
        let plugin_latency = extensions(&instance)
            .and_then(|e| e.latency)
            .map_or(0, |latency| latency.get(&instance.plugin_handle()));

        let config = PluginAudioConfiguration {
            sample_rate: f64::from(sample_rate),
            min_frames_count: BLOCK_FRAMES as u32,
            max_frames_count: BLOCK_FRAMES as u32,
        };
        let window = supports_window(&mut instance);
        let processor = instance
            .activate(|_, _| (), config)
            .map_err(|e| PluginError::Load(e.to_string()))?;
        let (producer, consumer) = rtrb::RingBuffer::new(CHANGE_QUEUE_CAPACITY);
        let alive = Arc::new(AtomicBool::new(true));
        let key = self.next_key;
        self.next_key += 1;
        let mut processor = PluginProcessor::new(
            key,
            role,
            Box::new(ClapRunner::new(
                processor.into(),
                param_ids,
                channels,
                producer,
            )),
            plugin_latency,
            Arc::clone(&alive),
        );
        processor.set_start_params(params);
        processor.set_any_thread(crate::builtin::is_builtin(&info.path));
        self.records.insert(
            owner,
            Record {
                key,
                plugin_id: plugin.id.clone(),
                sample_rate,
                latency: processor.latency(),
                backend: Backend::Local {
                    instance,
                    changes: consumer,
                },
                alive,
                window,
                gui_open: false,
                sidechain: false,
                takes_input: processor.takes_audio_input(),
            },
        );
        self.missing.remove(&owner);
        Ok(processor)
    }

    /// Make and start a new VST3 instance of `plugin` in this process, with the values `params`.
    fn start_vst3(
        &mut self,
        owner: Owner,
        info: &PluginInfo,
        plugin: &PluginRef,
        params: &[f32],
        sample_rate: u32,
        role: Role,
    ) -> Result<PluginProcessor, PluginError> {
        let mut instance = Box::new(self.instantiate_vst3(info)?);
        if let Some(state) = &plugin.state
            && let Err(error) = instance.load_state(state)
        {
            tracing::warn!(%error, "A VST3 plugin did not load its saved state");
        }
        let fresh = instance.params();
        if fresh != plugin.params && keeps_ids(&plugin.params, &fresh) {
            self.param_updates.push((owner, fresh));
        }
        let (producer, consumer) = rtrb::RingBuffer::new(CHANGE_QUEUE_CAPACITY);
        let (runner, plugin_latency) =
            instance.activate(sample_rate, role, &plugin.params, producer)?;
        let sidechain = runner.has_side_input();
        let alive = Arc::new(AtomicBool::new(true));
        let key = self.next_key;
        self.next_key += 1;
        let mut processor = PluginProcessor::new(
            key,
            role,
            Box::new(runner),
            plugin_latency,
            Arc::clone(&alive),
        );
        // The values of the project win over the state: automation and MIDI learn change them.
        processor.set_start_params(params);
        self.records.insert(
            owner,
            Record {
                key,
                plugin_id: plugin.id.clone(),
                sample_rate,
                latency: processor.latency(),
                backend: Backend::Vst3 {
                    instance,
                    changes: consumer,
                    params: plugin.params.clone(),
                },
                alive,
                window: false,
                gui_open: false,
                sidechain,
                takes_input: processor.takes_audio_input(),
            },
        );
        self.missing.remove(&owner);
        Ok(processor)
    }

    /// Write the state of the VST3 plugin of `owner` to a `.vstpreset` file.
    /// The plugin can run in this process or in its own process.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin is not a running VST3 plugin or the file
    /// does not write.
    pub fn export_vstpreset(&mut self, owner: Owner, path: &Path) -> Result<(), PluginError> {
        let class_id = self.vst3_class_id(owner)?;
        let record = self
            .records
            .get_mut(&owner)
            .ok_or_else(|| PluginError::Load("the plugin does not run".into()))?;
        let no_state = || PluginError::Load("the plugin gave no state".into());
        let (component, controller) = match &record.backend {
            Backend::Vst3 { instance, .. } => instance.state_parts().ok_or_else(no_state)?,
            _ => {
                let state = record.state().ok_or_else(no_state)?;
                let (component, controller) =
                    vst3::instance::unpack_state(&state).ok_or_else(no_state)?;
                (component.to_vec(), controller.to_vec())
            }
        };
        VstPreset {
            class_id,
            component,
            controller,
        }
        .write(path)
        .map_err(PluginError::Load)
    }

    /// Load a `.vstpreset` file into the VST3 plugin of `owner`. Give the
    /// parameter values after the load, in the index order of the device.
    /// The plugin can run in this process or in its own process.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin is not a running VST3 plugin, the file is
    /// not a preset of this plugin, or the plugin refuses it.
    pub fn import_vstpreset(&mut self, owner: Owner, path: &Path) -> Result<Vec<f32>, PluginError> {
        let preset = VstPreset::read(path).map_err(PluginError::Load)?;
        let class_id = self.vst3_class_id(owner)?;
        if !preset.class_id.eq_ignore_ascii_case(&class_id) {
            return Err(PluginError::Load("the preset is for another plugin".into()));
        }
        if let Some(Record {
            backend: Backend::Vst3 {
                instance, params, ..
            },
            ..
        }) = self.records.get(&owner)
        {
            instance.load_parts(&preset.component, &preset.controller)?;
            return Ok(instance.values(params));
        }
        let state = vst3::instance::pack_state(&preset.component, &preset.controller);
        self.load_preset_state(owner, &state)
    }

    /// Give the class ID of the running VST3 plugin of `owner`.
    fn vst3_class_id(&self, owner: Owner) -> Result<String, PluginError> {
        let record = self
            .records
            .get(&owner)
            .ok_or_else(|| PluginError::Load("the plugin does not run".into()))?;
        let format = self.catalog.find(&record.plugin_id).map(|info| info.format);
        if format != Some(PluginFormat::Vst3) {
            return Err(PluginError::Load(
                "only a VST3 plugin has .vstpreset files".into(),
            ));
        }
        Ok(record.plugin_id.clone())
    }

    /// Give the processor of `owner`: a stand-in if the instance runs in the
    /// graph now, or a new instance.
    fn provide(
        &mut self,
        owner: Owner,
        plugin: Option<&PluginRef>,
        params: &[f32],
        sample_rate: u32,
        role: Role,
    ) -> Option<Started> {
        let plugin = plugin?;
        if let Some(record) = self.records.get(&owner) {
            let same = record.plugin_id == plugin.id
                && record.sample_rate == sample_rate
                && record.isolated() == (plugin.isolated && self.host_program.is_some());
            if same && record.alive.load(Ordering::Acquire) {
                // The swap moves the running processor into the new graph.
                let mut stand_in =
                    PluginProcessor::stand_in(record.key, role, record.latency, record.takes_input);
                stand_in.set_any_thread(
                    matches!(record.backend, Backend::Local { .. }) && self.is_builtin(&plugin.id),
                );
                return Some(Started::Local(stand_in));
            }
            self.retire(owner);
        }
        match self.start(owner, plugin, params, sample_rate, role) {
            Ok(processor) => Some(processor),
            Err(error) => {
                let reason = error.to_string();
                let waits = self.scan_running && matches!(error, PluginError::NotFound(_));
                if self.missing.insert(owner, reason.clone()).is_none() && !waits {
                    self.messages
                        .push(format!("Plugin {} does not run: {reason}", plugin.name));
                }
                None
            }
        }
    }
}

impl PluginProvider for PluginHost {
    fn effect(&mut self, device: &DeviceModel, sample_rate: u32) -> Box<dyn Device> {
        match self.provide(
            Owner::Device(device.id),
            device.plugin.as_ref(),
            &device.params,
            sample_rate,
            Role::Effect,
        ) {
            Some(Started::Local(processor)) => Box::new(processor),
            Some(Started::Remote(processor)) => processor,
            None => Box::new(MissingPlugin),
        }
    }

    fn instrument(
        &mut self,
        track: TrackId,
        instrument: &InstrumentModel,
        sample_rate: u32,
    ) -> Box<dyn Instrument> {
        match self.provide(
            Owner::Instrument(track),
            instrument.plugin.as_ref(),
            &instrument.params,
            sample_rate,
            Role::Instrument,
        ) {
            Some(Started::Local(processor)) => Box::new(processor),
            Some(Started::Remote(processor)) => processor,
            None => Box::new(MissingPlugin),
        }
    }

    fn chain_instrument(
        &mut self,
        id: DeviceId,
        instrument: &ChainInstrument,
        sample_rate: u32,
    ) -> Box<dyn Instrument> {
        match self.provide(
            Owner::Chain(id),
            instrument.plugin.as_ref(),
            &instrument.params,
            sample_rate,
            Role::Instrument,
        ) {
            Some(Started::Local(processor)) => Box::new(processor),
            Some(Started::Remote(processor)) => processor,
            None => Box::new(MissingPlugin),
        }
    }
}

impl Drop for PluginHost {
    fn drop(&mut self) {
        for record in self.records.values_mut() {
            close_gui(record);
        }
    }
}

fn extensions(instance: &PluginInstance<SounderHost>) -> Option<Extensions> {
    instance.access_shared_handler(SharedState::extensions)
}

/// Read the parameter list of a plugin.
fn read_params(instance: &mut PluginInstance<SounderHost>) -> Vec<PluginParam> {
    let Some(params) = extensions(instance).and_then(|e| e.params) else {
        return Vec::new();
    };
    let handle = instance.plugin_handle();
    let mut buffer = ParamInfoBuffer::new();
    let mut text = [0_u8; 64];
    (0..params.count(&handle))
        .filter_map(|index| {
            let info = params.get_info(&handle, index, &mut buffer)?;
            if info.flags.contains(ParamInfoFlags::IS_HIDDEN) {
                return None;
            }
            let stepped = info.flags.contains(ParamInfoFlags::IS_STEPPED);
            // The step names of a short stepped list, for the menus of the device panel.
            let steps = if stepped && info.min_value == 0.0 && info.max_value <= MAX_STEP_NAMES {
                (0..=info.max_value as u32)
                    .map(|step| {
                        params
                            .value_to_text(&handle, info.id, f64::from(step), &mut text)
                            .ok()
                            .map(|bytes| {
                                String::from_utf8_lossy(bytes)
                                    .trim_end_matches('\0')
                                    .to_owned()
                            })
                    })
                    .collect::<Option<Vec<String>>>()
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            // The unit is the text after the number of the default value.
            let unit = if stepped {
                String::new()
            } else {
                params
                    .value_to_text(&handle, info.id, info.default_value, &mut text)
                    .map(|bytes| unit_of(&String::from_utf8_lossy(bytes)))
                    .unwrap_or_default()
            };
            Some(PluginParam {
                id: info.id.get(),
                name: c_text(info.name),
                min: info.min_value as f32,
                max: info.max_value as f32,
                default: info.default_value as f32,
                stepped,
                steps,
                unit,
                module: c_text(info.module),
            })
        })
        .collect()
}

/// Tell if the parameter list `fresh` of a plugin keeps the IDs of the saved
/// list `old` in the same order. A new version of a plugin can add
/// parameters at the end: the saved values and automation keep their indices.
fn keeps_ids(old: &[PluginParam], fresh: &[PluginParam]) -> bool {
    fresh.len() >= old.len() && old.iter().zip(fresh).all(|(a, b)| a.id == b.id)
}

/// Give the text of a C string buffer without the zero bytes at the end.
fn c_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_end_matches('\0')
        .to_owned()
}

/// Give the unit in the display text of a value: the text after the number,
/// for example `Hz` in `440 Hz` or `ms` in `12.5ms`. Empty if there is no number
/// at the start or no text after it.
pub(crate) fn unit_of(text: &str) -> String {
    let text = text.trim_end_matches('\0').trim();
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | ',')))
        .unwrap_or(text.len());
    if end == 0 {
        return String::new();
    }
    text[end..].trim().to_owned()
}

fn param_value(instance: &mut PluginInstance<SounderHost>, id: u32) -> Option<f32> {
    let params = extensions(instance)?.params?;
    let id = ClapId::from_raw(id)?;
    params
        .get_value(&instance.plugin_handle(), id)
        .map(|v| v as f32)
}

fn save_state(instance: &mut PluginInstance<SounderHost>) -> Option<Vec<u8>> {
    let state = extensions(instance)?.state?;
    let mut bytes = Vec::new();
    state.save(&instance.plugin_handle(), &mut bytes).ok()?;
    Some(bytes)
}

fn load_state(instance: &mut PluginInstance<SounderHost>, bytes: &[u8]) {
    if let Some(state) = extensions(instance).and_then(|e| e.state) {
        let mut reader = Cursor::new(bytes);
        if let Err(error) = state.load(&instance.plugin_handle(), &mut reader) {
            tracing::warn!(%error, "A plugin did not load its saved state");
        }
    }
}

/// Give the channel counts of the main audio ports: (input, output).
fn audio_channels(instance: &mut PluginInstance<SounderHost>, role: Role) -> (usize, usize) {
    let default = match role {
        Role::Effect => (2, 2),
        Role::Instrument => (0, 2),
    };
    let Some(ports) = extensions(instance).and_then(|e| e.audio_ports) else {
        return default;
    };
    let handle = instance.plugin_handle();
    let mut buffer = AudioPortInfoBuffer::default();
    let mut channels = |is_input: bool| {
        if ports.count(&handle, is_input) == 0 {
            return 0;
        }
        ports
            .get(&handle, 0, is_input, &mut buffer)
            .map_or(2, |info| (info.channel_count as usize).clamp(1, 2))
    };
    // An instrument with an input port gets the audio input of its track.
    (channels(true), channels(false).max(1))
}

fn run_timers(instance: &mut PluginInstance<SounderHost>, now: Instant) {
    let Some(timer) = extensions(instance).and_then(|e| e.timer) else {
        return;
    };
    let due: Vec<TimerId> = instance.access_handler(|main: &MainState| {
        let mut timers = main.timers.borrow_mut();
        timers
            .iter_mut()
            .filter(|t| t.next <= now)
            .map(|t| {
                t.next = now + t.period;
                t.id
            })
            .collect()
    });
    for id in due {
        timer.on_timer(&instance.plugin_handle(), id);
    }
}

/// Tell if the plugin has a floating window for this system.
fn supports_window(instance: &mut PluginInstance<SounderHost>) -> bool {
    let Some(gui) = extensions(instance).and_then(|e| e.gui) else {
        return false;
    };
    let Some(api_type) = GuiApiType::default_for_current_platform() else {
        return false;
    };
    let config = GuiConfiguration {
        api_type,
        is_floating: true,
    };
    gui.is_api_supported(&instance.plugin_handle(), config)
}

fn close_gui(record: &mut Record) {
    if !record.gui_open {
        return;
    }
    // The window of a plugin process closes with the process.
    if let Backend::Local { instance, .. } = &mut record.backend
        && let Some(gui) = extensions(instance).and_then(|e| e.gui)
    {
        gui.destroy(&instance.plugin_handle());
    }
    record.gui_open = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_is_the_text_after_the_number() {
        assert_eq!(unit_of("440 Hz"), "Hz");
        assert_eq!(unit_of("12.5ms\0\0"), "ms");
        assert_eq!(unit_of("-6.0 dB"), "dB");
        assert_eq!(unit_of("0.25"), "");
        assert_eq!(unit_of("Saw"), "", "no number at the start");
    }

    #[test]
    fn kept_ids_ignore_descriptions_and_allow_new_params() {
        let param = |id, unit: &str| PluginParam {
            id,
            name: "P".into(),
            min: 0.0,
            max: 1.0,
            default: 0.0,
            stepped: false,
            steps: Vec::new(),
            unit: unit.into(),
            module: String::new(),
        };
        assert!(keeps_ids(&[param(1, "Hz")], &[param(1, "")]));
        assert!(!keeps_ids(&[param(1, "")], &[param(2, "")]));
        assert!(!keeps_ids(&[param(1, "")], &[]));
        assert!(keeps_ids(&[param(1, "")], &[param(1, ""), param(2, "")]));
        assert!(!keeps_ids(
            &[param(1, ""), param(2, "")],
            &[param(2, ""), param(1, "")]
        ));
    }
}
