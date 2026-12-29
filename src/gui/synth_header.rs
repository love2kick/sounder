//! The preset header of the synths: one row above the synth panel.
//!
//! - The preset name opens the preset browser: a search field (names, tags
//!   and descriptions), the category chips, the favourites filter and the
//!   list. A star marks a favourite: the favourites are the browser
//!   favourites in the settings. A dot after the name tells that the values
//!   differ from the preset.
//! - The category and the tags of the preset as chips.
//! - ◀ and ▶ step in the category, Save, Save as, Init and Random (a random
//!   preset of the category).
//! - A and B: the A/B compare of the whole state (see
//!   [`crate::controller::compare`]). "A→B" copies the state that plays.
//! - Mutate with its amount: random steps around the values, one undo step.
//!
//! The header shows for the built-in synths, Sounder Patch and the Sounder
//! synth plugins (see [`has_header`]).

use eframe::egui::{self, Button, Id, PopupCloseBehavior, RichText, ScrollArea, TextEdit, Ui};
use sounder_dsp::ParamInfo;
use sounder_engine::InstrumentKind;
use sounder_plugin::Owner;

use super::actions::{
    Action, AskNameAction, BrowserAction, DialogAction, InstrumentAction, PluginAction,
};
use super::synth_window;
use crate::browser::category_title;
use crate::controller::Controller;
use crate::gui::info::Hint;
use crate::presets::{self, PresetEntry};

/// The time in seconds that a preset list stays in the cache before a new read.
const CATALOG_SECONDS: f64 = 3.0;

/// The amount of "Mutate" at the start.
const MUTATE_AMOUNT: f32 = 0.2;

/// The width of the preset browser in points.
const BROWSER_WIDTH: f32 = 340.0;

/// The height of the preset list of the browser in points.
const LIST_HEIGHT: f32 = 260.0;

/// The start of the plugin IDs of the Sounder synth plugins.
const SOUNDER_PLUGINS: &str = "org.sounder.";

/// One preset of a device with the facts for the browser.
#[derive(Clone)]
struct Item {
    entry: PresetEntry,
    /// The tags of the file and of the description.
    tags: Vec<String>,
    /// The category (see [`presets::category`]).
    category: Option<&'static str>,
    /// The description of a factory preset, or empty.
    description: String,
}

impl Item {
    /// Tell if the item matches the lower case `query` in its name, tags or description.
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self.entry.name.to_lowercase().contains(query)
            || self.tags.iter().any(|t| t.contains(query))
            || self.description.to_lowercase().contains(query)
    }

    /// The key of the item in the favourites (see `BrowserItem::key`).
    fn key(&self) -> String {
        format!("preset:{}", self.entry.path.display())
    }
}

/// The presets of a device and the time of the read.
#[derive(Clone)]
struct Catalog {
    at: f64,
    items: Vec<Item>,
}

/// The current preset of a device: its name, place and values.
#[derive(Clone)]
struct CurrentPreset {
    at: f64,
    name: String,
    factory: bool,
    tags: Vec<String>,
    values: Vec<f32>,
}

/// The filter of the preset browser of one device.
#[derive(Clone, Default)]
struct Filter {
    search: String,
    category: Option<&'static str>,
    favorites: bool,
}

/// Tell if the instrument of `owner` shows the synth header: a built-in
/// synth, a Sounder Patch or a Sounder synth plugin of a track.
pub fn has_header(controller: &Controller, owner: Owner) -> bool {
    let Owner::Instrument(track) = owner else {
        return false;
    };
    let Some(instrument) = controller
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
    else {
        return false;
    };
    match &instrument.plugin {
        Some(plugin) => plugin.id.starts_with(SOUNDER_PLUGINS),
        None => matches!(
            instrument.kind,
            InstrumentKind::Synth | InstrumentKind::Synth2 | InstrumentKind::Patch
        ),
    }
}

/// Give the presets of the device of `owner` with their tags. The list stays
/// in a cache for [`CATALOG_SECONDS`], so the files are not read in each frame.
fn catalog(ui: &Ui, controller: &Controller, owner: Owner) -> Vec<Item> {
    let id = Id::unique(("preset catalog", owner));
    let now = ui.input(|i| i.time);
    if let Some(cached) = ui
        .data(|d| d.get_temp::<Catalog>(id))
        .filter(|c| now - c.at < CATALOG_SECONDS)
    {
        return cached.items;
    }
    let items: Vec<Item> = controller
        .presets(owner)
        .into_iter()
        .map(|entry| {
            let file = presets::read(&entry.path)
                .map(|preset| preset.tags)
                .unwrap_or_default();
            let tags = presets::all_tags(&entry.path, file);
            Item {
                category: presets::category(&tags),
                description: presets::description(&entry.path).unwrap_or_default(),
                tags,
                entry,
            }
        })
        .collect();
    ui.data_mut(|d| {
        d.insert_temp(
            id,
            Catalog {
                at: now,
                items: items.clone(),
            },
        );
    });
    items
}

