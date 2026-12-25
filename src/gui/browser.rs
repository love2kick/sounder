//! The browser: a side panel with all instruments, effects, plugins, presets,
//! drum kits and samples, with a search field.
//!
//! - A click selects an item. With "Preview" on, a click on a sample or a kit
//!   plays it. A click on a preset of the instrument of the selected track
//!   loads it and plays a short phrase: the note C4 for one beat, or a chord
//!   for a pad.
//! - A search for a tag (for example `bass`) finds the presets with that tag.
//! - A double-click adds the item to the selected track (an effect or a preset
//!   to the channel of the device panel), or replaces the device of a hot-swap.
//! - During the hot-swap of a drum pad or of the Sampler, a sample does not play as a
//!   preview: it takes its place in the song as a try. Enter keeps it, and Esc gives
//!   the old sample back. A second Esc ends the hot-swap.
//! - Drag an item to a track header, a place in the device chain, a clip slot,
//!   a drum pad or the empty area of a view (a new track).
//! - A right-click opens a menu: add, preview, favorite.
//! - Keys after a click in the list, or Enter or Down in the search field: Up
//!   and Down move the selection, Ctrl+Up and Ctrl+Down go to the next row that
//!   the person did not hear, Enter adds the item, Space plays a preview,
//!   Esc gives the keys back to the views. With "Preview" on, a row plays when
//!   the selection rests on it (see [`walk::Rest`]).
//! - A row whose sound started in this run has the mark "✓" at its right end.
//! - Right puts the selected row aside as a candidate, Left takes it back. A candidate
//!   has the mark "◆" and a row in the section "Candidates" at the top. Shift+Right shows
//!   only the candidates and walks around them: the compare (see [`candidates`]).
//! - During the hot-swap of a sample, the list shows only samples.
//! - The pointer on a sample or a preset for 0.5 s shows a card: the length,
//!   the rate, a tempo guess and a waveform, or the device and the tags.
//! - The line at the bottom says what a double-click does with the selected item.
//! - The browser can show in its own window ("Window", and "Dock" puts it back).
//! - The settings keep the search text, the selected row and the "Preview" switch.
//!
//! The catalog comes from [`crate::browser::scan`] in a worker thread. A new
//! scan starts when the folders or the plugins change, and after "Rescan".

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use eframe::egui::{
    self, Align, Button, CollapsingHeader, Color32, Frame, Key, Layout, Modifiers, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, vec2,
};
use sounder_engine::{ChannelTarget, TrackId};

use super::actions::Action;
use crate::browser::{self, BrowserItem, Catalog, Category, Entry, Kind, ScanInput};
use crate::candidates::{Candidates, MAX_CANDIDATES};
use crate::controller::{Controller, Place, TriedSample, TryRequest, TrySound, TryView};
use crate::gui::info::Hint;
use crate::job_queue::JobQueue;
use crate::sample_info::{self, SampleInfo};
use crate::settings::Settings;

mod candidates;
mod walk;

/// The keys that the browser list takes before the global shortcuts while it has the keys.
pub const OWN_KEYS: [(Modifiers, Key); 1] = [(Modifiers::NONE, Key::Space)];

/// The most audio files with facts in the cache.
const SAMPLE_CACHE: usize = 200;

/// The height of the line at the bottom of the browser in points.
pub(super) const FOOTER_HEIGHT: f32 = 64.0;

/// The height of the line at the bottom of the browser while no row is selected.
pub(super) const FOLDED_FOOTER_HEIGHT: f32 = 22.0;

/// The width of the cell of one mark at the right end of a row in points.
const MARK_WIDTH: f32 = 16.0;

/// The mark cells of a row, from the right: "✓" and "◆".
const MARK_CELLS: usize = 2;

/// The cell of the mark "✓", counted from the right end of the row.
const HEARD_CELL: usize = 0;

/// The cell of the mark "◆", counted from the right end of the row.
const CANDIDATE_CELL: usize = 1;

/// The time in seconds between a change of the browser and its save in the settings.
const SAVE_DELAY: f64 = 1.0;

/// The hint of the hot-swap of a sample.
pub(super) const SAMPLE_SWAP_HINT: &str = "Hot-swap: walk through the samples in the browser \
     with Up and Down and hear each one in this place. Enter keeps it, Esc goes back";

/// The payload of a drag from the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserDrag(pub BrowserItem);

/// The state of the browser.
#[derive(Default)]
pub struct BrowserUi {
    search: String,
    /// Tells if the search field gets the focus in the next frame.
    focus_search: bool,
    catalog: Catalog,
    /// The index of each entry of the catalog by its key.
    index: HashMap<String, usize>,
    /// The catalog that a worker thread makes now.
    scan: Option<Receiver<Catalog>>,
    /// The folders and the revision of the plugin catalog of the last scan. A change starts a new scan.
    scanned: Option<(Vec<PathBuf>, u64)>,
    /// The key of the selected item.
    selected: Option<String>,
    /// The place of the selected row in `visible`: an item can have two rows.
    selected_at: usize,
    /// The row that plays when the selection rests on it.
    rest: walk::Rest,
    /// The rows that the person heard.
    heard: walk::Heard,
    /// The line at the bottom until the next key or click, for example
    /// "All 48 rows are heard."
    note: Option<String>,
    /// Tells if the list opens the section of the selected row and scrolls to it:
    /// the row comes from the settings.
    reveal: bool,
    /// The time in seconds since when the settings do not have the state of the browser.
    unsaved: Option<f64>,
    /// The device that a double-click replaces, and its name for people.
    hot_swap: Option<(Place, String)>,
    /// The number of the open project (see [`Controller::project_loads`]): the place of a
    /// hot-swap belongs to it.
    project_loads: u64,
    /// Tells if a click on a row, or the selection with the keys, plays it.
    preview: bool,
    /// Tells if the list has Up, Down, Enter, Space and Esc.
    keys: bool,
    /// The keys of the rows of the last frame, in order, for Up and Down.
    visible: Vec<String>,
    /// The keys of the rows of this frame.
    next_visible: Vec<String>,
    /// Tells if the list scrolls to the selected row in this frame.
    scroll_to_selected: bool,
    /// The compare of the candidates that runs, or `None`.
    compare: Option<candidates::Compare>,
    /// Tells if the compare starts or ends in this frame (after the first scan).
    toggle_compare: bool,
    /// The full list of the last frame.
    placed: candidates::Placed,
    /// The scroll place of the full list in the next frame, when its rows moved.
    scroll_offset: Option<f32>,
    /// The number of rows and the height of the section "Candidates" in this frame.
    section: (usize, f32),
    /// The place of the browser in the window in the last frame.
    rect: Option<Rect>,
    /// Facts about the audio files under the pointer or selected.
    samples: SampleCache,
    /// Tells if the first row gets the selection when the list has rows.
    select_first: bool,
    /// Tells if the first row then plays as a row that the person selected.
    hear_first: bool,
    /// Tells if the search field gave the keys to the list in the last frame.
    gave_keys: bool,
    /// Tells if the first row starts a preview then, for a screenshot.
    try_first: bool,
    /// The count of catalogs that a scan made: a new catalog makes the lists again.
    generation: u64,
    /// The height of a row of the last frame: a row out of the visible part
    /// takes its place without its widgets.
    row_height: Option<f32>,
    /// The sections of the last frame. They change only with the catalog,
    /// the search, the favorites or the recent items.
    lists: Option<Lists>,
}

/// The sections of the browser with the entries that match the search.
struct Lists {
    key: ListsKey,
    /// The number of items that match the search (0 without a search).
    count: usize,
    sections: Vec<Section>,
}

/// The values that the sections depend on.
#[derive(PartialEq)]
struct ListsKey {
    generation: u64,
    query: String,
    favorites: Vec<String>,
    recent: Vec<String>,
    candidates: Vec<String>,
    /// Tells if the lists have only samples: the hot-swap of a sample takes no other item.
    samples_only: bool,
}

/// One section of the browser: its title, the salt of its ID, the entries
/// and the open state at the start.
struct Section {
    title: String,
    salt: String,
    entries: Vec<Entry>,
    /// The key of each entry (see [`BrowserItem::key`]), made once with the list.
    keys: Vec<String>,
    open: bool,
    /// Tells if this is the section "Candidates": it has buttons and no subgroups.
    candidates: bool,
}

