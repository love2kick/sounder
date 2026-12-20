//! The panel of the built-in synth (version 2) in the instrument box, and the
//! preset header of the built-in synths.
//!
//! The panel has a page for each part of the synth: Osc, Wave, Mix, Filter,
//! Env, LFO, Matrix, FX, Voice and Mod. The tabs in the first row select the
//! page. A scope next to the piano strip shows the output of the synth (see
//! [`scope`]).
//!
//! - Osc: one cycle of each oscillator with its warps. A drag left or right
//!   on the picture changes the shape (the pulse width or the table
//!   position).
//! - Wave (the tab after Osc): the user table of each oscillator (import a
//!   WAV file, make it from an audio clip, a factory table, the editor
//!   window of [`super::wave_editor`], remove it), a 3D view of the frames,
//!   the cycle with the warps, the table, the position and the two warps.
//! - Filter: the curve of both filters over the spectrum of the synth
//!   output. The handle moves the cutoff and the resonance of filter 1. A
//!   filter of the type "Drawn" shows the editor of its response curve.
//! - Route: the voice route as a graph (see [`super::route_page`]) with the
//!   knobs of the selected block.
//! - Env: the envelopes with handles (see [`super::params::Knobs::envelope`]).
//! - LFO: the shape of each LFO with a moving dot while the transport plays.
//! - Matrix: a table of the used slots: source, target, amount.
//! - FX: the effect chain after the voices. The chips set the order (drag
//!   a chip to a new place) and turn each effect on or off. The knobs of
//!   the effects that are on (and of the selected chip) follow.
//! - Mod: the routes of the Mod kit and the editors of its LFOs, envelopes
//!   and lanes (see [`super::mod_kit`]).
//!
//! A knob that a slot or a route modulates shows a ring outside the dial:
//! the range of the modulation in the color of the source. A right-click on
//! a knob gives "Modulate with…" (a slot) and the rings of the routes. A drag
//! of a source chip (above each page) onto a knob adds a route with 50 %.
//!
//! The preset header shows the preset name (a dot after it when the values
//! differ from the preset), the category and the tags, and the buttons to
//! step in the category, save, init, a random preset and the A/B compare.
//! Init, Random and A/B change the whole state of a Synth v2: the values,
//! the Mod kit routes and modulators, the tables, the voice route and the
//! effect chain.

use eframe::egui::{
    self, Button, Color32, ComboBox, Id, Rect, RichText, ScrollArea, Sense, Slider, Ui, pos2, vec2,
};
use sounder_core::route::Node;
use sounder_core::wave::WavePatch;
use sounder_dsp::ParamInfo;
use sounder_dsp::synth2::{self as s2, Modulation};
use sounder_engine::TrackId;
use sounder_plugin::Owner;
use sounder_ui::graphs;
use sounder_ui::knob::{self, KNOB_CELL};

use super::actions::Action;
use super::mod_kit::{self, KitView};
use super::params::{Knobs, ParamTarget};
use super::route_page;
use super::wave_editor;
use crate::browser::category_title;
use crate::controller::mods::ModOwner;
use crate::controller::{Controller, LearnTarget};
use crate::gui::info::Hint;
use crate::presets::{self, PresetEntry};

/// The pages of the panel. New pages come at the end: `SOUNDER_SYNTH_PAGE`
/// and the tests use the indices.
const PAGES: [&str; 11] = [
    "Osc", "Mix", "Filter", "Env", "LFO", "Matrix", "FX", "Voice", "Mod", "Wave", "Route",
];

/// The order of the page tabs: the indices of [`PAGES`].
const TAB_ORDER: [usize; 11] = [0, WAVE_PAGE, 1, 2, ROUTE_PAGE, 3, 4, 5, 6, 7, 8];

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

/// The width of a knob column in points (a knob and the grid spacing).
const COLUMN: f32 = KNOB_CELL.x + 4.0;

/// The height of the wave, envelope and LFO pictures in points.
const PICTURE_HEIGHT: f32 = 36.0;

