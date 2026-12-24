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
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use sounder_engine::{ChannelTarget, Command};
use sounder_model::{AutomationOwner, AutomationTarget, DeviceId, PluginFormat};
use sounder_plugin::catalog::{self, FolderReport, ScanRequest, ScanResult, Scanner};
use sounder_plugin::folders::{
    FolderState, MAX_ENTRIES, PluginFolders, SearchFolder, StandardFolders, VST2_EXTENSION,
};
use sounder_plugin::{
    BuiltinPlugin, Catalog, Desktop, Owner, OwnerChange, ParamEdit, PluginStatus, PumpResult,
    builtin,
};
use sounder_synths::SynthEntry;

use super::{Controller, NoticeKind};

/// The longest time for the scan of one plugin file.
const SCAN_TIMEOUT: Duration = Duration::from_secs(10);

/// The name of the scan cache file in the cache folder.
const SCAN_CACHE_NAME: &str = "clap-scan.ron";

/// The longest time from the insert of a plugin to its window.
const NEW_WINDOW_WAIT: Duration = Duration::from_secs(10);

/// The label of the undo step of an edit in a plugin window.
const PLUGIN_EDIT: &str = "Plugin parameter";

/// The scan settings and the scan in progress.
pub(crate) struct PluginScan {
    /// The folder of the scan cache, or `None` for no cache.
    cache_dir: Option<PathBuf>,
    running: Option<RunningScan>,
    /// The file that the running scan reads now.
    progress: Option<ScanState>,
    /// The folder lists of the settings.
    folders: PluginFolders,
    /// The folders that Sounder searches without a setting.
    standard: StandardFolders,
    /// The reports of the last scan, one for each folder.
    reports: Vec<FolderReport>,
    /// The scanner of a test, or `None` for a child process of this program.
    scanner: Option<Scanner>,
}

/// A scan in its worker thread.
struct RunningScan {
    messages: Receiver<ScanMessage>,
    /// The files that this scan reads again.
    rescan: Rescan,
    /// Stops the scan. The folder lists changed then, and a new scan starts after it.
    cancel: Arc<AtomicBool>,
}

impl PluginScan {
    pub(crate) fn new(cache_dir: Option<PathBuf>) -> Self {
        Self {
            cache_dir,
            running: None,
            progress: None,
            folders: PluginFolders::default(),
            standard: StandardFolders::of_system(),
            reports: Vec::new(),
            scanner: None,
        }
    }

    /// Give the scan cache file, or `None` for no cache.
    fn cache_file(&self) -> Option<PathBuf> {
        self.cache_dir.as_deref().map(scan_cache_file)
    }

    /// Give the folders to search.
    fn search_list(&self) -> Vec<SearchFolder> {
        self.folders.search_list(&self.standard)
    }

    /// Give the scanner, or `None` if the program path is unknown.
    fn scanner(&self) -> Option<Scanner> {
        self.scanner.clone().or_else(isolated_scanner)
    }
}

/// One line of a folder list in the settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderLine {
    /// The folder.
    pub path: PathBuf,
    /// Tells if Sounder searches the folder without a setting.
    pub standard: bool,
    /// Tells if the search uses the folder. Only a standard folder can be off.
    pub on: bool,
    /// What the last scan found, or `None` before the first scan of the folder.
    pub report: Option<FolderReport>,
    /// The number of plugin files that only the list of the other format loads,
    /// or 0 if the folder is in that list too.
    pub other: usize,
}

impl FolderLine {
    /// Give the short state of the folder: the number of its plugins.
    pub fn state_text(&self) -> String {
        if !self.on {
            return "off".into();
        }
        let Some(report) = &self.report else {
            return "not searched yet".into();
        };
        if report.state == FolderState::Missing {
            return "no folder".into();
        }
        let mut text = count_text(report.plugins, "plugin");
        if report.failed > 0 {
            text += &format!(", {} failed", report.failed);
        }
        text
    }