impl Lists {
    /// Find the entries of each section that match the query of `key`.
    ///
    /// `index` has the index of each entry by its key: a search for 32 keys in thousands
    /// of files is too slow for a key press.
    fn new(catalog: &Catalog, index: &HashMap<String, usize>, key: ListsKey) -> Self {
        let query = key.query.as_str();
        let fits = |e: &Entry| !key.samples_only || e.kind() == Kind::Sample;
        let find = |keys: &[String]| -> Vec<Entry> {
            let found = keys.iter().filter_map(|k| index.get(k));
            let found = found.filter_map(|&i| catalog.entries.get(i).cloned());
            found.filter(fits).collect()
        };
        let pick = |keys: &[String]| -> Vec<Entry> {
            let mut found = find(keys);
            found.retain(|e| e.matches(query));
            found
        };
        let mut sections = vec![
            Section {
                title: "Candidates".into(),
                salt: "candidates".into(),
                // The search does not hide a candidate.
                entries: find(&key.candidates),
                keys: Vec::new(),
                open: true,
                candidates: true,
            },
            Section {
                title: "Favorites".into(),
                salt: "fav".into(),
                entries: pick(&key.favorites),
                keys: Vec::new(),
                open: true,
                candidates: false,
            },
            Section {
                title: "Recent".into(),
                salt: "recent".into(),
                entries: pick(&key.recent),
                keys: Vec::new(),
                open: false,
                candidates: false,
            },
        ];
        let categories = Category::FIXED
            .into_iter()
            .chain((0..catalog.folders.len()).map(Category::Folder));
        for category in categories {
            sections.push(Section {
                title: match category {
                    Category::Folder(index) => folder_title(&catalog.folders[index]),
                    _ => category.title().to_owned(),
                },
                salt: format!("{category:?}"),
                entries: catalog
                    .category(category)
                    .filter(|e| fits(e) && e.matches(query))
                    .cloned()
                    .collect(),
                keys: Vec::new(),
                open: matches!(category, Category::Instruments | Category::AudioEffects),
                candidates: false,
            });
        }
        for section in &mut sections {
            section.keys = section.entries.iter().map(|e| e.item.key()).collect();
        }
        let count = if query.is_empty() {
            0
        } else {
            catalog.count(|e| fits(e) && e.matches(query))
        };
        Self {
            count,
            sections,
            key,
        }
    }
}

/// Facts about audio files, read in a worker thread one file at a time.
#[derive(Default)]
struct SampleCache {
    infos: HashMap<PathBuf, Result<SampleInfo, String>>,
    /// The files in the cache, the oldest first.
    order: VecDeque<PathBuf>,
    /// The worker queue and its results. The first request makes them.
    reader: Option<(JobQueue<PathBuf>, Receiver<SampleRead>)>,
    /// The file of the newest request.
    requested: Option<PathBuf>,
}

/// A file and the result of its read.
type SampleRead = (PathBuf, Result<SampleInfo, String>);

impl SampleCache {
    /// Give the facts of an audio file, or `None` while the worker reads it.
    ///
    /// Only the newest request waits: a fast move through the list reads the
    /// file of the last row, not each file on the way.
    fn get(&mut self, ctx: &egui::Context, path: &Path) -> Option<&Result<SampleInfo, String>> {
        self.take_results();
        if !self.infos.contains_key(path) && self.requested.as_deref() != Some(path) {
            let (queue, _) = self.reader.get_or_insert_with(|| {
                let (sender, receiver) = mpsc::channel();
                let ctx = ctx.clone();
                let queue = JobQueue::new("sounder-sample-info", move |file: PathBuf| {
                    let info = sample_info::read(&file);
                    // The receiver is gone if the window closed: nothing to do then.
                    let _ = sender.send((file, info));
                    ctx.request_repaint();
                });
                (queue, receiver)
            });
            queue.push(path.to_owned(), |_| true);
            self.requested = Some(path.to_owned());
        }
        self.infos.get(path)
    }

    /// Put the finished reads into the cache.
    fn take_results(&mut self) {
        let Some((_, receiver)) = &self.reader else {
            return;
        };
        while let Ok((path, result)) = receiver.try_recv() {
            if self.requested.as_ref() == Some(&path) {
                self.requested = None;
            }
            if self.infos.contains_key(&path) {
                continue;
            }
            if self.order.len() >= SAMPLE_CACHE
                && let Some(old) = self.order.pop_front()
            {
                self.infos.remove(&old);
            }
            self.order.push_back(path.clone());
            self.infos.insert(path, result);
        }
    }
}

impl BrowserUi {
    /// Make the browser with the search, the selected row and the "Preview" switch of
    /// the last run. No sound plays before a key or a click.
    pub fn new(settings: &Settings) -> Self {
        Self {
            search: settings.browser_search.clone(),
            selected: settings.browser_selected.clone(),
            reveal: settings.browser_selected.is_some(),
            preview: settings.browser_preview,
            ..Self::default()
        }
    }

    /// Tell if `settings` have another state of the browser.
    pub fn is_unsaved(&self, settings: &Settings) -> bool {
        settings.browser_search != self.search
            || settings.browser_selected != *self.saved_row()
            || settings.browser_preview != self.preview
    }

    /// Tell if the settings need the state of the browser now: [`SAVE_DELAY`] after the
    /// first change, so a walk or a typed word does not write the file for each step.
    pub fn save_due(&mut self, ctx: &egui::Context, settings: &Settings) -> bool {
        if !self.is_unsaved(settings) {
            self.unsaved = None;
            return false;
        }
        let now = ctx.input(|i| i.time);
        let left = *self.unsaved.get_or_insert(now) + SAVE_DELAY - now;
        if left > 0.0 {
            ctx.request_repaint_after(Duration::from_secs_f64(left));
        }
        left <= 0.0
    }

    /// Put the state of the browser into the settings.
    pub fn save(&self, settings: &mut Settings) {
        settings.browser_search.clone_from(&self.search);
        settings.browser_selected.clone_from(self.saved_row());
        settings.browser_preview = self.preview;
    }

    /// Remove the marks of the heard rows.
    pub fn clear_heard(&mut self) {
        self.heard.clear();
    }

    /// Find the entry with this key. [`Catalog::find`] makes the key of each entry:
    /// that is too slow for each frame with thousands of files.
    fn find(&self, key: &str) -> Option<&Entry> {
        self.catalog.entries.get(*self.index.get(key)?)
    }

    /// The entry of the selected row, or `None`.
    fn selected_entry(&self) -> Option<&Entry> {
        self.find(self.selected.as_deref()?)
    }

    /// Select the row at `index` of the last frame, and show it.
    fn select(&mut self, index: usize) {
        self.selected = self.visible.get(index).cloned();
        self.selected_at = index;
        self.scroll_to_selected = true;
        self.note = None;
    }

    /// Take the finished catalog of a scan.
    fn take_catalog(&mut self, catalog: Catalog) {
        self.index.clear();
        for (index, entry) in catalog.entries.iter().enumerate() {
            // The first entry counts, as in `Catalog::find`.
            self.index.entry(entry.item.key()).or_insert(index);
        }
        self.catalog = catalog;
        self.generation += 1;
        self.scan = None;
        if self.reveal && self.selected_entry().is_none() {
            // The file or the folder of the last run is gone.
            self.selected = None;
            self.reveal = false;
        }
    }

    /// Read the folders again at the next frame, for example after a preset save.
    pub fn rescan(&mut self) {
        self.scanned = None;
    }

    /// Set the text of the search field.
    pub fn set_search(&mut self, text: &str) {
        text.clone_into(&mut self.search);
        self.end_compare();
    }

    /// Start the compare of the candidates, or end it, when the list has its rows.
    pub fn toggle_compare(&mut self) {
        self.toggle_compare = true;
    }

    /// Put the focus into the search field at the next frame.
    pub fn focus_search(&mut self) {
        self.focus_search = true;
    }

    /// Choose the device that the next double-click replaces, in the project with the
    /// number `project_loads`.
    pub fn set_hot_swap(&mut self, place: Place, name: String, project_loads: u64) {
        self.end_compare();
        self.hot_swap = Some((place, name));
        self.project_loads = project_loads;
        self.note = None;
    }

    /// End the hot-swap: the next item goes to its usual place.
    pub fn end_hot_swap(&mut self) {
        self.hot_swap = None;
    }

    /// Give the keys to the list for a walk through the samples. The walk goes on at the
    /// selected sample, else it starts at `file`, the sample that plays now.
    pub fn walk_samples(&mut self, file: Option<&Path>) {
        self.keys = true;
        let selected = self.selected_entry();
        let on_sample = selected.is_some_and(|e| matches!(e.item, BrowserItem::Sample(_)))
            && self
                .selected
                .as_ref()
                .is_some_and(|key| self.visible.contains(key));
        let Some(file) = file.filter(|_| !on_sample) else {
            return;
        };
        let key = BrowserItem::Sample(file.to_owned()).key();
        // Before the first scan nobody knows the files: the scan drops an unknown row.
        if self.generation == 0 || self.find(&key).is_some() {
            self.selected = Some(key);
            self.reveal = true;
        }
    }

