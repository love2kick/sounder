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
//!
//! The catalog comes from [`crate::browser::scan`] in a worker thread. A new
//! scan starts when the folders or the plugins change, and after "Rescan".

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{
    self, Button, CollapsingHeader, Frame, Id, Response, RichText, ScrollArea, Stroke, TextEdit, Ui,
};
use sounder_engine::{ChannelTarget, TrackId};

use super::actions::Action;
use crate::browser::{self, BrowserItem, Catalog, Category, Entry, ScanInput};
use crate::controller::{Controller, Place};
use crate::gui::info::Hint;
use crate::settings::Settings;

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
    /// The folders and the number of plugins of the last scan. A change starts a new scan.
    scanned: Option<(Vec<PathBuf>, usize)>,
    /// The key of the selected item.
    selected: Option<String>,
    /// The device that a double-click replaces, and its name for people.
    hot_swap: Option<(Place, String)>,
    /// Tells if a click on a sample or a kit plays it.
    preview: bool,
    /// The notes of a preset preview that end at a time (track, pitches, `egui` time in seconds).
    preview_notes: Option<(TrackId, Vec<u8>, f64)>,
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

    /// Start a new scan if the folders or the plugins changed, and take a finished scan.
    fn update_catalog(&mut self, ui: &Ui, controller: &Controller, settings: &Settings) {
        if let Some(catalog) = self.scan.as_ref().and_then(|r| r.try_recv().ok()) {
            self.catalog = catalog;
            self.scan = None;
        }
        let catalog = controller.plugin_catalog();
        let plugins: Vec<_> = catalog
            .effects()
            .chain(catalog.instruments())
            .cloned()
            .collect();
        let state = (settings.user_folders.clone(), plugins.len());
        if self.scan.is_some() || self.scanned.as_ref() == Some(&state) {
            return;
        }
        let input = ScanInput {
            plugins,
            factory_presets: crate::presets::factory_root(),
            user_presets: crate::presets::user_root(),
            demo: crate::demo::find_dir(),
            folders: settings.user_folders.clone(),
        };
        let (sender, receiver) = mpsc::channel();
        let ctx = ui.ctx().clone();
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
/// panel: a double-click adds the item there.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut BrowserUi,
    settings: &Settings,
    track: Option<TrackId>,
    channel: Option<ChannelTarget>,
    actions: &mut Vec<Action>,
) {
    state.update_catalog(ui, controller, settings);
    end_preview_notes(ui, state, actions);
    let preset_target = track.and_then(|track| {
        controller
            .preset_id(sounder_plugin::Owner::Instrument(track))
            .map(|id| PresetTarget {
                track,
                device: id,
                beat: 60.0 / controller.settings().tempo,
            })
    });
    ui.horizontal(|ui| {
        ui.heading("Browser");
        if state.scan.is_some() {
            ui.spinner();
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
            "A click on a sample or a kit plays it once. A click on a preset of the \
             instrument of the selected track loads it and plays a note.",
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
    ui.separator();
    let place = |item: &BrowserItem, hot_swap: &Option<(Place, String)>| {
        default_place(item, hot_swap.as_ref().map(|(p, _)| *p), track, channel)
    };
    let query = state.search.trim().to_owned();
    let searching = !query.is_empty();
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut rows = Rows {
                state,
                settings,
                actions,
                place: &place,
                preset_target: preset_target.as_ref(),
            };
            let favorites: Vec<Entry> = settings
                .favorites
                .iter()
                .filter_map(|key| rows.state.catalog.find(key).cloned())
                .filter(|e| e.matches(&query))
                .collect();
            rows.section(ui, "Favorites", "fav", &favorites, searching, true);
            let recent: Vec<Entry> = settings
                .recent
                .iter()
                .filter_map(|key| rows.state.catalog.find(key).cloned())
                .filter(|e| e.matches(&query))
                .collect();
            rows.section(ui, "Recent", "recent", &recent, searching, false);
            let categories = Category::FIXED
                .into_iter()
                .chain((0..rows.state.catalog.folders.len()).map(Category::Folder));
            for category in categories {
                let entries: Vec<Entry> = rows
                    .state
                    .catalog
                    .category(category)
                    .filter(|e| e.matches(&query))
                    .cloned()
                    .collect();
                let title = match category {
                    Category::Folder(index) => folder_title(&rows.state.catalog.folders[index]),
                    _ => category.title().to_owned(),
                };
                let open = matches!(category, Category::Instruments | Category::AudioEffects);
                rows.section(
                    ui,
                    &title,
                    &format!("{category:?}"),
                    &entries,
                    searching,
                    open,
                );
            }
            if rows.settings.user_folders.is_empty() {
                ui.add_space(8.0);
                ui.weak("Add your sample folders in Settings (Ctrl+,).");
            }
        });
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
        .map(|d| d.name().to_owned())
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

/// The instrument of the selected track, for the preview of its presets.
struct PresetTarget {
    track: TrackId,
    /// The preset ID of the instrument.
    device: String,
    /// The length of one beat in seconds.
    beat: f64,
}

/// End the notes of a preset preview when their time is over.
fn end_preview_notes(ui: &Ui, state: &mut BrowserUi, actions: &mut Vec<Action>) {
    let Some((track, pitches, end)) = &state.preview_notes else {
        return;
    };
    let now = ui.input(|i| i.time);
    if now < *end {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(*end - now));
        return;
    }
    for pitch in pitches {
        actions.push(Action::PreviewNote(*track, *pitch, 0));
    }
    state.preview_notes = None;
}

/// The rows of the browser and what they need.
struct Rows<'a, F> {
    state: &'a mut BrowserUi,
    settings: &'a Settings,
    actions: &'a mut Vec<Action>,
    place: &'a F,
    preset_target: Option<&'a PresetTarget>,
}

