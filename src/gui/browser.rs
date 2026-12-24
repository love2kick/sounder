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
//! - Drag an item to a track header, a place in the device chain, a clip slot,
//!   a drum pad or the empty area of a view (a new track).
//! - A right-click opens a menu: add, preview, favorite.
//! - Keys after a click in the list, or Enter or Down in the search field: Up
//!   and Down move the selection, Enter adds the item, Space plays a preview,
//!   Esc gives the keys back to the views.
//! - The pointer on a sample or a preset for 0.5 s shows a card: the length,
//!   the rate, a tempo guess and a waveform, or the device and the tags.
//! - The line at the bottom says what a double-click does with the selected item.
//! - The browser can show in its own window ("Window", and "Dock" puts it back).
//!
//! The catalog comes from [`crate::browser::scan`] in a worker thread. A new
//! scan starts when the folders or the plugins change, and after "Rescan".

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{
    self, Button, CollapsingHeader, Color32, Frame, Key, Modifiers, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui, vec2,
};
use sounder_engine::{ChannelTarget, TrackId};

use super::actions::Action;
use crate::browser::{self, BrowserItem, Catalog, Category, Entry, Kind, ScanInput};
use crate::controller::{Controller, Place, TryRequest, TrySound, TryView};
use crate::gui::info::Hint;
use crate::job_queue::JobQueue;
use crate::sample_info::{self, SampleInfo};
use crate::settings::Settings;

/// The keys that the browser list takes before the global shortcuts while it has the keys.
pub const OWN_KEYS: [(Modifiers, Key); 1] = [(Modifiers::NONE, Key::Space)];

/// The most audio files with facts in the cache.
const SAMPLE_CACHE: usize = 200;

/// The height of the line at the bottom of the browser in points.
pub(super) const FOOTER_HEIGHT: f32 = 64.0;

/// The height of the line at the bottom of the browser while no row is selected.
pub(super) const FOLDED_FOOTER_HEIGHT: f32 = 22.0;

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
    /// The catalog that a worker thread makes now.
    scan: Option<Receiver<Catalog>>,
    /// The folders and the revision of the plugin catalog of the last scan. A change starts a new scan.
    scanned: Option<(Vec<PathBuf>, u64)>,
    /// The key of the selected item.
    selected: Option<String>,
    /// The device that a double-click replaces, and its name for people.
    hot_swap: Option<(Place, String)>,
    /// Tells if a click on a sample or a kit plays it.
    preview: bool,
    /// Tells if the list has Up, Down, Enter, Space and Esc.
    keys: bool,
    /// The keys of the rows of the last frame, in order, for Up and Down.
    visible: Vec<String>,
    /// The keys of the rows of this frame.
    next_visible: Vec<String>,
    /// Tells if the list scrolls to the selected row in this frame.
    scroll_to_selected: bool,
    /// The place of the browser in the window in the last frame.
    rect: Option<Rect>,
    /// Facts about the audio files under the pointer or selected.
    samples: SampleCache,
    /// Tells if the first row gets the selection when the list has rows.
    select_first: bool,
    /// Tells if the first row starts a preview then, for a screenshot.
    try_first: bool,
    /// The count of catalogs that a scan made: a new catalog makes the lists again.
    generation: u64,
    /// The size of a row of the last frame: a row out of the visible part
    /// takes its place without its widgets.
    row_size: Option<egui::Vec2>,
    /// The sections of the last frame. They change only with the catalog,
    /// the search, the favorites or the recent items.
    lists: Option<Lists>,
}

/// The sections of the browser with the entries that match the search.
struct Lists {
    key: ListsKey,
    sections: Vec<Section>,
}

/// The values that the sections depend on.
#[derive(PartialEq)]
struct ListsKey {
    generation: u64,
    query: String,
    favorites: Vec<String>,
    recent: Vec<String>,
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
}

impl Lists {
    /// Find the entries of each section that match the query of `key`.
    fn new(catalog: &Catalog, key: ListsKey) -> Self {
        let query = key.query.as_str();
        let pick = |keys: &[String]| -> Vec<Entry> {
            keys.iter()
                .filter_map(|k| catalog.find(k).cloned())
                .filter(|e| e.matches(query))
                .collect()
        };
        let mut sections = vec![
            Section {
                title: "Favorites".into(),
                salt: "fav".into(),
                entries: pick(&key.favorites),
                keys: Vec::new(),
                open: true,
            },
            Section {
                title: "Recent".into(),
                salt: "recent".into(),
                entries: pick(&key.recent),
                keys: Vec::new(),
                open: false,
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
                    .filter(|e| e.matches(query))
                    .cloned()
                    .collect(),
                keys: Vec::new(),
                open: matches!(category, Category::Instruments | Category::AudioEffects),
            });
        }
        for section in &mut sections {
            section.keys = section.entries.iter().map(|e| e.item.key()).collect();
        }
        Self { key, sections }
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
    /// Read the folders again at the next frame, for example after a preset save.
    pub fn rescan(&mut self) {
        self.scanned = None;
    }

