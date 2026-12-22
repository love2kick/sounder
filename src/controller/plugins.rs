//! Plugins (CLAP and VST3): the scan, plugin devices and plugin instruments,
//! plugin windows and the plugin callbacks.
//!
//! The scan runs in a worker thread, and each plugin file loads in a child
//! process during the scan (see `sounder_plugin::catalog`). Thus a plugin that
//! crashes at load time does not stop Sounder.
//!
//! The Sounder synths are part of the program ([`register_builtin_synths`]):
//! they need no plugin file and no build step.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use sounder_model::{AutomationOwner, AutomationTarget, DeviceId};
use sounder_plugin::catalog::{self, Scanner};
use sounder_plugin::{BuiltinPlugin, Catalog, Owner, OwnerChange, PluginStatus, builtin};
use sounder_synths::SynthEntry;

use super::{Controller, NoticeKind};

/// The longest time for the scan of one plugin file.
const SCAN_TIMEOUT: Duration = Duration::from_secs(10);

/// The name of the scan cache file in the cache folder.
const SCAN_CACHE_NAME: &str = "clap-scan.ron";

/// The scan settings and the scan in progress.
pub(crate) struct PluginScan {
    /// The folder of the scan cache, or `None` for no cache.
    cache_dir: Option<PathBuf>,
    running: Option<Receiver<ScanMessage>>,
    /// The file that the running scan reads now.
    progress: Option<ScanState>,
    /// The folders and the scanner of a test, or `None` for the standard
    /// folders and a child process of this program.
    source: Option<(Vec<PathBuf>, Scanner)>,
}

impl PluginScan {
    pub(crate) fn new(cache_dir: Option<PathBuf>) -> Self {
        Self {
            cache_dir,
            running: None,
            progress: None,
            source: None,
        }
    }

    /// Give the scan cache file, or `None` for no cache.
    fn cache_file(&self) -> Option<PathBuf> {
        self.cache_dir.as_deref().map(scan_cache_file)
    }
}

/// The progress of a running plugin scan, for the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanState {
    /// The number of files that the scan read.
    pub done: usize,
    /// The number of plugin files in the folders.
    pub total: usize,
    /// The name of the file that the scan reads now.
    pub file: String,
}

/// A message of the scan thread.
enum ScanMessage {
    Progress(ScanState),
    Done(Catalog),
}

/// Which files a scan reads again instead of taking the cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rescan {
    /// Take the cache for files that did not change.
    Changed,
    /// Read all files again.
    All,
    /// Read this file again, take the cache for the other files.
    File(PathBuf),
}

/// Scan the standard plugin folders and the folder of the plugins that come
/// with Sounder. Each file loads in a child process of this program.
///
/// `cache` is the scan cache file. `rescan` ignores the cache.
pub fn scan_catalog(cache: Option<&std::path::Path>, rescan: bool) -> Catalog {
    let rescan = if rescan { Rescan::All } else { Rescan::Changed };
    match standard_source() {
        Some((folders, scanner)) => {
            scan_catalog_with(&folders, &scanner, cache, &rescan, &mut |_| {})
        }
        None => Catalog::default(),
    }
}

/// Give the standard plugin folders and a scanner that reads each file in a
/// child process of this program, or `None` if the program path is unknown.
fn standard_source() -> Option<(Vec<PathBuf>, Scanner)> {
    match std::env::current_exe() {
        Ok(program) => Some((
            catalog::standard_folders(),
            Scanner::Isolated {
                program,
                timeout: SCAN_TIMEOUT,
            },
        )),
        Err(error) => {
            tracing::warn!(%error, "The program path is unknown: no plugin scan");
            None
        }
    }
}

