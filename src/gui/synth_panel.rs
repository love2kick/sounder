//! The panel of the built-in synth (version 2) in the instrument box, in the
//! shared synth window style (see [`super::synth_ui`]). The preset header
//! above it is [`super::synth_header`].
//!
//! The panel has a page for each part of the synth: Osc, Wave, Mix, Filter,
//! Env, LFO, Matrix, FX, Voice and Mod. The tabs in the first row select the
//! page. A scope next to the piano strip shows the output of the synth (see
//! [`scope`]).
//!
//! - Osc: one cycle of each oscillator with its warps, and the output of
//!   the synth behind it while it sounds. A drag left or right on the
//!   picture changes the shape (the pulse width or the table position).
//! - Wave (the tab after Osc): the user table of each oscillator (import a
//!   WAV file, make it from an audio clip, a factory table, the editor
//!   window of [`super::wave_editor`], remove it), a 3D view of the frames,
//!   the cycle with the warps, the table, the position and the two warps.
//!   The switch of the oversampled warps is after the tabs.
//! - Filter: the curve of both filters over the spectrum of the synth
//!   output. The handle moves the cutoff and the resonance of filter 1. A
//!   filter of the type "Drawn" shows the editor of its response curve. A
//!   thin line shows the curve that the filter envelope of the newest voice
//!   moves the filter to.
//! - Route: the voice route as a graph (see [`super::route_page`]) with the
//!   knobs of the selected block.
//! - Env: the envelopes with handles (see [`super::params::Knobs::envelope`])
//!   and a dot for each voice that sounds.
//! - LFO: the shape of each LFO with a dot for each voice (an LFO that
//!   starts again at each note) or one dot (a free LFO).
//! - Matrix: a table of the used slots: source, target, amount.
//! - FX: the effect chain after the voices. The chips set the order (drag
//!   a chip to a new place) and turn each effect on or off. The knobs of
//!   the effects that are on (and of the selected chip) follow.
//! - Mod: the routes of the Mod kit and the editors of its LFOs, envelopes
//!   and lanes (see [`super::mod_kit`]).
//!
//! A knob that a slot or a route modulates shows a ring outside the dial:
//! the range of the modulation in the color of the source. A right-click on
//! a knob gives "Modulate in the matrix" (a slot) and the rings of the routes. A drag
//! of a source chip (above each page) onto a knob adds a route with 50 %.

use eframe::egui::{self, Id, Response, RichText, Ui};
use sounder_core::route::Node;
use sounder_dsp::synth2::{self as s2, Modulation};
use sounder_engine::TrackId;
use sounder_modkit::Source;
use sounder_ui::knob;

use self::env_lfo::own_lfos;
use self::fx::{fx_id, fx_of};
use self::matrix::modulate_menu;
use super::actions::{Action, InstrumentAction};
use super::mod_kit::KitView;
use super::params::{Knobs, ParamTarget};
use super::synth_voices::Voices;
use super::{
    knob_link, knob_routes, learn, mod_colors, mod_page, route_page, source_rail, synth_skin,
    synth_ui,
};
use crate::controller::mods::ModOwner;
use crate::controller::{Controller, LearnTarget};

mod env_lfo;
mod filter;
mod fx;
mod matrix;
mod osc;
mod route;
mod scope;

pub use self::scope::scope;

/// The pages of the panel. New pages come at the end: `SOUNDER_SYNTH_PAGE`
/// and the tests use the indices.
const PAGES: [&str; 11] = [
    "Osc", "Mix", "Filter", "Env", "LFO", "Matrix", "FX", "Voice", "Mod", "Wave", "Route",
];

/// The page tabs in module groups: the indices of [`PAGES`] (sound,
/// modulation, effects and voice, the Mod kit).
const TAB_GROUPS: [&[usize]; 4] = [&[0, WAVE_PAGE, 1, 2, ROUTE_PAGE], &[3, 4, 5], &[6, 7], &[8]];

/// The modules of the signal path of the synth, from the oscillators to the effects.
const SIGNAL_PATH: [&str; 5] = ["Osc", "Mix", "Filter", "Amp", "FX"];

