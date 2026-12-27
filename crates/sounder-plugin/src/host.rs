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

use std::collections::HashMap;
use std::ffi::CString;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use clack_extensions::audio_ports::{AudioPortInfoBuffer, PluginAudioPorts};
use clack_extensions::gui::{GuiSize, HostGui, HostGuiImpl, PluginGui};
use clack_extensions::latency::{HostLatency, HostLatencyImpl, PluginLatency};
use clack_extensions::params::{
    HostParams, HostParamsImplMainThread, HostParamsImplShared, ParamClearFlags, ParamInfoBuffer,
    ParamInfoFlags, ParamRescanFlags, PluginParams,
};
#[cfg(target_os = "linux")]
use clack_extensions::posix_fd::{FdFlags, HostPosixFd, HostPosixFdImpl, PluginPosixFd};
use clack_extensions::state::{HostState, HostStateImpl, PluginState};
use clack_extensions::timer::{HostTimer, HostTimerImpl, PluginTimer, TimerId};
use clack_host::events::Pckn;
use clack_host::events::event_types::ParamValueEvent;
use clack_host::prelude::*;
use sounder_dsp::{Device, Instrument};
use sounder_engine::{MissingPlugin, PluginProvider};
use sounder_model::{
    ChainInstrument, DeviceId, DeviceModel, InstrumentModel, PluginFormat, PluginParam, PluginRef,
    TrackId,
};
use sounder_synths::live_step::PluginLiveStep;
use sounder_synths::params::{STATE_HEADER, with_values};

use crate::catalog::{Catalog, PluginInfo};
use crate::clap_gui::{self, ClapWindowState};
use crate::clap_runner::ClapRunner;
use crate::isolation::{
    self, HostProgram, Remote, RemoteProcessor, Reply, Request, StartPlugin, WindowMessage,
};
use crate::processor::{BLOCK_FRAMES, EchoFilter, KnownValues, ParamChange, PluginProcessor, Role};
#[cfg(target_os = "linux")]
use crate::run_loop::FdEvents;
use crate::run_loop::RunLoop;
use crate::vst3::preset::VstPreset;
use crate::vst3::{self, Vst3Instance};
use crate::window::{Desktop, MAX_SIDE, WindowNews, WindowRequest};
use crate::{PluginError, load_entry};

/// The number of parameter changes from one plugin that wait for the UI thread.
const CHANGE_QUEUE_CAPACITY: usize = 1024;

/// The longest time that a plugin process can wait for one block before
/// Sounder stops it as hung.
const HANG_TIMEOUT: Duration = Duration::from_secs(2);

/// In this time after its activation, a plugin only reports the latency that it
/// has from the start (see [`takes_restart`]).
const START_TIME: Duration = Duration::from_secs(2);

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
        #[cfg(target_os = "linux")]
        builder.register::<HostPosixFd>();
    }
}

/// The plugin extensions that Sounder uses.
#[derive(Clone, Copy)]
pub(crate) struct Extensions {
    params: Option<PluginParams>,
    state: Option<PluginState>,
    latency: Option<PluginLatency>,
    audio_ports: Option<PluginAudioPorts>,
    pub(crate) gui: Option<PluginGui>,
    timer: Option<PluginTimer>,
    live_step: Option<PluginLiveStep>,
    #[cfg(target_os = "linux")]
    posix_fd: Option<PluginPosixFd>,
}

/// The host data that all threads of a plugin share.
pub struct SharedState {
    main_thread: ThreadId,
    callback: AtomicBool,
    restart: AtomicBool,
    /// The plugin asked for a restart on the main thread (see [`takes_restart`]).
    restart_main: AtomicBool,
    gui_closed: AtomicBool,
    /// The size that the plugin asks for its window (width, then height in the
    /// low half), or 0.
    gui_size: AtomicU64,
    gui_show: AtomicBool,
    extensions: OnceLock<Extensions>,
}