    /// Show `text` in the line at the bottom until the next key or click.
    pub fn tell(&mut self, text: String) {
        self.note = Some(text);
    }

    /// Select the first result of the list when the list has rows, and give the keys to it.
    pub fn select_first(&mut self) {
        self.select_first = true;
        self.keys = true;
    }

    /// Let the person hear the first result when the list has rows, for a screenshot.
    pub fn try_first(&mut self) {
        self.try_first = true;
    }

    /// Tell if the list has the keys: then the shortcuts leave [`OWN_KEYS`] to it.
    pub fn takes_keys(&self) -> bool {
        self.keys
    }

    /// Give the keys to the list (`true`) or back to the views.
    pub fn set_keys(&mut self, keys: bool) {
        self.keys = keys;
    }

    /// The key of the selected row, for the window tests.
    #[cfg(test)]
    pub fn selected_row(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Tell if a compare runs, for the window tests.
    #[cfg(test)]
    pub fn compares(&self) -> bool {
        self.compare.is_some()
    }

    /// The place of the browser in the window in the last frame, or `None`.
    pub fn rect(&self) -> Option<Rect> {
        self.rect
    }

    /// Give the catalog and its number: the number is 0 before the first scan ends.
    pub fn catalog(&self) -> (&Catalog, u64) {
        (&self.catalog, self.generation)
    }

    /// Start a new scan if the folders or the plugins changed, and take a finished scan.
    pub fn update_catalog(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        settings: &Settings,
    ) {
        if let Some(catalog) = self.scan.as_ref().and_then(|r| r.try_recv().ok()) {
            self.take_catalog(catalog);
        }
        // A copy of the plugin list only for a new scan: this runs in each frame.
        let catalog = controller.plugin_catalog();
        let revision = controller.plugin_catalog_revision();
        let same = self.scanned.as_ref().is_some_and(|(folders, plugins)| {
            *folders == settings.user_folders && *plugins == revision
        });
        if self.scan.is_some() || same {
            return;
        }
        let plugins: Vec<_> = catalog
            .effects()
            .chain(catalog.instruments())
            .cloned()
            .collect();
        let state = (settings.user_folders.clone(), revision);
        let input = ScanInput {
            plugins,
            factory_presets: crate::presets::factory_root(),
            user_presets: crate::presets::user_root(),
            demo: crate::demo::find_dir(),
            impulses: crate::impulses::find_dir(),
            folders: settings.user_folders.clone(),
        };
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // The receiver is gone if the window closed: nothing to do then.
            let _ = sender.send(browser::scan(&input));
            ctx.request_repaint();
        });
        self.scan = Some(receiver);
        self.scanned = Some(state);
    }
}

/// Show the browser. Add the actions of the user to `actions`.
///
/// `track` is the selected track and `channel` the channel of the device
/// panel: a double-click adds the item there. `window` tells if the browser
/// shows in its own window.
#[expect(
    clippy::too_many_arguments,
    reason = "the browser needs the selection and the mode"
)]
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut BrowserUi,
    settings: &Settings,
    track: Option<TrackId>,
    channel: Option<ChannelTarget>,
    window: bool,
    actions: &mut Vec<Action>,
) {
    state.rect = Some(ui.max_rect());
    state.update_catalog(ui.ctx(), controller, settings);
    if let Some((count, item)) = controller.heard_item()
        && count != state.heard.seen
    {
        state.heard.seen = count;
        state.heard.add(item.key());
    }
    if state.project_loads != controller.project_loads() {
        // The track of the hot-swap was in another project.
        state.project_loads = controller.project_loads();
        state.hot_swap = None;
    }
    let place = state.hot_swap.as_ref().map(|(place, _)| *place);
    let sample_swap = place.filter(|&place| controller.sample_place(place).is_some());
    if matches!(place, Some(Place::Pad(..))) && sample_swap.is_none() {
        // The drum machine is gone.
        state.hot_swap = None;
    }
    let mut preset_target = PresetTarget {
        sample_swap,
        tried: browser_try(controller),
        track,
        device: track
            .and_then(|track| controller.preset_id(sounder_plugin::Owner::Instrument(track))),
    };
    ui.horizontal(|ui| {
        ui.heading("Browser");
        if state.scan.is_some() {
            ui.spinner();
        }
        let (text, hint) = if window {
            (
                "Dock",
                "Put the browser back at the left of the main window",
            )
        } else {
            (
                "Window",
                "Show the browser in its own window, for example on a second screen",
            )
        };
        if ui.small_button(text).hint(hint).clicked() {
            actions.push(Action::BrowserWindow(!window));
        }
    });
    if controller.plugin_scan_running() {
        scan_line(ui, controller.plugin_scan_progress());
    }
    save_preset_target(ui, controller, actions);
    // The buttons come first, from the right: the search field takes the room that they
    // leave. Their width depends on the symbol font of the system.
    let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
        if ui
            .small_button("⟳")
            .hint("Read the folders and the presets again")
            .clicked()
        {
            state.rescan();
        }
        if ui.small_button("✕").hint("Clear the search").clicked() {
            state.set_search("");
        }
        let search = ui.add(
            TextEdit::singleline(&mut state.search)
                .hint_text("Search or tag (Ctrl+F)")
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut state.focus_search) {
            search.request_focus();
        }
        // The field tells the lost focus also in the frame after Enter: the list keeps
        // the keys that Enter gave to it.
        let gave_keys = std::mem::take(&mut state.gave_keys);
        if search.has_focus() || (search.lost_focus() && !gave_keys) {
            // Esc in the search field leaves the field: it does not end a preview.
            state.keys = false;
        }
        // Down or Enter in the search field gives the keys to the result list.
        // The key ends here: the list must not use it for the row from before the search.
        let take = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let down = search.has_focus() && take(Key::ArrowDown);
        let enter = search.lost_focus() && take(Key::Enter);
        if down || enter || search.changed() {
            // The person looks for another sound.
            state.end_compare();
        }
        if down || enter {
            search.surrender_focus();
            state.select_first();
            state.hear_first = true;
            state.gave_keys = true;
        }
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut state.preview, "Preview").hint(
            "A click on a row, or Up and Down, plays it: a sample or a kit once, a preset \
             of an instrument in the song. Then keep the preset, or go back.",
        );
        if let Some(file) = controller.preview_file() {
            if ui.small_button("■").hint("Stop the preview").clicked() {
                actions.push(Action::StopPreview);
            }
            // A long name ends with "…": it must not make the list wider.
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            ui.add(egui::Label::new(RichText::new(name).weak()).truncate());
        }
    });
    if let Some((_, name)) = &state.hot_swap {
        let mut cancel = false;
        Frame::group(ui.style())
            .stroke(Stroke::new(1.0, ui.visuals().selection.stroke.color))
            .show(ui, |ui| {
                ui.label(RichText::new(format!("Hot-swap: {name}")).strong());
                let text = match (sample_swap, state.keys, state.preview) {
                    (Some(_), true, _) if state.compare.is_some() => {
                        "Up, Down: try · Left: out · Enter: keep"
                    }
                    (None, ..) => "Double-click an item to replace it.",
                    (_, false, true) => "Click a sample to hear it there.",
                    (_, false, false) => "Click a sample, then press Space.",
                    (_, true, true) => "Up, Down: try · Enter: keep · Esc: back",
                    (_, true, false) => "Space: try · Enter: keep · Esc: back",
                };
                ui.add(egui::Label::new(RichText::new(text).weak()).truncate());
                let hint = match sample_swap {
                    Some(_) => "End the hot-swap: the old sample stays in its place",
                    None => "End the hot-swap",
                };
                cancel = ui.small_button("Cancel").hint(hint).clicked();
            });
        if cancel {
            state.hot_swap = None;
            preset_target.sample_swap = None;
            if sample_swap.is_some() {
                actions.push(Action::DropTry);
            }
        }
    }
    let place = |item: &BrowserItem, hot_swap: &Option<(Place, String)>| {
        default_place(item, hot_swap.as_ref().map(|(p, _)| *p), track, channel)
    };
    let samples_only = preset_target.sample_swap.is_some();
    let query = state.search.trim().to_owned();
    let searching = !query.is_empty();
    // Compare by reference: the clones of the key only for a new list.
    let lists = match state.lists.take() {
        Some(lists)
            if lists.key.generation == state.generation
                && lists.key.query == *query
                && lists.key.favorites == settings.favorites
                && lists.key.recent == settings.recent
                && lists.key.candidates == controller.candidates().keys()
                && lists.key.samples_only == samples_only =>
        {
            lists
        }
        _ => Lists::new(
            &state.catalog,
            &state.index,
            ListsKey {
                generation: state.generation,
                query: query.clone(),
                favorites: settings.favorites.clone(),
                recent: settings.recent.clone(),
                candidates: controller.candidates().keys().to_vec(),
                samples_only,
            },
        ),
    };
    if searching {
        let count = lists.count;
        if count == 0 {
            // Only presets have tags.
            let tags = if samples_only { 0 } else { 5 };
            let tags = state.catalog.frequent_tags(tags);
            ui.label(RichText::new(browser::no_result_text(&query, &tags)).weak());
        } else {
            let noun = if count == 1 { "result" } else { "results" };
            ui.weak(format!("{count} {noun} · Enter or Down: go to the list"));
        }
    }
    super::line_light::separator(ui);
    if state.keys && !ui.ctx().egui_wants_keyboard_input() {
        let context = (controller, settings);
        list_keys(ui, context, state, &place, &preset_target, actions);
    }
    let toggle = state.generation > 0 && std::mem::take(&mut state.toggle_compare);
    let mut rows = Vec::new();
    let mut hidden = 0;
    if toggle || state.compare.is_some() {
        let section = &lists.sections[0];
        let swap = state.hot_swap.as_ref().map(|(place, _)| *place);
        rows = candidates::fitting(controller, swap, section);
        let keys: Vec<String> = rows.iter().map(|&i| section.keys[i].clone()).collect();
        let all = controller.candidates().keys().iter();
        hidden = all.filter(|key| state.find(key).is_some()).count() - rows.len();
        if toggle {
            state.switch_compare(ui, &keys, hidden);
            if state.compare.is_none() {
                stop_sound(controller, &preset_target, actions);
            }
        }
        state.check_compare(&keys);
    }
    rest_step(ui, controller, state, &preset_target, actions);
    let one_left = state.compare.is_some() && rows.len() == 1;
    let note = state.note.clone();
    let note = note.or_else(|| one_left.then(|| candidates::ONE_LEFT.to_owned()));
    // The info box folds to one line until a row is selected: the list takes the room.
    let footer = if state.selected.is_some() || browser_try(controller).is_some() {
        FOOTER_HEIGHT
    } else {
        FOLDED_FOOTER_HEIGHT
    };
    let panel = egui::Panel::bottom("browser where")
        .resizable(false)
        .exact_size(footer);
    super::line_light::show_panel(panel, ui, |ui| {
        if browser_try(controller).is_some() {
            try_line(ui, controller, state.keys, note.as_deref(), actions);
        } else {
            where_line(ui, controller, state, &place, note.as_deref());
        }
    });
    let compares = state.compare.is_some();
    if compares && candidates::compare_line(ui, state.selected_at, rows.len(), hidden, actions) {
        state.toggle_compare = true;
    }
    let reveal = (state.reveal && !compares).then(|| reveal_section(&lists.sections, state));
    state.section = (0, 0.0);
    let mut area = ScrollArea::vertical();
    if let Some(offset) = state.scroll_offset.take().filter(|_| !compares) {
        area = area.vertical_scroll_offset(offset);
    }
    let area = area
        .id_salt(if compares {
            // An own scroll place: the full list comes back as it was.
            "browser compare"
        } else if searching {
            "browser results"
        } else {
            "browser tree"
        })
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let compared = std::mem::take(&mut rows);
            let mut rows = Rows {
                state,
                settings,
                candidates: controller.candidates(),
                actions,
                place: &place,
                preset_target: &preset_target,
            };
            if compares {
                let section = &lists.sections[0];
                for index in compared {
                    rows.row(ui, &section.entries[index], &section.keys[index], false);
                }
                return;
            }
            for (index, section) in lists.sections.iter().enumerate() {
                rows.section(ui, section, searching, reveal == Some(Some(index)));
            }
            if rows.settings.user_folders.is_empty() {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Your own samples:");
                    if ui
                        .button("Add a folder…")
                        .hint("Choose a folder with samples. Settings (Ctrl+,) lists the folders.")
                        .clicked()
                    {
                        rows.actions.push(Action::ChooseSampleFolder);
                    }
                });
            }
        });
    state.lists = Some(lists);
    state.visible = std::mem::take(&mut state.next_visible);
    state.scroll_to_selected = false;
    if !compares {
        let (keys, offset) = (
            controller.candidates().keys(),
            area.state.clamped_offset().y,
        );
        if let Some(height) = state.settle(keys, samples_only, state.section, offset) {
            // The rows that the person reads stay in their place.
            state.scroll_offset = Some((offset + height).max(0.0));
            ui.ctx()
                .request_discard("the section of the candidates changed");
        }
        if state.scroll_to_selected {
            ui.ctx().request_repaint();
        }
    }
    // The first result comes after the candidates: the search does not find them.
    let first = if compares { 0 } else { state.section.0 };
    if state.select_first && state.visible.len() > first {
        state.select_first = false;
        state.reveal = false;
        state.select(first);
        if std::mem::take(&mut state.try_first)
            && let Some(entry) = state.selected_entry()
        {
            hear(&preset_target, entry, actions);
        }
        if std::mem::take(&mut state.hear_first) {
            state.wait_for_rest(ui);
        }
        ui.ctx().request_repaint();
    }
}