/// Give the current preset of the device of `owner`, or `None` if it has no preset.
fn current_preset(
    ui: &Ui,
    controller: &Controller,
    owner: Owner,
    infos: &[ParamInfo],
) -> Option<CurrentPreset> {
    let name = controller.preset_name(owner)?;
    let id = Id::unique(("preset current", owner));
    let now = ui.input(|i| i.time);
    if let Some(cached) = ui
        .data(|d| d.get_temp::<CurrentPreset>(id))
        .filter(|c| c.name == name && now - c.at < CATALOG_SECONDS)
    {
        return Some(cached);
    }
    let item = catalog(ui, controller, owner)
        .into_iter()
        .find(|item| item.entry.name == name)?;
    // A plugin state is not a list of values: no dot for a plugin.
    let values = presets::read(&item.entry.path)
        .ok()
        .and_then(|preset| preset.state)
        .and_then(|state| presets::decode_values(infos, &state).ok())
        .unwrap_or_default();
    let current = CurrentPreset {
        at: now,
        name: item.entry.name,
        factory: item.entry.factory,
        tags: item.tags,
        values,
    };
    ui.data_mut(|d| d.insert_temp(id, current.clone()));
    Some(current)
}

/// Tell if the `values` differ from the values of a preset.
fn edited(preset: &[f32], values: &[f32]) -> bool {
    !preset.is_empty()
        && preset
            .iter()
            .zip(values)
            .any(|(a, b)| (a - b).abs() > 1e-6 * a.abs().max(1.0))
}

/// The header of a synth: its presets, the compare buttons and the random buttons.
pub struct SynthHeader<'a> {
    /// The synth.
    pub owner: Owner,
    /// Its parameters.
    pub infos: &'a [ParamInfo],
    /// Its values, one for each parameter.
    pub values: &'a [f32],
    /// The favourite browser items of the settings.
    pub favorites: &'a [String],
    /// Tells if the header leaves out the tags, Random and Mutate.
    pub compact: bool,
    /// Tells if the header has the button that opens the synth in a large window.
    pub has_large: bool,
}

impl SynthHeader<'_> {
    /// Show the header.
    pub fn show(&self, ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
        let Self {
            owner,
            infos,
            values,
            favorites,
            compact,
            has_large,
        } = *self;
        let current = current_preset(ui, controller, owner, infos);
        let changed = current.as_ref().is_some_and(|c| edited(&c.values, values));
        let title = match (&current, controller.preset_name(owner)) {
            (Some(c), _) if changed => format!("{} •", c.name),
            (Some(c), _) => c.name.clone(),
            (None, Some(name)) => name.to_owned(),
            (None, None) => "Presets".to_owned(),
        };
        let category = current.as_ref().and_then(|c| presets::category(&c.tags));
        ui.horizontal(|ui| {
            // The first place: the name of the preset does not move the button.
            if let Owner::Instrument(track) = owner
                && has_large
            {
                synth_window::button(ui, track);
            }
            let button = ui
                .button(format!("{title} ⏷"))
                .hint(if changed {
                    "Browse the presets: search, categories, favourites. The dot: the values differ from the preset."
                } else {
                    "Browse the presets: search, categories, favourites"
                });
            let mut popup = egui::Popup::from_toggle_button_response(&button)
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .width(BROWSER_WIDTH);
            // The toggle of the button stays unless a screenshot asks to open it.
            if let Some(open) = ui.data_mut(|d| d.remove_temp::<bool>(open_id(owner))) {
                popup = popup.open_memory(egui::SetOpenCommand::Bool(open));
            }
            popup.show(|ui| browser(ui, controller, owner, favorites, actions));
            if let Some(c) = current.as_ref().filter(|_| !compact) {
                if let Some(category) = category {
                    chip(ui, &category_title(category), true);
                }
                let others = c.tags.iter().filter(|t| Some(t.as_str()) != category);
                for tag in others.take(3) {
                    chip(ui, tag, false);
                }
            }
            for (text, step, hint) in [
                ("◀", -1, "Previous preset of the category"),
                ("▶", 1, "Next preset of the category"),
            ] {
                if ui.small_button(text).hint(hint).clicked() {
                    let list = in_category(&catalog(ui, controller, owner), category);
                    let name = controller.preset_name(owner);
                    let index = list.iter().position(|e| Some(e.name.as_str()) == name);
                    let next = match index {
                        Some(index) => (index as isize + step).rem_euclid(list.len() as isize) as usize,
                        None => 0,
                    };
                    if let Some(entry) = list.get(next) {
                        actions.push(PluginAction::LoadPreset(owner, entry.path.clone()).into());
                    }
                }
            }
            save_buttons(ui, current.as_ref(), owner, actions);
            init_and_random(ui, controller, owner, infos, (category, compact), actions);
            ui.separator();
            compare(ui, controller, owner, actions);
            if !compact {
                ui.separator();
                mutate(ui, owner, actions);
            }
            if controller.is_fm6(owner) {
                sysex_buttons(ui, owner, actions);
            }
        });
    }
}

