//! The panel of a Sounder synth plugin from its layout ([`super::synth_layouts`]), and the parts
//! that all synth panels use (also Synth v2 in [`super::synth_panel`]):
//!
//! - Page tabs in the first row ([`tabs`]) and the source chips of the Mod
//!   kit next to them.
//! - Knobs of one size from [`Knobs`]: a value tooltip, a double-click for
//!   the default value, Shift + drag for fine steps, the rings of the
//!   modulations.
//! - The displays of [`super::synth_displays`].
//! - The Mod page: the routes and the modulators of the Mod kit ([`super::mod_page`]).

use eframe::egui::{self, Id, Ui};
use sounder_dsp::ParamInfo;
use sounder_engine::TrackId;
use sounder_modkit::Source;

use self::page_view::PageView;
use self::tabs::one_page_button;
use super::actions::{Action, InstrumentAction};
use super::mod_kit::KitView;
use super::mod_page::mod_page;
use super::params::Knobs;
use super::synth_layouts::{SynthLayout, block_params_of};
use super::synth_skin::{Hero, SynthSkin, Tabs};
use super::synth_voices::Voices;
use super::{knob_link, source_rail, synth_hero};
use crate::controller::{Controller, LearnTarget};

mod block_display;
mod lfos;
mod page_view;
mod table;
mod tabs;

pub use self::lfos::own_lfos;
pub use self::tabs::{module_tabs, signal_path, tabs_in};

/// Give the page of the panel `id` that the user selected last (0 at the start).
pub fn page(ui: &Ui, id: Id) -> usize {
    ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(0)
}

/// Keep the page of the panel `id` for the next frame.
pub fn keep_page(ui: &Ui, id: Id, page: usize) {
    ui.data_mut(|d| d.insert_temp(id, page));
}

/// Give the ID of the selected page of the plugin panel of `track`.
fn plugin_page_id(track: TrackId) -> Id {
    Id::unique(("synth plugin page", track.0))
}

/// Show page `page` (from the left tab) of the synth plugin panel of `track`.
pub fn set_plugin_page(ctx: &egui::Context, track: TrackId, page: usize) {
    ctx.data_mut(|d| d.insert_temp(plugin_page_id(track), page));
}

/// The page that shows the Mod kit routes and modulators in a plugin panel.
pub const MOD_PAGE_NAME: &str = "Mod";

/// Show the panel of a synth plugin of `track` from `layout`: the page tabs,
/// then the blocks of the page. A synth with the Mod kit (`kit`) gets the
/// source rail at the left and a last page "Mod". `skin` sets the frames of
/// the blocks and the one-page form (see [`crate::gui::synth_skin::Tabs::None`]).
#[expect(
    clippy::too_many_arguments,
    reason = "the panel needs the synth, its parameters, its knobs and its kit"
)]
pub fn plugin_panel<L, A>(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    layout: &SynthLayout,
    infos: &[ParamInfo],
    knobs: &Knobs<'_, L, A>,
    kit: Option<&KitView<'_>>,
    skin: Option<&SynthSkin>,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    // The live wave and the spectrum of the displays come from the instrument scope.
    if controller.instrument_wave(track).is_none() {
        actions.push(InstrumentAction::Scope(Some(track)).into());
    }
    let id = plugin_page_id(track);
    let mut page = page(ui, id);
    let mut names: Vec<(usize, &str)> = layout.pages.iter().map(|p| p.name).enumerate().collect();
    if kit.is_some() {
        names.push((layout.pages.len(), MOD_PAGE_NAME));
    }
    page = page.min(names.len().saturating_sub(1));
    if let Some(kit) = kit
        && let Some(source) = source_rail::take_edit(ui, kit.owner)
    {
        page = source_page(layout, kit, source);
    }
    if let Some(index) = knob_link::wanted_instrument(ui.ctx(), track) {
        page = param_page(ui.ctx(), track, layout, infos, page, index);
    }
    let voices = Voices::of(ui, controller, track);
    let one_page = skin.is_some_and(|skin| skin.tabs == Tabs::None);
    let hero = skin.and_then(|skin| skin.home);
    let capitals = skin.is_some_and(SynthSkin::capital_tabs);
    if hero == Some(Hero::Rompler) {
        synth_hero::lcd(
            ui,
            controller,
            track,
            infos,
            &|index| knobs.value(index),
            voices.held(),
        );
    }
    let mod_index = kit.map(|_| layout.pages.len());
    source_rail::with_rail(ui, kit, actions, |ui, actions, narrow| {
        // A one-page synth has no tab row: the button "Mod ▸" opens the
        // Mod page (the narrow rail keeps its button in the row).
        if !one_page || (narrow && kit.is_some()) {
            ui.horizontal(|ui| {
                if one_page {
                    one_page_button(ui, &mut page, mod_index);
                } else {
                    tabs_in(ui, &mut page, &names, capitals);
                }
                if let Some(kit) = kit.filter(|_| narrow) {
                    ui.separator();
                    source_rail::sources_button(ui, kit, actions);
                }
            });
        }
        match layout.pages.get(page) {
            Some(shown) => {
                let view = PageView {
                    controller,
                    track,
                    infos,
                    knobs,
                    voices: &voices,
                    frames: skin.is_some_and(|skin| skin.panel.frames),
                    one_page,
                    hero: hero.filter(|_| page == 0),
                };
                let more = one_page && !narrow && mod_index.is_some();
                if view.show(ui, shown, more, actions) {
                    page = mod_index.unwrap_or(page);
                }
            }
            None => {
                if let Some(kit) = kit {
                    if one_page && !narrow {
                        ui.horizontal(|ui| one_page_button(ui, &mut page, mod_index));
                    }
                    mod_page(ui, kit, actions);
                }
            }
        }
    });
    keep_page(ui, id, page);
}

/// Give the page with the settings of `source`: the page `LFO` or `Env` of the
/// synth for its own LFOs and envelopes (the first page of a synth without
/// such a page), else the Mod page.
fn source_page(layout: &SynthLayout, kit: &KitView<'_>, source: Source) -> usize {
    let name = match source {
        Source::Lfo(n) if usize::from(n) < kit.place.kit.first_lfo => "LFO",
        Source::Env(n) if usize::from(n) < kit.place.kit.first_envelope => "Env",
        _ => return layout.pages.len(),
    };
    let page = layout.pages.iter().position(|page| page.name == name);
    page.unwrap_or(0)
}

/// Give the page with the knob of parameter `index` and select its FM6
/// operator. The page `current` stays if it has the knob or if no page has it.
fn param_page(
    ctx: &egui::Context,
    track: TrackId,
    layout: &SynthLayout,
    infos: &[ParamInfo],
    current: usize,
    index: usize,
) -> usize {
    use super::synth_hero::{OPERATORS, operator, set_operator};
    let shows = |page: usize, op: usize| {
        layout.pages.get(page).is_some_and(|page| {
            let mut blocks = page.blocks.iter();
            blocks.any(|block| block_params_of(block, infos, op).contains(&index))
        })
    };
    let selected = operator(ctx, track);
    let pages = || std::iter::once(current).chain(0..layout.pages.len());
    let found = std::iter::once(selected)
        .chain(1..=OPERATORS)
        .find_map(|op| pages().find(|page| shows(*page, op)).map(|page| (page, op)));
    let Some((page, op)) = found else {
        return current;
    };
    if op != selected {
        set_operator(ctx, track, op);
    }
    page
}

#[cfg(test)]
mod tests;