/// Scan `folders` with `scanner`, with the files of `rescan` and a `progress` callback.
fn scan_catalog_with(
    folders: &[PathBuf],
    scanner: &Scanner,
    cache: Option<&std::path::Path>,
    rescan: &Rescan,
    progress: &mut dyn FnMut(catalog::ScanProgress<'_>),
) -> Catalog {
    let again = |path: &std::path::Path| match rescan {
        Rescan::Changed => false,
        Rescan::All => true,
        Rescan::File(file) => file == path,
    };
    catalog::scan_with(folders, scanner, cache, &again, progress)
}

/// Register the Sounder synths as built-in plugins.
///
/// Call it one time at the start of each Sounder process, also of a plugin
/// child process. The plugin path of a synth is `plugins/<Name>.clap` next to
/// the program: no file must be there, but the Workstation finds its samples
/// next to this path in the package (`plugins/Workstation.samples`), else in
/// the source tree.
pub fn register_builtin_synths() {
    let folder = std::env::current_exe()
        .ok()
        .and_then(|program| Some(program.parent()?.join("plugins")))
        .unwrap_or_else(|| PathBuf::from("plugins"));
    let path = |name: &str| folder.join(format!("{name}.clap"));
    builtin::register(vec![
        BuiltinPlugin::new::<SynthEntry<sounder_sketch::Sketch>>(path("Sketch")),
        BuiltinPlugin::new::<SynthEntry<sounder_mono::Mono>>(path("Mono")),
        BuiltinPlugin::new::<SynthEntry<sounder_supernova::Supernova>>(path("Supernova")),
        BuiltinPlugin::new::<SynthEntry<sounder_fm6::Fm6>>(path("FM6")),
        BuiltinPlugin::new::<SynthEntry<sounder_workstation::Workstation>>(path("Workstation")),
    ]);
}

/// Give the scan cache file in the cache folder `cache_dir`.
pub fn scan_cache_file(cache_dir: &std::path::Path) -> PathBuf {
    cache_dir.join(SCAN_CACHE_NAME)
}

impl Controller {
    /// Start a scan of the plugin folders in a worker thread.
    ///
    /// `rescan` reads all files again and ignores the scan cache. The result
    /// comes as a notice.
    pub fn start_plugin_scan(&mut self, rescan: bool) {
        self.start_scan(if rescan { Rescan::All } else { Rescan::Changed });
    }

    /// Start a scan in a worker thread that reads the files of `rescan` again.
    /// Nothing happens while a scan runs.
    pub fn start_scan(&mut self, rescan: Rescan) {
        if self.plugin_scan.running.is_some() {
            return;
        }
        let Some((folders, scanner)) = self.plugin_scan.source.clone().or_else(standard_source)
        else {
            return;
        };
        let cache = self.plugin_scan.cache_file();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let progress_tx = tx.clone();
            let catalog =
                scan_catalog_with(&folders, &scanner, cache.as_deref(), &rescan, &mut |p| {
                    let file = p.path.file_name().map_or_else(
                        || p.path.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    // The receiver is gone only when Sounder stops.
                    let _ = progress_tx.send(ScanMessage::Progress(ScanState {
                        done: p.done,
                        total: p.total,
                        file,
                    }));
                });
            // The receiver is gone only when Sounder stops.
            let _ = tx.send(ScanMessage::Done(catalog));
        });
        self.plugin_scan.running = Some(rx);
        self.plugin_scan.progress = None;
        self.plugins.set_scan_running(true);
    }

    /// Take the plugins of the scan cache without a scan, then start a scan
    /// of the changed files in a worker thread (P-2).
    ///
    /// `main` calls this before it opens a project: the window opens at once,
    /// and the plugins of the project that are in the cache run at the first
    /// compile. A plugin that is not in the cache waits as a missing plugin
    /// and loads when the scan ends.
    pub fn start_with_plugin_cache(&mut self) {
        let catalog = catalog::cached(self.plugin_scan.cache_file().as_deref());
        self.plugins.set_catalog(catalog);
        self.rebuild_graph();
        self.start_scan(Rescan::Changed);
    }

    /// Scan `folders` with `scanner` instead of the standard folders and a
    /// child process of this program. For tests.
    #[cfg(test)]
    pub(crate) fn set_plugin_scan_source(&mut self, folders: Vec<PathBuf>, scanner: Scanner) {
        self.plugin_scan.source = Some((folders, scanner));
    }

    /// The progress of the running plugin scan, or `None` if no scan runs or
    /// the scan has not found the files yet.
    pub fn plugin_scan_progress(&self) -> Option<&ScanState> {
        self.plugin_scan.progress.as_ref()
    }

    /// Scan the plugin folders now and wait for the result.
    ///
    /// The console `rescan` command uses it: the next command finds the new
    /// plugins. `rescan` ignores the scan cache.
    pub fn scan_plugins_now(&mut self, rescan: bool) {
        let catalog = scan_catalog(self.plugin_scan.cache_file().as_deref(), rescan);
        self.plugins.set_catalog(catalog);
        self.rebuild_graph();
    }

    /// Tell if a plugin scan runs.
    pub fn plugin_scan_running(&self) -> bool {
        self.plugin_scan.running.is_some()
    }

    /// The known plugins.
    pub fn plugin_catalog(&self) -> &Catalog {
        self.plugins.catalog()
    }

    /// The state of the plugin of `owner`, or `None` if `owner` has no plugin.
    pub fn plugin_status(&self, owner: Owner) -> Option<PluginStatus> {
        self.plugins.status(owner)
    }

    /// Tell if the plugin of `owner` has its own window.
    pub fn plugin_has_window(&self, owner: Owner) -> bool {
        self.plugins.has_window(owner)
    }

    /// Tell if the plugin of `owner` runs in its own process.
    pub fn plugin_isolated(&self, owner: Owner) -> bool {
        self.plugin_ref(owner).is_some_and(|p| p.isolated)
    }

    /// The number of blocks of the plugin process of `owner` that had no result
    /// in time, or `None` for a plugin in the Sounder process.
    pub fn plugin_dropouts(&self, owner: Owner) -> Option<u64> {
        self.plugins.dropouts(owner)
    }

    /// Tell if the running plugin device `device` has a side-chain input.
    pub fn plugin_takes_sidechain(&self, device: DeviceId) -> bool {
        self.plugins.takes_sidechain(Owner::Device(device))
    }

    /// The number of crashes and hangs of the plugin process of `owner`
    /// since Sounder started.
    pub fn plugin_crashes(&self, owner: Owner) -> u32 {
        self.plugins.crash_count(owner)
    }

    /// Run the plugin of `owner` in its own process (`on`) or in the Sounder
    /// process. The plugin starts again with its current state. This is an undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if `owner` has no plugin.
    pub fn set_plugin_isolated(&mut self, owner: Owner, on: bool) -> Result<(), String> {
        if self.plugin_ref(owner).is_none() {
            return Err("The device is not a plugin.".into());
        }
        self.store_plugin_states();
        let label = if on {
            "Run plugin in own process"
        } else {
            "Run plugin in Sounder"
        };
        self.checkpoint(label, None);
        if let Some(plugin) = self.plugin_ref_mut(owner) {
            plugin.isolated = on;
        }
        self.plugins.retire(owner);
        self.rebuild_graph();
        Ok(())
    }

    /// Start the plugin of `owner` again, after a crash, with its last state.
    ///
    /// # Errors
    ///
    /// Gives a message if `owner` has no plugin.
    pub fn restart_plugin(&mut self, owner: Owner) -> Result<(), String> {
        if self.plugin_ref(owner).is_none() {
            return Err("The device is not a plugin.".into());
        }
        let base = self.plugin_params(owner).unwrap_or_default().to_vec();
        let state = self.plugins.restart(owner, &base);
        if let (Some(state), Some(plugin)) = (state, self.plugin_ref_mut(owner)) {
            plugin.state = Some(state);
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Start the plugin of `owner` again with the default values of its
    /// parameters and without its saved state. Use this when the last values
    /// crash the plugin again. This is an undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if `owner` has no plugin.
    pub fn restart_plugin_defaults(&mut self, owner: Owner) -> Result<(), String> {
        let Some(plugin) = self.plugin_ref(owner) else {
            return Err("The device is not a plugin.".into());
        };
        let defaults: Vec<f32> = plugin.params.iter().map(|p| p.default).collect();
        self.checkpoint("Restart plugin with default values", None);
        // The old instance and its state go: the new one starts from the defaults.
        self.plugins.retire(owner);
        if let Some(plugin) = self.plugin_ref_mut(owner) {
            plugin.state = None;
        }
        if let Some(params) = self.plugin_params_mut(owner) {
            *params = defaults;
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Open the window of the plugin of `owner`.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin does not run or has no window.
    pub fn open_plugin_window(&mut self, owner: Owner) -> Result<(), String> {
        let title = match owner {
            Owner::Device(id) => self.project.device(id).map(|d| d.name().to_owned()),
            Owner::Chain(id) => self.project.chain_instrument(id).map(|i| i.name()),
            Owner::Instrument(track) => self
                .project
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .map(|i| i.name().to_owned()),
        }
        .unwrap_or_default();
        self.plugins
            .open_window(owner, &title)
            .map_err(|e| format!("Cannot open the window of {title}: {e}."))
    }

    /// Save the state of each running plugin into the project, with the
    /// parameter values of the project: a value that only automation, a clip
    /// envelope or a modulator moved does not go into the project.
    ///
    /// Call this before a save, an autosave, an export, an engine restart and an
    /// edit that removes or copies a plugin (for undo and for the copy).
    pub(crate) fn store_plugin_states(&mut self) {
        // An edit in a plugin window can wait in the queue: it is a value of the project.
        self.take_plugin_changes();
        for owner in self.plugin_owners() {
            let Some(state) = self.base_plugin_state(owner) else {
                continue;
            };
            // The same state is not a change of the project.
            if self
                .plugin_ref(owner)
                .is_some_and(|plugin| plugin.state.as_deref() != Some(&state[..]))
                && let Some(plugin) = self.plugin_ref_mut(owner)
            {
                plugin.state = Some(state);
            }
        }
    }

    /// Give the state of the running plugin of `owner` with the parameter
    /// values of the project (see [`sounder_plugin::PluginHost::base_state`]).
    pub(super) fn base_plugin_state(&mut self, owner: Owner) -> Option<Vec<u8>> {
        let base = self.plugin_params(owner)?.to_vec();
        self.plugins.base_state(owner, &base)
    }

    /// Put the parameter changes that the plugins made, for example in their
    /// windows, into the project.
    fn take_plugin_changes(&mut self) {
        for change in self.plugins.take_changes() {
            self.keep_plugin_change(change);
        }
    }

    /// Put one parameter change of a plugin into the project.
    fn keep_plugin_change(&mut self, OwnerChange { owner, change }: OwnerChange) {
        if let Some(value) = self
            .plugin_params_mut(owner)
            .and_then(|values| values.get_mut(change.index))
        {
            // The plugin has the value already: only the project changes.
            *value = change.value;
        }
    }

    /// The owners of all plugins in the project.
    fn plugin_owners(&self) -> Vec<Owner> {
        let mut owners: Vec<Owner> = self
            .project
            .plugin_device_ids()
            .into_iter()
            .map(Owner::Device)
            .collect();
        owners.extend(
            self.project
                .tracks()
                .iter()
                .filter(|t| t.instrument.as_ref().is_some_and(|i| i.plugin.is_some()))
                .map(|t| Owner::Instrument(t.id)),
        );
        owners.extend(
            self.project
                .chain_plugin_ids()
                .into_iter()
                .map(Owner::Chain),
        );
        owners
    }

    /// Free the plugin instances that the project does not use. Call this
    /// after old render graphs are freed.
    pub(crate) fn collect_plugins(&mut self) {
        let owners = self.plugin_owners();
        self.plugins.collect(&owners);
    }

    /// Do the plugin work of [`Controller::tick`]: the scan result, the plugin
    /// callbacks, the parameter changes from plugin windows and restarts.
    pub(crate) fn handle_plugins(&mut self) {
        let mut finished = None;
        if let Some(rx) = &self.plugin_scan.running {
            for message in rx.try_iter() {
                match message {
                    ScanMessage::Progress(state) => self.plugin_scan.progress = Some(state),
                    ScanMessage::Done(catalog) => finished = Some(catalog),
                }
            }
        }
        if let Some(catalog) = finished {
            self.plugin_scan.running = None;
            self.plugin_scan.progress = None;
            let text = format!(
                "Plugin scan: {} plugins, {} files with errors.",
                catalog.plugins().len(),
                catalog.errors().len()
            );
            for error in catalog.errors() {
                tracing::warn!(path = %error.path.display(), error = error.message, "Plugin scan");
            }
            let retry = self.plugins.has_missing();
            self.plugins.set_scan_running(false);
            self.plugins.set_catalog(catalog);
            self.notice(NoticeKind::Log, text);
            if retry {
                self.rebuild_graph();
            }
        }

        let (changes, mut restarts) = self.plugins.poll();
        for change in changes {
            self.keep_plugin_change(change);
        }
        for (owner, params) in self.plugins.take_param_updates() {
            let place = match owner {
                Owner::Device(id) => self
                    .project
                    .device_mut(id)
                    .and_then(|d| d.plugin.as_mut().map(|p| (p, &mut d.params))),
                Owner::Chain(id) => self
                    .project
                    .chain_instrument_mut(id)
                    .and_then(|i| i.plugin.as_mut().map(|p| (p, &mut i.params))),
                Owner::Instrument(track) => self
                    .project
                    .track_mut(track)
                    .and_then(|t| t.instrument.as_mut())
                    .and_then(|i| i.plugin.as_mut().map(|p| (p, &mut i.params))),
            };
            // The IDs of the saved list stay in their places. A new version of
            // the plugin can add parameters at the end: they get their default
            // values, and the instance starts again to know their IDs.
            if let Some((plugin, values)) = place {
                let added = params.len() > plugin.params.len();
                for param in params.iter().skip(values.len()) {
                    values.push(param.default.clamp(param.min, param.max));
                }
                plugin.params = params;
                if added {
                    restarts.push(owner);
                }
            }
        }
        if !restarts.is_empty() {
            self.store_plugin_states();
            for owner in restarts {
                self.plugins.retire(owner);
            }
            // New instances start with the project values: send the automation again.
            self.synced_automation.clear();
            self.rebuild_graph();
        }
        self.sync_automated_plugins();
        for message in self.plugins.take_messages() {
            self.notice(NoticeKind::Error, message);
        }
    }

    /// Give the VST3 controllers the plugin values that the arrangement
    /// automation sets now, so the controller state follows the processor.
    /// Only changed values go to the plugin host.
    fn sync_automated_plugins(&mut self) {
        let mut owners: Vec<AutomationOwner> = self
            .project
            .tracks()
            .iter()
            .map(|t| AutomationOwner::Track(t.id))
            .collect();
        owners.extend(
            self.project
                .returns()
                .iter()
                .map(|r| AutomationOwner::Return(r.id)),
        );
        owners.push(AutomationOwner::Master);
        let mut values = Vec::new();
        for owner in owners {
            let Some(lanes) = self.project.lanes(owner) else {
                continue;
            };
            for lane in lanes {
                let plugin = match (lane.target, owner) {
                    (AutomationTarget::Device(id, index), _) => (Owner::Device(id), index),
                    (AutomationTarget::Instrument(index), AutomationOwner::Track(track)) => {
                        (Owner::Instrument(track), index)
                    }
                    _ => continue,
                };
                if self.plugin_ref(plugin.0).is_some()
                    && let Some(value) = self.automated_value(owner, lane.target)
                {
                    values.push((plugin, value));
                }
            }
        }
        for ((owner, index), value) in values {
            if self.synced_automation.insert((owner, index), value) != Some(value) {
                self.plugins.sync_param(owner, index, value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use sounder_engine::PluginProvider;
    use sounder_model::{InstrumentKind, InstrumentModel, TrackId};
    use sounder_plugin::PluginHost;

    use super::*;

    /// The five Sounder synths: ID and name.
    const SYNTHS: [(&str, &str); 5] = [
        (sounder_sketch::ID, "Sketch"),
        (sounder_mono::ID, "Mono"),
        (sounder_supernova::ID, "Supernova"),
        (sounder_fm6::ID, "FM6"),
        (sounder_workstation::ID, "Workstation"),
    ];

    #[test]
    fn the_start_takes_the_cache_and_the_scan_runs_in_the_background() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::Instant;

        // P-2: a scan that takes 1 s for each file does not hold the start.
        register_builtin_synths();
        let dir =
            std::env::temp_dir().join(format!("sounder-test-start-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let plugins = dir.join("plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        for name in ["a.clap", "b.clap"] {
            std::fs::write(plugins.join(name), "x").unwrap();
        }
        let program = dir.join("slow-scan.sh");
        std::fs::write(
            &program,
            "#!/bin/sh\nsleep 1\necho 'Err(\"not a plugin\")'\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cache = dir.join("cache");
        let importer = crate::importer::Importer::new(cache.clone(), 60.0).unwrap();
        let mut controller = Controller::new(
            sounder_io::audio::OutputRequest::default(),
            importer,
            Some(cache.clone()),
        );
        controller.set_plugin_scan_source(
            vec![plugins],
            Scanner::Isolated {
                program,
                timeout: Duration::from_secs(10),
            },
        );

        let started = Instant::now();
        controller.start_with_plugin_cache();
        let ready = started.elapsed();
        assert!(ready < Duration::from_millis(100), "ready after {ready:?}");
        assert!(controller.plugin_scan_running());
        // The Sounder synths need no scan.
        assert!(controller.plugin_catalog().find(sounder_mono::ID).is_some());

        let mut total = None;
        while controller.plugin_scan_running() && started.elapsed() < Duration::from_secs(20) {
            controller.handle_plugins();
            total = controller.plugin_scan_progress().map(|p| p.total).or(total);
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!controller.plugin_scan_running());
        assert_eq!(total, Some(2));
        assert_eq!(controller.plugin_catalog().errors().len(), 2);
        assert!(
            controller
                .take_notices()
                .iter()
                .any(|n| n.text.starts_with("Plugin scan:"))
        );
        // The next start finds the result in the cache.
        let cached = catalog::cached(Some(&scan_cache_file(&cache)));
        assert_eq!(cached.errors().len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn builtin_synths_are_in_the_catalog_and_play_without_plugin_files() {
        register_builtin_synths();
        let empty =
            std::env::temp_dir().join(format!("sounder-test-no-plugins-{}", std::process::id()));
        let catalog = catalog::scan(&[empty], &Scanner::InProcess, None, false);
        let mut host = PluginHost::new(catalog);
        for (index, (id, name)) in SYNTHS.into_iter().enumerate() {
            let info = host
                .catalog()
                .find(id)
                .expect("the synth is in the catalog");
            assert_eq!(info.name, name);
            assert!(info.is_instrument());
            assert!(builtin::is_builtin(&info.path), "{}", info.path.display());
            let (plugin, params) = host.describe(id).expect("the synth describes itself");
            let model = InstrumentModel {
                kind: InstrumentKind::Plugin,
                params,
                samples: Vec::new(),
                plugin: Some(plugin),
                rack: None,
                pad_chains: Vec::new(),
                zones: Vec::new(),
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: None,
            };
            let mut synth = host.instrument(TrackId(index as u32 + 1), &model, 48_000);
            // P-1: the Sounder synths are part of the program, so the workers can run them.
            assert!(!synth.needs_audio_thread(), "{name}");
            synth.note_on(60, 110);
            let peak = (0..24_000).fold(0.0_f32, |peak, _| {
                let (left, right) = synth.next_frame();
                peak.max(left.abs()).max(right.abs())
            });
            assert!(peak > 0.01, "{name} peak {peak}");
        }
    }

    #[test]
    fn rack_chain_plays_a_plugin_and_a_copy_gets_its_own_instance() {
        use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
        use sounder_model::{ChainInstrument, DeviceId, RackOwner};

        register_builtin_synths();
        let empty =
            std::env::temp_dir().join(format!("sounder-test-chain-plugin-{}", std::process::id()));
        let mut host = PluginHost::new(catalog::scan(
            std::slice::from_ref(&empty),
            &Scanner::InProcess,
            None,
            false,
        ));
        let (plugin, params) = host.describe(sounder_mono::ID).unwrap();
        let chain = ChainInstrument {
            kind: InstrumentKind::Plugin,
            params,
            plugin: Some(plugin),
            id: Some(DeviceId(900)),
            sample: None,
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
        };
        let mut synth = host.chain_instrument(DeviceId(900), &chain, 48_000);
        synth.note_on(48, 110);
        let peak = (0..24_000).fold(0.0_f32, |peak, _| peak.max(synth.next_frame().0.abs()));
        assert!(peak > 0.01, "peak {peak}");

        let mut controller = offline_controller();
        controller
            .plugins
            .set_catalog(catalog::scan(&[empty], &Scanner::InProcess, None, false));
        let rack = InstrumentChoice::Builtin(InstrumentKind::Rack);
        let track = controller
            .add_track(NewTrack::Midi(Some(rack)), None)
            .unwrap();
        let owner = RackOwner::Instrument(track);
        if controller.project.rack(owner).unwrap().chains.is_empty() {
            controller.add_rack_chain(owner).unwrap();
        }
        controller
            .set_chain_plugin(track, 0, sounder_mono::ID)
            .unwrap();
        let chain_id = |c: &Controller, track| {
            c.project.rack(RackOwner::Instrument(track)).unwrap().chains[0]
                .instrument
                .as_ref()
                .and_then(|i| i.id)
                .unwrap()
        };
        let id = chain_id(&controller, track);
        assert_eq!(
            controller.project.chain_instrument_place(id),
            Some((track, 0))
        );
        assert!(controller.plugin_ref(Owner::Chain(id)).is_some());
        assert!(controller.plugin_owners().contains(&Owner::Chain(id)));
        controller.set_chain_plugin_param(id, 0, 0.5).unwrap();
        let copy = controller.project.duplicate_track(track).unwrap();
        assert_ne!(chain_id(&controller, copy), id);
        controller.undo().unwrap();
        controller.undo().unwrap();
        assert!(controller.project.chain_instrument(id).is_none());
    }

    #[test]
    fn restart_with_defaults_clears_the_state_and_the_values() {
        use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

        register_builtin_synths();
        let empty =
            std::env::temp_dir().join(format!("sounder-test-defaults-{}", std::process::id()));
        let mut controller = offline_controller();
        controller
            .plugins
            .set_catalog(catalog::scan(&[empty], &Scanner::InProcess, None, false));
        let choice = InstrumentChoice::Plugin(sounder_mono::ID.into());
        let track = controller
            .add_track(NewTrack::Midi(Some(choice)), None)
            .unwrap();
        let owner = Owner::Instrument(track);
        let defaults: Vec<f32> = controller
            .plugin_ref(owner)
            .unwrap()
            .params
            .iter()
            .map(|p| p.default)
            .collect();
        let changed = {
            let params = controller.plugin_params_mut(owner).unwrap();
            params[0] = if params[0] == defaults[0] {
                0.25
            } else {
                defaults[0]
            };
            params.clone()
        };
        controller.plugin_ref_mut(owner).unwrap().state = Some(vec![1, 2, 3]);

        controller.restart_plugin_defaults(owner).unwrap();
        assert_eq!(controller.plugin_ref(owner).unwrap().state, None);
        assert_eq!(controller.plugin_params_mut(owner).unwrap(), &defaults);
        controller.undo().unwrap();
        assert_eq!(controller.plugin_params_mut(owner).unwrap(), &changed);
        assert!(
            controller
                .restart_plugin_defaults(Owner::Instrument(TrackId(999)))
                .is_err()
        );
    }

    /// A project from an older Sounder has fewer parameters of a synth: a
    /// new version adds parameters at the end (the inserts of Supernova).
    #[test]
    fn a_saved_plugin_gets_the_new_parameters_of_its_version() {
        use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

        register_builtin_synths();
        let empty =
            std::env::temp_dir().join(format!("sounder-test-new-params-{}", std::process::id()));
        let mut controller = offline_controller();
        controller
            .plugins
            .set_catalog(catalog::scan(&[empty], &Scanner::InProcess, None, false));
        let choice = InstrumentChoice::Plugin(sounder_supernova::ID.into());
        let track = controller
            .add_track(NewTrack::Midi(Some(choice)), None)
            .unwrap();
        let owner = Owner::Instrument(track);
        let full = controller.plugin_ref(owner).unwrap().params.len();
        let old = full - 12;
        controller
            .plugin_ref_mut(owner)
            .unwrap()
            .params
            .truncate(old);
        controller.plugin_params_mut(owner).unwrap().truncate(old);
        controller.plugins.retire(owner);
        // The offline controller has no engine: compile a graph to start the instance.
        drop(controller.compile_graph(48_000));
        controller.handle_plugins();
        let plugin = controller.plugin_ref(owner).unwrap();
        assert_eq!(plugin.params.len(), full);
        assert_eq!(plugin.params[old].name, "Insert 1 type");
        assert_eq!(controller.plugin_params_mut(owner).unwrap().len(), full);
    }

    #[test]
    fn automated_plugin_values_are_sent_once_for_each_change() {
        use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

        register_builtin_synths();
        let empty = std::env::temp_dir().join(format!("sounder-test-sync-{}", std::process::id()));
        let mut controller = offline_controller();
        controller
            .plugins
            .set_catalog(catalog::scan(&[empty], &Scanner::InProcess, None, false));
        let choice = InstrumentChoice::Plugin(sounder_mono::ID.into());
        let track = controller
            .add_track(NewTrack::Midi(Some(choice)), None)
            .unwrap();
        let owner = Owner::Instrument(track);
        let param = &controller.plugin_ref(owner).unwrap().params[0];
        let (low, high) = (param.min, param.max);
        controller
            .draw_automation(
                AutomationOwner::Track(track),
                AutomationTarget::Instrument(0),
                &[(0.0, low), (960.0, high)],
                false,
            )
            .unwrap();
        controller.sync_automated_plugins();
        assert_eq!(controller.synced_automation.get(&(owner, 0)), Some(&low));
        controller.settings.position = 960.0;
        controller.sync_automated_plugins();
        assert_eq!(controller.synced_automation.get(&(owner, 0)), Some(&high));
    }
}