/// Give the section that shows the selected row of the last run: its own section, else
/// "Candidates", "Favorites" or "Recent". `None` if the search hides the row.
fn reveal_section(sections: &[Section], state: &mut BrowserUi) -> Option<usize> {
    if state.generation == 0 {
        // The first scan runs.
        return None;
    }
    let key = state.selected.as_ref()?;
    let holds = |section: &Section| section.keys.contains(key);
    let own = |section: &Section| !matches!(section.salt.as_str(), "candidates" | "fav" | "recent");
    let found = sections
        .iter()
        .position(|s| own(s) && holds(s))
        .or_else(|| sections.iter().position(holds));
    state.reveal = found.is_some();
    found
}

impl BrowserUi {
    /// Let the selected row play when the selection rests on it.
    fn wait_for_rest(&mut self, ui: &Ui) {
        self.rest.cancel();
        if let Some(key) = self.selected.as_deref().filter(|_| self.plays()) {
            self.rest.start(key, ui.input(|i| i.time));
        }
    }

    /// Go `steps` rows down (up with a negative number). A compare goes around. Tell if
    /// the row changed.
    fn walk(&mut self, ui: &Ui, steps: isize) -> bool {
        let at = walk::position(&self.visible, self.selected.as_deref(), self.selected_at);
        let step = match &self.compare {
            Some(_) => walk::around,
            None => walk::step,
        };
        let Some(next) = step(self.visible.len(), at, steps) else {
            return false;
        };
        self.select(next);
        let moved = at != Some(next);
        if moved {
            self.wait_for_rest(ui);
        }
        moved
    }

    /// Go to the next row (`down`) or the row before that has a sound and no mark, or
    /// tell that there is none. Tell if the row changed.
    fn walk_unheard(&mut self, ui: &Ui, controller: &Controller, marks: bool, down: bool) -> bool {
        let rows = &self.visible;
        let sounds: Vec<bool> = rows
            .iter()
            .map(|key| self.find(key).is_some_and(|e| has_sound(controller, e)))
            .collect();
        let heard = |i: usize| marks && self.heard.has(&rows[i]);
        let at = walk::position(rows, self.selected.as_deref(), self.selected_at);
        match walk::next_where(rows.len(), at, down, |i| sounds[i] && !heard(i)) {
            Some(next) => {
                self.select(next);
                self.wait_for_rest(ui);
                true
            }
            None => {
                let all = (0..rows.len()).filter(|&i| sounds[i]);
                let count = all.clone().count();
                let done = all.filter(|&i| heard(i)).count();
                self.note = Some(walk::no_next_text(count, done, down));
                false
            }
        }
    }
}

