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
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use eframe::egui::{
    self, Align, Frame, Key, Layout, Modifiers, Rect, RichText, ScrollArea, Stroke, TextEdit, Ui,
    vec2,
};
use sounder_engine::{ChannelTarget, TrackId};

use super::actions::{Action, BrowserAction, ShowAction, SoundAction};
use crate::browser::sort::CatalogOrder;
use crate::browser::{self, BrowserItem, Catalog, Entry, ScanInput};
use crate::controller::{Controller, Place};
use crate::gui::info::Hint;
use crate::settings::Settings;
use keys::{PresetTarget, default_place, list_keys, save_preset_target};
use lists::{Lists, ListsKey, Section};
use preview::{SampleCache, browser_try, hear, rest_step, stop_sound, try_line, where_line};
use rows::Rows;

mod candidates;
mod drops;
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
    catalog: Catalog,
    /// The keys and the A to Z places of the entries of the catalog.
    order: CatalogOrder,
    /// The index of each entry of the catalog by its key.
    index: HashMap<String, usize>,
    /// The catalog that a worker thread makes now.
    scan: Option<Receiver<(Catalog, CatalogOrder)>>,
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
    /// the search, the order, the favorites, the recent items or the candidates.
    lists: Option<Lists>,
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
    fn take_catalog(&mut self, catalog: Catalog, order: CatalogOrder) {
        self.index.clear();
        for (index, key) in order.keys.iter().enumerate() {
            // The first entry counts, as in `Catalog::find`.
            self.index.entry(key.clone()).or_insert(index);
        }
        self.catalog = catalog;
        self.order = order;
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
        if let Some((catalog, order)) = self.scan.as_ref().and_then(|r| r.try_recv().ok()) {
            self.take_catalog(catalog, order);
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
            let catalog = browser::scan(&input);
            let order = CatalogOrder::new(&catalog);
            // The receiver is gone if the window closed: nothing to do then.
            let _ = sender.send((catalog, order));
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
        state.renew_order();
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
            actions.push(BrowserAction::OwnWindow(!window).into());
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
                actions.push(SoundAction::StopPreview.into());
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
                actions.push(SoundAction::DropTry.into());
            }
        }
    }
    let place = |item: &BrowserItem, hot_swap: &Option<(Place, String)>| {
        default_place(item, hot_swap.as_ref().map(|(p, _)| *p), track, channel)
    };
    let samples_only = preset_target.sample_swap.is_some();
    let query = state.search.trim().to_owned();
    let searching = !query.is_empty();
    let wanted = ListsKey {
        generation: state.generation,
        query: Cow::Borrowed(&query),
        sort: settings.browser_sort,
        favorites: Cow::Borrowed(&settings.favorites),
        recent: Cow::Borrowed(&settings.recent),
        candidates: Cow::Borrowed(controller.candidates().keys()),
        samples_only,
    };
    let lists = state.take_lists(wanted, settings.browser_uses.as_ref());
    sort_menu::line(ui, settings, searching.then_some(lists.count), actions);
    if searching && lists.count == 0 {
        // Only presets have tags.
        let tags = if samples_only { 0 } else { 5 };
        let tags = state.catalog.frequent_tags(tags);
        ui.label(RichText::new(browser::no_result_text(&query, &tags)).weak());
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
                        rows.actions.push(ShowAction::ChooseSampleFolder.into());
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