/// Give the module of [`SIGNAL_PATH`] that page `page` (an index of
/// [`PAGES`]) changes, or `None` for a modulation page.
fn module_of(page: usize) -> Option<usize> {
    match PAGES.get(page).copied() {
        Some("Osc" | "Wave") => Some(0),
        Some("Mix") => Some(1),
        Some("Filter" | "Route") => Some(2),
        Some("Env" | "Voice") => Some(3),
        Some("FX") => Some(4),
        _ => None,
    }
}

/// The index of the page of the envelopes of the synth.
const ENV_PAGE: usize = 3;

/// The index of the page of the LFOs of the synth.
const LFO_PAGE: usize = 4;

/// The index of the matrix page: it has no source chips.
const MATRIX_PAGE: usize = 5;

/// The index of the Mod kit page.
const MOD_PAGE: usize = 8;

/// The index of the page of the user tables and the warps.
const WAVE_PAGE: usize = 9;

/// The index of the page of the voice route.
pub const ROUTE_PAGE: usize = 10;

/// The index of the page of the effect chain.
pub const FX_PAGE: usize = 6;

/// The width of the switch of the oversampled warps in the row of the tabs, in points.
const QUALITY_ROOM: f32 = 150.0;

/// Show the panel of the synth version 2 of `track` with the parameter `values` (all of them).
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    values: &[f32],
    actions: &mut Vec<Action>,
) {
    if controller.instrument_wave(track).is_none() {
        actions.push(InstrumentAction::Scope(Some(track)).into());
    }
    let target = ParamTarget {
        learn: |index| Some(LearnTarget::Instrument(track, index)),
        action: |index, value| Action::Instrument(InstrumentAction::Param(track, index, value)),
        favorites_of: None,
        favorites: Vec::new(),
        mapping: None,
    };
    let menu = |ui: &mut Ui, index: usize, actions: &mut Vec<Action>| {
        modulate_menu(ui, track, values, index, actions);
    };
    let owner = ModOwner::Track(track);
    let voices = Voices::of(ui, controller, track);
    let kit = controller.mods(owner).ok().map(|place| KitView {
        owner,
        place,
        voices: Some(voices.clone()),
        own_lfos: own_lfos(values, &voices),
    });
    let knobs = Knobs::new(
        controller,
        Id::unique(("synth2", track.0)),
        &s2::PARAMS,
        values,
        &target,
    )
    .with_menu(&menu)
    .with_kit(kit.as_ref())
    .with_skin(Some(&synth_skin::shown(ui.ctx(), &synth_skin::SYNTH_V2)));
    let panel = Panel {
        controller,
        track,
        values,
        knobs: &knobs,
        kit: kit.as_ref(),
        modulations: s2::modulations(values).collect(),
        voices,
    };
    let id = page_id(track);
    let mut page = panel.wanted_page(ui, synth_ui::page(ui, id));
    // The matrix page is wide and has its own source menus: no rail.
    let rail = kit.as_ref().filter(|_| page != MATRIX_PAGE);
    source_rail::with_rail(ui, rail, actions, |ui, actions, narrow| {
        panel.first_row(ui, &mut page, rail.filter(|_| narrow), actions);
        panel.page(ui, page, actions);
    });
    synth_ui::keep_page(ui, id, page);
}

/// Show page `page` (an index of [`PAGES`]) of the synth panel of `track`.
pub fn set_page(ctx: &egui::Context, track: TrackId, page: usize) {
    ctx.data_mut(|d| d.insert_temp(page_id(track), page.min(PAGES.len() - 1)));
}

/// Give the ID of the selected page of the panel of `track`.
fn page_id(track: TrackId) -> Id {
    Id::unique(("synth2 page", track.0))
}

/// The synth of one track and its controls, for the pages.
struct Panel<'a, L, A> {
    controller: &'a Controller,
    track: TrackId,
    values: &'a [f32],
    knobs: &'a Knobs<'a, L, A>,
    kit: Option<&'a KitView<'a>>,
    modulations: Vec<Modulation>,
    /// The notes that sound, for the voice dots of the displays.
    voices: Voices,
}