    /// Give the texts of the problems of the folder: a missing or a closed
    /// folder and files that this list does not load. A standard folder that
    /// does not exist is normal.
    pub fn warnings(&self) -> Vec<String> {
        let Some(report) = &self.report else {
            return Vec::new();
        };
        let mut texts = Vec::new();
        match &report.state {
            FolderState::Missing if !self.standard => {
                texts.push("The folder does not exist.".into());
            }
            FolderState::Unreadable(error) => {
                texts.push(format!("Sounder cannot read the folder: {error}."));
            }
            FolderState::TooLarge => texts.push(format!(
                "The folder has more than {MAX_ENTRIES} files. The search stopped there. \
                 Select the folder of the plugins."
            )),
            FolderState::Ok if !self.standard && report.files == 0 => {
                texts.push(format!(
                    "No {} files in this folder.",
                    report.folder.format.label()
                ));
            }
            FolderState::Missing | FolderState::Ok => {}
        }
        if self.other > 0 {
            let other = other_format(report.folder.format).label();
            texts.push(format!(
                "{} in this folder. {other} files load only from the {other} folders.",
                count_text(self.other, &format!("{other} file")),
            ));
        }
        if report.duplicates > 0 {
            texts.push(format!(
                "{} not used: another file has the same plugin, or it is built in.",
                count_text(report.duplicates, "plugin"),
            ));
        }
        if report.vst2 > 0 {
            texts.push(format!(
                "{} (VST2 plugins or libraries): Sounder loads VST3 and CLAP, not VST2.",
                count_text(report.vst2, &format!(".{VST2_EXTENSION} file")),
            ));
        }
        texts
    }
}