/// Give the ID of the request to open the preset browser of `owner`.
fn open_id(owner: Owner) -> Id {
    Id::unique(("open preset browser", owner))
}

/// Open the preset browser of the synth header of `owner` in the next frame
/// with `search` in its search field (for the screenshots).
pub fn open_browser(ctx: &egui::Context, owner: Owner, search: &str) {
    ctx.data_mut(|d| {
        d.insert_temp(open_id(owner), true);
        let id = Id::unique(("preset browser", owner));
        let mut filter = d.get_temp::<Filter>(id).unwrap_or_default();
        filter.search = search.to_owned();
        d.insert_temp(id, filter);
    });
}

/// Show Save (a user preset) and Save as.
fn save_buttons(
    ui: &mut Ui,
    current: Option<&CurrentPreset>,
    owner: Owner,
    actions: &mut Vec<Action>,
) {
    let user = current.filter(|c| !c.factory);
    if ui
        .add_enabled(user.is_some(), Button::new("Save").small())
        .hint("Save the changes into the user preset")
        .on_disabled_hover_text("A factory preset does not change: use Save as")
        .clicked()
        && let Some(c) = user
    {
        actions.push(PluginAction::SavePreset(owner, c.name.clone(), c.tags.clone()).into());
    }
    if ui
        .small_button("Save as…")
        .hint("Save the state as a new user preset with a name and tags")
        .clicked()
    {
        actions.push(AskNameAction::Preset(owner).into());
    }
}

/// Show Init (the "Init" preset or the defaults) and Random (a random
/// preset of `category`, not in a `compact` header).
fn init_and_random(
    ui: &mut Ui,
    controller: &Controller,
    owner: Owner,
    infos: &[ParamInfo],
    (category, compact): (Option<&str>, bool),
    actions: &mut Vec<Action>,
) {
    if ui
        .small_button("Init")
        .hint("Load the default sound: the default values, no Mod kit routes, no user tables, no voice route and the default effect chain")
        .clicked()
    {
        let list = catalog(ui, controller, owner);
        match list.iter().find(|i| i.entry.factory && i.entry.name == "Init") {
            Some(item) => actions.push(PluginAction::LoadPreset(owner, item.entry.path.clone()).into()),
            None => {
                let defaults: Vec<f32> = infos.iter().map(|p| p.default).collect();
                let state = presets::encode_values(infos, &defaults);
                actions.push(InstrumentAction::ApplyState(owner, state, "Init".to_owned()).into());
            }
        }
    }
    if !compact
        && ui
            .small_button("Random")
            .hint("Load a random preset of the same category")
            .clicked()
    {
        let list = catalog(ui, controller, owner);
        let mut choices = in_category(&list, category);
        choices.retain(|e| Some(e.name.as_str()) != controller.preset_name(owner));
        if !choices.is_empty() {
            let seed = (ui.input(|i| i.time) * 1e6) as usize;
            actions.push(Action::Plugin(PluginAction::LoadPreset(
                owner,
                choices[seed % choices.len()].path.clone(),
            )));
        }
    }
}