/// The height of the 3D view and the cycle of the Wave page in points.
const VIEW_HEIGHT: f32 = 56.0;

/// The frames of the 3D view of the Wave page.
const VIEW_SLICES: usize = 24;

/// The size of the filter plot in points.
const FILTER_PLOT: [f32; 2] = [240.0, 120.0];

/// The dB range of the filter plot.
const FILTER_RANGE: (f32, f32) = (24.0, -48.0);

/// The part of the filter plot height that the resonance handle uses, from the bottom.
const RESONANCE_SPAN: (f32, f32) = (0.1, 0.9);

/// The size of the scope in points.
const SCOPE_SIZE: [f32; 2] = [160.0, 38.0];

/// The number of samples that the scope shows (about 21 ms at 48 kHz).
const SCOPE_SAMPLES: usize = 1024;

/// The number of points of a wave or LFO picture.
const PICTURE_POINTS: usize = 128;

/// The time in seconds that a preset list stays in the cache before a new read.
const CATALOG_SECONDS: f64 = 3.0;

/// The amount of a new matrix slot.
const NEW_AMOUNT: f32 = 0.5;

/// Give the color of a modulation source.
fn source_color(source: usize) -> Color32 {
    match source {
        s2::SRC_AMP_ENV..=s2::SRC_MOD_ENV => Color32::from_rgb(240, 160, 60),
        s2::SRC_LFO1 | 5 => Color32::from_rgb(80, 200, 140),
        s2::SRC_VELOCITY | s2::SRC_KEY => Color32::from_rgb(180, 130, 240),
        s2::SRC_MOD_WHEEL..=s2::SRC_NOTE_SLIDE | s2::SRC_NOTE_BEND => {
            Color32::from_rgb(90, 170, 240)
        }
        s2::SRC_RANDOM => Color32::from_rgb(230, 110, 140),
        _ => Color32::from_rgb(200, 200, 90),
    }
}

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