/// Use the keys of the list: Up and Down move the selection, Ctrl+Up and Ctrl+Down go
/// to the next row that the person did not hear, Enter adds the item, Space plays a
/// preview, Esc gives the keys back to the views. During the try of a sound, Enter on
/// its row keeps it. Right, Left and Shift+Right are for the candidates. Esc ends one
/// thing at a time: the try, the compare, the hot-swap of a sample, then the keys.
fn list_keys<F: Fn(&BrowserItem, &Option<(Place, String)>) -> Place>(
    ui: &Ui,
    (controller, settings): (&Controller, &Settings),
    state: &mut BrowserUi,
    place: &F,
    target: &PresetTarget,
    actions: &mut Vec<Action>,
) {
    // A slow frame can have many presses of a held key: each one is a step.
    let (steps, held, unheard) = ui.input_mut(|i| {
        let held = i.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key: Key::ArrowDown | Key::ArrowUp,
                    pressed: true,
                    repeat: true,
                    ..
                }
            )
        });
        let mut count = |modifiers, key| i.count_and_consume_key(modifiers, key) as isize;
        let steps = count(Modifiers::NONE, Key::ArrowDown) - count(Modifiers::NONE, Key::ArrowUp);
        let down = count(Modifiers::COMMAND, Key::ArrowDown) > 0;
        let up = count(Modifiers::COMMAND, Key::ArrowUp) > 0;
        (steps, held, (down != up).then_some(down))
    });
    let [enter, space, escape] = ui.input_mut(|i| {
        [Key::Enter, Key::Space, Key::Escape].map(|key| i.consume_key(Modifiers::NONE, key))
    });
    if escape {
        state.rest.cancel();
        state.note = None;
        if target.tried.is_some() || controller.try_loads() {
            actions.push(Action::DropTry);
        } else if state.compare.is_some() {
            state.end_compare();
            stop_sound(controller, target, actions);
        } else if target.sample_swap.is_some() {
            state.hot_swap = None;
        } else {
            state.keys = false;
        }
        return;
    }
    let moved = match unheard {
        Some(down) => state.walk_unheard(ui, controller, settings.heard_marks, down),
        None => steps != 0 && state.walk(ui, steps),
    };
    if enter || space {
        // The key decides about the row: it does not play by itself after that.
        state.rest.cancel();
        state.note = None;
    }
    if held && moved && state.plays() && controller.preview_file().is_some() {
        // A held key scrolls without sound, also without the sound of its first row.
        actions.push(Action::StopPreview);
    }
    let keys = candidates::take_keys(ui);
    state.toggle_compare |= keys.compare;
    if keys.remove {
        state.remove_selected(ui, controller, actions);
    }
    let Some(entry) = state.selected_entry().cloned() else {
        return;
    };
    if keys.add {
        let key = entry.item.key();
        if !controller.candidates().has(&key) {
            actions.push(Action::AddCandidate(key));
        }
    }
    if enter && target.hears(&entry) && state.hot_swap.is_none() {
        actions.push(Action::KeepTry);
    } else if enter {
        let place = place(&entry.item, &state.hot_swap);
        state.use_entry(target, &entry, place, actions);
    }
    if space {
        hear(target, &entry, actions);
    }
}

/// End the sound of a compare that ends: the full list has another selected row.
fn stop_sound(controller: &Controller, target: &PresetTarget, actions: &mut Vec<Action>) {
    if target.tried.is_some() || controller.try_loads() {
        actions.push(Action::DropTry);
    }
    if controller.preview_file().is_some() {
        actions.push(Action::StopPreview);
    }
}

/// Start the sound of the selected row when the selection rested on it. The list must
/// have the keys, and "Preview" must be on or a compare must run: no sound starts without
/// a key or a click.
fn rest_step(
    ui: &Ui,
    controller: &Controller,
    state: &mut BrowserUi,
    preset_target: &PresetTarget,
    actions: &mut Vec<Action>,
) {
    if !(state.keys && state.plays()) {
        state.rest.cancel();
    }
    let Some(key) = state.rest.ready(ui.ctx()) else {
        return;
    };
    let entry = state.selected_entry().filter(|e| e.item.key() == key);
    let Some(entry) = entry else {
        return;
    };
    let swaps = preset_target.sample_swap.is_some() && matches!(entry.item, BrowserItem::Sample(_));
    if swaps
        && preset_target.hears(entry)
        && controller.settings().playing
        && !controller.try_loads()
    {
        // The person came back to the row that the pattern plays.
        return;
    }
    if swaps || has_sound(controller, entry) {
        hear(preset_target, entry, actions);
    } else if controller.preview_file().is_some() {
        // The sound of another row must not seem to be the sound of this one.
        actions.push(Action::StopPreview);
    }
}

/// Tell if a row has a sound: a sample, a kit or a preset of an instrument.
fn has_sound(controller: &Controller, entry: &Entry) -> bool {
    match &entry.item {
        BrowserItem::Preset { device, .. } => controller.is_instrument_preset(device),
        item => item.can_preview(),
    }
}

/// Start the sound of a row: the preview of a sample or a kit, the try of a preset, or
/// the try of a sample at the place of a hot-swap.
fn hear(target: &PresetTarget, entry: &Entry, actions: &mut Vec<Action>) {
    if let (Some(place), BrowserItem::Sample(_)) = (target.sample_swap, &entry.item) {
        actions.push(Action::TrySound(TryRequest {
            sound: TrySound::Item(entry.item.clone()),
            name: entry.name.clone(),
            place,
            view: TryView::Browser,
            chord: false,
        }));
        return;
    }
    if entry.item.can_preview() {
        actions.push(Action::PreviewItem(entry.item.clone()));
    }
    preview_preset(target, entry, actions);
}

/// Show what a double-click or Enter does with the selected item, and the
/// facts of a selected audio file.
fn where_line<F: Fn(&BrowserItem, &Option<(Place, String)>) -> Place>(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut BrowserUi,
    place: &F,
    note: Option<&str>,
) {
    let Some(entry) = state.selected_entry().cloned() else {
        let text = match note {
            Some(note) => RichText::new(note).small(),
            None => RichText::new("Select an item to see where it goes.").weak(),
        };
        ui.add(egui::Label::new(text).truncate())
            .hint("Drag an item to a track, a chain, a slot or a pad.");
        return;
    };
    let text = match controller.plan_item_drop(&entry.item, place(&entry.item, &state.hot_swap)) {
        Ok(plan) => format!(
            "Double-click or Enter: {}. Drag: any track, chain or slot.",
            plan.doing
        ),
        Err(reason) => format!("Double-click: {reason} Drag it to a place that takes it."),
    };
    let text = note.map_or(text, str::to_owned);
    ui.add(egui::Label::new(RichText::new(text).small()).wrap());
    if let (Kind::Sample, BrowserItem::Sample(path)) = (entry.kind(), &entry.item) {
        sample_facts(ui, &mut state.samples, path, ui.available_width(), false);
    }
}

/// Show the facts and the waveform of an audio file, or "Reading…". With `loudness`,
/// a second line has the loudness.
fn sample_facts(ui: &mut Ui, samples: &mut SampleCache, path: &Path, width: f32, loudness: bool) {
    match samples.get(ui.ctx(), path) {
        None => {
            ui.weak("Reading the file…");
        }
        Some(Err(error)) => {
            ui.weak(error.as_str());
        }
        Some(Ok(info)) => {
            ui.horizontal(|ui| {
                draw_peaks(ui, &info.peaks, vec2((width * 0.45).min(120.0), 18.0));
                ui.label(RichText::new(info.summary()).small());
            });
            if loudness {
                ui.label(RichText::new(info.level.text()).small());
            }
        }
    }
}

/// Draw a waveform from peak levels, one bar for each value.
fn draw_peaks(ui: &mut Ui, peaks: &[f32], size: egui::Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let color = ui.visuals().widgets.active.bg_fill;
    let step = rect.width() / peaks.len().max(1) as f32;
    for (index, peak) in peaks.iter().enumerate() {
        let x = rect.left() + (index as f32 + 0.5) * step;
        let half = peak.max(0.02) * rect.height() * 0.5;
        painter.line_segment(
            [
                egui::pos2(x, rect.center().y - half),
                egui::pos2(x, rect.center().y + half),
            ],
            Stroke::new(step.max(1.0), color),
        );
    }
}

/// Show a drop place for a dragged device while a device drag runs: a drop
/// asks for a name and saves the device as a user preset.
fn save_preset_target(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let Some(drag) = egui::DragAndDrop::payload::<super::devices::DeviceDrag>(ui.ctx()) else {
        return;
    };
    let Some(name) = controller
        .project()
        .device(drag.0)
        .map(|d| d.name().into_owned())
    else {
        return;
    };
    let response = Frame::group(ui.style())
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label("⬇ User presets: drop a device here to save it as a preset");
        })
        .response;
    super::dnd::target::<super::devices::DeviceDrag>(ui, &response, |_| {
        Ok(crate::controller::DropPlan {
            doing: format!("Save {name} as a user preset"),
            done: format!("{name} saved as a user preset"),
        })
    });
    if let Some(drag) = super::dnd::take::<super::devices::DeviceDrag>(&response) {
        actions.push(Action::OpenSavePreset(sounder_plugin::Owner::Device(
            drag.0,
        )));
    }
}

