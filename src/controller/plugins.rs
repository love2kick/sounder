//! External plugins (CLAP): the scan, plugin devices and plugin instruments,
//! plugin windows and the plugin callbacks.
//!
//! The scan runs in a worker thread, and each plugin file loads in a child
//! process during the scan (see `sounder_plugin::catalog`). Thus a plugin that
//! crashes at load time does not stop Sounder.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use sounder_engine::ChannelTarget;
use sounder_plugin::catalog::{self, Scanner};
use sounder_plugin::{Catalog, Owner, PluginStatus};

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
}

impl PluginScan {
    pub(crate) fn new(cache_dir: Option<PathBuf>) -> Self {
        Self {
            cache_dir,
            running: None,
            progress: None,
        }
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
    scan_catalog_with(cache, &rescan, &mut |_| {})
}

/// Scan like [`scan_catalog`], with the files of `rescan` and a `progress` callback.
fn scan_catalog_with(
    cache: Option<&std::path::Path>,
    rescan: &Rescan,
    progress: &mut dyn FnMut(catalog::ScanProgress<'_>),
) -> Catalog {
    let scanner = match std::env::current_exe() {
        Ok(program) => Scanner::Isolated {
            program,
            timeout: SCAN_TIMEOUT,
        },
        Err(error) => {
            tracing::warn!(%error, "The program path is unknown: no plugin scan");
            return Catalog::default();
        }
    };
    let mut folders = catalog::standard_folders();
    folders.extend(bundled_folder());
    let again = |path: &std::path::Path| match rescan {
        Rescan::Changed => false,
        Rescan::All => true,
        Rescan::File(file) => file == path,
    };
    catalog::scan_with(&folders, &scanner, cache, &again, progress)
}

/// Give the folder of the plugins that come with Sounder: `plugins` next to
/// the program. `scripts/build-plugins.sh` fills it in the build folder, and
/// the package has it next to the program.
fn bundled_folder() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    Some(program.parent()?.join("plugins"))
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
        let cache = self
            .plugin_scan
            .cache_dir
            .as_ref()
            .map(|dir| dir.join(SCAN_CACHE_NAME));
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let progress_tx = tx.clone();
            let catalog = scan_catalog_with(cache.as_deref(), &rescan, &mut |p| {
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
    }

    /// The progress of the running plugin scan, or `None` if no scan runs or
    /// the scan has not found the files yet.
    pub fn plugin_scan_progress(&self) -> Option<&ScanState> {
        self.plugin_scan.progress.as_ref()
    }

    /// Scan the plugin folders now and wait for the result.
    ///
    /// `main` calls this before it opens a project, so the plugins of the
    /// project are known at the first compile. `rescan` ignores the scan cache.
    pub fn scan_plugins_now(&mut self, rescan: bool) {
        let cache = self
            .plugin_scan
            .cache_dir
            .as_ref()
            .map(|dir| dir.join(SCAN_CACHE_NAME));
        let catalog = scan_catalog(cache.as_deref(), rescan);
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
        let state = self.plugins.restart(owner);
        if let (Some(state), Some(plugin)) = (state, self.plugin_ref_mut(owner)) {
            plugin.state = Some(state);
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

    /// Save the current state of each running plugin into the project.
    ///
    /// Call this before a save, an autosave, an export, an engine restart and an
    /// edit that removes or copies a plugin (for undo and for the copy).
    pub(crate) fn store_plugin_states(&mut self) {
        let (mut devices, mut instruments) = self.project.plugin_models_mut();
        self.plugins.store_states(&mut devices, &mut instruments);
    }

    /// The owners of all plugins in the project.
    fn plugin_owners(&self) -> Vec<Owner> {
        let mut owners = Vec::new();
        let chains = self
            .project
            .tracks()
            .iter()
            .map(|t| t.devices.as_slice())
            .chain(self.project.returns().iter().map(|r| r.devices.as_slice()))
            .chain(self.project.devices(ChannelTarget::Master));
        for chain in chains {
            owners.extend(
                chain
                    .iter()
                    .filter(|d| d.plugin.is_some())
                    .map(|d| Owner::Device(d.id)),
            );
        }
        owners.extend(
            self.project
                .tracks()
                .iter()
                .filter(|t| t.instrument.as_ref().is_some_and(|i| i.plugin.is_some()))
                .map(|t| Owner::Instrument(t.id)),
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
            self.plugins.set_catalog(catalog);
            self.notice(NoticeKind::Info, text);
            if retry {
                self.rebuild_graph();
            }
        }

        let (changes, restarts) = self.plugins.poll();
        for change in changes {
            let values = match change.owner {
                Owner::Device(id) => self.project.device_mut(id).map(|d| &mut d.params),
                Owner::Instrument(track) => self
                    .project
                    .track_mut(track)
                    .and_then(|t| t.instrument.as_mut())
                    .map(|i| &mut i.params),
            };
            if let Some(value) = values.and_then(|v| v.get_mut(change.change.index)) {
                // The plugin has the value already: only the project changes.
                *value = change.change.value;
            }
        }
        for (owner, params) in self.plugins.take_param_updates() {
            let plugin = match owner {
                Owner::Device(id) => self.project.device_mut(id).and_then(|d| d.plugin.as_mut()),
                Owner::Instrument(track) => self
                    .project
                    .track_mut(track)
                    .and_then(|t| t.instrument.as_mut())
                    .and_then(|i| i.plugin.as_mut()),
            };
            // Only the descriptions change (units, sections, step names): the IDs are the same.
            if let Some(plugin) = plugin {
                plugin.params = params;
            }
        }
        if !restarts.is_empty() {
            self.store_plugin_states();
            for owner in restarts {
                self.plugins.retire(owner);
            }
            self.rebuild_graph();
        }
        for message in self.plugins.take_messages() {
            self.notice(NoticeKind::Error, message);
        }
    }
}