impl SharedState {
    fn new() -> Self {
        Self {
            main_thread: std::thread::current().id(),
            callback: AtomicBool::new(false),
            restart: AtomicBool::new(false),
            restart_main: AtomicBool::new(false),
            gui_closed: AtomicBool::new(false),
            gui_size: AtomicU64::new(0),
            gui_show: AtomicBool::new(false),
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
            live_step: instance.get_extension(),
            #[cfg(target_os = "linux")]
            posix_fd: instance.get_extension(),
        });
    }

    fn request_restart(&self) {
        if std::thread::current().id() == self.main_thread {
            self.restart_main.store(true, Ordering::Release);
        } else {
            self.restart.store(true, Ordering::Release);
        }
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

    fn request_resize(&self, size: GuiSize) -> Result<(), HostError> {
        let sides = 1..=MAX_SIDE;
        if !sides.contains(&size.width) || !sides.contains(&size.height) {
            return Err(HostError::Message("the window size is not possible"));
        }
        // Any thread can call this: the next poll of the main thread does it.
        let size = u64::from(size.width) << 32 | u64::from(size.height);
        self.gui_size.store(size, Ordering::Release);
        Ok(())
    }

    fn request_show(&self) -> Result<(), HostError> {
        self.gui_show.store(true, Ordering::Release);
        Ok(())
    }

    fn request_hide(&self) -> Result<(), HostError> {
        // A hidden window has no use here: it closes, and the user opens it again.
        self.gui_closed.store(true, Ordering::Release);
        Ok(())
    }

    fn closed(&self, _was_destroyed: bool) {
        self.gui_closed.store(true, Ordering::Release);
    }
}

/// The host data of the main (UI) thread of a plugin.
pub struct MainState<'a> {
    shared: &'a SharedState,
    run_loop: RunLoop,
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
        self.shared.restart_main.store(true, Ordering::Release);
    }
}

impl HostTimerImpl for MainState<'_> {
    fn register_timer(&self, period_ms: u32) -> Result<TimerId, HostError> {
        let period = Duration::from_millis(u64::from(period_ms));
        Ok(TimerId(self.run_loop.add_timer(period)))
    }

    fn unregister_timer(&self, timer_id: TimerId) -> Result<(), HostError> {
        self.run_loop.remove_timer(timer_id.0);
        Ok(())
    }
}