/// The places where the rows of the browser sound.
struct PresetTarget<'a> {
    /// The place of a hot-swap that takes a sample: a drum pad or the Sampler.
    sample_swap: Option<Place>,
    /// The sound that the person tries now from the browser.
    tried: Option<&'a TryRequest>,
    /// The selected track, for the preview of presets.
    track: Option<TrackId>,
    /// The preset ID of its instrument.
    device: Option<String>,
}

impl PresetTarget<'_> {
    /// Tell if the person tries the sound of a row now.
    fn hears(&self, entry: &Entry) -> bool {
        let sound = self.tried.map(|t| &t.sound);
        matches!(sound, Some(TrySound::Item(item)) if *item == entry.item)
    }
}

impl BrowserUi {
    /// Put an item at `place` for good, and end the hot-swap. A sample that the person
    /// tries there stays.
    fn use_entry(
        &mut self,
        target: &PresetTarget,
        entry: &Entry,
        place: Place,
        actions: &mut Vec<Action>,
    ) {
        if target.sample_swap.is_some() && entry.kind() == Kind::MidiFile {
            self.tell(format!("{} is a MIDI file. It has no sound.", entry.name));
            return;
        }
        let sample = matches!(entry.item, BrowserItem::Sample(_));
        if sample && target.sample_swap.is_some() && target.hears(entry) {
            actions.push(Action::KeepTry);
        } else {
            actions.push(Action::UseItem(entry.item.clone(), place));
        }
        self.hot_swap = None;
        self.end_compare();
    }
}

/// The rows of the browser and what they need.
struct Rows<'a, F> {
    state: &'a mut BrowserUi,
    settings: &'a Settings,
    candidates: &'a Candidates,
    actions: &'a mut Vec<Action>,
    place: &'a F,
    preset_target: &'a PresetTarget<'a>,
}

impl<F: Fn(&BrowserItem, &Option<(Place, String)>) -> Place> Rows<'_, F> {
    /// Show one section with its entries, in subgroups if the entries have groups.
    ///
    /// An empty section is not shown, except "Candidates" when it is full of files that
    /// are gone: its "Clear" makes room. During a search all sections start
    /// open. The search has its own open state, so the folders of the tree
    /// stay as the user left them. With `reveal`, the section and the subgroup of the
    /// selected row open, and the list scrolls to the row.
    fn section(&mut self, ui: &mut Ui, section: &Section, searching: bool, reveal: bool) {
        let (entries, keys) = (&section.entries, &section.keys);
        let full = section.candidates && self.candidates.keys().len() == MAX_CANDIDATES;
        if entries.is_empty() && !full {
            return;
        }
        let (top, before) = (ui.cursor().top(), self.state.next_visible.len());
        let groups = if section.candidates {
            vec![("", (0..entries.len()).collect())]
        } else {
            groups(entries)
        };
        let selected = reveal.then(|| self.state.selected.clone()).flatten();
        let shows = |index: &usize| selected.as_ref() == Some(&keys[*index]);
        // The headers open with an animation: the row has its place at the end of it.
        let mut opened = true;
        let (title, cut) = header_title(ui, &section.title, entries.len());
        let shown = CollapsingHeader::new(RichText::new(title).strong())
            .id_salt(("browser section", &section.salt, searching))
            .default_open(section.open || searching)
            .open(reveal.then_some(true))
            .show(ui, |ui| {
                for (group, rows) in groups {
                    if group.is_empty() {
                        for index in rows {
                            self.row(ui, &entries[index], &keys[index], shows(&index));
                        }
                    } else {
                        let holds = reveal && rows.iter().any(&shows);
                        let count = rows.len();
                        let (title, cut) = header_title(ui, group, count);
                        let shown = CollapsingHeader::new(title)
                            .id_salt(("browser group", &section.salt, group, searching))
                            .default_open(searching)
                            .open(holds.then_some(true))
                            .show(ui, |ui| {
                                for index in rows {
                                    self.row(ui, &entries[index], &keys[index], shows(&index));
                                }
                            });
                        opened &= !holds || shown.fully_open();
                        if cut {
                            shown.header_response.hint(format!("{group} ({count})"));
                        }
                    }
                }
            });
        if cut {
            let full = format!("{} ({})", section.title, entries.len());
            shown.header_response.clone().hint(full);
        }
        if section.candidates {
            let header = shown.header_response.rect;
            if candidates::header_buttons(ui, header, self.actions) {
                self.state.toggle_compare = true;
                ui.ctx().request_repaint();
            }
            let rows = self.state.next_visible.len() - before;
            self.state.section = (rows, ui.cursor().top() - top);
        }
        if reveal {
            self.state.reveal = !(opened && shown.fully_open());
            ui.ctx().request_repaint();
        }
    }

    /// Show one item: click, double-click, drag, its marks and its menu. With `reveal`,
    /// the list scrolls to the row.
    fn row(&mut self, ui: &mut Ui, entry: &Entry, key: &str, reveal: bool) {
        let selected = self.state.selected.as_deref() == Some(key);
        let at = self.state.next_visible.len();
        if reveal {
            self.state.selected_at = at;
        }
        let scrolls = selected && self.state.scroll_to_selected && self.state.selected_at == at;
        if let Some(height) = self.state.row_height
            && !(scrolls || reveal)
            && let size = vec2(ui.available_width(), height)
            && !ui.is_rect_visible(egui::Rect::from_min_size(ui.cursor().min, size))
        {
            ui.allocate_exact_size(size, Sense::hover());
            self.state.next_visible.push(key.to_owned());
            return;
        }
        let favorite = self.settings.favorites.iter().any(|f| f == key);
        let mut text = if favorite {
            format!("★ {}", entry.name)
        } else {
            entry.name.clone()
        };
        if !entry.badge.is_empty() {
            text = format!("{text}  [{}]", entry.badge);
        }
        let kind = entry.kind();
        let heard = self.settings.heard_marks && self.state.heard.has(key);
        let candidate = self.candidates.has(key);
        // One widget that takes clicks and drags: in egui 0.38 a widget inside
        // `dnd_drag_source` gets no click (D17 in the plan).
        // A stable ID for each row: the rows outside the view take no IDs,
        // and a drag that scrolls the list must keep the ID of its row (D55).
        let row = ui.push_id(("browser row", &key), |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(kind.label())
                        .small()
                        .monospace()
                        .color(super::theme::on_color(kind_color(kind)))
                        .background_color(kind_color(kind)),
                );
                // A long name ends with "…": the panel keeps its width. The hover shows the name.
                // The cells of the marks have their room in each row: a mark moves nothing.
                let marks = MARK_CELLS as f32 * MARK_WIDTH + ui.spacing().item_spacing.x;
                let width = (ui.available_width() - marks).max(0.0);
                let name = ui.scope(|ui| {
                    ui.set_max_width(width);
                    ui.add(
                        Button::selectable(selected, text)
                            .truncate()
                            .sense(Sense::click_and_drag()),
                    )
                });
                let mark = ("◆", "A candidate. Shift+Right compares the candidates");
                mark_cell(ui, CANDIDATE_CELL, candidate.then_some(mark));
                mark_cell(ui, HEARD_CELL, heard.then_some(("✓", "Heard in this run")));
                name.inner
            })
        });
        self.state.row_height = Some(row.response.rect.height());
        let response = row.inner.inner;
        // The payload only for a drag: a copy of the item for each row and
        // frame costs an allocation for nothing.
        if response.drag_started() {
            response.dnd_set_drag_payload(BrowserDrag(entry.item.clone()));
        }
        // egui sets the payload only in the frame where the drag starts: a
        // row that was not drawn in that frame (a second pass of the frame)
        // gets it in the next frame (D55).
        if response.dragged() && !egui::DragAndDrop::has_any_payload(ui.ctx()) {
            egui::DragAndDrop::set_payload(ui.ctx(), BrowserDrag(entry.item.clone()));
        }
        self.state.next_visible.push(key.to_owned());
        if scrolls || reveal {
            // Without an animation: a held key must not run out of the view.
            let align = reveal.then_some(Align::Center);
            response.scroll_to_me_animation(align, egui::style::ScrollAnimation::none());
        }
        let response = self.hover(entry, response);
        // The window tools of agents press the center of the bounds: give
        // the part of a row at the list edge that takes the press, and hide
        // a row under the edge (D55).
        let visible = response.rect.intersect(ui.clip_rect());
        if visible != response.rect {
            ui.ctx().accesskit_node_builder(response.id, |node| {
                if visible.is_positive() {
                    node.set_bounds(egui::accesskit::Rect {
                        x0: visible.min.x.into(),
                        y0: visible.min.y.into(),
                        x1: visible.max.x.into(),
                        y1: visible.max.y.into(),
                    });
                } else {
                    node.set_hidden();
                }
            });
        }
        if response.clicked() {
            self.state.selected = Some(key.to_owned());
            self.state.selected_at = at;
            self.state.keys = true;
            self.state.rest.cancel();
            self.state.note = None;
            if self.state.plays() {
                hear(self.preset_target, entry, self.actions);
            }
        }
        if response.double_clicked() {
            let place = (self.place)(&entry.item, &self.state.hot_swap);
            self.state
                .use_entry(self.preset_target, entry, place, self.actions);
        }
        response.context_menu(|ui| {
            let place = (self.place)(&entry.item, &self.state.hot_swap);
            if ui.button(add_text(place)).clicked() {
                self.state
                    .use_entry(self.preset_target, entry, place, self.actions);
                ui.close();
            }
            if let BrowserItem::Sample(path) = &entry.item {
                super::menus::ask_agent_item(
                    ui,
                    crate::mcp::companion::AskTarget::File(path.clone()),
                    self.actions,
                );
            }
            if ui.button("Add to a new track").clicked() {
                self.actions
                    .push(Action::UseItem(entry.item.clone(), Place::NewTrack));
                ui.close();
            }
            if let BrowserItem::Track(path) = &entry.item {
                if self.settings.default_midi_track.as_ref() == Some(path) {
                    super::menus::factory_midi_track_item(ui, self.actions);
                } else if ui
                    .button("Use as default MIDI track")
                    .hint("Each new MIDI track (Ctrl+Shift+T) is a copy of this track")
                    .clicked()
                {
                    self.actions
                        .push(Action::DefaultMidiTrack(Some(path.clone())));
                    ui.close();
                }
            }
            if entry.item.can_preview() && ui.button("Preview").clicked() {
                self.actions.push(Action::PreviewItem(entry.item.clone()));
                ui.close();
            }
            let favorite_text = if favorite {
                "Remove from favorites"
            } else {
                "Add to favorites"
            };
            if ui.button(favorite_text).clicked() {
                self.actions.push(Action::FavoriteItem(key.to_owned()));
                ui.close();
            }
            if candidate {
                if ui.button("Remove from candidates").clicked() {
                    self.actions.push(Action::RemoveCandidate(key.to_owned()));
                    ui.close();
                }
            } else if ui
                .button("Add to candidates")
                .hint("Put it aside to compare it later (Right in the list)")
                .clicked()
            {
                self.actions.push(Action::AddCandidate(key.to_owned()));
                ui.close();
            }
            let marks = self.state.heard.len();
            if self.settings.heard_marks
                && marks > 0
                && ui
                    .button(format!("Clear the heard marks ({marks})"))
                    .hint("Remove the ✓ of all rows")
                    .clicked()
            {
                self.actions.push(Action::ClearHeardMarks);
                ui.close();
            }
        });
    }
}