    /// Set the text of the search field.
    pub fn set_search(&mut self, text: &str) {
        text.clone_into(&mut self.search);
    }

    /// Put the focus into the search field at the next frame.
    pub fn focus_search(&mut self) {
        self.focus_search = true;
    }

    /// Choose the device that the next double-click replaces.
    pub fn set_hot_swap(&mut self, place: Place, name: String) {
        self.hot_swap = Some((place, name));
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
            self.catalog = catalog;
            self.generation += 1;
            self.scan = None;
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
    let preset_target = PresetTarget {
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
    ui.horizontal(|ui| {
        let search = ui.add(
            TextEdit::singleline(&mut state.search)
                .hint_text("Search or tag (Ctrl+F)")
                .desired_width(ui.available_width() - 70.0),
        );
        if std::mem::take(&mut state.focus_search) {
            search.request_focus();
        }
        if search.has_focus() || search.lost_focus() {
            // Esc in the search field leaves the field: it does not end a preview.
            state.keys = false;
        }
        // Down or Enter in the search field gives the keys to the result list.
        let down = search.has_focus() && ui.input(|i| i.key_pressed(Key::ArrowDown));
        let enter = search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if down || enter {
            search.surrender_focus();
            state.select_first();
        }
        if ui.small_button("✕").hint("Clear the search").clicked() {
            state.search.clear();
        }
        if ui
            .small_button("⟳")
            .hint("Read the folders and the presets again")
            .clicked()
        {
            state.rescan();
        }
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut state.preview, "Preview").hint(
            "A click on a sample or a kit plays it once. A click on a preset of an \
             instrument lets you hear it in the song. Then keep it, or go back.",
        );
        if let Some(file) = controller.preview_file() {
            if ui.small_button("■").hint("Stop the preview").clicked() {
                actions.push(Action::StopPreview);
            }
            ui.weak(
                file.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            );
        }
    });
    if let Some((_, name)) = &state.hot_swap {
        let mut cancel = false;
        Frame::group(ui.style())
            .stroke(Stroke::new(1.0, ui.visuals().selection.stroke.color))
            .show(ui, |ui| {
                ui.label(RichText::new(format!("Hot-swap: {name}")).strong());
                ui.weak("Double-click an item to replace it.");
                cancel = ui.small_button("Cancel").clicked();
            });
        if cancel {
            state.hot_swap = None;
        }
    }
    let place = |item: &BrowserItem, hot_swap: &Option<(Place, String)>| {
        default_place(item, hot_swap.as_ref().map(|(p, _)| *p), track, channel)
    };
    let query = state.search.trim().to_owned();
    let searching = !query.is_empty();
    if searching {
        let count = state.catalog.count_matching(&query);
        if count == 0 {
            ui.label(
                RichText::new(browser::no_result_text(
                    &query,
                    &state.catalog.frequent_tags(5),
                ))
                .weak(),
            );
        } else {
            let noun = if count == 1 { "result" } else { "results" };
            ui.weak(format!("{count} {noun} · Enter or Down: go to the list"));
        }
    }
    super::line_light::separator(ui);
    if state.keys && !ui.ctx().egui_wants_keyboard_input() {
        let tried = browser_try(controller);
        list_keys(ui, state, &place, (&preset_target, tried), actions);
    }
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
            try_line(ui, controller, state.keys, actions);
        } else {
            where_line(ui, controller, state, &place);
        }
    });
    // Compare by reference: the clones of the key only for a new list.
    let lists = match state.lists.take() {
        Some(lists)
            if lists.key.generation == state.generation
                && lists.key.query == *query
                && lists.key.favorites == settings.favorites
                && lists.key.recent == settings.recent =>
        {
            lists
        }
        _ => Lists::new(
            &state.catalog,
            ListsKey {
                generation: state.generation,
                query: query.clone(),
                favorites: settings.favorites.clone(),
                recent: settings.recent.clone(),
            },
        ),
    };
    ScrollArea::vertical()
        .id_salt(if searching {
            "browser results"
        } else {
            "browser tree"
        })
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut rows = Rows {
                state,
                settings,
                actions,
                place: &place,
                preset_target: &preset_target,
            };
            for section in &lists.sections {
                rows.section(ui, section, searching);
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
    if state.select_first && !state.visible.is_empty() {
        state.select_first = false;
        state.selected = state.visible.first().cloned();
        state.scroll_to_selected = true;
        let first = state.selected.as_deref();
        if std::mem::take(&mut state.try_first)
            && let Some(entry) = first.and_then(|key| state.catalog.find(key))
        {
            preview_preset(&preset_target, entry, actions);
        }
        ui.ctx().request_repaint();
    }
}