/// Give `count` and `word`, with an "s" for the plural.
fn count_text(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// Give the format of the other folder list.
pub fn other_format(format: PluginFormat) -> PluginFormat {
    match format {
        PluginFormat::Clap => PluginFormat::Vst3,
        PluginFormat::Vst3 => PluginFormat::Clap,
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
    /// The scan ended. `None`: it was cancelled.
    Done(Option<ScanResult>),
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

impl Rescan {
    /// Tell if the scan reads the file `path` again.
    fn reads(&self, path: &std::path::Path) -> bool {
        match self {
            Rescan::Changed => false,
            Rescan::All => true,
            Rescan::File(file) => file == path,
        }
    }
}

/// Scan the plugin folders of the settings for a run without a controller.
/// Each file loads in a child process of this program.
///
/// `cache` is the scan cache file.
pub fn scan_catalog(folders: &PluginFolders, cache: Option<&std::path::Path>) -> Catalog {
    let list = folders.search_list(&StandardFolders::of_system());
    isolated_scanner()
        .and_then(|scanner| run_scan(&list, &scanner, cache, &Rescan::Changed))
        .map(|result| result.catalog)
        .unwrap_or_default()
}

/// Give a scanner that reads each file in a child process of this program, or
/// `None` if the program path is unknown.
fn isolated_scanner() -> Option<Scanner> {
    match std::env::current_exe() {
        Ok(program) => Some(Scanner::Isolated {
            program,
            timeout: SCAN_TIMEOUT,
        }),
        Err(error) => {
            tracing::warn!(%error, "The program path is unknown: no plugin scan");
            None
        }
    }
}

/// Scan `folders` in this thread and wait for the result.
fn run_scan(
    folders: &[SearchFolder],
    scanner: &Scanner,
    cache: Option<&std::path::Path>,
    rescan: &Rescan,
) -> Option<ScanResult> {
    let request = ScanRequest {
        folders,
        scanner,
        cache,
        rescan: &|path| rescan.reads(path),
        cancel: &AtomicBool::new(false),
    };
    catalog::scan_with(&request, &mut |_| {})
}

/// Register the Sounder synths as built-in plugins.
///
/// Call it one time at the start of each Sounder process, also of a plugin
/// child process. The plugin path of a synth is `plugins/<Name>.clap` in the
/// folder of [`crate::program_folder::find`]: no file must be there, but the
/// Workstation finds its samples next to this path in the package
/// (`plugins/Workstation.samples`), else in the source tree.
pub fn register_builtin_synths() {
    let folder = crate::program_folder::find("plugins", std::path::Path::is_dir)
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
        let Some(scanner) = self.plugin_scan.scanner() else {
            return;
        };
        let folders = self.plugin_scan.search_list();
        let cache = self.plugin_scan.cache_file();
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, messages) = mpsc::channel();
        self.plugin_scan.running = Some(RunningScan {
            messages,
            rescan: rescan.clone(),
            cancel: Arc::clone(&cancel),
        });
        thread::spawn(move || {
            let request = ScanRequest {
                folders: &folders,
                scanner: &scanner,
                cache: cache.as_deref(),
                rescan: &|path| rescan.reads(path),
                cancel: &cancel,
            };
            let result = catalog::scan_with(&request, &mut |p| {
                let file = p.path.file_name().map_or_else(
                    || p.path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                // The receiver is gone only when Sounder stops.
                let _ = tx.send(ScanMessage::Progress(ScanState {
                    done: p.done,
                    total: p.total,
                    file,
                }));
            });
            // The receiver is gone only when Sounder stops.
            let _ = tx.send(ScanMessage::Done(result));
        });
        self.plugin_scan.progress = None;
        self.plugins.set_scan_running(true);
    }

    /// Use the folder lists `folders` from the next scan on. `main` calls it
    /// before the first scan.
    pub fn use_plugin_folders(&mut self, folders: PluginFolders) {
        self.plugin_scan.folders = folders;
    }

    /// Change the folder lists and search the folders at once in a worker
    /// thread. A scan that runs stops first and keeps what it read. The cache
    /// gives the files that did not change, so only new files load.
    pub fn set_plugin_folders(&mut self, folders: PluginFolders) {
        if folders == self.plugin_scan.folders {
            return;
        }
        self.plugin_scan.folders = folders;
        match &self.plugin_scan.running {
            // The end of this scan starts the new one (see `poll_plugin_scan`).
            Some(scan) => scan.cancel.store(true, Ordering::Relaxed),
            None => self.start_scan(Rescan::Changed),
        }
    }

    /// Give the lines of the folder list of `format`: the standard folders,
    /// then the folders of the user.
    pub fn plugin_folder_lines(&self, format: PluginFormat) -> Vec<FolderLine> {
        let scan = &self.plugin_scan;
        let folders = scan.folders.of(format);
        let line = |folder: SearchFolder, standard: bool| {
            let on = !standard || !folders.off.contains(&folder.path);
            let report = scan.reports.iter().find(|r| on && r.folder == folder);
            let listed = scan.folders.of(other_format(format));
            let other = match report {
                Some(report) if !listed.own.contains(&folder.path) => report.other,
                _ => 0,
            };
            FolderLine {
                on,
                standard,
                other,
                report: report.cloned(),
                path: folder.path,
            }
        };
        let standard = scan.standard.of(format).iter();
        let own = folders.own.iter();
        standard
            .map(|path| line(SearchFolder::standard(path.clone(), format), true))
            .chain(own.map(|path| line(SearchFolder::own(path.clone(), format), false)))
            .collect()
    }

    /// Take the plugins of the scan cache without a scan, then start a scan
    /// of the changed files in a worker thread (P-2).
    ///
    /// `main` calls this before it opens a project: the window opens at once,
    /// and the plugins of the project that are in the cache run at the first
    /// compile. A plugin that is not in the cache waits as a missing plugin
    /// and loads when the scan ends.
    pub fn start_with_plugin_cache(&mut self) {
        let folders = self.plugin_scan.search_list();
        let catalog = catalog::cached(self.plugin_scan.cache_file().as_deref(), &folders);
        self.plugins.set_catalog(catalog);
        self.rebuild_graph();
        self.start_scan(Rescan::Changed);
    }

    /// Scan `folders` with `scanner` instead of the standard folders and a
    /// child process of this program. For tests.
    #[cfg(test)]
    pub(crate) fn set_plugin_scan_source(&mut self, folders: Vec<PathBuf>, scanner: Scanner) {
        self.plugin_scan.standard = StandardFolders {
            clap: folders,
            vst3: Vec::new(),
        };
        self.plugin_scan.scanner = Some(scanner);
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
        let Some(scanner) = self.plugin_scan.scanner() else {
            return;
        };
        let folders = self.plugin_scan.search_list();
        let cache = self.plugin_scan.cache_file();
        let rescan = if rescan { Rescan::All } else { Rescan::Changed };
        if let Some(result) = run_scan(&folders, &scanner, cache.as_deref(), &rescan) {
            self.use_scan_result(result);
            self.rebuild_graph();
        }
    }

    /// Use the plugins of a finished scan. A plugin of the project whose
    /// folder is not searched any more stops: its state goes into the project
    /// first, and it shows as missing after the next compile. Gives `true` if
    /// the graph must compile again.
    fn use_scan_result(&mut self, result: ScanResult) -> bool {
        let folders = self.plugin_scan.search_list();
        let old = self.plugins.catalog();
        let left = |id: &str| {
            result.catalog.find(id).is_none()
                && old
                    .find(id)
                    .is_some_and(|info| !folders.iter().any(|f| f.covers(&info.path)))
        };
        let gone: Vec<Owner> = self
            .plugin_owners()
            .into_iter()
            .filter(|owner| self.plugin_ref(*owner).is_some_and(|p| left(&p.id)))
            .collect();
        if !gone.is_empty() {
            self.store_plugin_states();
        }
        let retry = self.plugins.has_missing() || !gone.is_empty();
        self.plugins.set_catalog(result.catalog);
        for owner in gone {
            self.plugins.retire(owner);
        }
        self.plugin_scan.reports = result.folders;
        retry
    }

    /// Tell if a plugin scan runs.
    pub fn plugin_scan_running(&self) -> bool {
        self.plugin_scan.running.is_some()
    }

    /// The known plugins.
    pub fn plugin_catalog(&self) -> &Catalog {
        self.plugins.catalog()
    }

    /// The number of times that the known plugins changed.
    pub fn plugin_catalog_revision(&self) -> u64 {
        self.plugins.catalog_revision()
    }

    /// The state of the plugin of `owner`, or `None` if `owner` has no plugin.
    pub fn plugin_status(&self, owner: Owner) -> Option<PluginStatus> {
        self.plugins.status(owner)
    }

    /// Tell if the plugin of `owner` has its own window.
    pub fn plugin_has_window(&self, owner: Owner) -> bool {
        self.plugins.has_window(owner)
    }

    /// Tell if the plugin of `owner` runs and has its own window.
    pub fn plugin_can_open_window(&self, owner: Owner) -> bool {
        self.plugin_has_window(owner)
            && matches!(self.plugin_status(owner), Some(PluginStatus::Running))
    }

    /// Give each plugin of the project with its ID.
    pub fn plugin_list(&self) -> Vec<(Owner, String)> {
        let id = |owner| self.plugin_ref(owner).map(|p| p.id.clone());
        (self.plugin_owners().into_iter())
            .filter_map(|owner| Some((owner, id(owner)?)))
            .collect()
    }

    /// Open the window of the one plugin that is not in `before`, because the
    /// user added it. The window opens when the plugin runs. Two or more new
    /// plugins, for example of a rack, open no window.
    pub fn open_new_plugin_window(&mut self, before: &[(Owner, String)]) {
        let mut new = self.plugin_list();
        new.retain(|plugin| !before.contains(plugin));
        if let [(owner, _)] = new[..] {
            self.new_plugin_window = Some((owner, Instant::now()));
        }
    }

    /// Open the window that [`Self::open_new_plugin_window`] asked for, if its plugin runs now.
    fn open_waiting_window(&mut self) {
        let Some((owner, since)) = self.new_plugin_window else {
            return;
        };
        // The project decides: a removed plugin runs until its graph is gone.
        // A plugin that starts much later would open its window by surprise.
        if self.plugin_ref(owner).is_none() || since.elapsed() > NEW_WINDOW_WAIT {
            self.new_plugin_window = None;
        } else if self.plugin_status(owner) == Some(PluginStatus::Running)
            // The process of a VST3 plugin tells a moment later that it has a window.
            && self.plugin_has_window(owner)
        {
            self.new_plugin_window = None;
            if let Err(error) = self.open_plugin_window(owner) {
                self.notice(NoticeKind::Error, error);
            }
        }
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

    /// Set where the plugin windows open: the window of Sounder calls it at the
    /// start. Without it (console, MCP server, tests) no plugin opens a window.
    pub fn set_plugin_desktop(&mut self, desktop: Option<Desktop>) {
        self.plugins.set_desktop(desktop);
    }

    /// Do the work of the open plugin windows (see
    /// [`sounder_plugin::PluginHost::pump_windows`]).
    pub fn pump_plugin_windows(&mut self) -> PumpResult {
        self.plugins.pump_windows()
    }

    /// Tell if the window of the plugin of `owner` is open.
    pub fn plugin_window_open(&self, owner: Owner) -> bool {
        self.plugins.window_open(owner)
    }

    /// Close the window of the plugin of `owner`.
    pub fn close_plugin_window(&mut self, owner: Owner) {
        self.plugins.close_window(owner);
    }

    /// Close the windows of the plugins that are not in the project any more.
    pub(crate) fn close_unused_plugin_windows(&mut self) {
        if self.plugins.has_open_windows() {
            let owners = self.plugin_owners();
            self.plugins.close_unused_windows(&owners);
        }
    }

    /// Give the title of the window of the plugin of `owner`: the channel and
    /// the plugin.
    fn plugin_window_title(&self, owner: Owner) -> String {
        let project = &self.project;
        let (channel, name) = match owner {
            Owner::Device(id) => (
                project.device_channel(id),
                project.device(id).map(|d| d.name().into_owned()),
            ),
            Owner::Chain(id) => (
                project
                    .chain_instrument_place(id)
                    .map(|(track, _)| ChannelTarget::Track(track)),
                project.chain_instrument(id).map(|i| i.name()),
            ),
            Owner::Instrument(track) => (
                Some(ChannelTarget::Track(track)),
                project
                    .track(track)
                    .and_then(|t| t.instrument.as_ref())
                    .map(|i| i.name().to_owned()),
            ),
        };
        let name = name.unwrap_or_default();
        match channel {
            Some(channel) => format!("{} · {name}", project.channel_label(channel)),
            None => name,
        }
    }

    /// Open the window of the plugin of `owner`, or bring it to the front.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin does not run or has no window.
    pub fn open_plugin_window(&mut self, owner: Owner) -> Result<(), String> {
        let title = self.plugin_window_title(owner);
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
    ///
    /// A change of a person (a held control, or any change while the window of
    /// the plugin is open) is an undo step and can write automation. One drag
    /// is one step. A change that the plugin makes alone only keeps the value.
    fn keep_plugin_change(&mut self, OwnerChange { owner, change }: OwnerChange) {
        let key = (owner, change.index);
        let value = match change.edit {
            ParamEdit::Begin => {
                self.plugin_edits.insert(key, false);
                return;
            }
            ParamEdit::End => {
                self.plugin_edits.remove(&key);
                return;
            }
            ParamEdit::Value(value) => value,
        };
        let old = self
            .plugin_params(owner)
            .and_then(|values| values.get(change.index).copied());
        if old.is_none_or(|old| old == value) {
            return;
        }
        let held = self.plugin_edits.get(&key).copied();
        // A change in the window of a plugin that a person tries is a part of the try.
        let tried = self.is_tried_plugin(owner);
        let by_person = !tried && (held.is_some() || self.plugins.window_open(owner));
        match held.filter(|_| !tried) {
            // The drag has its step already, also after a long pause.
            Some(true) => self.project.touch(),
            Some(false) => {
                self.checkpoint(PLUGIN_EDIT, None);
                self.plugin_edits.insert(key, true);
            }
            // A plugin without press and release, or a preset in its window:
            // changes that follow each other are one step.
            None if by_person => self.checkpoint(PLUGIN_EDIT, Some(&format!("plugin {owner:?}"))),
            None => {}
        }
        if let Some(stored) = self
            .plugin_params_mut(owner)
            .and_then(|values| values.get_mut(change.index))
        {
            *stored = value;
        }
        // The plugin has the value already: only the engine notes it.
        let (note, touched) = match owner {
            Owner::Device(id) => (
                Some(Command::NoteDeviceParam(id, change.index, value)),
                self.project
                    .device_channel(id)
                    .map(|channel| (channel, AutomationTarget::Device(id, change.index))),
            ),
            Owner::Instrument(track) => (
                Some(Command::NoteInstrumentParam(track, change.index, value)),
                Some((
                    ChannelTarget::Track(track),
                    AutomationTarget::Instrument(change.index),
                )),
            ),
            // A chain instrument has no automation lane and no command.
            Owner::Chain(_) => (None, None),
        };
        if let Some(note) = note {
            self.send(note);
        }
        if by_person && let Some((channel, target)) = touched {
            self.touch_parameter(channel, target, value);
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

    /// Take the messages of the running scan. A scan that ends gives the new
    /// catalog, or starts again if the folder lists changed meanwhile.
    fn poll_plugin_scan(&mut self) {
        let Some(scan) = &self.plugin_scan.running else {
            return;
        };
        let mut finished = None;
        for message in scan.messages.try_iter() {
            match message {
                ScanMessage::Progress(state) => self.plugin_scan.progress = Some(state),
                ScanMessage::Done(result) => finished = Some(result),
            }
        }
        let Some(result) = finished else {
            return;
        };
        let again = (scan.cancel.load(Ordering::Relaxed)).then(|| scan.rescan.clone());
        self.plugin_scan.running = None;
        self.plugin_scan.progress = None;
        if let Some(rescan) = again {
            self.start_scan(rescan);
            return;
        }
        self.plugins.set_scan_running(false);
        let Some(result) = result else {
            return;
        };
        let text = format!(
            "Plugin scan: {} plugins, {} files with errors.",
            result.catalog.plugins().len(),
            result.catalog.errors().len()
        );
        for error in result.catalog.errors() {
            tracing::warn!(path = %error.path.display(), error = error.message, "Plugin scan");
        }
        self.notice(NoticeKind::Log, text);
        if self.use_scan_result(result) {
            self.rebuild_graph();
        }
    }

    /// Do the plugin work of [`Controller::tick`]: the scan result, the plugin
    /// callbacks, the parameter changes from plugin windows and restarts.
    pub(crate) fn handle_plugins(&mut self) {
        self.poll_plugin_scan();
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
        self.open_waiting_window();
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
#[cfg(target_os = "linux")]
mod window_tests;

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

    #[cfg(unix)]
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
        let folders = controller.plugin_scan.search_list();
        let cached = catalog::cached(Some(&scan_cache_file(&cache)), &folders);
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