/// Show the A/B compare: A and B swap the states, "A→B" copies the state that plays.
fn compare(ui: &mut Ui, controller: &Controller, owner: Owner, actions: &mut Vec<Action>) {
    let b = controller.compare_b(owner);
    for (side, text) in [(false, "A"), (true, "B")] {
        if ui
            .add(Button::new(text).small().selected(b == side))
            .hint("A/B compare: two states of the synth (the values, the Mod kit, the tables, the voice route and the effect chain). A click on the other one swaps them.")
            .clicked()
            && b != side
        {
            actions.push(InstrumentAction::CompareSelect(owner, side).into());
        }
    }
    let (from, to) = if b { ("B", "A") } else { ("A", "B") };
    if ui
        .small_button(format!("{from}→{to}"))
        .hint_with(|| format!("Copy {from} to {to}"))
        .clicked()
    {
        actions.push(InstrumentAction::CompareCopy(owner).into());
    }
}

/// Show Mutate with its amount slider.
fn mutate(ui: &mut Ui, owner: Owner, actions: &mut Vec<Action>) {
    let id = Id::unique(("mutate amount", owner));
    let mut amount = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(MUTATE_AMOUNT);
    if ui
        .small_button("Mutate")
        .hint("Move the knobs by random steps around the loaded sound. The level, the volume, the pitch and the voice count stay, also after many clicks. Ctrl+Z undoes it.")
        .clicked()
    {
        let seed = (ui.input(|i| i.time) * 1e6) as u64;
        actions.push(InstrumentAction::Mutate(owner, amount, seed).into());
    }
    ui.spacing_mut().slider_width = 60.0;
    let response = sounder_ui::cell::plain_slider(ui, &mut amount, 0.01..=1.0);
    // The name for screen readers and for the window tools of agents.
    response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(amount), "Mutate amount"));
    response.hint_with(|| {
        format!(
            "The amount of Mutate: {:.0} % of the knob range at most",
            amount * 100.0
        )
    });
    ui.data_mut(|d| d.insert_temp(id, amount));
}

/// Show the SysEx import and export buttons of FM6.
fn sysex_buttons(ui: &mut Ui, owner: Owner, actions: &mut Vec<Action>) {
    ui.separator();
    if ui
        .small_button("Import .syx…")
        .hint("Import a SysEx voice or a bank of 32 voices as user presets")
        .clicked()
    {
        actions.push(DialogAction::Sysex(owner, false).into());
    }
    if ui
        .small_button("Export .syx…")
        .hint("Save the current voice as a SysEx file")
        .clicked()
    {
        actions.push(DialogAction::Sysex(owner, true).into());
    }
}

/// Show the preset browser: the search, the category chips, the favourites
/// filter and the list. A click on a name loads the preset, a click on the
/// star adds it to the favourites or removes it.
fn browser(
    ui: &mut Ui,
    controller: &Controller,
    owner: Owner,
    favorites: &[String],
    actions: &mut Vec<Action>,
) {
    let id = Id::unique(("preset browser", owner));
    let mut filter = ui.data(|d| d.get_temp::<Filter>(id)).unwrap_or_default();
    let items = catalog(ui, controller, owner);
    let search = ui.add(
        TextEdit::singleline(&mut filter.search)
            .id(id.with("search"))
            .hint_text("Search names, tags and descriptions")
            .desired_width(f32::INFINITY),
    );
    if !search.has_focus() && filter.search.is_empty() {
        search.request_focus();
    }
    ui.horizontal_wrapped(|ui| {
        ui.toggle_value(&mut filter.favorites, "★ Favourites")
            .hint("Show only the favourite presets");
        if ui
            .selectable_label(filter.category.is_none(), "All")
            .clicked()
        {
            filter.category = None;
        }
        for category in presets::CATEGORIES {
            let count = items
                .iter()
                .filter(|i| i.category == Some(category))
                .count();
            if count == 0 {
                continue;
            }
            let text = format!("{} {count}", category_title(category));
            if ui
                .selectable_label(filter.category == Some(category), text)
                .clicked()
            {
                filter.category = (filter.category != Some(category)).then_some(category);
            }
        }
    });
    ui.separator();
    let query = filter.search.trim().to_lowercase();
    let shown: Vec<&Item> = items
        .iter()
        .filter(|i| filter.category.is_none_or(|c| i.category == Some(c)))
        .filter(|i| !filter.favorites || favorites.contains(&i.key()))
        .filter(|i| i.matches(&query))
        .collect();
    let playing = controller.preset_name(owner);
    // A fixed height keeps the popup in one place while the list changes.
    ScrollArea::vertical()
        .min_scrolled_height(LIST_HEIGHT)
        .max_height(LIST_HEIGHT)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for item in &shown {
                ui.horizontal(|ui| {
                    let key = item.key();
                    let favorite = favorites.contains(&key);
                    if ui
                        .small_button(if favorite { "★" } else { "☆" })
                        .hint(if favorite {
                            "Remove from the favourites"
                        } else {
                            "Add to the favourites"
                        })
                        .clicked()
                    {
                        actions.push(BrowserAction::Favorite(key).into());
                    }
                    let name = if item.entry.factory {
                        RichText::new(&item.entry.name)
                    } else {
                        RichText::new(&item.entry.name).italics()
                    };
                    let response = ui.selectable_label(playing == Some(&item.entry.name), name);
                    let response = if item.description.is_empty() {
                        response
                    } else {
                        response.on_hover_text(&item.description)
                    };
                    if response.clicked() {
                        actions
                            .push(PluginAction::LoadPreset(owner, item.entry.path.clone()).into());
                    }
                    if let Some(category) = item.category {
                        ui.weak(category_title(category));
                    }
                });
            }
        });
    ui.weak(format!("{} of {} presets", shown.len(), items.len()));
    ui.data_mut(|d| d.insert_temp(id, filter));
}