impl<L, A> Panel<'_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Give the page to show: the page with the knob or the source that the
    /// user asked for since the last frame, else `current`.
    fn wanted_page(&self, ui: &Ui, current: usize) -> usize {
        let mut page = current;
        if let Some(index) = knob_link::wanted_instrument(ui.ctx(), self.track)
            && let Some(wanted) = page_of(index)
        {
            page = wanted;
            self.select_part(ui, wanted, index);
        }
        if let Some(kit) = self.kit
            && let Some(source) = source_rail::take_edit(ui, kit.owner)
        {
            page = match source {
                Source::Lfo(n) if usize::from(n) < kit.place.kit.first_lfo => LFO_PAGE,
                Source::Env(n) if usize::from(n) < kit.place.kit.first_envelope => ENV_PAGE,
                _ => MOD_PAGE,
            };
        }
        page
    }

    /// Select the effect or the insert of `page` that has the knob of parameter `index`.
    fn select_part(&self, ui: &Ui, page: usize, index: usize) {
        match page {
            FX_PAGE => {
                if let Some(fx) = fx_of(index) {
                    ui.data_mut(|d| d.insert_temp(fx_id(self.track), fx));
                }
            }
            ROUTE_PAGE => {
                let insert = (index - s2::INSERT1) / s2::INSERT_PARAMS;
                route_page::select(ui, self.track, Node::Insert(insert as u8));
            }
            _ => {}
        }
    }

    /// Show the row of the tabs with the signal path, and the sources button
    /// of `kit` while the panel is too narrow for the rail.
    fn first_row(
        &self,
        ui: &mut Ui,
        page: &mut usize,
        kit: Option<&KitView<'_>>,
        actions: &mut Vec<Action>,
    ) {
        ui.horizontal(|ui| {
            let groups: Vec<Vec<(usize, &str)>> = TAB_GROUPS
                .iter()
                .map(|group| group.iter().map(|&n| (n, PAGES[n])).collect())
                .collect();
            synth_ui::module_tabs(ui, page, &groups);
            let room = if *page == WAVE_PAGE {
                QUALITY_ROOM
            } else {
                0.0
            };
            synth_ui::signal_path(ui, &SIGNAL_PATH, module_of(*page), room);
            if let Some(kit) = kit {
                ui.separator();
                source_rail::sources_button(ui, kit, actions);
            }
            if *page == WAVE_PAGE {
                self.warp_quality(ui, actions);
            }
        });
    }

    /// Show page `page` (an index of [`PAGES`]).
    fn page(&self, ui: &mut Ui, page: usize, actions: &mut Vec<Action>) {
        match page {
            0 => self.osc_page(ui, actions),
            1 => self.mix_page(ui, actions),
            2 => self.filter_page(ui, actions),
            ENV_PAGE => self.env_page(ui, actions),
            LFO_PAGE => self.lfo_page(ui, actions),
            MATRIX_PAGE => self.matrix_page(ui, actions),
            FX_PAGE => self.fx_page(ui, actions),
            MOD_PAGE => self.mod_page(ui, actions),
            WAVE_PAGE => self.wave_page(ui, actions),
            ROUTE_PAGE => self.route_page(ui, actions),
            _ => self.voice_page(ui, actions),
        }
    }

    /// Show the knob of parameter `index` with the rings of its slots
    /// outside the rings of its routes ([`Knobs::control`] paints those).
    fn knob(&self, ui: &mut Ui, index: usize, section: &str, actions: &mut Vec<Action>) {
        let Some(response) = self.knobs.control(ui, index, section, actions) else {
            return;
        };
        let info = &s2::PARAMS[index];
        if info.steps.is_empty() {
            let position = info.to_normalized(self.values[index]);
            let learn = LearnTarget::Instrument(self.track, index);
            let first =
                knob_routes::routes(ui, self.controller, self.kit, index, Some(learn)).len();
            let rings = self.modulations.iter().filter(|m| m.target == index);
            for (ring, modulation) in rings.enumerate() {
                knob::modulation_ring(
                    ui,
                    response.rect,
                    (position, modulation.amount),
                    mod_colors::kit(ui.visuals(), s2::kit_source(modulation.source)),
                    first + ring,
                    knob::RING_WIDTH,
                );
            }
        }
    }

    /// Give a picture that changes the parameters `indices` its menu with MIDI learn.
    fn picture_menu(
        &self,
        ui: &Ui,
        response: &Response,
        indices: &[usize],
        actions: &mut Vec<Action>,
    ) {
        let part = |index: &usize| {
            let target = LearnTarget::Instrument(self.track, *index);
            (s2::PARAMS[*index].name, target)
        };
        let parts: Vec<_> = indices.iter().map(part).collect();
        learn::picture_menu(ui, response, self.controller, &parts, actions);
    }

    /// Show the knobs of `params` in rows of `columns` knob columns.
    fn grid(
        &self,
        ui: &mut Ui,
        section: &str,
        params: impl IntoIterator<Item = usize>,
        columns: usize,
        actions: &mut Vec<Action>,
    ) {
        let params: Vec<usize> = params.into_iter().collect();
        self.knobs.rows(ui, &params, columns, 2.0, |ui, index| {
            self.knob(ui, index, section, actions);
        });
    }

    /// Show a section: a header and a grid of knobs.
    fn section(
        &self,
        ui: &mut Ui,
        name: &str,
        params: impl IntoIterator<Item = usize>,
        columns: usize,
        actions: &mut Vec<Action>,
    ) {
        ui.vertical(|ui| {
            ui.label(RichText::new(name).small().strong());
            self.grid(ui, name, params, columns, actions);
        });
    }

    /// Show the page of the mixer and the unison voices.
    fn mix_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal_top(|ui| {
            let mixer = (s2::HARD_SYNC..=s2::NOISE_TYPE).chain([
                s2::NOISE_PITCH,
                s2::NOISE_KEY_TRACK,
                s2::SUB_OCTAVE,
            ]);
            self.section(ui, "Mixer", mixer, 5, actions);
            ui.separator();
            let unison = (s2::UNISON_VOICES..=s2::UNISON_BLEND).chain([
                s2::UNISON_CURVE,
                s2::UNISON_WARP_SPREAD,
                s2::UNISON_PHASE,
            ]);
            self.section(ui, "Unison", unison, 4, actions);
        });
    }

    /// Show the routes of the Mod kit and the editors of its modulators.
    fn mod_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        if let Some(kit) = self.kit {
            mod_page::show(ui, kit, actions);
        }
    }

    /// Show the page of the voice, the output and the macros.
    fn voice_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal_top(|ui| {
            self.section(ui, "Voice", s2::VOICE_MODE..=s2::TRANSPOSE, 3, actions);
            ui.separator();
            self.section(ui, "Output", s2::OVERSAMPLE..=s2::VOLUME, 1, actions);
            ui.separator();
            let macros = s2::MACRO1..s2::MACRO1 + s2::MACROS;
            self.section(ui, "Macros", macros, 4, actions);
        });
    }
}

/// Give the page (an index of [`PAGES`]) with the knob of parameter `index`, or
/// `None` for a parameter without a knob (the matrix, the switches of the effects).
fn page_of(index: usize) -> Option<usize> {
    match index {
        0..s2::HARD_SYNC => Some(0),
        s2::HARD_SYNC..s2::FILTER1 | s2::UNISON_CURVE..s2::FILTER1_MORPH => Some(1),
        s2::FILTER1..s2::AMP_ENV | s2::FILTER1_MORPH | s2::FILTER2_MORPH => Some(2),
        s2::AMP_ENV..s2::LFO1 => Some(ENV_PAGE),
        s2::LFO1..s2::MATRIX => Some(LFO_PAGE),
        s2::VOICE_MODE..=s2::TRANSPOSE | s2::OVERSAMPLE..=s2::VOLUME | s2::MACRO1..s2::SLOT_ON1 => {
            Some(7)
        }
        s2::OSC_WARPS..s2::UNISON_CURVE | s2::WARP_OVERSAMPLE => Some(WAVE_PAGE),
        s2::INSERT1..s2::FX_SLOT1 => Some(ROUTE_PAGE),
        _ => fx_of(index).map(|_| FX_PAGE),
    }
}

#[cfg(test)]
mod tests;