/// Use the keys of the list: Up and Down move the selection, Enter adds the
/// item, Space plays a preview, Esc gives the keys back to the views. During the
/// preview of a preset (`tried`), Enter on its row keeps it and Esc ends it.
fn list_keys<F: Fn(&BrowserItem, &Option<(Place, String)>) -> Place>(
    ui: &Ui,
    state: &mut BrowserUi,
    place: &F,
    (preset_target, tried): (&PresetTarget, Option<&TryRequest>),
    actions: &mut Vec<Action>,
) {
    let [down, up, enter, space, escape] = ui.input_mut(|i| {
        [
            Key::ArrowDown,
            Key::ArrowUp,
            Key::Enter,
            Key::Space,
            Key::Escape,
        ]
        .map(|key| i.consume_key(Modifiers::NONE, key))
    });
    if escape {
        match tried {
            Some(_) => actions.push(Action::DropTry),
            None => state.keys = false,
        }
        return;
    }
    if down || up {
        state.selected = step_selection(&state.visible, state.selected.as_deref(), down);
        state.scroll_to_selected = true;
    }
    let Some(entry) = state
        .selected
        .as_deref()
        .and_then(|key| state.catalog.find(key))
        .cloned()
    else {
        return;
    };
    let hears = tried.is_some_and(|t| t.sound == TrySound::Item(entry.item.clone()));
    if enter && hears && state.hot_swap.is_none() {
        actions.push(Action::KeepTry);
    } else if enter {
        actions.push(Action::UseItem(
            entry.item.clone(),
            place(&entry.item, &state.hot_swap),
        ));
        state.hot_swap = None;
    }
    if space {
        if entry.item.can_preview() {
            actions.push(Action::PreviewItem(entry.item.clone()));
        }
        preview_preset(preset_target, &entry, actions);
    }
}

/// Give the row after (`down`) or before the selected row, or the first row
/// if no row is selected. The selection stays at the first and the last row.
fn step_selection(visible: &[String], selected: Option<&str>, down: bool) -> Option<String> {
    let index = selected.and_then(|key| visible.iter().position(|k| k == key));
    let next = match (index, down) {
        (None, _) => 0,
        (Some(i), true) => (i + 1).min(visible.len().saturating_sub(1)),
        (Some(i), false) => i.saturating_sub(1),
    };
    visible.get(next).cloned()
}

