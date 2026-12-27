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

use eframe::egui::{self, Button, ComboBox, Id, Rect, RichText, ScrollArea, Sense, Ui, pos2, vec2};
use sounder_core::route::Node;
use sounder_core::wave::WavePatch;
use sounder_dsp::synth2::{self as s2, Modulation};
use sounder_engine::TrackId;
use sounder_modkit::Source;
use sounder_ui::format::{SIGNED_PERCENT_CHARS, signed_percent};
use sounder_ui::knob;
use sounder_ui::{cell, graphs};

use super::actions::Action;
use super::knob_link;
use super::mod_card;
use super::mod_colors;
use super::mod_kit::KitView;
use super::params::{Knobs, ParamTarget};
use super::source_rail;
use super::synth_ui::{self, COLUMN, DISPLAY_HEIGHT, DISPLAY_POINTS, FilterView, Voices};
use super::{route_page, wave_editor};
use crate::controller::mods::ModOwner;
use crate::controller::{Controller, LearnTarget};
use crate::gui::info::Hint;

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

/// The size of the editor of a drawn filter response in points.
const DRAWN_EDITOR: [f32; 2] = [200.0, 80.0];

/// The height of the 3D view and the cycle of the Wave page in points.
const VIEW_HEIGHT: f32 = 56.0;

/// The width of the switch of the oversampled warps in the row of the tabs, in points.
const QUALITY_ROOM: f32 = 150.0;

/// The frames of the 3D view of the Wave page.
const VIEW_SLICES: usize = 24;

/// The size of the scope in points.
const SCOPE_SIZE: [f32; 2] = [160.0, 32.0];

/// The number of samples that the scope shows (about 21 ms at 48 kHz).
const SCOPE_SAMPLES: usize = 1024;

/// The amount of a new matrix slot.
const NEW_AMOUNT: f32 = 0.5;

/// Give the action that puts `source` on parameter `index` in the first free
/// slot with [`NEW_AMOUNT`], or `None` if no slot is free or the matrix
/// cannot modulate the parameter.
fn add_slot(track: TrackId, values: &[f32], source: usize, index: usize) -> Option<Action> {
    let slot = s2::free_slot(values)?;
    let target = s2::target_step(index)?;
    Some(Action::InstrumentParams(
        track,
        vec![
            (s2::slot_param(slot, s2::SOURCE), source as f32),
            (s2::slot_param(slot, s2::TARGET), target as f32),
            (s2::slot_param(slot, s2::AMOUNT), NEW_AMOUNT),
            (s2::SLOT_ON1 + slot, 1.0),
        ],
    ))
}

/// Give the action that clears matrix slot `slot`.
fn clear_slot(track: TrackId, slot: usize) -> Action {
    Action::InstrumentParams(
        track,
        vec![
            (s2::slot_param(slot, s2::SOURCE), 0.0),
            (s2::slot_param(slot, s2::TARGET), 0.0),
            (s2::slot_param(slot, s2::AMOUNT), 0.0),
            (s2::SLOT_ON1 + slot, 1.0),
        ],
    )
}

/// Show the items "Modulate in the matrix" and "Remove … modulation" in the right-click menu of a knob.
fn modulate_menu(
    ui: &mut Ui,
    track: TrackId,
    values: &[f32],
    index: usize,
    actions: &mut Vec<Action>,
) {
    if s2::target_step(index).is_none() {
        return;
    }
    ui.separator();
    let free = s2::free_slot(values).is_some();
    ui.add_enabled_ui(free, |ui| {
        ui.menu_button("Modulate in the matrix", |ui| {
            for (source, name) in s2::SOURCE_NAMES.iter().enumerate().skip(1) {
                if ui.button(*name).clicked() {
                    actions.extend(add_slot(track, values, source, index));
                    ui.close();
                }
            }
        })
    })
    .response
    .on_disabled_hover_text("All 16 slots of the matrix are in use");
    for modulation in s2::modulations(values).filter(|m| m.target == index) {
        let text = format!("Remove {} modulation", s2::SOURCE_NAMES[modulation.source]);
        if ui.button(text).clicked() {
            actions.push(clear_slot(track, modulation.slot));
            ui.close();
        }
    }
}