impl<F> Rows<'_, F> {
    /// Show the hover card of a row: the facts and the waveform of an audio
    /// file, the device and the tags of a preset, or the hover text.
    fn hover(&mut self, entry: &Entry, response: Response) -> Response {
        // The text only for the row under the pointer.
        if !response.contains_pointer() {
            return response;
        }
        let text = hover_text(entry);
        match &entry.item {
            BrowserItem::Sample(path) if entry.kind() == Kind::Sample => {
                if response.hovered() {
                    super::info::set(&response.ctx, &text);
                }
                let samples = &mut self.state.samples;
                response.on_hover_ui(|ui| {
                    ui.label(RichText::new(&entry.name).strong());
                    sample_facts(ui, samples, path, 220.0, true);
                    ui.weak("Double-click: add. Drag: a track, a slot or a pad.");
                })
            }
            BrowserItem::Preset { .. } => {
                if response.hovered() {
                    super::info::set(&response.ctx, &text);
                }
                response.on_hover_ui(|ui| preset_card(ui, entry))
            }
            BrowserItem::Track(path) => match crate::presets::description(path) {
                Some(description) => response.hint(format!("{text}\n{description}")),
                None => response.hint(text),
            },
            _ => response.hint(text),
        }
    }
}

/// Show the cell `cell` of the marks at the right end of a row (0 is the last one),
/// with a mark and its hint, or empty. The cell has the same place in both cases.
fn mark_cell(ui: &mut Ui, cell: usize, mark: Option<(&str, &str)>) {
    let right = ui.max_rect().right() - cell as f32 * MARK_WIDTH;
    let rect = Rect::from_x_y_ranges(right - MARK_WIDTH..=right, ui.min_rect().y_range());
    let response = ui.allocate_rect(rect, Sense::hover());
    let Some((mark, hint)) = mark else {
        return;
    };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = super::theme::Palette::of(ui.visuals()).ok;
    let place = egui::Align2::CENTER_CENTER;
    ui.painter().text(rect.center(), place, mark, font, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, mark));
    response.hint(hint);
}

/// Give the title of a header with its `count`, and tell if it is cut. A name that
/// is too long ends with "…": a wide header would push the marks of the rows out of view.
fn header_title(ui: &Ui, name: &str, count: usize) -> (String, bool) {
    let spacing = ui.spacing();
    let room = ui.available_width() - spacing.indent - 2.0 * spacing.button_padding.x;
    let fits = |text: &str| {
        let font = egui::TextStyle::Button.resolve(ui.style());
        let galley = (ui.painter()).layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
        galley.size().x <= room
    };
    let full = format!("{name} ({count})");
    if fits(&full) {
        return (full, false);
    }
    let ends: Vec<usize> = name.char_indices().map(|(at, _)| at).collect();
    let cut = |end: usize| format!("{}… ({count})", name[..end].trim_end());
    let short = ends.partition_point(|&end| fits(&cut(end)));
    (cut(short.checked_sub(1).map_or(0, |n| ends[n])), true)
}

/// Collect the entries by their group, in the order of the first entry of each group.
///
/// Each group gets one header, also when its entries are not next to each
/// other (two headers with one ID share one open state, see D13 in the plan).
fn groups(entries: &[Entry]) -> Vec<(&str, Vec<usize>)> {
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match groups.iter_mut().find(|(group, _)| *group == entry.group) {
            Some((_, rows)) => rows.push(index),
            None => groups.push((&entry.group, vec![index])),
        }
    }
    groups
}

/// Show the card of a preset: the device, the tags and who made it.
fn preset_card(ui: &mut Ui, entry: &Entry) {
    ui.label(RichText::new(&entry.name).strong());
    let device = entry.group.split(" · ").next().unwrap_or_default();
    ui.label(format!("Device: {device}"));
    if !entry.tags.is_empty() {
        ui.label(format!("Tags: {}", entry.tags.join(", ")));
    }
    let author = if entry.detail == "factory" {
        "Sounder (factory preset)"
    } else {
        "You (user preset)"
    };
    ui.label(format!("By: {author}"));
    ui.weak("Double-click: load it on the selected track. Space: load and play a note.");
}

/// The color of the badge of a kind.
fn kind_color(kind: Kind) -> Color32 {
    match kind {
        Kind::Instrument => Color32::from_rgb(52, 101, 164),
        Kind::MidiEffect => Color32::from_rgb(117, 80, 123),
        Kind::AudioEffect => Color32::from_rgb(78, 154, 6),
        Kind::Preset => Color32::from_rgb(206, 92, 0),
        Kind::Track => Color32::from_rgb(92, 53, 102),
        Kind::Kit => Color32::from_rgb(164, 0, 0),
        Kind::Sample => Color32::from_rgb(6, 152, 154),
        Kind::MidiFile => Color32::from_rgb(136, 138, 133),
        Kind::Wavetable => Color32::from_rgb(196, 160, 0),
    }
}

/// Let the person hear a preset in the song: on the selected track if its instrument
/// takes the preset, else on a new track next to it. The browser then shows how to
/// keep the sound (see [`crate::controller::Try`]).
fn preview_preset(target: &PresetTarget, entry: &Entry, actions: &mut Vec<Action>) {
    let BrowserItem::Preset { device, .. } = &entry.item else {
        return;
    };
    let place = match target.track {
        Some(track) if target.device.as_ref() == Some(device) => {
            Place::Replace(sounder_plugin::Owner::Instrument(track))
        }
        Some(track) => Place::After(track),
        None => Place::NewTrack,
    };
    actions.push(Action::TrySound(TryRequest {
        sound: TrySound::Item(entry.item.clone()),
        name: entry.name.clone(),
        place,
        view: TryView::Browser,
        chord: entry.tags.iter().any(|tag| tag == "pad"),
    }));
}

