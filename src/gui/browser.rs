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
//! - The menu over the list sorts the rows and the groups: A to Z, most used, last used
//!   or by type (see [`sort_menu`] and [`lists`]).
//! - The browser can show in its own window ("Window", and "Dock" puts it back).
//! - The settings keep the search text, the selected row and the "Preview" switch.
//!
//! The catalog comes from [`crate::browser::scan`] in a worker thread. A new
//! scan starts when the folders or the plugins change, and after "Rescan".

use std::borrow::Cow;
use std::path::Path;
use std::time::Duration;

use eframe::egui::{self, Key, Modifiers, Rect, RichText, Ui};
use sounder_engine::{ChannelTarget, TrackId};

use super::actions::Action;
use crate::browser::{self, BrowserItem, Catalog, Entry};
use crate::controller::{Controller, Place};
use crate::settings::Settings;
use items::Items;
use keys::{PresetTarget, default_place, list_keys, save_preset_target};
use lists::{Lists, ListsKey, Section};
use preview::{SampleCache, browser_try, hear, rest_step};
use rows::List;

mod candidates;
mod drops;
mod head;
mod items;
mod keys;
mod lists;
mod preview;
mod rows;
mod sort_menu;
mod walk;

pub use drops::{BrowserDrag, accept_drop, accept_instrument_drop, hot_swap_button};
pub use sort_menu::added_item;

/// The keys that the browser list takes before the global shortcuts while it has the keys.
pub const OWN_KEYS: [(Modifiers, Key); 1] = [(Modifiers::NONE, Key::Space)];

/// The height of the line at the bottom of the browser in points.
pub(super) const FOOTER_HEIGHT: f32 = 64.0;

/// The height of the line at the bottom of the browser while no row is selected.
pub(super) const FOLDED_FOOTER_HEIGHT: f32 = 22.0;

/// The time in seconds between a change of the browser and its save in the settings.
const SAVE_DELAY: f64 = 1.0;

/// The hint of the hot-swap of a sample.
pub(super) const SAMPLE_SWAP_HINT: &str = "Hot-swap: walk through the samples in the browser \
     with Up and Down and hear each one in this place. Enter keeps it, Esc goes back";

/// The state of the browser.
#[derive(Default)]
pub struct BrowserUi {
    search: String,
    /// Tells if the search field gets the focus in the next frame.
    focus_search: bool,
    /// The items of the browser, from the last scan.
    items: Items,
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
    /// What the first row gets when the list has rows.
    first: FirstRow,
    /// Tells if the search field gave the keys to the list in the last frame.
    gave_keys: bool,
    /// The height of a row of the last frame: a row out of the visible part
    /// takes its place without its widgets.
    row_height: Option<f32>,
    /// The sections of the last frame. They change only with the catalog,
    /// the search, the order, the favorites, the recent items or the candidates.
    lists: Option<Lists>,
}

/// What the first row of the list gets when the list has rows.
#[derive(Debug, Default)]
struct FirstRow {
    /// It gets the selection.
    select: bool,
    /// It then plays as a row that the person selected.
    hear: bool,
    /// It then starts a preview, for a screenshot.
    preview: bool,
}

/// What the browser shows and where its items go.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    /// The song and the engine.
    pub controller: &'a Controller,
    /// The settings with the favorites and the folders.
    pub settings: &'a Settings,
    /// The selected track: a double-click adds the item there.
    pub track: Option<TrackId>,
    /// The channel of the device panel: a double-click adds an effect there.
    pub channel: Option<ChannelTarget>,
    /// Tells if the browser shows in its own window.
    pub window: bool,
}