/// Show what a double-click or Enter does with the selected item, and the
/// facts of a selected audio file.
fn where_line<F: Fn(&BrowserItem, &Option<(Place, String)>) -> Place>(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut BrowserUi,
    place: &F,
) {
    let Some(entry) = state
        .selected
        .as_deref()
        .and_then(|key| state.catalog.find(key))
        .cloned()
    else {
        ui.add(
            egui::Label::new(RichText::new("Select an item to see where it goes.").weak())
                .truncate(),
        )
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
    ui.add(egui::Label::new(RichText::new(text).small()).wrap());
    if let (Kind::Sample, BrowserItem::Sample(path)) = (entry.kind(), &entry.item) {
        sample_facts(ui, &mut state.samples, path, ui.available_width());
    }
}

/// Show the facts and the waveform of an audio file, or "Reading…".
fn sample_facts(ui: &mut Ui, samples: &mut SampleCache, path: &Path, width: f32) {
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

/// The selected track, for the preview of presets.
struct PresetTarget {
    track: Option<TrackId>,
    /// The preset ID of its instrument.
    device: Option<String>,
}

/// The rows of the browser and what they need.
struct Rows<'a, F> {
    state: &'a mut BrowserUi,
    settings: &'a Settings,
    actions: &'a mut Vec<Action>,
    place: &'a F,
    preset_target: &'a PresetTarget,
}

impl<F: Fn(&BrowserItem, &Option<(Place, String)>) -> Place> Rows<'_, F> {
    /// Show one section with its entries, in subgroups if the entries have groups.
    ///
    /// An empty section is not shown. During a search all sections start
    /// open. The search has its own open state, so the folders of the tree
    /// stay as the user left them.
    fn section(&mut self, ui: &mut Ui, section: &Section, searching: bool) {
        let (entries, keys) = (&section.entries, &section.keys);
        if entries.is_empty() {
            return;
        }
        CollapsingHeader::new(
            RichText::new(format!("{} ({})", section.title, entries.len())).strong(),
        )
        .id_salt(("browser section", &section.salt, searching))
        .default_open(section.open || searching)
        .show(ui, |ui| {
            for (group, rows) in groups(entries) {
                if group.is_empty() {
                    for index in rows {
                        self.row(ui, &entries[index], &keys[index]);
                    }
                } else {
                    CollapsingHeader::new(format!("{group} ({})", rows.len()))
                        .id_salt(("browser group", &section.salt, group, searching))
                        .default_open(searching)
                        .show(ui, |ui| {
                            for index in rows {
                                self.row(ui, &entries[index], &keys[index]);
                            }
                        });
                }
            }
        });
    }

    /// Show one item: click, double-click, drag and its menu.
    fn row(&mut self, ui: &mut Ui, entry: &Entry, key: &str) {
        let selected = self.state.selected.as_deref() == Some(key);
        if let Some(size) = self.state.row_size
            && !(selected && self.state.scroll_to_selected)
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
                ui.add(
                    Button::selectable(selected, text)
                        .truncate()
                        .sense(Sense::click_and_drag()),
                )
            })
        });
        self.state.row_size = Some(row.response.rect.size());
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
        if selected && self.state.scroll_to_selected {
            response.scroll_to_me(None);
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
            self.state.keys = true;
            if self.state.preview && entry.item.can_preview() {
                self.actions.push(Action::PreviewItem(entry.item.clone()));
            }
            if self.state.preview {
                preview_preset(self.preset_target, entry, self.actions);
            }
        }
        if response.double_clicked() {
            let place = (self.place)(&entry.item, &self.state.hot_swap);
            self.actions
                .push(Action::UseItem(entry.item.clone(), place));
            self.state.hot_swap = None;
        }
        response.context_menu(|ui| {
            let place = (self.place)(&entry.item, &self.state.hot_swap);
            if ui.button(add_text(place)).clicked() {
                self.actions
                    .push(Action::UseItem(entry.item.clone(), place));
                self.state.hot_swap = None;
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
                    sample_facts(ui, samples, path, 220.0);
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

/// Show the preset that a person hears, with the buttons to keep it or to go back.
/// `keys` tells if the list has Enter and Esc.
fn try_line(ui: &mut Ui, controller: &Controller, keys: bool, actions: &mut Vec<Action>) {
    let Some(tried) = controller.trying() else {
        return;
    };
    let track = controller.project().track(tried.track());
    let track = track.map_or_else(String::new, |t| format!("{} {}", t.id, t.name));
    let new = if tried.adds() { "the new track " } else { "" };
    let name = &tried.request().name;
    let text = format!("Trying {name} on {new}{track}.");
    ui.add(egui::Label::new(RichText::new(text).small().strong()).truncate());
    ui.horizontal(|ui| {
        let keep = ui.small_button("Keep");
        if keep.hint("Keep this sound: one undo step").clicked() {
            actions.push(Action::KeepTry);
        }
        let back = ui.small_button("Back");
        let hint = "The sound from before the first preview comes back";
        if back.hint(hint).clicked() {
            actions.push(Action::DropTry);
        }
        if keys {
            let text = RichText::new("Enter: keep · Esc: back").small();
            ui.add(egui::Label::new(text).truncate());
        }
    });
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

/// Show the hot-swap button of a device: it selects the device as the target
/// of the next double-click in the browser.
pub fn hot_swap_button(ui: &mut Ui, place: Place, name: &str, actions: &mut Vec<Action>) {
    if ui
        .add(Button::new("⇄").frame(false))
        .hint("Hot-swap: double-click an item in the browser to replace this")
        .clicked()
    {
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
    fn up_and_down_step_through_the_rows_and_stop_at_the_ends() {
        let rows: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        assert_eq!(step_selection(&rows, None, true).as_deref(), Some("a"));
        assert_eq!(step_selection(&rows, Some("a"), true).as_deref(), Some("b"));
        assert_eq!(step_selection(&rows, Some("c"), true).as_deref(), Some("c"));
        assert_eq!(
            step_selection(&rows, Some("b"), false).as_deref(),
            Some("a")
        );
        assert_eq!(
            step_selection(&rows, Some("a"), false).as_deref(),
            Some("a")
        );
        assert_eq!(
            step_selection(&rows, Some("gone"), true).as_deref(),
            Some("a")
        );
        assert_eq!(step_selection(&[], None, true), None);
    }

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