/// Show the presets of the device of `owner` as a bank list of `height`
/// points: `A01 Name`, 16 presets in each bank, in the monospace font. With
/// `combis` the list has the presets whose name starts with `Combi`, else
/// the others. A click loads a preset.
pub fn bank_list(
    ui: &mut Ui,
    controller: &Controller,
    owner: Owner,
    combis: bool,
    height: f32,
    actions: &mut Vec<Action>,
) {
    let items: Vec<Item> = catalog(ui, controller, owner)
        .into_iter()
        .filter(|item| item.entry.name.starts_with("Combi") == combis)
        .collect();
    let playing = controller.preset_name(owner);
    ScrollArea::vertical()
        .id_salt(("bank list", owner, combis))
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (n, item) in items.iter().enumerate() {
                let bank = char::from(b'A' + (n / 16).min(25) as u8);
                let text = RichText::new(format!("{bank}{:02} {}", n % 16 + 1, item.entry.name))
                    .monospace()
                    .size(11.0);
                let response = ui
                    .add(
                        egui::Button::selectable(playing == Some(item.entry.name.as_str()), text)
                            .truncate(),
                    )
                    .hint(format!("Load the preset {}", item.entry.name));
                if response.clicked() {
                    actions.push(PluginAction::LoadPreset(owner, item.entry.path.clone()).into());
                }
            }
        });
}

/// Show a small chip with a tag. The `strong` chip is the category.
fn chip(ui: &mut Ui, text: &str, strong: bool) {
    let visuals = ui.visuals();
    let (fill, color) = if strong {
        (visuals.selection.bg_fill, visuals.strong_text_color())
    } else {
        (visuals.widgets.inactive.bg_fill, visuals.text_color())
    };
    ui.label(
        RichText::new(text)
            .small()
            .color(color)
            .background_color(fill),
    );
}

/// Give the presets of a category, or all presets for `None`.
fn in_category(list: &[Item], category: Option<&str>) -> Vec<PresetEntry> {
    list.iter()
        .filter(|item| category.is_none_or(|c| item.category == Some(c)))
        .map(|item| item.entry.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn item(name: &str, tags: &[&str], description: &str) -> Item {
        let tags: Vec<String> = tags.iter().map(|t| (*t).to_owned()).collect();
        Item {
            entry: PresetEntry {
                name: name.to_owned(),
                path: PathBuf::from(name),
                factory: true,
            },
            category: presets::category(&tags),
            tags,
            description: description.to_owned(),
        }
    }

    #[test]
    fn categories_and_search_find_the_presets() {
        let list = vec![
            item("Sub", &["deep", "bass"], "A dark sound."),
            item("Lead", &["lead", "bass"], ""),
            item("Plain", &[], "A wide, bright pad."),
        ];
        let names =
            |c| -> Vec<String> { in_category(&list, c).into_iter().map(|e| e.name).collect() };
        // The category is the first category tag, not the first tag.
        assert_eq!(names(Some("bass")), ["Sub"]);
        assert_eq!(names(None).len(), 3);
        assert!(list[0].matches("deep") && list[0].matches("dark"));
        assert!(list[2].matches("bright") && !list[2].matches("bass"));
        assert!(list[1].matches(""));
        assert_eq!(list[0].key(), "preset:Sub");
    }

    #[test]
    fn edited_compares_with_a_tolerance() {
        assert!(!edited(&[1.0, 1000.0], &[1.0, 1000.0001]));
        assert!(edited(&[1.0, 2.0], &[1.0, 2.5]));
        // No preset values: nothing to compare.
        assert!(!edited(&[], &[1.0]));
    }
}