impl Shown<'_> {
    /// Give the place where a double-click puts `item`.
    fn place(&self, item: &BrowserItem, hot_swap: Option<&(Place, String)>) -> Place {
        let swap = hot_swap.map(|(place, _)| *place);
        default_place(item, swap, self.track, self.channel)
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

    /// Find the entry with this key.
    fn find(&self, key: &str) -> Option<&Entry> {
        self.items.find(key)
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

    /// Read the folders again at the next frame, for example after a preset save.
    pub fn rescan(&mut self) {
        self.items.rescan();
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
        if self.items.generation() == 0 || self.find(&key).is_some() {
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
        self.first.select = true;
        self.keys = true;
    }

    /// Let the person hear the first result when the list has rows, for a screenshot.
    pub fn try_first(&mut self) {
        self.first.preview = true;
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
        (self.items.catalog(), self.items.generation())
    }

    /// Start a new scan if the folders or the plugins changed, and take a finished scan.
    pub fn update_catalog(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        settings: &Settings,
    ) {
        let new = self.items.update(ctx, controller, settings);
        if new && self.reveal && self.selected_entry().is_none() {
            // The file or the folder of the last run is gone.
            self.selected = None;
            self.reveal = false;
        }
    }

    /// Follow the scan, the sounds that play and the open project. Give the places where
    /// the rows sound.
    fn follow<'a>(&mut self, ctx: &egui::Context, shown: &Shown<'a>) -> PresetTarget<'a> {
        let (controller, track) = (shown.controller, shown.track);
        self.update_catalog(ctx, controller, shown.settings);
        if let Some((count, item)) = controller.heard_item()
            && count != self.heard.seen
        {
            self.heard.seen = count;
            self.heard.add(item.key());
        }
        if self.project_loads != controller.project_loads() {
            // The track of the hot-swap was in another project.
            self.project_loads = controller.project_loads();
            self.hot_swap = None;
            self.renew_order();
        }
        let place = self.hot_swap.as_ref().map(|(place, _)| *place);
        let sample_swap = place.filter(|&place| controller.sample_place(place).is_some());
        if matches!(place, Some(Place::Pad(..))) && sample_swap.is_none() {
            // The drum machine is gone.
            self.hot_swap = None;
        }
        PresetTarget {
            sample_swap,
            tried: browser_try(controller),
            track,
            device: track
                .and_then(|track| controller.preset_id(sounder_plugin::Owner::Instrument(track))),
        }
    }

    /// Give the sections of the list, and the text of the search without the spaces around it.
    fn lists(&mut self, shown: &Shown<'_>, samples_only: bool) -> (Lists, String) {
        let settings = shown.settings;
        let query = self.search.trim().to_owned();
        let wanted = ListsKey {
            generation: self.items.generation(),
            query: Cow::Borrowed(&query),
            sort: settings.browser_sort,
            favorites: Cow::Borrowed(&settings.favorites),
            recent: Cow::Borrowed(&settings.recent),
            candidates: Cow::Borrowed(shown.controller.candidates().keys()),
            samples_only,
        };
        let lists = self.take_lists(wanted, settings.browser_uses.as_ref());
        (lists, query)
    }

    /// Take the rows of this frame. `offset` is the scroll place of the list, or `None`
    /// during a compare: its rows do not move.
    fn take_rows(
        &mut self,
        ui: &Ui,
        candidates: &[String],
        samples_only: bool,
        offset: Option<f32>,
    ) {
        self.visible = std::mem::take(&mut self.next_visible);
        self.scroll_to_selected = false;
        let Some(offset) = offset else {
            return;
        };
        if let Some(height) = self.settle(candidates, samples_only, self.section, offset) {
            // The rows that the person reads stay in their place.
            self.scroll_offset = Some((offset + height).max(0.0));
            ui.ctx()
                .request_discard("the section of the candidates changed");
        }
        if self.scroll_to_selected {
            ui.ctx().request_repaint();
        }
    }

    /// Select the first result, the row `first`, when the list has rows, and let the
    /// person hear it.
    fn take_first(
        &mut self,
        ui: &Ui,
        first: usize,
        target: &PresetTarget,
        actions: &mut Vec<Action>,
    ) {
        if !self.first.select || self.visible.len() <= first {
            return;
        }
        self.first.select = false;
        self.reveal = false;
        self.select(first);
        if std::mem::take(&mut self.first.preview)
            && let Some(entry) = self.selected_entry()
        {
            hear(target, entry, actions);
        }
        if std::mem::take(&mut self.first.hear) {
            self.wait_for_rest(ui);
        }
        ui.ctx().request_repaint();
    }
}

/// Show the browser. Add the actions of the user to `actions`.
pub fn show(ui: &mut Ui, state: &mut BrowserUi, shown: &Shown<'_>, actions: &mut Vec<Action>) {
    let controller = shown.controller;
    state.rect = Some(ui.max_rect());
    let mut target = state.follow(ui.ctx(), shown);
    head::title(ui, state.items.scans(), shown.window, actions);
    if controller.plugin_scan_running() {
        scan_line(ui, controller.plugin_scan_progress());
    }
    save_preset_target(ui, controller, actions);
    head::search(ui, state);
    head::preview(ui, controller, &mut state.preview, actions);
    head::hot_swap(ui, state, &mut target, actions);
    let samples_only = target.sample_swap.is_some();
    let (lists, query) = state.lists(shown, samples_only);
    let searching = !query.is_empty();
    let results = searching.then_some(lists.count);
    sort_menu::line(ui, shown.settings, results, actions);
    if results == Some(0) {
        // Only presets have tags.
        let tags = if samples_only { 0 } else { 5 };
        let tags = state.items.catalog().frequent_tags(tags);
        ui.label(RichText::new(browser::no_result_text(&query, &tags)).weak());
    }
    super::line_light::separator(ui);
    if state.keys && !ui.ctx().egui_wants_keyboard_input() {
        list_keys(ui, state, shown, &target, actions);
    }
    let compared = state.compared_rows(ui, controller, &lists.sections[0], &target, actions);
    rest_step(ui, controller, state, &target, actions);
    let one_left = state.compare.is_some() && compared.rows.len() == 1;
    head::footer(ui, state, shown, one_left, actions);
    let compares = state.compare.is_some();
    let count = compared.rows.len();
    if compares && candidates::compare_line(ui, state.selected_at, count, compared.hidden, actions)
    {
        state.toggle_compare = true;
    }
    let list = List {
        shown,
        target: &target,
        sections: &lists.sections,
        searching,
        compared: compares.then_some(compared.rows),
    };
    let offset = list.show(ui, state, actions);
    state.lists = Some(lists);
    let candidates = controller.candidates().keys();
    state.take_rows(ui, candidates, samples_only, (!compares).then_some(offset));
    // The first result comes after the candidates: the search does not find them.
    let first = if compares { 0 } else { state.section.0 };
    state.take_first(ui, first, &target, actions);
}

/// Give the section that shows the selected row of the last run: its own section, else
/// "Candidates", "Favorites" or "Recent". `None` if the search hides the row.
fn reveal_section(sections: &[Section], state: &mut BrowserUi) -> Option<usize> {
    if state.items.generation() == 0 {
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
mod tests;