/// Show the panel of the synth version 2 of `track` with the parameter `values` (all of them).
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    values: &[f32],
    actions: &mut Vec<Action>,
) {
    if controller.instrument_wave(track).is_none() {
        actions.push(Action::InstrumentScope(Some(track)));
    }
    let target = ParamTarget {
        learn: |index| Some(LearnTarget::Instrument(track, index)),
        action: |index, value| Action::InstrumentParam(track, index, value),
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
    .with_skin(Some(&super::synth_skin::shown(
        ui.ctx(),
        &super::synth_skin::SYNTH_V2,
    )));
    let panel = Panel {
        controller,
        track,
        values,
        knobs: &knobs,
        kit: kit.as_ref(),
        modulations: s2::modulations(values).collect(),
        voices,
    };
    let page_id = page_id(track);
    let mut page = synth_ui::page(ui, page_id);
    if let Some(index) = knob_link::wanted_instrument(ui.ctx(), track)
        && let Some(wanted) = page_of(index)
    {
        page = wanted;
        match wanted {
            FX_PAGE => {
                if let Some(fx) = fx_of(index) {
                    ui.data_mut(|d| d.insert_temp(fx_id(track), fx));
                }
            }
            ROUTE_PAGE => {
                let insert = (index - s2::INSERT1) / s2::INSERT_PARAMS;
                route_page::select(ui, track, Node::Insert(insert as u8));
            }
            _ => {}
        }
    }
    if let Some(kit) = &kit
        && let Some(source) = source_rail::take_edit(ui, kit.owner)
    {
        page = match source {
            Source::Lfo(n) if usize::from(n) < kit.place.kit.first_lfo => LFO_PAGE,
            Source::Env(n) if usize::from(n) < kit.place.kit.first_envelope => ENV_PAGE,
            _ => MOD_PAGE,
        };
    }
    // The matrix page is wide and has its own source menus: no rail.
    let rail = kit.as_ref().filter(|_| page != MATRIX_PAGE);
    source_rail::with_rail(ui, rail, actions, |ui, actions, narrow| {
        ui.horizontal(|ui| {
            let groups: Vec<Vec<(usize, &str)>> = TAB_GROUPS
                .iter()
                .map(|group| group.iter().map(|&n| (n, PAGES[n])).collect())
                .collect();
            synth_ui::module_tabs(ui, &mut page, &groups);
            let room = if page == WAVE_PAGE { QUALITY_ROOM } else { 0.0 };
            synth_ui::signal_path(ui, &SIGNAL_PATH, module_of(page), room);
            if let Some(kit) = rail.filter(|_| narrow) {
                ui.separator();
                source_rail::sources_button(ui, kit, actions);
            }
            if page == WAVE_PAGE {
                panel.warp_quality(ui, actions);
            }
        });
        match page {
            0 => panel.osc_page(ui, actions),
            1 => panel.mix_page(ui, actions),
            2 => panel.filter_page(ui, actions),
            ENV_PAGE => panel.env_page(ui, actions),
            LFO_PAGE => panel.lfo_page(ui, actions),
            MATRIX_PAGE => panel.matrix_page(ui, actions),
            FX_PAGE => panel.fx_page(ui, actions),
            MOD_PAGE => panel.mod_page(ui, actions),
            WAVE_PAGE => panel.wave_page(ui, actions),
            ROUTE_PAGE => panel.route_page(ui, actions),
            _ => panel.voice_page(ui, actions),
        }
    });
    synth_ui::keep_page(ui, page_id, page);
}

/// Show page `page` (an index of [`PAGES`]) of the synth panel of `track`.
pub fn set_page(ctx: &egui::Context, track: TrackId, page: usize) {
    ctx.data_mut(|d| d.insert_temp(page_id(track), page.min(PAGES.len() - 1)));
}

/// Give the value from -1 to 1 of the two LFOs of the synth now for the
/// newest note. Nothing while no note sounds.
fn own_lfos(values: &[f32], voices: &Voices) -> Vec<Option<f32>> {
    if voices.newest().is_none() {
        return Vec::new();
    }
    let (_, tempo) = voices.clock();
    (0..2)
        .map(|lfo| {
            let hz = s2::lfo_cycle_hz(values, lfo, tempo);
            let retrigger = values[s2::LFO1 + lfo * s2::LFO_PARAMS + s2::LFO_MODE] < 0.5;
            let phase = voices.lfo_phases(hz, retrigger).last().copied()?;
            Some(s2::lfo_value(values, lfo, phase))
        })
        .collect()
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
            let first = mod_card::routes(ui, self.controller, self.kit, index, Some(learn)).len();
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

    fn osc_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let waves = self.controller.waves(ModOwner::Track(self.track)).ok();
        let waves = waves.as_deref();
        ui.horizontal_top(|ui| {
            for osc in 0..s2::OSCILLATORS {
                if osc > 0 {
                    ui.separator();
                }
                let name = format!("Osc {}", osc + 1);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&name).small().strong());
                    self.wave_picture(ui, osc, waves, actions);
                    let params = (0..s2::OSC_PARAMS).map(|offset| s2::osc_param(osc, offset));
                    self.grid(ui, &name, params, 4, actions);
                });
            }
        });
    }

    /// Show the page of the user tables and the warps: for each oscillator
    /// the wave, the table row, the table, the position and the two warps.
    fn wave_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let waves = self.controller.waves(ModOwner::Track(self.track)).ok();
        let waves = waves.as_deref();
        ui.horizontal_top(|ui| {
            for osc in 0..s2::OSCILLATORS {
                if osc > 0 {
                    ui.separator();
                }
                let name = format!("Osc {}", osc + 1);
                ui.vertical(|ui| {
                    self.table_row(ui, &name, osc, waves, actions);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        self.table_view(ui, osc, waves, actions);
                        self.picture(ui, osc, waves, vec2(COLUMN * 2.0, VIEW_HEIGHT), actions);
                    });
                    let params = [s2::TABLE, s2::SHAPE]
                        .map(|offset| s2::osc_param(osc, offset))
                        .into_iter()
                        .chain((0..s2::WARP_PARAMS).map(|offset| s2::warp_param(osc, offset)));
                    self.grid(ui, &name, params, 4, actions);
                });
            }
        });
    }

    /// Show the switch of the oversampled warps, for all oscillators, in one
    /// row at the end of the tabs.
    fn warp_quality(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.separator();
        ui.label(RichText::new("Warp quality").small());
        let knobs = self.knobs.bare();
        if let Some(response) = knobs.control(ui, s2::WARP_OVERSAMPLE, "", actions) {
            response.hint("2x: PWM, Flip, Mirror, Remap and Phase dist run at twice the rate, so high notes have much less aliasing. These oscillators need about twice the processor time. The next note takes the change.");
        }
    }

    /// Show the name `name` of oscillator `osc` and its user table with the
    /// buttons that import, make (from an audio clip) and remove it.
    fn table_row(
        &self,
        ui: &mut Ui,
        name: &str,
        osc: usize,
        waves: Option<&WavePatch>,
        actions: &mut Vec<Action>,
    ) {
        let table = waves.and_then(|w| w.tables[osc].as_deref());
        ui.horizontal(|ui| {
            ui.set_max_width(COLUMN * 4.0);
            ui.label(RichText::new(name).small().strong());
            if ui
                .small_button("Import…")
                .hint("Import a WAV wavetable: frames of 256 to 4096 samples (also with the clm chunk of Serum), one cycle, or a sample cut into 64 frames at its pitch")
                .clicked()
            {
                actions.push(Action::OpenWavetableDialog(self.track, osc));
            }
            ui.menu_button(RichText::new("Clip").small(), |ui| {
                let clips = self.controller.audio_clips();
                if clips.is_empty() {
                    ui.label("The project has no audio clips");
                }
                for (clip, track, name) in clips {
                    if ui.button(format!("{name} (track {track})")).clicked() {
                        actions.push(Action::WavetableFromClip(self.track, osc, clip));
                        ui.close();
                    }
                }
            })
            .response
            .hint("Make the table from an audio clip of the project: 64 frames cut at its pitch");
            wave_editor::factory_menu(ui, self.track, osc, actions);
            if ui
                .small_button("Edit…")
                .hint("Open the wavetable editor: draw frames, formulas, harmonics, morph and the remap curve")
                .clicked()
            {
                actions.push(Action::OpenWaveEditor(self.track, osc));
            }
            if table.is_some()
                && ui
                    .small_button("✕")
                    .hint("Remove the user table")
                    .clicked()
            {
                actions.push(Action::ClearWavetable(self.track, osc));
            }
        });
    }

    /// Show one cycle of oscillator `osc` with its warps. A horizontal drag changes its shape.
    fn wave_picture(
        &self,
        ui: &mut Ui,
        osc: usize,
        waves: Option<&WavePatch>,
        actions: &mut Vec<Action>,
    ) {
        self.picture(ui, osc, waves, vec2(COLUMN * 4.0, DISPLAY_HEIGHT), actions);
    }

    /// Show one cycle of oscillator `osc` with its warps in `size`. A
    /// horizontal drag changes its shape.
    fn picture(
        &self,
        ui: &mut Ui,
        osc: usize,
        waves: Option<&WavePatch>,
        size: egui::Vec2,
        actions: &mut Vec<Action>,
    ) {
        let mut samples = [0.0; DISPLAY_POINTS];
        let table = waves.and_then(|w| w.tables[osc].as_deref());
        let remap = waves.map_or(&[][..], |w| &w.remaps[osc]);
        s2::wave_cycle_with(self.values, osc, table, remap, &mut samples);
        let live = synth_ui::live_cycle(self.controller, self.track);
        let response = synth_ui::wave(ui, size, &samples, &live)
            .hint("One cycle of the wave with the warps, and the output of the synth behind it while it sounds. Drag left or right: the shape (the pulse width or the table position).");
        self.drag_shape(osc, &response, size.x, actions);
    }

    /// Change the shape of oscillator `osc` with a horizontal drag on `response` of `width`.
    fn drag_shape(
        &self,
        osc: usize,
        response: &egui::Response,
        width: f32,
        actions: &mut Vec<Action>,
    ) {
        let shape = s2::osc_param(osc, s2::SHAPE);
        let delta = response.drag_delta().x / width;
        if response.dragged() && delta != 0.0 {
            let value = (self.values[shape] + delta).clamp(0.0, 1.0);
            actions.push(Action::InstrumentParam(self.track, shape, value));
        }
    }

    /// Show the 3D view of oscillator `osc`: its cycle over the shape (the
    /// frames of a table, the pulse widths) without the warps. The strong
    /// line is the shape now. A drag changes the shape.
    fn table_view(
        &self,
        ui: &mut Ui,
        osc: usize,
        waves: Option<&WavePatch>,
        actions: &mut Vec<Action>,
    ) {
        let shared = waves.and_then(|w| w.tables[osc].as_ref());
        let table = shared.map(|t| &**t);
        let (wave, table_step) = (s2::osc_param(osc, s2::WAVE), s2::osc_param(osc, s2::TABLE));
        let key = wave_editor::view_key([self.values[wave], self.values[table_step]], shared);
        let slices = || {
            let mut values = self.values.to_vec();
            for mode in [s2::WARP1_MODE, s2::WARP2_MODE] {
                values[s2::warp_param(osc, mode)] = 0.0;
            }
            (0..VIEW_SLICES)
                .map(|n| {
                    values[s2::osc_param(osc, s2::SHAPE)] = n as f32 / (VIEW_SLICES - 1) as f32;
                    let mut samples = vec![0.0; DISPLAY_POINTS / 2];
                    s2::wave_cycle_with(&values, osc, table, &[], &mut samples);
                    samples
                })
                .collect()
        };
        let shape = self.values[s2::osc_param(osc, s2::SHAPE)];
        let response = wave_editor::table_view(
            ui,
            vec2(COLUMN * 2.0, VIEW_HEIGHT),
            Id::unique(("synth2 table view", self.track.0, osc)),
            key,
            &slices,
            Some(shape),
            &[],
        )
        .interact(Sense::drag())
        .hint("The frames of the wave over the shape, the first in front. The bright line is the shape now. Drag left or right: the shape. The text names the user table: the table step \"User\" plays it.");
        let text = table.map_or_else(
            || "No user table".to_owned(),
            |t| format!("{} · {} frames", t.name, t.frame_count()),
        );
        ui.painter_at(response.rect).text(
            response.rect.left_top() + vec2(3.0, 1.0),
            egui::Align2::LEFT_TOP,
            text,
            super::small_font(ui.style()),
            ui.visuals().text_color(),
        );
        self.drag_shape(osc, &response, COLUMN * 2.0, actions);
    }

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

    fn filter_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal_top(|ui| {
            self.filter_plot(ui, actions);
            let drawn: Vec<usize> = (0..2).filter(|f| self.is_drawn(*f)).collect();
            if !drawn.is_empty() {
                ui.separator();
                ui.vertical(|ui| {
                    for filter in drawn {
                        self.drawn_editor(ui, filter, actions);
                    }
                });
            }
            ui.separator();
            let first = s2::FILTER1;
            let params = (first..first + s2::FILTER_PARAMS).chain([s2::FILTER1_MORPH]);
            self.section(ui, "Filter 1", params, 4, actions);
            ui.separator();
            let second = s2::FILTER2;
            let params = (second..=s2::FILTER_BALANCE).chain([s2::FILTER2_MORPH]);
            // Five columns keep the nine knobs in two rows.
            self.section(ui, "Filter 2", params, 5, actions);
        });
    }

    /// Tell if filter `filter` (0 or 1) has the type "Drawn".
    fn is_drawn(&self, filter: usize) -> bool {
        let first = [s2::FILTER1, s2::FILTER2][filter];
        // The steps of filter 2 start with "Off".
        let step = self.values[first + s2::FILTER_TYPE] as usize;
        let step = if filter == 0 {
            Some(step)
        } else {
            step.checked_sub(1)
        };
        step.and_then(|step| s2::FILTER_TYPES.get(step)) == Some(&"Drawn")
    }

    /// Give the drawn responses of both filters (empty: the default response).
    fn responses(&self) -> [Vec<[f32; 2]>; 2] {
        self.controller
            .route(ModOwner::Track(self.track))
            .map(|route| route.responses.clone())
            .unwrap_or_default()
    }

    /// Show the editor of the drawn response of filter `filter` (0 or 1):
    /// the points from 4 octaves below the cutoff to 4 octaves above it and
    /// from -24 dB to +24 dB, over the response of the eight bands that play.
    fn drawn_editor(&self, ui: &mut Ui, filter: usize, actions: &mut Vec<Action>) {
        let owner = ModOwner::Track(self.track);
        let points = self.responses()[filter].clone();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Filter {} curve", filter + 1))
                    .small()
                    .strong(),
            )
            .hint("The response of the \"Drawn\" filter around its cutoff");
            if ui
                .add_enabled(!points.is_empty(), Button::new("Default").small())
                .hint("Remove the points: the default curve, a low pass with a peak at the cutoff")
                .clicked()
            {
                actions.push(Action::FilterResponse(owner, filter, Vec::new()));
            }
        });
        let shown = if points.is_empty() {
            sounder_core::route::DEFAULT_RESPONSE.to_vec()
        } else {
            points
        };
        let visuals = ui.visuals();
        let grid = egui::Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        let band = egui::Stroke::new(1.0, sounder_ui::widgets::dim_color(visuals));
        let center = egui::Stroke::new(1.0, visuals.widgets.active.bg_stroke.color);
        let bands = sounder_dsp::filter::DrawnCoefficients::new(
            1_000.0,
            &sounder_dsp::filter::drawn_gains(&shown),
            48_000.0,
        );
        let background = |painter: &egui::Painter, rect: Rect| {
            super::point_editor::grid(painter, rect, 8, 4, grid);
            painter.line_segment([rect.center_top(), rect.center_bottom()], center);
            let line: Vec<egui::Pos2> = (0..=64)
                .map(|n| {
                    let x = n as f32 / 64.0;
                    let db = bands.response_db(1_000.0 * 2_f32.powf(8.0 * x - 4.0), 48_000.0);
                    let y =
                        (0.5 + db / (2.0 * sounder_dsp::filter::DRAWN_RANGE_DB)).clamp(0.0, 1.0);
                    pos2(
                        rect.left() + x * rect.width(),
                        rect.bottom() - y * rect.height(),
                    )
                })
                .collect();
            painter.add(egui::Shape::line(line, band));
        };
        let id = Id::unique(("synth2 drawn curve", self.track.0, filter));
        let hint = "Drag to add or move a point, right-click a point to remove it. Left to right: 4 octaves below the cutoff to 4 octaves above it (the line in the middle). Bottom to top: -24 dB to +24 dB. The thin line is the response that plays.";
        let size = vec2(DRAWN_EDITOR[0], DRAWN_EDITOR[1]);
        let label = format!("Filter {} curve editor", filter + 1);
        if let Some(points) =
            super::point_editor::edit(ui, id, &label, size, &shown, hint, background)
        {
            actions.push(Action::FilterResponse(owner, filter, points));
        }
    }

    /// Show the curve of the filters over the spectrum of the synth, with the
    /// handle of filter 1 and the curve that the filter envelope of the
    /// newest voice moves the filters to.
    fn filter_plot(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let rate = self.controller.sample_rate().unwrap_or(48_000) as f32;
        let responses = self.responses();
        let drawn = [&responses[0][..], &responses[1][..]];
        let spectrum = self.controller.instrument_spectrum(self.track);
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let response = |hz| s2::filter_response_db_with(self.values, &drawn, hz, rate);
        let moved_values = self.moved_filters();
        let moved = moved_values
            .as_ref()
            .map(|values| move |hz| s2::filter_response_db_with(values, &drawn, hz, rate));
        let view = FilterView {
            response: &response,
            moved: moved.as_ref().map(|f| f as &dyn Fn(f32) -> f32),
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
        };
        let cutoff = s2::FILTER1 + s2::CUTOFF;
        let resonance = s2::FILTER1 + s2::RESONANCE;
        let size = vec2(synth_ui::FILTER_SIZE[0], synth_ui::FILTER_SIZE[1]);
        let id = Id::unique(("synth2 filter handle", self.track.0));
        let (hz, res) = (self.values[cutoff], self.values[resonance]);
        if let Some((hz, res)) = synth_ui::filter(ui, id, size, &view, hz, res) {
            actions.push(Action::InstrumentParams(
                self.track,
                vec![(cutoff, hz), (resonance, res)],
            ));
        }
    }

    /// Give the values with the cutoffs that the filter envelope of the
    /// newest voice moves now, or `None` while no voice sounds.
    fn moved_filters(&self) -> Option<Vec<f32>> {
        let env = |offset: usize| self.values[s2::FILTER_ENV + offset];
        let times = [s2::ATTACK, s2::DECAY, s2::RELEASE].map(env);
        let level = self.voices.newest_level(times, env(s2::SUSTAIN))?;
        let mut values = self.values.to_vec();
        for first in [s2::FILTER1, s2::FILTER2] {
            let octaves = values[first + s2::ENV_AMOUNT] * level;
            let cutoff = &mut values[first + s2::CUTOFF];
            *cutoff = (*cutoff * 2_f32.powf(octaves)).clamp(20.0, 20_000.0);
        }
        Some(values)
    }

    fn env_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal_top(|ui| {
            for (n, (name, first, count)) in [
                ("Amp", s2::AMP_ENV, s2::ENV_PARAMS + 1),
                ("Filter env", s2::FILTER_ENV, s2::ENV_PARAMS),
                ("Mod env", s2::MOD_ENV, s2::ENV_PARAMS),
            ]
            .into_iter()
            .enumerate()
            {
                if n > 0 {
                    ui.separator();
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(name).small().strong());
                    synth_ui::envelope(
                        ui,
                        self.knobs,
                        vec2(COLUMN * 4.0, DISPLAY_HEIGHT),
                        [s2::ATTACK, s2::DECAY, s2::SUSTAIN, s2::RELEASE].map(|o| first + o),
                        &self.voices,
                        actions,
                    );
                    self.grid(ui, name, first..first + count, 4, actions);
                });
            }
        });
    }

    fn lfo_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let tempo = self.controller.settings().tempo;
        ui.horizontal_top(|ui| {
            for lfo in 0..2 {
                if lfo > 0 {
                    ui.separator();
                }
                let name = format!("LFO {}", lfo + 1);
                let first = s2::LFO1 + lfo * s2::LFO_PARAMS;
                ui.vertical(|ui| {
                    ui.label(RichText::new(&name).small().strong());
                    let samples: Vec<f32> = (0..DISPLAY_POINTS)
                        .map(|n| s2::lfo_value(self.values, lfo, n as f32 / DISPLAY_POINTS as f32))
                        .collect();
                    let hz = s2::lfo_cycle_hz(self.values, lfo, tempo);
                    // The first mode starts the LFO again at each note: a dot for each voice.
                    let retrigger = self.values[first + s2::LFO_MODE] < 0.5;
                    let phases = self.voices.lfo_phases(hz, retrigger);
                    synth_ui::lfo(ui, vec2(COLUMN * 3.0, DISPLAY_HEIGHT), &samples, &phases);
                    self.grid(ui, &name, first..first + s2::LFO_PARAMS, 3, actions);
                });
            }
        });
    }

    /// Show the used slots of the matrix in a table, and a button for a new slot.
    fn matrix_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let track = self.track;
        let used: Vec<usize> = (0..s2::SLOTS)
            .filter(|&slot| {
                self.values[s2::slot_param(slot, s2::SOURCE)] > 0.5
                    || self.values[s2::slot_param(slot, s2::TARGET)] > 0.5
            })
            .collect();
        ScrollArea::vertical()
            .id_salt(("synth2 matrix", track.0))
            .max_height(190.0)
            .show(ui, |ui| {
                egui::Grid::new(("synth2 matrix grid", track.0))
                    .num_columns(6)
                    .striped(true)
                    .show(ui, |ui| {
                        for header in ["On", "Slot", "Source", "Target", "Amount", ""] {
                            ui.label(RichText::new(header).small().strong());
                        }
                        ui.end_row();
                        for slot in used {
                            self.matrix_row(ui, slot, actions);
                            ui.end_row();
                        }
                    });
            });
        let free = s2::free_slot(self.values);
        if ui
            .add_enabled(free.is_some(), Button::new("+ Slot"))
            .why("+ Slot: all 16 slots are in use. Remove a slot first")
            .hint("Add a slot: LFO 1 on the cutoff of filter 1. Change the source and the target in the table.")
            .clicked()
            && let Some(slot) = free
        {
            actions.push(Action::InstrumentParams(
                track,
                vec![
                    (s2::slot_param(slot, s2::SOURCE), s2::SRC_LFO1 as f32),
                    (
                        s2::slot_param(slot, s2::TARGET),
                        s2::target_step(s2::FILTER1 + s2::CUTOFF).unwrap_or(0) as f32,
                    ),
                    (s2::slot_param(slot, s2::AMOUNT), 0.25),
                    (s2::SLOT_ON1 + slot, 1.0),
                ],
            ));
        }
    }

    /// Show one row of the matrix table.
    fn matrix_row(&self, ui: &mut Ui, slot: usize, actions: &mut Vec<Action>) {
        let track = self.track;
        let source = s2::slot_param(slot, s2::SOURCE);
        let target = s2::slot_param(slot, s2::TARGET);
        let amount = s2::slot_param(slot, s2::AMOUNT);
        let on_index = s2::SLOT_ON1 + slot;
        let mut on = self.values.get(on_index).is_none_or(|v| *v > 0.5);
        if ui
            .checkbox(&mut on, "")
            .hint("Turn the slot off to hear the sound without it. The slot keeps its settings.")
            .changed()
        {
            actions.push(Action::InstrumentParam(
                track,
                on_index,
                if on { 1.0 } else { 0.0 },
            ));
        }
        ui.label(format!("{}", slot + 1));
        for (index, names, width) in [
            (source, s2::SOURCE_NAMES, 110.0),
            (target, s2::TARGET_NAMES, 140.0),
        ] {
            let current = self.values[index] as usize;
            ComboBox::from_id_salt(("synth2 slot", track.0, index))
                .width(width)
                .selected_text(names.get(current).copied().unwrap_or("Off"))
                .show_ui(ui, |ui| {
                    for (step, name) in names.iter().enumerate() {
                        if ui.selectable_label(step == current, *name).clicked() {
                            actions.push(Action::InstrumentParam(track, index, step as f32));
                        }
                    }
                });
        }
        let mut value = self.values[amount];
        ui.horizontal(|ui| {
            let text = signed_percent(value);
            let range = -1.0..=1.0;
            let slider = cell::slider_cell(ui, &mut value, range, &text, SIGNED_PERCENT_CHARS);
            if slider.changed() {
                actions.push(Action::InstrumentParam(track, amount, value));
            }
            if slider.double_clicked() {
                actions.push(Action::InstrumentParam(track, amount, 0.0));
            }
        });
        if ui.small_button("🗑").hint("Clear the slot").clicked() {
            actions.push(clear_slot(track, slot));
        }
    }

    /// Show the effect chain: a chip for each effect in the order of the
    /// chain (a drag moves it, the box turns it on or off, a click selects
    /// it), the buttons that move the selected effect, and the knobs of the
    /// effects that are on and of the selected effect.
    fn fx_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let order = s2::chain_order(self.values);
        let selected_id = fx_id(self.track);
        let mut selected = ui
            .data(|d| d.get_temp::<s2::Fx>(selected_id))
            .unwrap_or(s2::Fx::Distortion);
        let mut moved: Option<(usize, usize)> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Chain").small().strong())
                .hint("The effects after the voices, left to right. Drag a name to a new place.");
            for (place, fx) in order.into_iter().enumerate() {
                let on_index = fx.on_param();
                let mut on = self.values[on_index] > 0.5;
                if ui
                    .checkbox(&mut on, "")
                    .hint_with(|| format!("Turn {} on or off", fx.name()))
                    .changed()
                {
                    let value = if on { 1.0 } else { 0.0 };
                    actions.push(Action::InstrumentParam(self.track, on_index, value));
                }
                let response = ui
                    .selectable_label(selected == fx, fx.name())
                    .interact(Sense::drag())
                    .hint("Click: show the knobs. Drag: move the effect in the chain.");
                response.dnd_set_drag_payload(place);
                if response.clicked() {
                    selected = fx;
                }
                if let Some(from) = response.dnd_release_payload::<usize>() {
                    moved = Some((*from, place));
                }
                ui.add_space(2.0);
            }
            ui.separator();
            let at = order.iter().position(|fx| *fx == selected).unwrap_or(0);
            if ui
                .add_enabled(at > 0, Button::new("◀").small())
                .hint("Move the selected effect one place to the left: it runs earlier")
                .clicked()
            {
                moved = Some((at, at - 1));
            }
            if ui
                .add_enabled(at + 1 < order.len(), Button::new("▶").small())
                .hint("Move the selected effect one place to the right: it runs later")
                .clicked()
            {
                moved = Some((at, at + 1));
            }
        });
        ui.data_mut(|d| d.insert_temp(selected_id, selected));
        if let Some((from, to)) = moved
            && from != to
        {
            actions.push(Action::InstrumentParams(
                self.track,
                order_changes(&order, from, to),
            ));
        }
        ui.horizontal_wrapped(|ui| {
            for fx in order {
                let on = self.values[fx.on_param()] > 0.5;
                if on || fx == selected {
                    let (_, knobs) = s2::fx_controls(fx);
                    let columns = if knobs.len() > 4 { 3 } else { 2 };
                    let title = if on {
                        fx_title(fx).to_owned()
                    } else {
                        format!("{} (off)", fx_title(fx))
                    };
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).small().strong());
                        // The knob names drop the name of the effect.
                        let key = match fx {
                            s2::Fx::Filter => "FX filter",
                            s2::Fx::Distortion => "Drive",
                            fx => fx.name(),
                        };
                        self.grid(ui, key, knobs.iter().copied(), columns, actions);
                    });
                    ui.separator();
                }
            }
        });
    }

    /// Show the voice route: the preset buttons and the graph, with the
    /// knobs of the selected block next to it.
    fn route_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal_top(|ui| {
            route_page::presets(ui, self.controller, self.track, actions);
            route_page::graph(ui, self.controller, self.track, actions);
            ui.separator();
            let node = route_page::selected(ui, self.track);
            let params = node_params(node);
            // Two rows of knobs fit next to the graph.
            let columns = params.len().div_ceil(2).max(1);
            self.section(ui, node.name(), params, columns, actions);
        });
    }

    /// Show the routes of the Mod kit and the editors of its modulators.
    fn mod_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        if let Some(kit) = self.kit {
            synth_ui::mod_page(ui, kit, actions);
        }
    }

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