/// Give the preset that the browser lets the person hear now, or `None`.
fn browser_try(controller: &Controller) -> Option<&TryRequest> {
    let tried = controller.trying()?.request();
    (tried.view == TryView::Browser).then_some(tried)
}

/// Show the sound that a person hears, with the buttons to keep it or to go back. A
/// sample also shows the old one and the difference of the loudness. A note of the list
/// takes the place of the name.
fn try_line(
    ui: &mut Ui,
    controller: &Controller,
    keys: bool,
    note: Option<&str>,
    actions: &mut Vec<Action>,
) {
    let Some(tried) = controller.trying() else {
        return;
    };
    let name = &tried.request().name;
    let text = match (note, tried.sample()) {
        (Some(note), _) => note.to_owned(),
        (None, Some(sample)) => format!("Trying {name} on {}.", sample.place),
        (None, None) => {
            let track = controller.project().track(tried.track());
            let track = track.map_or_else(String::new, |t| format!("{} {}", t.id, t.name));
            let new = if tried.adds() { "the new track " } else { "" };
            format!("Trying {name} on {new}{track}.")
        }
    };
    ui.add(egui::Label::new(RichText::new(text).small().strong()).truncate());
    if let Some(sample) = tried.sample() {
        let text = RichText::new(level_text(sample)).small();
        ui.add(egui::Label::new(text).truncate())
            .hint("The loudness against the old sound. Sounder does not change the level.");
    }
    ui.horizontal(|ui| {
        let keep = ui.small_button("Keep");
        if keep.hint("Keep this sound: one undo step").clicked() {
            actions.push(Action::KeepTry);
        }
        let back = ui.small_button("Back");
        let hint = match tried.sample() {
            Some(sample) => format!("Back to {}", sample.before),
            None => "The sound from before the first preview comes back".to_owned(),
        };
        if back.hint(hint).clicked() {
            actions.push(Action::DropTry);
        }
        if keys {
            let text = RichText::new("Enter: keep · Esc: back").small();
            ui.add(egui::Label::new(text).truncate());
        }
    });
}

/// Tell what a tried sample replaces and how much louder it is, for example "3.2 dB
/// louder than kick_01".
fn level_text(sample: &TriedSample) -> String {
    let before = &sample.before;
    match sample.louder_db {
        None => format!("Before: {before}"),
        Some(db) if db.abs() < 0.05 => format!("As loud as {before}"),
        Some(db) if db > 0.0 => format!("{db:.1} dB louder than {before}"),
        Some(db) => format!("{:.1} dB quieter than {before}", -db),
    }
}

/// Give the place of a double-click: the hot-swap target, else the channel of
/// the device panel for effects and presets, else a new track for an
/// instrument, else the selected track, else a new track.
///
/// An instrument goes to a new track: a new track selects itself, so a second
/// instrument on the selected track replaced the first one (the beat walk of
/// phase 84 lost its drums for a bass). A drag or the hot-swap replaces it.
fn default_place(
    item: &BrowserItem,
    hot_swap: Option<Place>,
    track: Option<TrackId>,
    channel: Option<ChannelTarget>,
) -> Place {
    if let Some(place) = hot_swap {
        return place;
    }
    match (item, channel, track) {
        (BrowserItem::Effect(_) | BrowserItem::Preset { .. }, Some(channel), _) => {
            Place::Chain(channel, None)
        }
        (BrowserItem::Instrument(_) | BrowserItem::Track(_), _, _) => Place::NewTrack,
        (_, _, Some(track)) => Place::Track(track),
        _ => Place::NewTrack,
    }
}

/// The text of the "add" menu item for a place.
fn add_text(place: Place) -> String {
    match place {
        Place::Replace(_) | Place::Pad(..) => "Replace (hot-swap)".to_owned(),
        Place::Track(track) | Place::Timeline(track, _) => format!("Add to track {track}"),
        Place::Chain(ChannelTarget::Track(track), _) => format!("Add to track {track}"),
        Place::Chain(ChannelTarget::Return(id), _) => format!("Add to return {id}"),
        Place::Chain(ChannelTarget::Master, _) => "Add to the master".to_owned(),
        Place::Slot(track, scene) => format!("Load into slot {} of track {track}", scene + 1),
        Place::RackChain(..) => "Add to the chain".to_owned(),
        Place::NewTrack => "Add to a new track".to_owned(),
        Place::After(track) => format!("Add to a new track after track {track}"),
    }
}

/// The hover text of an entry: the kind, the detail and how to use it.
fn hover_text(entry: &Entry) -> String {
    let mut text = format!("{}: {}", entry.kind().name(), entry.name);
    if !entry.detail.is_empty() {
        text.push('\n');
        text.push_str(&entry.detail);
    }
    if !entry.tags.is_empty() {
        text.push_str("\nTags: ");
        text.push_str(&entry.tags.join(", "));
    }
    text.push_str("\nDouble-click: add. Drag: drop on a track, a chain, a slot or a pad.");
    text
}

/// The title of a user folder: its name.
fn folder_title(folder: &std::path::Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Accept a browser item that the user drops on `response`: it goes to `place`.
///
/// The response shows a frame and the label shows the result while an item
/// is over it. Give `true` if an item was dropped.
pub fn accept_drop(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    place: Place,
    actions: &mut Vec<Action>,
) -> bool {
    super::dnd::item_target(ui, response, controller, place, actions)
}

/// Make `response` the instrument of `track` as a target: a browser item
/// replaces the instrument or loads into it. An effect goes to the target around
/// it. Give `true` if an item was dropped.
pub fn accept_instrument_drop(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    track: TrackId,
    actions: &mut Vec<Action>,
) -> bool {
    let fits = egui::DragAndDrop::payload::<BrowserDrag>(ui.ctx())
        .is_some_and(|drag| !matches!(drag.0, BrowserItem::Effect(_)));
    let place = Place::Replace(sounder_plugin::Owner::Instrument(track));
    fits && accept_drop(ui, response, controller, place, actions)
}

/// Show the hot-swap button of a device or a pad: it selects it as the target
/// of the browser. `sample` tells if the place takes samples.
pub fn hot_swap_button(
    ui: &mut Ui,
    place: Place,
    name: &str,
    sample: bool,
    actions: &mut Vec<Action>,
) {
    let hint = if sample {
        SAMPLE_SWAP_HINT
    } else {
        "Hot-swap: double-click an item in the browser to replace this"
    };
    if ui.add(Button::new("⇄").frame(false)).hint(hint).clicked() {
        actions.push(Action::HotSwap(place, name.to_owned()));
    }
}

/// Show the progress of the plugin scan: "Plugin scan: 34 of 120 · Surge XT.clap".
pub fn scan_line(ui: &mut Ui, progress: Option<&crate::controller::ScanState>) {
    ui.horizontal(|ui| {
        ui.spinner();
        match progress {
            Some(p) => {
                ui.add(
                    egui::ProgressBar::new(p.done as f32 / p.total.max(1) as f32)
                        .desired_width(60.0),
                );
                ui.weak(format!(
                    "Plugin scan: {} of {} · {}",
                    p.done + 1,
                    p.total,
                    p.file
                ))
                .on_hover_text(
                    "Each plugin file loads in its own process. A file that crashes or \
                         takes more than 10 s goes to Settings → Plugins.",
                );
            }
            None => {
                ui.weak("Plugin scan: finding the files…");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use sounder_engine::{DeviceKind, ReturnId};
    use sounder_plugin::Owner;

    use super::*;
    use crate::controller::DeviceChoice;

    #[test]
    fn double_click_goes_to_hot_swap_then_channel_then_track() {
        let eq = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq));
        let sample = BrowserItem::Sample(PathBuf::from("a.wav"));
        let track = TrackId(3);
        let fx = ChannelTarget::Return(ReturnId(1));
        let swap = Place::Replace(Owner::Instrument(track));
        assert_eq!(default_place(&eq, Some(swap), Some(track), Some(fx)), swap);
        assert_eq!(
            default_place(&eq, None, Some(track), Some(fx)),
            Place::Chain(fx, None)
        );
        assert_eq!(
            default_place(&sample, None, Some(track), Some(fx)),
            Place::Track(track)
        );
        assert_eq!(default_place(&sample, None, None, None), Place::NewTrack);
        assert_eq!(default_place(&eq, None, None, None), Place::NewTrack);
        let synth = BrowserItem::Instrument(crate::controller::InstrumentChoice::Builtin(
            sounder_model::InstrumentKind::Synth2,
        ));
        assert_eq!(
            default_place(&synth, None, Some(track), Some(fx)),
            Place::NewTrack
        );
        assert_eq!(default_place(&synth, Some(swap), Some(track), None), swap);
    }
}