impl<F: Fn(&BrowserItem, &Option<(Place, String)>) -> Place> Rows<'_, F> {
    /// Show one section with its entries, in subgroups if the entries have groups.
    ///
    /// An empty section is not shown. During a search all sections are open.
    fn section(
        &mut self,
        ui: &mut Ui,
        title: &str,
        salt: &str,
        entries: &[Entry],
        searching: bool,
        default_open: bool,
    ) {
        if entries.is_empty() {
            return;
        }
        CollapsingHeader::new(RichText::new(format!("{title} ({})", entries.len())).strong())
            .id_salt(("browser section", salt))
            .default_open(default_open)
            .open(searching.then_some(true))
            .show(ui, |ui| {
                let mut start = 0;
                while start < entries.len() {
                    let group = &entries[start].group;
                    let end = entries[start..]
                        .iter()
                        .position(|e| e.group != *group)
                        .map_or(entries.len(), |count| start + count);
                    if group.is_empty() {
                        for entry in &entries[start..end] {
                            self.row(ui, entry, salt);
                        }
                    } else {
                        CollapsingHeader::new(format!("{group} ({})", end - start))
                            .id_salt(("browser group", salt, group))
                            .open(searching.then_some(true))
                            .show(ui, |ui| {
                                for entry in &entries[start..end] {
                                    self.row(ui, entry, salt);
                                }
                            });
                    }
                    start = end;
                }
            });
    }

    /// Show one item: click, double-click, drag and its menu.
    fn row(&mut self, ui: &mut Ui, entry: &Entry, salt: &str) {
        let key = entry.item.key();
        let selected = self.state.selected.as_deref() == Some(key.as_str());
        let favorite = self.settings.favorites.contains(&key);
        let mut text = if favorite {
            format!("★ {}", entry.name)
        } else {
            entry.name.clone()
        };
        if !entry.badge.is_empty() {
            text = format!("{text}  [{}]", entry.badge);
        }
        let response = ui
            .dnd_drag_source(
                Id::unique(("browser item", salt, &key)),
                BrowserDrag(entry.item.clone()),
                |ui| ui.selectable_label(selected, text),
            )
            .inner;
        let response = response.hint(hover_text(entry));
        if response.clicked() {
            self.state.selected = Some(key.clone());
            if self.state.preview && entry.item.can_preview() {
                self.actions.push(Action::PreviewItem(entry.item.clone()));
            }
            if self.state.preview {
                self.preview_preset(ui, entry);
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
            if ui.button("Add to a new track").clicked() {
                self.actions
                    .push(Action::UseItem(entry.item.clone(), Place::NewTrack));
                ui.close();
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
                self.actions.push(Action::FavoriteItem(key.clone()));
                ui.close();
            }
        });
    }
}

impl<F> Rows<'_, F> {
    /// Load a preset of the instrument of the selected track and play a
    /// short phrase: C4 for one beat, or a chord for two beats for a pad.
    fn preview_preset(&mut self, ui: &Ui, entry: &Entry) {
        let (BrowserItem::Preset { device, path }, Some(target)) =
            (&entry.item, self.preset_target)
        else {
            return;
        };
        if *device != target.device {
            return;
        }
        let track = target.track;
        if let Some((old, pitches, _)) = self.state.preview_notes.take() {
            for pitch in pitches {
                self.actions.push(Action::PreviewNote(old, pitch, 0));
            }
        }
        let pad = entry.tags.iter().any(|tag| tag == "pad");
        let (pitches, beats) = if pad {
            (vec![60, 64, 67], 2.0)
        } else {
            (vec![60], 1.0)
        };
        self.actions.push(Action::LoadPreset(
            sounder_plugin::Owner::Instrument(track),
            path.clone(),
        ));
        for pitch in &pitches {
            self.actions.push(Action::PreviewNote(track, *pitch, 100));
        }
        let end = ui.input(|i| i.time) + target.beat * beats;
        self.state.preview_notes = Some((track, pitches, end));
    }
}

/// Give the place of a double-click: the hot-swap target, else the channel of
/// the device panel for effects and presets, else the selected track, else a new track.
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
        (_, _, Some(track)) => Place::Track(track),
        _ => Place::NewTrack,
    }
}

/// The text of the "add" menu item for a place.
fn add_text(place: Place) -> String {
    match place {
        Place::Replace(_) | Place::Pad(..) => "Replace (hot-swap)".to_owned(),
        Place::Track(track) => format!("Add to track {track}"),
        Place::Chain(ChannelTarget::Track(track), _) => format!("Add to track {track}"),
        Place::Chain(ChannelTarget::Return(id), _) => format!("Add to return {id}"),
        Place::Chain(ChannelTarget::Master, _) => "Add to the master".to_owned(),
        Place::Slot(track, scene) => format!("Load into slot {} of track {track}", scene + 1),
        Place::RackChain(..) => "Add to the chain".to_owned(),
        Place::NewTrack => "Add to a new track".to_owned(),
    }
}

/// The hover text of an entry: the kind, the detail and how to use it.
fn hover_text(entry: &Entry) -> String {
    let kind = match &entry.item {
        BrowserItem::Instrument(_) => "Instrument",
        BrowserItem::Effect(_) => "Effect",
        BrowserItem::Preset { .. } => "Preset",
        BrowserItem::Kit(_) => "Drum kit",
        BrowserItem::Sample(_) => "Sample",
    };
    let mut text = format!("{kind}: {}", entry.name);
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
    }
}
