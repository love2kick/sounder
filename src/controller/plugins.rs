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

use sounder_engine::{ChannelTarget, DeviceId, TrackId};
use sounder_model::{InstrumentKind, InstrumentModel};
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
    running: Option<Receiver<Catalog>>,
}

impl PluginScan {
    pub(crate) fn new(cache_dir: Option<PathBuf>) -> Self {
        Self {
            cache_dir,
            running: None,
        }
    }
}

/// Scan the standard plugin folders. Each file loads in a child process of this program.
///
/// `cache` is the scan cache file. `rescan` ignores the cache.
pub fn scan_catalog(cache: Option<&std::path::Path>, rescan: bool) -> Catalog {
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
    catalog::scan(&catalog::standard_folders(), &scanner, cache, rescan)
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
            // The receiver is gone only when Sounder stops.
            let _ = tx.send(scan_catalog(cache.as_deref(), rescan));
        });
        self.plugin_scan.running = Some(rx);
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

    /// Add a plugin effect at the end of the chain of a channel. Give its device ID.
    ///
    /// # Errors
    ///
    /// Gives a message if the channel does not exist or the plugin does not load.
    pub fn add_plugin_device(
        &mut self,
        target: ChannelTarget,
        plugin_id: &str,
    ) -> Result<DeviceId, String> {
        if !self.project.has_channel(target) {
            return Err(format!("No channel {target}."));
        }
        let (plugin, values) = self
            .plugins
            .describe(plugin_id)
            .map_err(|e| e.to_string())?;
        let name = plugin.name.clone();
        self.checkpoint("Add plugin", None);
        let id = self
            .project
            .add_plugin_device(target, plugin, values)
            .ok_or_else(|| format!("No channel {target}."))?;
        self.rebuild_graph();
        self.notice(NoticeKind::Info, format!("Added {name} as {id}."));
        Ok(id)
    }

    /// Add a MIDI track with a plugin instrument. Give the track ID.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin does not load.
    pub fn add_plugin_track(&mut self, plugin_id: &str) -> Result<TrackId, String> {
        let (plugin, values) = self
            .plugins
            .describe(plugin_id)
            .map_err(|e| e.to_string())?;
        let name = plugin.name.clone();
        let instrument = InstrumentModel {
            kind: InstrumentKind::Plugin,
            params: values,
            sample: None,
            plugin: Some(plugin),
        };
        Ok(self.add_instrument_track(&name, instrument))
    }

    /// The state of the plugin of `owner`, or `None` if `owner` has no plugin.
    pub fn plugin_status(&self, owner: Owner) -> Option<PluginStatus> {
        self.plugins.status(owner)
    }

    /// Tell if the plugin of `owner` has its own window.
    pub fn plugin_has_window(&self, owner: Owner) -> bool {
        self.plugins.has_window(owner)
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
    /// Call this before a save, an autosave, an export and an engine restart.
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
        if let Some(rx) = &self.plugin_scan.running
            && let Ok(catalog) = rx.try_recv()
        {
            self.plugin_scan.running = None;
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