#[cfg(target_os = "linux")]
impl HostPosixFdImpl for MainState<'_> {
    fn register_fd(&self, fd: i32, flags: FdFlags) -> Result<(), HostError> {
        self.run_loop.watch_fd(fd, fd_events(flags));
        Ok(())
    }

    fn modify_fd(&self, fd: i32, flags: FdFlags) -> Result<(), HostError> {
        self.run_loop.watch_fd(fd, fd_events(flags));
        Ok(())
    }

    fn unregister_fd(&self, fd: i32) -> Result<(), HostError> {
        self.run_loop.forget_fd(fd);
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn fd_events(flags: FdFlags) -> FdEvents {
    FdEvents {
        read: flags.contains(FdFlags::READ),
        write: flags.contains(FdFlags::WRITE),
        error: flags.contains(FdFlags::ERROR),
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
        known: Arc<KnownValues>,
        /// The open window of the plugin.
        window: Option<Box<ClapWindowState>>,
        /// The time of the activation.
        started: Instant,
    },
    /// A VST3 plugin in the Sounder process.
    Vst3 {
        instance: Box<Vst3Instance>,
        changes: rtrb::Consumer<ParamChange>,
        known: Arc<KnownValues>,
        /// The time of the activation.
        started: Instant,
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
    format: PluginFormat,
    sample_rate: u32,
    /// The total latency of the processor (block and plugin latency).
    latency: u32,
    backend: Backend,
    /// The parameters of the device.
    params: Vec<PluginParam>,
    alive: Arc<AtomicBool>,
    /// Tells if the plugin has a window for this system.
    has_window: bool,
    /// Tells if the plugin has a side-chain input.
    sidechain: bool,
    /// Tells if the processor takes the audio input of the track (an
    /// instrument with an input port). The stand-in of a swap tells the same.
    takes_input: bool,
    /// The last state that a second instance changed to the values of the project.
    base: Option<BaseState>,
}

/// A state with the values of the project, and what it came from.
struct BaseState {
    live: Vec<u8>,
    moved: Vec<(usize, f32)>,
    state: Vec<u8>,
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

/// The result of [`PluginHost::pump_windows`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PumpResult {
    /// Tells if a plugin window is open: call again soon.
    pub open: bool,
    /// Tells if [`PluginHost::poll`] has news now, for example a new value of
    /// a parameter.
    pub news: bool,
    /// The user pressed Space in a plugin window: start or stop the song.
    pub space: bool,
}

impl Record {
    fn isolated(&self) -> bool {
        matches!(self.backend, Backend::Remote(_))
    }

    /// Give the plugin state with the values that play now. A crashed plugin
    /// process gives its last state.
    fn live_state(&mut self) -> Option<Vec<u8>> {
        match &mut self.backend {
            Backend::Local { instance, .. } => save_state(instance),
            Backend::Vst3 { instance, .. } => instance.save_state(),
            Backend::Remote(remote) => remote.state(None, STATE_TIMEOUT),
        }
    }

    /// Tell if the window of the plugin is open.
    fn window_open(&self) -> bool {
        match &self.backend {
            Backend::Local { window, .. } => window.is_some(),
            Backend::Vst3 { instance, .. } => instance.window_open(),
            Backend::Remote(remote) => remote.window_open(),
        }
    }

    /// Close the window of the plugin. Give its place on the screen if this
    /// process knows it.
    fn close_window(&mut self) -> Option<(i32, i32)> {
        match &mut self.backend {
            Backend::Local {
                instance, window, ..
            } => window.take()?.close(instance),
            Backend::Vst3 { instance, .. } => instance.close_window(),
            Backend::Remote(remote) => {
                remote.close_window();
                None
            }
        }
    }

    /// Give the parameters whose value in the plugin is not the value in
    /// `base` (the values of the project): index and base value. A plugin
    /// process does this work itself.
    fn moved(&self, base: &[f32]) -> Vec<(usize, f32)> {
        match &self.backend {
            Backend::Local { known, .. } | Backend::Vst3 { known, .. } => known.moved(base),
            Backend::Remote(_) => Vec::new(),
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

    /// Give the state of the running plugin of `owner` with the values that
    /// play now: also the values that automation or a modulator moved.
    ///
    /// Use it only to give the state back to the plugin. The project and the
    /// presets get [`Self::base_state`].
    pub fn live_state(&mut self, owner: Owner) -> Option<Vec<u8>> {
        self.records.get_mut(&owner)?.live_state()
    }

    /// Give the state of the running plugin of `owner` with the parameter
    /// values `base`: the values of the project, in the index order of the
    /// device. A value that only automation, a clip envelope or a modulator
    /// moved is not in it. All other data of the plugin is the current data.
    ///
    /// The state of a Sounder synth is text: its values are replaced. For
    /// another plugin whose values moved, a second instance loads the state,
    /// gets the values of `base` and saves again. If that fails, the state
    /// keeps the values that play now, because the other data must not get lost.
    pub fn base_state(&mut self, owner: Owner, base: &[f32]) -> Option<Vec<u8>> {
        let record = self.records.get_mut(&owner)?;
        let live = match &mut record.backend {
            Backend::Remote(remote) => remote.state(Some(base), BASE_STATE_TIMEOUT),
            Backend::Local { .. } | Backend::Vst3 { .. } => record.live_state(),
        }?;
        if live.starts_with(STATE_HEADER.as_bytes()) {
            let values: Vec<(u32, f64)> = record
                .params
                .iter()
                .zip(base)
                .map(|(param, value)| (param.id, f64::from(*value)))
                .collect();
            let text = std::str::from_utf8(&live)
                .ok()
                .and_then(|text| with_values(text, &values));
            return Some(text.map_or(live, String::into_bytes));
        }
        let moved = record.moved(base);
        if moved.is_empty() {
            return Some(live);
        }
        if let Some(last) = &record.base
            && last.live == live
            && last.moved == moved
        {
            return Some(last.state.clone());
        }
        let (plugin_id, sample_rate) = (record.plugin_id.clone(), record.sample_rate);
        let params = record.params.clone();
        let role = match owner {
            Owner::Device(_) => Role::Effect,
            Owner::Instrument(_) | Owner::Chain(_) => Role::Instrument,
        };
        match self.state_with(&plugin_id, sample_rate, role, &params, &live, &moved) {
            Ok(state) => {
                if let Some(record) = self.records.get_mut(&owner) {
                    record.base = Some(BaseState {
                        live,
                        moved,
                        state: state.clone(),
                    });
                }
                Some(state)
            }
            Err(error) => {
                tracing::warn!(%error, plugin_id, "The state keeps the automation values");
                Some(live)
            }
        }
    }

    /// Give `state` of the plugin `plugin_id` with the parameters `values`
    /// (index in `params` and value). A temporary instance does the change:
    /// the running instance and its sound stay as they are.
    fn state_with(
        &mut self,
        plugin_id: &str,
        sample_rate: u32,
        role: Role,
        params: &[PluginParam],
        state: &[u8],
        values: &[(usize, f32)],
    ) -> Result<Vec<u8>, PluginError> {
        let info = self
            .catalog
            .find(plugin_id)
            .cloned()
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_owned()))?;
        let no_state = || PluginError::Load("the plugin gave no state".into());
        if info.format == PluginFormat::Vst3 {
            let mut instance = self.instantiate_vst3(&info)?;
            instance.load_state(state)?;
            instance.apply_values(role, sample_rate, params, values)?;
            return instance.save_state().ok_or_else(no_state);
        }
        let mut instance = self.instantiate(&info)?;
        let used = extensions(&instance).ok_or_else(no_state)?;
        let (state_ext, params_ext) = used.state.zip(used.params).ok_or_else(no_state)?;
        state_ext
            .load(&instance.plugin_handle(), &mut Cursor::new(state))
            .map_err(|e| PluginError::Load(e.to_string()))?;
        flush_values(&mut instance, params_ext, params, values)?;
        save_state(&mut instance).ok_or_else(no_state)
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
            Backend::Vst3 { instance, .. } => {
                instance.load_state(state)?;
                return Ok(instance.values(&record.params));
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

    /// Open the windows of the instances that started again.
    fn reopen_windows(&mut self) {
        let ready: Vec<Owner> = self
            .reopen
            .keys()
            .filter(|owner| self.records.contains_key(owner))
            .copied()
            .collect();
        for owner in ready {
            if let Some((plugin_id, title)) = self.reopen.remove(&owner)
                && self.records[&owner].plugin_id == plugin_id
                && let Err(error) = self.open_window(owner, &title)
            {
                tracing::warn!(%error, plugin_id, "A plugin window did not open again");
            }
        }
    }

    /// Set where the windows of the plugins open. Without a desktop (`None`,
    /// the start value) no plugin opens a window.
    pub fn set_desktop(&mut self, desktop: Option<Desktop>) {
        self.desktop = desktop;
        self.find_vst3_windows();
    }

    /// Find out which running VST3 plugins have a window. Without a desktop no
    /// window opens: the plugins then make no view, because many need a
    /// window system for it.
    fn find_vst3_windows(&mut self) {
        let Some(desktop) = &self.desktop else {
            return;
        };
        for record in self.records.values_mut() {
            if record.has_window || record.format != PluginFormat::Vst3 {
                continue;
            }
            let known = self.vst3_windows.get(&record.plugin_id).copied();
            record.has_window = match (known, &mut record.backend) {
                (Some(known), _) => known,
                (None, Backend::Vst3 { instance, .. }) => {
                    let found = instance.has_window();
                    self.vst3_windows.insert(record.plugin_id.clone(), found);
                    found
                }
                (None, Backend::Remote(remote)) => {
                    // The answer comes with the messages of the process.
                    remote.find_window(desktop);
                    false
                }
                (None, Backend::Local { .. }) => false,
            };
        }
    }

    /// Tell if the user pressed Space in a plugin window since the last call.
    pub(crate) fn take_space(&mut self) -> bool {
        std::mem::take(&mut self.space)
    }

    /// Give the last place of the window of `owner` on the screen.
    pub(crate) fn window_place(&self, owner: Owner) -> Option<(i32, i32)> {
        self.places.get(&owner).copied()
    }

    /// Set the place of the next window of `owner`.
    pub(crate) fn set_window_place(&mut self, owner: Owner, place: Option<(i32, i32)>) {
        if let Some(place) = place {
            self.places.insert(owner, place);
        }
    }

    /// Do the work of the open plugin windows: their timers, file descriptors
    /// and window events. Does not wait, and does nothing without an open window.
    ///
    /// The windows need this call more often than the window of Sounder draws
    /// a frame. [`Self::poll`] does the same work, and all other work.
    pub fn pump_windows(&mut self) -> PumpResult {
        let mut result = PumpResult::default();
        for (owner, record) in &mut self.records {
            if !record.window_open() {
                continue;
            }
            result.open = true;
            match &mut record.backend {
                Backend::Local {
                    instance, window, ..
                } => {
                    let news = service_clap(instance, window);
                    result.space |= news.space;
                    if news.closed {
                        result.news = true;
                        if let Some(place) = record.close_window() {
                            self.places.insert(*owner, place);
                        }
                    }
                    if let Backend::Local { changes, .. } = &record.backend {
                        result.news |= !changes.is_empty();
                    }
                }
                Backend::Vst3 {
                    instance, changes, ..
                } => {
                    let news = instance.service();
                    result.space |= news.space;
                    if news.closed
                        && let Some(place) = instance.close_window()
                    {
                        self.places.insert(*owner, place);
                    }
                    result.news |= news.closed || instance.has_changes() || !changes.is_empty();
                }
                Backend::Remote(remote) => result.news |= remote.has_news(),
            }
        }
        result.space |= self.take_space();
        result
    }

    /// Tell if the window of the plugin of `owner` is open.
    pub fn window_open(&self, owner: Owner) -> bool {
        self.records.get(&owner).is_some_and(Record::window_open)
    }

    /// Close the window of the plugin of `owner`. Its next window opens at the same place.
    pub fn close_window(&mut self, owner: Owner) {
        if let Some(record) = self.records.get_mut(&owner)
            && let Some(place) = record.close_window()
        {
            self.places.insert(owner, place);
        }
        self.reopen.remove(&owner);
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

    /// Close the windows of all plugins and forget their places, for example
    /// before another project opens.
    pub fn forget_windows(&mut self) {
        for record in self.records.values_mut() {
            record.close_window();
        }
        self.reopen.clear();
        self.places.clear();
        self.titles.clear();
    }

    /// Tell if a plugin window is open, or opens with the next instance.
    pub fn has_open_windows(&self) -> bool {
        !self.reopen.is_empty() || self.records.values().any(Record::window_open)
    }

    /// Close the windows of the owners that are not in `in_use`. The instances
    /// can go only after the audio thread gave the old graph back
    /// ([`Self::collect`]), but a removed device must not keep its window.
    pub fn close_unused_windows(&mut self, in_use: &[Owner]) {
        for (owner, record) in &mut self.records {
            if !in_use.contains(owner) {
                record.close_window();
            }
        }
        self.reopen.retain(|owner, _| in_use.contains(owner));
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

    /// Open the window of the plugin of `owner`, or bring it to the front.
    ///
    /// The window of a plugin process opens a little later. If it fails, the
    /// text comes with [`Self::take_messages`].
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin has no window or cannot open it.
    pub fn open_window(&mut self, owner: Owner, title: &str) -> Result<(), PluginError> {
        let record = self
            .records
            .get_mut(&owner)
            .ok_or_else(|| PluginError::Window("the plugin does not run".into()))?;
        if !record.has_window {
            return Err(PluginError::NoWindow);
        }
        let desktop = self.desktop.as_ref().ok_or_else(|| {
            PluginError::Window("windows of plugins need the window of Sounder".into())
        })?;
        let request = WindowRequest {
            title,
            desktop,
            place: self.places.get(&owner).copied(),
        };
        match &mut record.backend {
            Backend::Local {
                instance, window, ..
            } => match window {
                Some(window) => window.activate(instance),
                None => {
                    // An old wish of the plugin is not for the new window.
                    instance.access_shared_handler(|s| {
                        s.gui_closed.store(false, Ordering::Release);
                        s.gui_size.store(0, Ordering::Release);
                    });
                    *window = Some(Box::new(clap_gui::open(instance, &request)?));
                }
            },
            Backend::Vst3 { instance, .. } => instance.open_window(&request)?,
            Backend::Remote(remote) => remote.open_window(&request)?,
        }
        self.titles.insert(owner, title.to_owned());
        Ok(())
    }

    /// Tell if the plugin of `owner` has a window.
    pub fn has_window(&self, owner: Owner) -> bool {
        self.records.get(&owner).is_some_and(|r| r.has_window)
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
                run_loop: RunLoop::default(),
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
        let format = info.format;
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
                format,
                sample_rate,
                latency: start.processor.latency(),
                backend: Backend::Remote(Box::new(start.remote)),
                params: plugin.params.clone(),
                alive,
                has_window: start.window,
                sidechain: false,
                takes_input: start.processor.takes_audio_input(),
                base: None,
            },
        );
        self.missing.remove(&owner);
        self.find_vst3_windows();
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
        // The values of the project win over the state. The plugin gets them
        // before its first block: thus a song starts with its own values, not
        // with a glide from the values of an older state.
        let stale: Vec<(usize, f32)> = plugin
            .params
            .iter()
            .zip(params)
            .enumerate()
            .filter(|(_, (param, value))| {
                // Exact: 0.2 as `f64` in a state is not the 0.2 of the project.
                exact_value(&mut instance, param.id) != Some(f64::from(**value))
            })
            .map(|(index, (_, value))| (index, *value))
            .collect();
        if let Some(params_ext) = extensions(&instance).and_then(|e| e.params)
            && !stale.is_empty()
        {
            flush_values(&mut instance, params_ext, &plugin.params, &stale)?;
        }
        let param_ids: Vec<ClapId> = plugin
            .params
            .iter()
            .filter_map(|p| ClapId::from_raw(p.id))
            .collect();
        let channels = audio_channels(&mut instance, role);
        let config = PluginAudioConfiguration {
            sample_rate: f64::from(sample_rate),
            min_frames_count: BLOCK_FRAMES as u32,
            max_frames_count: BLOCK_FRAMES as u32,
        };
        let has_window = clap_gui::has_window(&mut instance);
        let processor = instance
            .activate(|_, _| (), config)
            .map_err(|e| PluginError::Load(e.to_string()))?;
        // A plugin knows its latency only after the activation.
        let plugin_latency = clap_latency(&mut instance);
        let (producer, consumer) = rtrb::RingBuffer::new(CHANGE_QUEUE_CAPACITY);
        let known = KnownValues::new(plugin.params.len());
        let echo = EchoFilter::new(
            Arc::clone(&known),
            plugin.params.iter().map(|p| p.max - p.min),
        );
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
                echo,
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
                format: info.format,
                sample_rate,
                latency: processor.latency(),
                backend: Backend::Local {
                    instance,
                    changes: consumer,
                    known,
                    window: None,
                    started: Instant::now(),
                },
                params: plugin.params.clone(),
                alive,
                has_window,
                sidechain: false,
                takes_input: processor.takes_audio_input(),
                base: None,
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
        let known = KnownValues::new(plugin.params.len());
        let (runner, plugin_latency) = instance.activate(
            sample_rate,
            role,
            &plugin.params,
            producer,
            Arc::clone(&known),
        )?;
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
                format: info.format,
                sample_rate,
                latency: processor.latency(),
                backend: Backend::Vst3 {
                    instance,
                    changes: consumer,
                    known,
                    started: Instant::now(),
                },
                params: plugin.params.clone(),
                alive,
                has_window: false,
                sidechain,
                takes_input: processor.takes_audio_input(),
                base: None,
            },
        );
        self.missing.remove(&owner);
        self.find_vst3_windows();
        Ok(processor)
    }

    /// Write the state of the VST3 plugin of `owner` with the parameter values
    /// `base` of the project to a `.vstpreset` file. The plugin can run in this process or in its own process.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin is not a running VST3 plugin or the file
    /// does not write.
    pub fn export_vstpreset(
        &mut self,
        owner: Owner,
        base: &[f32],
        path: &Path,
    ) -> Result<(), PluginError> {
        let class_id = self.vst3_class_id(owner)?;
        let no_state = || PluginError::Load("the plugin gave no state".into());
        let state = self.base_state(owner, base).ok_or_else(no_state)?;
        let (component, controller) = vst3::instance::unpack_state(&state).ok_or_else(no_state)?;
        VstPreset {
            class_id,
            component: component.to_vec(),
            controller: controller.to_vec(),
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
            backend: Backend::Vst3 { instance, .. },
            params,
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
            record.close_window();
        }
    }
}

pub(crate) fn extensions(instance: &PluginInstance<SounderHost>) -> Option<Extensions> {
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
    exact_value(instance, id).map(|v| v as f32)
}

fn exact_value(instance: &mut PluginInstance<SounderHost>, id: u32) -> Option<f64> {
    let params = extensions(instance)?.params?;
    let id = ClapId::from_raw(id)?;
    params.get_value(&instance.plugin_handle(), id)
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

/// Give the parameters `values` (index in `params` and value) to an instance
/// that is not active.
fn flush_values(
    instance: &mut PluginInstance<SounderHost>,
    params_ext: PluginParams,
    params: &[PluginParam],
    values: &[(usize, f32)],
) -> Result<(), PluginError> {
    let mut events = EventBuffer::with_capacity(values.len());
    for (index, value) in values {
        if let Some(id) = params.get(*index).and_then(|p| ClapId::from_raw(p.id)) {
            events.push(&ParamValueEvent::new(
                0,
                id,
                Pckn::match_all(),
                f64::from(*value),
            ));
        }
    }
    let mut reports = EventBuffer::new();
    let mut handle = instance
        .inactive_plugin_handle()
        .ok_or_else(|| PluginError::Load("the plugin is active".into()))?;
    params_ext.flush(
        &mut handle,
        &InputEvents::from_buffer(&events),
        &mut OutputEvents::from_buffer(&mut reports),
    );
    Ok(())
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

/// Do the main thread work of a CLAP plugin: its callback, its timers, its
/// file descriptors and the events and wishes of its window.
fn service_clap(
    instance: &mut PluginInstance<SounderHost>,
    window: &mut Option<Box<ClapWindowState>>,
) -> WindowNews {
    if instance.access_shared_handler(|s| s.callback.swap(false, Ordering::AcqRel)) {
        instance.call_on_main_thread_callback();
    }
    run_timers(instance);
    #[cfg(target_os = "linux")]
    run_fds(instance);

    let Some(window) = window else {
        return WindowNews::default();
    };
    let (closed, size, show) = instance.access_shared_handler(|s| {
        (
            s.gui_closed.swap(false, Ordering::AcqRel),
            s.gui_size.swap(0, Ordering::AcqRel),
            s.gui_show.swap(false, Ordering::AcqRel),
        )
    });
    if size != 0 {
        window.resize(((size >> 32) as u32, size as u32));
    }
    if show {
        window.activate(instance);
    }
    let mut news = window.poll(instance);
    news.closed |= closed;
    news
}

/// Tell if a plugin asked for a restart and needs it. `age` is the time since
/// its activation, and `latency` the latency of its processor.
///
/// Many plugins set their latency in the activation and report it as a change a
/// moment later, on the main thread. The graph has this latency already. A
/// restart makes a new instance that asks again: the plugin would start
/// again without an end, and its window would never stay open.
fn takes_restart(instance: &mut PluginInstance<SounderHost>, age: Duration, latency: u32) -> bool {
    let (any, main) = instance.access_shared_handler(|s| {
        (
            s.restart.swap(false, Ordering::AcqRel),
            s.restart_main.swap(false, Ordering::AcqRel),
        )
    });
    any || main && is_new_latency(age, clap_latency(instance), latency)
}

/// Tell if a report of the plugin latency `now` needs a new graph, for a plugin
/// that runs since `age` in a processor with the latency `latency`.
fn is_new_latency(age: Duration, now: u32, latency: u32) -> bool {
    age > START_TIME || now + BLOCK_FRAMES as u32 != latency
}

/// Give the latency of an active CLAP plugin in frames.
fn clap_latency(instance: &mut PluginInstance<SounderHost>) -> u32 {
    extensions(instance)
        .and_then(|e| e.latency)
        .map_or(0, |latency| latency.get(&instance.plugin_handle()))
}

/// Give the live step of a Sounder synth, if it plays one.
fn clap_live_step(instance: &PluginInstance<SounderHost>) -> Option<usize> {
    let extension = extensions(instance)?.live_step?;
    let plugin = instance.plugin_shared_handle();
    let table = plugin.use_extension(extension.raw());
    // SAFETY: the instance lives here, and the table is the one that it gave.
    unsafe { PluginLiveStep::read(table, plugin.as_raw_ptr()) }
}

fn run_timers(instance: &mut PluginInstance<SounderHost>) {
    let Some(timer) = extensions(instance).and_then(|e| e.timer) else {
        return;
    };
    let now = Instant::now();
    for id in instance.access_handler(|main: &MainState| main.run_loop.due_timers(now)) {
        // The call before can remove this timer.
        if instance.access_handler(|main: &MainState| main.run_loop.has_timer(id)) {
            timer.on_timer(&instance.plugin_handle(), TimerId(id));
        }
    }
}

#[cfg(target_os = "linux")]
fn run_fds(instance: &mut PluginInstance<SounderHost>) {
    let Some(posix_fd) = extensions(instance).and_then(|e| e.posix_fd) else {
        return;
    };
    for (fd, events) in instance.access_handler(|main: &MainState| main.run_loop.ready_fds()) {
        // The call before can remove this descriptor.
        if instance.access_handler(|main: &MainState| main.run_loop.has_fd(fd)) {
            let mut flags = FdFlags::empty();
            flags.set(FdFlags::READ, events.read);
            flags.set(FdFlags::WRITE, events.write);
            flags.set(FdFlags::ERROR, events.error);
            posix_fd.on_fd(&instance.plugin_handle(), fd, flags);
        }
    }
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