/// Give the title of effect `fx` on the FX page.
fn fx_title(fx: s2::Fx) -> &'static str {
    match fx {
        s2::Fx::Hyper => "Hyper/Dimension",
        fx => fx.name(),
    }
}

/// Give the parameter changes that move the effect in place `from` of
/// `order` to place `to`: the order parameters that change.
fn order_changes(order: &[s2::Fx; s2::FX_COUNT], from: usize, to: usize) -> Vec<(usize, f32)> {
    let mut new = order.to_vec();
    let fx = new.remove(from);
    new.insert(to, fx);
    new.iter()
        .enumerate()
        .filter(|(place, fx)| order[*place] != **fx)
        .map(|(place, fx)| (s2::FX_SLOT1 + place, *fx as usize as f32))
        .collect()
}

/// Give the ID of the selected effect of the FX page of `track`.
fn fx_id(track: TrackId) -> Id {
    Id::unique(("synth2 fx selected", track.0))
}

/// Give the effect with the knob of parameter `index`, or `None`.
fn fx_of(index: usize) -> Option<s2::Fx> {
    s2::Fx::ALL
        .into_iter()
        .find(|fx| s2::fx_controls(*fx).1.contains(&index))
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

/// Give the knobs of a block of the voice route.
fn node_params(node: Node) -> Vec<usize> {
    match node {
        Node::Osc(n) => (0..s2::OSC_PARAMS)
            .map(|offset| s2::osc_param(usize::from(n), offset))
            .collect(),
        Node::Sub => vec![s2::SUB_LEVEL, s2::SUB_WAVE, s2::SUB_OCTAVE],
        Node::Noise => vec![
            s2::NOISE_LEVEL,
            s2::NOISE_TYPE,
            s2::NOISE_PITCH,
            s2::NOISE_KEY_TRACK,
        ],
        Node::Ring => vec![s2::RING],
        Node::Filter(n) => {
            let first = [s2::FILTER1, s2::FILTER2][usize::from(n)];
            (first..first + s2::FILTER_PARAMS)
                .chain([s2::morph_param(first)])
                .collect()
        }
        Node::Insert(n) => (0..s2::INSERT_PARAMS)
            .map(|offset| s2::insert_param(usize::from(n), offset))
            .collect(),
        Node::Out => vec![s2::AMP_LEVEL, s2::FILTER_BALANCE, s2::VOLUME],
    }
}

/// Show the scope of the synth of `track`: about 20 ms of its output from a
/// rising zero crossing.
pub fn scope(ui: &mut Ui, controller: &Controller, track: TrackId) {
    let wave = controller.instrument_wave(track).unwrap_or_default();
    let (points, hint) = match synth_ui::one_period(wave) {
        Some(period) => (
            synth_ui::resample(period, DISPLAY_POINTS),
            "The output of the synth: one period of the wave",
        ),
        None => {
            let window = &wave[wave.len().saturating_sub(SCOPE_SAMPLES)..];
            let step = (window.len() / DISPLAY_POINTS).max(1);
            (
                window.iter().step_by(step).copied().collect(),
                "The output of the synth: about 20 ms (no clear period, for example noise or a chord)",
            )
        }
    };
    graphs::cycle(ui, vec2(SCOPE_SIZE[0], SCOPE_SIZE[1]), &points, None).hint(hint);
    // Draw again only while the synth sounds: zeros from a silent synth do
    // not change the picture. While the transport plays, the window draws
    // frames at the play frame rate.
    if !controller.settings().playing && controller.instrument_wave_live(track) {
        // 15 frames a second are enough for a picture of the wave.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(66));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_goes_into_the_first_free_place() {
        let values: Vec<f32> = s2::PARAMS.iter().map(|p| p.default).collect();
        let Some(Action::InstrumentParams(track, changes)) =
            add_slot(TrackId(2), &values, s2::SRC_LFO1, s2::FILTER2 + s2::CUTOFF)
        else {
            panic!("no slot");
        };
        assert_eq!(track, TrackId(2));
        // The defaults use slots 1 to 3.
        assert_eq!(
            changes[0],
            (s2::slot_param(3, s2::SOURCE), s2::SRC_LFO1 as f32)
        );
        assert_eq!(changes[2].1, NEW_AMOUNT);
        // The volume is not a target.
        assert!(add_slot(TrackId(2), &values, s2::SRC_LFO1, s2::VOLUME).is_none());
    }

    /// M-5: each knob that a modulator can move has a page. The matrix and the
    /// step parameters of the effect chain have none.
    #[test]
    fn each_knob_has_a_page() {
        for (index, info) in s2::PARAMS.iter().enumerate() {
            let own = (s2::MATRIX..s2::VOICE_MODE).contains(&index)
                || (s2::SLOT_ON1..s2::OSC_WARPS).contains(&index)
                || !info.steps.is_empty();
            assert!(own || page_of(index).is_some(), "{}", info.name);
        }
        assert_eq!(page_of(s2::FILTER1 + s2::CUTOFF), Some(2));
        assert_eq!(page_of(s2::insert_param(1, 1)), Some(ROUTE_PAGE));
        assert_eq!(page_of(s2::DELAY_MIX), Some(FX_PAGE));
        assert_eq!(fx_of(s2::DELAY_MIX), Some(s2::Fx::Delay));
    }
}
