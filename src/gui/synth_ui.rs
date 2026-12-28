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
use super::params::Knobs;
use super::synth_layouts::{Page, SynthLayout};
use super::synth_skin::{Hero, SynthSkin, Tabs};
use super::synth_view::SynthView;
use super::synth_voices::Voices;
use super::{knob_link, mod_page, source_rail, synth_hero};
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

/// The panel of a synth plugin of `track` from its `layout`: the page tabs,
/// then the blocks of the page. A synth with the Mod kit (`kit`) gets the
/// source rail at the left and a last page "Mod". `skin` sets the frames of
/// the blocks and the one-page form (see [`Tabs::None`]).
pub struct PluginPanel<'a, 'k, L, A> {
    /// The controller of the project.
    pub controller: &'a Controller,
    /// The track of the synth.
    pub track: TrackId,
    /// The pages with their blocks.
    pub layout: &'a SynthLayout,
    /// The parameters.
    pub infos: &'a [ParamInfo],
    /// The value of each parameter.
    pub values: &'a [f32],
    /// The knobs of the parameters.
    pub knobs: &'a Knobs<'k, L, A>,
    /// The Mod kit of the synth.
    pub kit: Option<&'a KitView<'a>>,
    /// The look of the synth.
    pub skin: Option<&'a SynthSkin>,
}

impl<L, A> PluginPanel<'_, '_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the panel.
    pub fn show(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        // The live wave and the spectrum of the displays come from the instrument scope.
        if self.controller.instrument_wave(self.track).is_none() {
            actions.push(InstrumentAction::Scope(Some(self.track)).into());
        }
        let id = plugin_page_id(self.track);
        let mut page = self.wanted_page(ui, page(ui, id));
        let voices = Voices::of(ui, self.controller, self.track);
        let synth = SynthView {
            controller: self.controller,
            track: self.track,
            infos: self.infos,
            values: self.values,
            voices: &voices,
        };
        if self.hero() == Some(Hero::Rompler) {
            synth_hero::lcd(ui, &synth);
        }
        source_rail::with_rail(ui, self.kit, actions, |ui, actions, narrow| {
            self.first_row(ui, &mut page, narrow, actions);
            match self.layout.pages.get(page) {
                Some(shown) => self.sound_page(ui, &synth, shown, (&mut page, narrow), actions),
                None => self.kit_page(ui, (&mut page, narrow), actions),
            }
        });
        keep_page(ui, id, page);
    }

    /// Tell if the panel shows the synth on one page, without tabs.
    fn is_one_page(&self) -> bool {
        self.skin.is_some_and(|skin| skin.tabs == Tabs::None)
    }

    /// Give the hero view of the first page.
    fn hero(&self) -> Option<Hero> {
        self.skin.and_then(|skin| skin.home)
    }

    /// Give the index of the Mod page.
    fn mod_index(&self) -> Option<usize> {
        self.kit.map(|_| self.layout.pages.len())
    }

    /// Give the page to show: the page with the source or the knob that the
    /// user asked for since the last frame, else `current`.
    fn wanted_page(&self, ui: &Ui, current: usize) -> usize {
        let count = self.layout.pages.len() + usize::from(self.kit.is_some());
        let mut page = current.min(count.saturating_sub(1));
        if let Some(kit) = self.kit
            && let Some(source) = source_rail::take_edit(ui, kit.owner)
        {
            page = source_page(self.layout, kit, source);
        }
        if let Some(index) = knob_link::wanted_instrument(ui.ctx(), self.track) {
            page = param_page(ui.ctx(), self.track, self.layout, self.infos, page, index);
        }
        page
    }

    /// Show the row of the page tabs. A one-page synth has no tab row: the
    /// button "Mod ▸" opens the Mod page (the narrow rail keeps its button in
    /// the row).
    fn first_row(&self, ui: &mut Ui, page: &mut usize, narrow: bool, actions: &mut Vec<Action>) {
        let one_page = self.is_one_page();
        if one_page && !(narrow && self.kit.is_some()) {
            return;
        }
        ui.horizontal(|ui| {
            if one_page {
                one_page_button(ui, page, self.mod_index());
            } else {
                let pages = self.layout.pages.iter().map(|page| page.name);
                let kit = self.kit.map(|_| MOD_PAGE_NAME);
                let names: Vec<(usize, &str)> = pages.chain(kit).enumerate().collect();
                let capitals = self.skin.is_some_and(SynthSkin::capital_tabs);
                tabs_in(ui, page, &names, capitals);
            }
            if let Some(kit) = self.kit.filter(|_| narrow) {
                ui.separator();
                source_rail::sources_button(ui, kit, actions);
            }
        });
    }

    /// Show the blocks of `shown`, the page with the index `page`.
    fn sound_page(
        &self,
        ui: &mut Ui,
        synth: &SynthView<'_>,
        shown: &Page,
        (page, narrow): (&mut usize, bool),
        actions: &mut Vec<Action>,
    ) {
        let view = PageView {
            synth: *synth,
            knobs: self.knobs,
            frames: self.skin.is_some_and(|skin| skin.panel.frames),
            one_page: self.is_one_page(),
            hero: self.hero().filter(|_| *page == 0),
        };
        let more = self.is_one_page() && !narrow && self.kit.is_some();
        if view.show(ui, shown, more, actions) {
            *page = self.mod_index().unwrap_or(*page);
        }
    }

    /// Show the Mod page.
    fn kit_page(&self, ui: &mut Ui, (page, narrow): (&mut usize, bool), actions: &mut Vec<Action>) {
        let Some(kit) = self.kit else { return };
        if self.is_one_page() && !narrow {
            ui.horizontal(|ui| one_page_button(ui, page, self.mod_index()));
        }
        mod_page::show(ui, kit, actions);
    }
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
            blocks.any(|block| block.params_of(infos, op).contains(&index))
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