/// Show the items "Modulate with…" and "Remove … modulation" in the right-click menu of a knob.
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
        ui.menu_button("Modulate with…", |ui| {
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
    let kit = controller
        .mods(owner)
        .ok()
        .map(|place| KitView { owner, place });
    let knobs = Knobs::new(
        controller,
        Id::unique(("synth2", track.0)),
        &s2::PARAMS,
        values,
        &target,
    )
    .with_menu(&menu)
    .with_kit(kit.as_ref());
    let panel = Panel {
        controller,
        track,
        values,
        knobs: &knobs,
        kit: kit.as_ref(),
        modulations: s2::modulations(values).collect(),
    };
    let page_id = page_id(track);
    let mut page = ui.data(|d| d.get_temp::<usize>(page_id)).unwrap_or(0);
    ui.horizontal(|ui| {
        for n in TAB_ORDER {
            if ui.selectable_label(page == n, PAGES[n]).clicked() {
                page = n;
            }
        }
        if page != MATRIX_PAGE
            && let Some(kit) = &kit
        {
            ui.separator();
            ui.label(RichText::new("Drag to a knob:").small().weak());
            mod_kit::chips(ui, kit, false);
        }
    });
    match page {
        0 => panel.osc_page(ui, actions),
        1 => panel.mix_page(ui, actions),
        2 => panel.filter_page(ui, actions),
        3 => panel.env_page(ui, actions),
        4 => panel.lfo_page(ui, actions),
        MATRIX_PAGE => panel.matrix_page(ui, actions),
        FX_PAGE => panel.fx_page(ui, actions),
        MOD_PAGE => panel.mod_page(ui, actions),
        WAVE_PAGE => panel.wave_page(ui, actions),
        ROUTE_PAGE => panel.route_page(ui, actions),
        _ => panel.voice_page(ui, actions),
    }
    ui.data_mut(|d| d.insert_temp(page_id, page));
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
}

impl<L, A> Panel<'_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the knob of parameter `index` with the rings of its slots
    /// outside the rings of its kit routes ([`Knobs::control`] paints those).
    fn knob(&self, ui: &mut Ui, index: usize, section: &str, actions: &mut Vec<Action>) {
        let Some(response) = self.knobs.control(ui, index, section, actions) else {
            return;
        };
        let info = &s2::PARAMS[index];
        if info.steps.is_empty() {
            let position = info.to_normalized(self.values[index]);
            let first = self.kit.map_or(0, |kit| mod_kit::ring_count(kit, index));
            let rings = self.modulations.iter().filter(|m| m.target == index);
            for (ring, modulation) in rings.enumerate() {
                knob::modulation_ring(
                    ui,
                    response.rect,
                    position,
                    modulation.amount,
                    source_color(modulation.source),
                    first + ring,
                );
            }
        }
    }

    /// Show the knobs of `params` in a grid of `columns` columns.
    fn grid(
        &self,
        ui: &mut Ui,
        section: &str,
        params: impl IntoIterator<Item = usize>,
        columns: usize,
        actions: &mut Vec<Action>,
    ) {
        let params: Vec<usize> = params.into_iter().collect();
        // A section can have more than one grid: the first parameter tells them apart.
        let first = params.first().copied().unwrap_or_default();
        egui::Grid::new(("synth2 grid", self.track.0, section, first))
            .num_columns(columns)
            .spacing([4.0, 2.0])
            .show(ui, |ui| {
                for (n, index) in params.into_iter().enumerate() {
                    self.knob(ui, index, section, actions);
                    if (n + 1) % columns == 0 {
                        ui.end_row();
                    }
                }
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
        self.picture(ui, osc, waves, vec2(COLUMN * 4.0, PICTURE_HEIGHT), actions);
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
        let mut samples = [0.0; PICTURE_POINTS];
        let table = waves.and_then(|w| w.tables[osc].as_deref());
        let remap = waves.map_or(&[][..], |w| &w.remaps[osc]);
        s2::wave_cycle_with(self.values, osc, table, remap, &mut samples);
        let response = graphs::cycle(ui, size, &samples, None)
            .hint("One cycle of the wave with the warps. Drag left or right: the shape (the pulse width or the table position).");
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
                    let mut samples = vec![0.0; PICTURE_POINTS / 2];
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
            egui::FontId::proportional(9.0),
            ui.visuals().weak_text_color(),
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
        let band = egui::Stroke::new(1.0, visuals.weak_text_color());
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

    /// Show the curve of the filters over the spectrum of the synth, with the handle of filter 1.
    fn filter_plot(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let rate = self.controller.sample_rate().unwrap_or(48_000) as f32;
        let responses = self.responses();
        let spectrum = self.controller.instrument_spectrum(self.track);
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let level = level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32);
        let (_, axes) = graphs::frequency_plot(
            ui,
            vec2(FILTER_PLOT[0], FILTER_PLOT[1]),
            FILTER_RANGE,
            |hz| {
                s2::filter_response_db_with(self.values, &[&responses[0], &responses[1]], hz, rate)
            },
            level,
        );
        let cutoff = s2::FILTER1 + s2::CUTOFF;
        let resonance = s2::FILTER1 + s2::RESONANCE;
        let (low, high) = RESONANCE_SPAN;
        let rect = axes.rect;
        let y = rect.bottom() - rect.height() * (low + (high - low) * self.values[resonance]);
        let center = pos2(axes.x(self.values[cutoff]), y);
        let handle = ui
            .interact(
                Rect::from_center_size(center, vec2(16.0, 16.0)),
                Id::unique(("synth2 filter handle", self.track.0)),
                Sense::drag(),
            )
            .hint("Filter 1: drag left and right for the cutoff, up and down for the resonance");
        if handle.dragged()
            && let Some(pointer) = handle.interact_pointer_pos()
        {
            let fraction = (rect.bottom() - pointer.y) / rect.height();
            let value = ((fraction - low) / (high - low)).clamp(0.0, 1.0);
            actions.push(Action::InstrumentParams(
                self.track,
                vec![(cutoff, axes.hz(pointer.x)), (resonance, value)],
            ));
        }
        let active = handle.hovered() || handle.dragged();
        ui.painter()
            .circle_filled(center, 5.0, graphs::handle_color(ui, active));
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
                    self.knobs.envelope(
                        ui,
                        vec2(COLUMN * 4.0, PICTURE_HEIGHT),
                        [s2::ATTACK, s2::DECAY, s2::SUSTAIN, s2::RELEASE].map(|o| first + o),
                        actions,
                    );
                    self.grid(ui, name, first..first + count, 4, actions);
                });
            }
        });
    }

    fn lfo_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let settings = self.controller.settings();
        ui.horizontal_top(|ui| {
            for lfo in 0..2 {
                if lfo > 0 {
                    ui.separator();
                }
                let name = format!("LFO {}", lfo + 1);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&name).small().strong());
                    let samples: Vec<f32> = (0..PICTURE_POINTS)
                        .map(|n| s2::lfo_value(self.values, lfo, n as f32 / PICTURE_POINTS as f32))
                        .collect();
                    // The dot runs at the rate of the LFO while the transport plays.
                    // The window draws frames at the play frame rate then.
                    let marker = settings.playing.then(|| {
                        let hz = s2::lfo_cycle_hz(self.values, lfo, settings.tempo);
                        (ui.input(|i| i.time) * f64::from(hz)).fract() as f32
                    });
                    graphs::cycle(ui, vec2(COLUMN * 3.0, PICTURE_HEIGHT), &samples, marker)
                        .hint("The shape of the LFO. The dot moves at its rate while the transport plays.");
                    let first = s2::LFO1 + lfo * s2::LFO_PARAMS;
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
            let slider = ui.add(Slider::new(&mut value, -1.0..=1.0).show_value(false));
            if slider.changed() {
                actions.push(Action::InstrumentParam(track, amount, value));
            }
            if slider.double_clicked() {
                actions.push(Action::InstrumentParam(track, amount, 0.0));
            }
            ui.label(format!("{:+.0} %", value * 100.0));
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
        let selected_id = Id::unique(("synth2 fx selected", self.track.0));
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
        let Some(kit) = self.kit else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("All sources:").small().weak());
            mod_kit::chips(ui, kit, true);
        });
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Routes").small().strong());
                mod_kit::route_list(ui, kit, actions);
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.label(RichText::new("LFOs, envelopes and lanes").small().strong());
                mod_kit::modulators(ui, kit, actions);
            });
        });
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
    let (points, hint) = match one_period(wave) {
        Some(period) => (
            resample(period, PICTURE_POINTS),
            "The output of the synth: one period of the wave",
        ),
        None => {
            let window = &wave[wave.len().saturating_sub(SCOPE_SAMPLES)..];
            let step = (window.len() / PICTURE_POINTS).max(1);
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

/// Give the last full period of `wave`: the samples between the last two
/// rising zero crossings that are the same distance apart as the two before
/// them (within 2 %). Gives `None` for noise, a chord or a silence.
fn one_period(wave: &[f32]) -> Option<&[f32]> {
    let crossings: Vec<usize> = (1..wave.len())
        .rev()
        .filter(|&i| wave[i - 1] <= 0.0 && wave[i] > 0.0)
        .take(3)
        .collect();
    let [end, start, before] = crossings[..] else {
        return None;
    };
    let (length, previous) = ((end - start) as f32, (start - before) as f32);
    ((length - previous).abs() <= 0.02 * length && length >= 8.0).then(|| &wave[start..end])
}

/// Give `count` points of `samples` with linear interpolation.
fn resample(samples: &[f32], count: usize) -> Vec<f32> {
    let last = samples.len().saturating_sub(1) as f32;
    (0..count)
        .map(|n| {
            let at = n as f32 / (count - 1).max(1) as f32 * last;
            let (i, fraction) = (at as usize, at.fract());
            let next = samples.get(i + 1).copied().unwrap_or(samples[i]);
            samples[i] + (next - samples[i]) * fraction
        })
        .collect()
}

/// The presets of a device with their tags, and the time of the read.
#[derive(Clone)]
struct Catalog {
    at: f64,
    entries: Vec<(PresetEntry, Vec<String>)>,
}

/// Give the presets of the device of `owner` with their tags. The list stays
/// in a cache for [`CATALOG_SECONDS`], so the files are not read in each frame.
fn catalog(ui: &Ui, controller: &Controller, owner: Owner) -> Vec<(PresetEntry, Vec<String>)> {
    let id = Id::unique(("preset catalog", owner));
    let now = ui.input(|i| i.time);
    if let Some(cached) = ui
        .data(|d| d.get_temp::<Catalog>(id))
        .filter(|c| now - c.at < CATALOG_SECONDS)
    {
        return cached.entries;
    }
    let entries: Vec<_> = controller
        .presets(owner)
        .into_iter()
        .map(|entry| {
            let tags = presets::read(&entry.path)
                .map(|preset| preset.tags)
                .unwrap_or_default();
            (entry, tags)
        })
        .collect();
    ui.data_mut(|d| {
        d.insert_temp(
            id,
            Catalog {
                at: now,
                entries: entries.clone(),
            },
        );
    });
    entries
}

/// The current preset of a device: its file, tags and values.
#[derive(Clone)]
struct CurrentPreset {
    at: f64,
    name: String,
    factory: bool,
    tags: Vec<String>,
    values: Vec<f32>,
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
    let (entry, tags) = catalog(ui, controller, owner)
        .into_iter()
        .find(|(entry, _)| entry.name == name)?;
    let values = presets::read(&entry.path)
        .ok()
        .and_then(|preset| preset.state)
        .and_then(|state| presets::decode_values(infos, &state).ok())
        .unwrap_or_default();
    let current = CurrentPreset {
        at: now,
        name: entry.name,
        factory: entry.factory,
        tags,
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

/// The two states of the A/B compare: the state that does not play now.
#[derive(Clone, Default)]
struct Compare {
    /// Tells if B plays now.
    b: bool,
    /// The other state as a preset state (see [`Controller::builtin_state`]):
    /// the values and for a Synth v2 the Mod kit, the tables, the voice route
    /// and the effect chain. `None` until the first swap: then B is a copy of A.
    other: Option<Vec<u8>>,
}

/// Show the preset header of a built-in instrument: the preset menu by
/// category, the category and tags, the step buttons in the category, Save,
/// Save as, Init, Random and the A/B compare.
pub fn preset_header(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    infos: &'static [ParamInfo],
    values: &[f32],
    actions: &mut Vec<Action>,
) {
    let owner = Owner::Instrument(track);
    let current = current_preset(ui, controller, owner, infos);
    let changed = current.as_ref().is_some_and(|c| edited(&c.values, values));
    let title = match (&current, controller.preset_name(owner)) {
        (Some(c), _) if changed => format!("{} •", c.name),
        (Some(c), _) => c.name.clone(),
        (None, Some(name)) => name.to_owned(),
        (None, None) => "Presets".to_owned(),
    };
    let category = current.as_ref().and_then(|c| c.tags.first().cloned());
    ui.horizontal(|ui| {
        ui.menu_button(title, |ui| preset_menu(ui, controller, owner, actions))
            .response
            .hint(if changed {
                "The preset menu. The dot: the values differ from the preset."
            } else {
                "The preset menu, by category"
            });
        if let Some(c) = &current {
            for (n, tag) in c.tags.iter().enumerate() {
                let text = if n == 0 {
                    category_title(tag)
                } else {
                    tag.clone()
                };
                chip(ui, &text, n == 0);
            }
        }
        for (text, step, hint) in [
            ("◀", -1, "Previous preset of the category"),
            ("▶", 1, "Next preset of the category"),
        ] {
            if ui.small_button(text).hint(hint).clicked() {
                let list = in_category(&catalog(ui, controller, owner), category.as_deref());
                let name = controller.preset_name(owner);
                let index = list.iter().position(|e| Some(e.name.as_str()) == name);
                let next = match index {
                    Some(index) => (index as isize + step).rem_euclid(list.len() as isize) as usize,
                    None => 0,
                };
                if let Some(entry) = list.get(next) {
                    actions.push(Action::LoadPreset(owner, entry.path.clone()));
                }
            }
        }
        let user = current.as_ref().filter(|c| !c.factory);
        if ui
            .add_enabled(user.is_some(), Button::new("Save").small())
            .hint("Save the changes into the user preset")
            .on_disabled_hover_text("A factory preset does not change: use Save as")
            .clicked()
            && let Some(c) = user
        {
            actions.push(Action::SavePreset(owner, c.name.clone(), c.tags.clone()));
        }
        if ui
            .small_button("Save as…")
            .hint("Save the state as a new user preset with a name and tags")
            .clicked()
        {
            actions.push(Action::OpenSavePreset(owner));
        }
        if ui
            .small_button("Init")
            .hint("Load the default sound: the default values, no Mod kit routes, no user tables, no voice route and the default effect chain")
            .clicked()
        {
            let list = catalog(ui, controller, owner);
            match list.iter().find(|(e, _)| e.factory && e.name == "Init") {
                Some((entry, _)) => actions.push(Action::LoadPreset(owner, entry.path.clone())),
                None => {
                    let defaults: Vec<f32> = infos.iter().map(|p| p.default).collect();
                    let state = presets::encode_values(infos, &defaults);
                    actions.push(Action::ApplyState(owner, state, "Init".to_owned()));
                }
            }
        }
        if ui
            .small_button("Random")
            .hint("Load a random preset of the same category: its values, Mod kit routes, tables, voice route and effect chain")
            .clicked()
        {
            let list = catalog(ui, controller, owner);
            let mut choices = in_category(&list, category.as_deref());
            choices.retain(|e| Some(e.name.as_str()) != controller.preset_name(owner));
            if !choices.is_empty() {
                let seed = (ui.input(|i| i.time) * 1e6) as usize;
                actions.push(Action::LoadPreset(
                    owner,
                    choices[seed % choices.len()].path.clone(),
                ));
            }
        }
        compare(ui, controller, owner, actions);
    });
}

/// Show the A/B compare: two buttons that swap the states and a copy button.
fn compare(ui: &mut Ui, controller: &Controller, owner: Owner, actions: &mut Vec<Action>) {
    let Owner::Instrument(track) = owner else {
        return;
    };
    let id = Id::unique(("preset compare", track.0));
    let mut state = ui.data(|d| d.get_temp::<Compare>(id)).unwrap_or_default();
    for (b, text) in [(false, "A"), (true, "B")] {
        if ui
            .add(Button::new(text).small().selected(state.b == b))
            .hint("A/B compare: two states of the synth (the values, the Mod kit, the tables, the voice route and the effect chain). A click on the other one swaps them.")
            .clicked()
            && state.b != b
        {
            let current = controller.builtin_state(owner).unwrap_or_default();
            let other = state.other.take().unwrap_or_else(|| current.clone());
            if other != current {
                actions.push(Action::ApplyState(owner, other, format!("A/B compare: {text}")));
            }
            state.other = Some(current);
            state.b = b;
        }
    }
    let (from, to) = if state.b { ("B", "A") } else { ("A", "B") };
    if ui
        .small_button(format!("{from}→{to}"))
        .hint_with(|| format!("Copy {from} to {to}"))
        .clicked()
    {
        state.other = controller.builtin_state(owner);
    }
    ui.data_mut(|d| d.insert_temp(id, state));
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

/// Give the presets of a category (the first tag), or all presets for `None`.
fn in_category(list: &[(PresetEntry, Vec<String>)], category: Option<&str>) -> Vec<PresetEntry> {
    list.iter()
        .filter(|(_, tags)| category.is_none_or(|c| tags.first().map(String::as_str) == Some(c)))
        .map(|(entry, _)| entry.clone())
        .collect()
}

/// The categories of the presets in the order of the menu.
const CATEGORIES: [&str; 9] = [
    "init", "bass", "lead", "pad", "keys", "pluck", "arp", "fx", "drums",
];

/// Show the preset menu: a submenu for each category, the presets without a
/// category, and the user presets without a category in "User".
fn preset_menu(ui: &mut Ui, controller: &Controller, owner: Owner, actions: &mut Vec<Action>) {
    let list = catalog(ui, controller, owner);
    if list.is_empty() {
        ui.weak("No presets");
        return;
    }
    let mut categories: Vec<&str> = CATEGORIES.to_vec();
    for (_, tags) in &list {
        if let Some(tag) = tags.first()
            && !categories.contains(&tag.as_str())
        {
            categories.push(tag);
        }
    }
    let mut load = |ui: &mut Ui, entry: &PresetEntry| {
        if ui.button(&entry.name).clicked() {
            actions.push(Action::LoadPreset(owner, entry.path.clone()));
            ui.close();
        }
    };
    for category in categories {
        let entries = in_category(&list, Some(category));
        match entries.as_slice() {
            [] => {}
            // A category with one preset (Init) needs no submenu.
            [entry] => load(ui, entry),
            _ => {
                ui.menu_button(category_title(category), |ui| {
                    for entry in &entries {
                        load(ui, entry);
                    }
                });
            }
        }
    }
    let plain = |factory: bool| {
        list.iter()
            .filter(move |(entry, tags)| tags.is_empty() && entry.factory == factory)
            .map(|(entry, _)| entry)
    };
    for entry in plain(true) {
        load(ui, entry);
    }
    let user: Vec<&PresetEntry> = plain(false).collect();
    if !user.is_empty() {
        ui.menu_button("User", |ui| {
            for entry in user {
                load(ui, entry);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn entry(name: &str) -> PresetEntry {
        PresetEntry {
            name: name.to_owned(),
            path: PathBuf::from(name),
            factory: true,
        }
    }

    #[test]
    fn categories_filter_by_the_first_tag() {
        let list = vec![
            (entry("Sub"), vec!["bass".to_owned(), "deep".to_owned()]),
            (entry("Lead"), vec!["lead".to_owned(), "bass".to_owned()]),
            (entry("Plain"), Vec::new()),
        ];
        let names =
            |c| -> Vec<String> { in_category(&list, c).into_iter().map(|e| e.name).collect() };
        assert_eq!(names(Some("bass")), ["Sub"]);
        assert_eq!(names(None).len(), 3);
    }

    #[test]
    fn edited_compares_with_a_tolerance() {
        assert!(!edited(&[1.0, 1000.0], &[1.0, 1000.0001]));
        assert!(edited(&[1.0, 2.0], &[1.0, 2.5]));
        // No preset values: nothing to compare.
        assert!(!edited(&[], &[1.0]));
    }

    #[test]
    fn the_scope_finds_one_period_of_a_steady_wave() {
        let period = 100;
        let wave: Vec<f32> = (0..1_000)
            .map(|n| (std::f32::consts::TAU * (n as f32 + 0.5) / period as f32).sin())
            .collect();
        let found = one_period(&wave).unwrap();
        assert_eq!(found.len(), period);
        assert!(found[0] > 0.0 && found[found.len() - 1] < 0.0);
        let points = resample(found, 64);
        assert_eq!(points.len(), 64);
        assert!((points[0] - found[0]).abs() < 1e-6);
        // Noise with no steady period gives no period.
        let mut seed = 1u32;
        let noise: Vec<f32> = (0..1_000)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
            })
            .collect();
        assert!(one_period(&noise).is_none());
    }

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
}
