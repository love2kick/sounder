//! The shared look of the synth panels: the page tabs, the big displays that
//! move with the sound, and the panel of a synth plugin from its layout.
//!
//! The synth panels (Synth v2 in [`super::synth_panel`], the Sounder synth
//! plugins with a [`SynthLayout`] of [`super::synth_layouts`]) use the same
//! parts:
//!
//! - Page tabs in the first row ([`tabs`]) and the source chips of the Mod
//!   kit next to them.
//! - Knobs of one size from [`Knobs`]: a value tooltip, a double-click for
//!   the default value, Shift + drag for fine steps, the rings of the
//!   modulations.
//! - Displays: the cycle of an oscillator with the live output behind it
//!   ([`wave`]), the filter curve with the curve that the filter envelope
//!   moves it to ([`filter`]), and the envelope and LFO shapes with a dot
//!   for each voice that sounds ([`envelope`], [`lfo`]).
//! - The Mod page: the routes and the modulators of the Mod kit ([`mod_page`]).
//!
//! The displays cost little while nothing plays: the dots need voices, and
//! only a voice that sounds makes the window draw again.

use std::time::Duration;

use eframe::egui::{self, Id, Rect, RichText, Sense, Ui, pos2, vec2};
use sounder_dsp::ParamInfo;
use sounder_dsp::filter::{FILTER_TYPES, FilterKind, StackedSvf, SvfTap, kind};
use sounder_dsp::lfo::{Lfo, LfoShape};
use sounder_engine::TrackId;
use sounder_modkit::Source;
use sounder_ui::graphs::{self, FrequencyAxes};
use sounder_ui::knob::KNOB_CELL;

use super::actions::Action;
use super::mod_kit::{self, KitView};
use super::params::Knobs;
use super::source_rail;
use super::synth_skin::{Hero, SynthSkin, Tabs};
use crate::controller::{Controller, LearnTarget, VoiceTime};
use crate::gui::info::Hint;

/// The width of a knob column in points (a knob and the grid spacing).
pub const COLUMN: f32 = KNOB_CELL.x + 4.0;

/// The height of the wave, envelope and LFO displays in points.
pub const DISPLAY_HEIGHT: f32 = 44.0;

/// The size of the filter display in points.
pub const FILTER_SIZE: [f32; 2] = [240.0, 120.0];

/// The dB range of the filter display.
pub const FILTER_RANGE: (f32, f32) = (24.0, -48.0);

/// The part of the filter display height that the resonance handle uses, from the bottom.
const RESONANCE_SPAN: (f32, f32) = (0.1, 0.9);

/// The number of points of a wave or LFO display.
pub const DISPLAY_POINTS: usize = 128;

/// The most knob columns of a block: two rows of an FM6 operator.
const MAX_COLUMNS: usize = 11;

/// The time between two frames while a voice dot moves: 30 frames a second.
const DOT_FRAME: Duration = Duration::from_millis(33);

/// The time in seconds that a voice dot needs to cross the sustain part of an envelope display.
const SUSTAIN_CROSS: f32 = 1.0;

/// The shortest stage time in seconds for the voice dots (no division by 0).
const MIN_STAGE: f32 = 0.001;

/// Show the page tabs: one tab for each (page, name) of `pages` in their
/// order. A click selects the page in `page`.
pub fn tabs(ui: &mut Ui, page: &mut usize, pages: &[(usize, &str)]) {
    tabs_in(ui, page, pages, false);
}

/// Show the page tabs (see [`tabs`]), with `capitals` in bold capitals. The
/// names for screen readers and the window tools stay as in `pages`.
pub fn tabs_in(ui: &mut Ui, page: &mut usize, pages: &[(usize, &str)], capitals: bool) {
    for &(index, name) in pages {
        let text = if capitals {
            RichText::new(name.to_uppercase())
                .strong()
                .extra_letter_spacing(0.6)
        } else {
            RichText::new(name).strong()
        };
        let selected = *page == index;
        let response = ui.selectable_label(selected, text);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::accesskit::Role::Tab, true, selected, name)
        });
        if response
            .hint_with(|| format!("Show the page {name}"))
            .clicked()
        {
            *page = index;
        }
    }
}

/// Show the page tabs in module groups (see [`tabs`]) with a separator
/// between two groups.
pub fn module_tabs(ui: &mut Ui, page: &mut usize, groups: &[Vec<(usize, &str)>]) {
    for (n, group) in groups.iter().enumerate() {
        if n > 0 {
            ui.separator();
        }
        tabs(ui, page, group);
    }
}

/// Show the signal path of a synth: the `modules` from the left with a line
/// between them. Module `lit` (the module of the open page) has the accent
/// color. The path shows only if the row has the room for it, and `room`
/// points more for a control at the end of the row.
pub fn signal_path(ui: &mut Ui, modules: &[&str], lit: Option<usize>, room: f32) {
    let font = super::label_font(ui.style());
    let visuals = ui.visuals();
    let (accent, weak) = (visuals.selection.stroke.color, visuals.weak_text_color());
    let galleys: Vec<_> = modules
        .iter()
        .enumerate()
        .map(|(n, name)| {
            let color = if lit == Some(n) { accent } else { weak };
            ui.painter()
                .layout_no_wrap((*name).to_owned(), font.clone(), color)
        })
        .collect();
    const DASH: f32 = 10.0;
    let width: f32 = galleys.iter().map(|g| g.size().x + 2.0 * DASH).sum::<f32>() - DASH;
    if ui.available_width() < width + 8.0 + room {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(width, 14.0), Sense::hover());
    let painter = ui.painter();
    let mut x = rect.left();
    let y = rect.center().y;
    for (n, galley) in galleys.into_iter().enumerate() {
        if n > 0 {
            painter.hline(x..=x + DASH * 1.5, y, egui::Stroke::new(1.0, weak));
            x += 2.0 * DASH;
        }
        let size = galley.size();
        if lit == Some(n) {
            painter.circle_filled(pos2(x + size.x / 2.0, rect.bottom()), 1.5, accent);
        }
        painter.galley(pos2(x, y - size.y / 2.0), galley, accent);
        x += size.x;
    }
}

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

/// The notes of the instrument of one track for the voice dots of the displays.
#[derive(Clone)]
pub struct Voices {
    notes: Vec<VoiceTime>,
    /// The time of the window in seconds, for the LFOs that run free.
    time: f64,
    /// Tells if the transport plays: a free LFO shows its dot then too.
    playing: bool,
    /// The tempo in beats a minute, for the synced LFOs.
    tempo: f64,
}

impl Voices {
    /// Give the notes of the instrument of `track`. While a note sounds the
    /// window draws again at 30 frames a second.
    pub fn of(ui: &Ui, controller: &Controller, track: TrackId) -> Self {
        let notes = controller.voice_times(track);
        if !notes.is_empty() {
            ui.ctx().request_repaint_after(DOT_FRAME);
        }
        Self {
            notes,
            time: ui.input(|i| i.time),
            playing: controller.settings().playing,
            tempo: controller.settings().tempo,
        }
    }

    /// Give the number of notes that are held down.
    pub fn held(&self) -> usize {
        self.notes.iter().filter(|note| note.off.is_none()).count()
    }

    /// Give the newest note, or `None` while no note sounds.
    pub fn newest(&self) -> Option<VoiceTime> {
        self.notes.last().copied()
    }

    /// Give the time of the window in seconds and the tempo in beats a minute.
    pub fn clock(&self) -> (f64, f64) {
        (self.time, self.tempo)
    }

    /// Give the place of each voice on an envelope display with the stage
    /// times `[attack, decay, release]` in seconds: the segment (0 attack,
    /// 1 decay, 2 sustain, 3 release) and the part of it (0 to 1). A voice
    /// after the end of its release has no place.
    pub fn envelope_places(&self, times: [f32; 3]) -> Vec<(usize, f32)> {
        self.notes
            .iter()
            .filter_map(|note| envelope_place(times, *note))
            .collect()
    }

    /// Give the level (0 to 1) of an envelope with the stage times `times`
    /// (see [`Self::envelope_places`]) and `sustain` for the newest voice,
    /// or `None` without a voice.
    pub fn newest_level(&self, times: [f32; 3], sustain: f32) -> Option<f32> {
        let (segment, part) = self
            .notes
            .iter()
            .rev()
            .find_map(|note| envelope_place(times, *note))?;
        Some(match segment {
            0 => part,
            1 => 1.0 - (1.0 - sustain) * part,
            2 => sustain,
            _ => sustain * (1.0 - part),
        })
    }

    /// Give the phases (0 to 1) of an LFO of `hz` for the dots: one for
    /// each held voice when the LFO starts again at each note (`retrigger`),
    /// else one phase of the window clock while a note sounds or the
    /// transport plays.
    pub fn lfo_phases(&self, hz: f32, retrigger: bool) -> Vec<f32> {
        if retrigger {
            return self
                .notes
                .iter()
                .filter(|note| note.off.is_none())
                .map(|note| (note.on * hz).fract())
                .collect();
        }
        if self.playing || self.notes.iter().any(|note| note.off.is_none()) {
            vec![(self.time * f64::from(hz)).fract() as f32]
        } else {
            Vec::new()
        }
    }
}

/// Give the place of a note on an envelope display (see [`Voices::envelope_places`]).
fn envelope_place(times: [f32; 3], note: VoiceTime) -> Option<(usize, f32)> {
    let [attack, decay, release] = times.map(|t| t.max(MIN_STAGE));
    match note.off {
        Some(off) => (off < release).then_some((3, off / release)),
        None if note.on < attack => Some((0, note.on / attack)),
        None if note.on < attack + decay => Some((1, (note.on - attack) / decay)),
        None => Some((2, ((note.on - attack - decay) / SUSTAIN_CROSS).min(1.0))),
    }
}

/// Show the envelope display with the handles of the attack, decay, sustain
/// and release parameters `stages` (see [`Knobs::envelope`]) in `size`,
/// and a dot for each voice of `voices`. The stage times are the values of
/// the parameters in seconds.
pub fn envelope<L, A>(
    ui: &mut Ui,
    knobs: &Knobs<'_, L, A>,
    size: egui::Vec2,
    stages: [usize; 4],
    voices: &Voices,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let (response, curve) = knobs.envelope(ui, size, stages, actions);
    let times = [stages[0], stages[1], stages[3]].map(|index| knobs.value(index));
    let places = voices.envelope_places(times);
    if places.is_empty() {
        return;
    }
    let positions = stages.map(|index| knobs.position(index));
    let painter = ui.painter_at(response.rect);
    let color = ui.visuals().strong_text_color();
    for (segment, part) in places {
        let at = graphs::envelope_point(response.rect, positions, curve, segment, part);
        painter.circle_filled(at, 3.0, color);
    }
}

/// Show the cycle of an LFO (`samples` from -1 to 1) in `size` with a dot
/// at each of `phases` (see [`Voices::lfo_phases`]).
pub fn lfo(ui: &mut Ui, size: egui::Vec2, samples: &[f32], phases: &[f32]) -> egui::Response {
    graphs::cycle_with(ui, size, samples, phases, &[])
        .hint("The shape of the LFO. A dot for each voice moves at its rate while a note sounds.")
}

/// Give the shape and the rate in Hz of an LFO of a synth from the names of
/// its shape, rate and sync parameters. `value` gives the value of a parameter.
/// A rate in other units than Hz (the 0 to 99 of FM6) gives `None`.
fn lfo_settings(
    infos: &[ParamInfo],
    value: &dyn Fn(usize) -> f32,
    tempo: f64,
    (shape, rate, sync): (Option<&str>, &str, Option<&str>),
) -> (LfoShape, Option<f32>) {
    let find = |name: &str| infos.iter().position(|info| info.name == name);
    let shape = shape.and_then(find).map_or(LfoShape::Sine, |index| {
        let step = value(index).max(0.0).round() as usize;
        lfo_shape(infos[index].steps.get(step).copied().unwrap_or_default())
    });
    let beats = sync
        .and_then(find)
        .and_then(|index| sounder_dsp::lfo::sync_beats(value(index)));
    let hz = match beats {
        Some(beats) => Some((tempo / 60.0 / beats) as f32),
        None => find(rate)
            .filter(|&i| infos[i].format(value(i)).ends_with("Hz"))
            .map(value),
    };
    (shape, hz)
}

/// Give the value from -1 to 1 of each LFO of a synth plugin itself now, in
/// the order of `layout`. `None` while no note sounds.
pub fn own_lfos(
    layout: &SynthLayout,
    infos: &[ParamInfo],
    values: &[f32],
    voices: &Voices,
) -> Vec<Option<f32>> {
    if voices.newest().is_none() {
        return Vec::new();
    }
    let value = |index: usize| values.get(index).copied().unwrap_or(infos[index].default);
    layout
        .pages
        .iter()
        .flat_map(|page| page.blocks)
        .filter_map(|block| match &block.display {
            Display::Lfo { shape, rate, sync } => Some((*shape, *rate, *sync)),
            _ => None,
        })
        .map(|names| {
            let (shape, hz) = lfo_settings(infos, &value, voices.tempo, names);
            let phase = voices.lfo_phases(hz?, false).first().copied()?;
            Some(Lfo::new(0.0, 1).value_at(shape, phase))
        })
        .collect()
}

/// Show the cycle of an oscillator (`samples` from -1 to 1) in `size` with
/// the live output of the synth behind it (see [`live_cycle`], empty for none).
pub fn wave(ui: &mut Ui, size: egui::Vec2, samples: &[f32], live: &[f32]) -> egui::Response {
    graphs::cycle_with(ui, size, samples, &[], live)
}

/// Give one period of the output of the instrument of `track` while it
/// sounds, as [`DISPLAY_POINTS`] points with a peak of 1, or nothing.
pub fn live_cycle(controller: &Controller, track: TrackId) -> Vec<f32> {
    if !controller.instrument_wave_live(track) {
        return Vec::new();
    }
    let wave = controller.instrument_wave(track).unwrap_or_default();
    let Some(period) = one_period(wave) else {
        return Vec::new();
    };
    let peak = period.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
    if peak <= f32::EPSILON {
        return Vec::new();
    }
    resample(period, DISPLAY_POINTS)
        .into_iter()
        .map(|s| s / peak)
        .collect()
}

/// Give the last full period of `wave`: the samples between the last two
/// rising zero crossings that are the same distance apart as the two before
/// them (within 2 %). Gives `None` for noise, a chord or a silence.
pub fn one_period(wave: &[f32]) -> Option<&[f32]> {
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
pub fn resample(samples: &[f32], count: usize) -> Vec<f32> {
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

/// The filter display: the curve, the curve that the filter envelope moves
/// it to, and the spectrum of the synth behind them.
pub struct FilterView<'a> {
    /// The gain in dB at a frequency in Hz.
    pub response: &'a dyn Fn(f32) -> f32,
    /// The gain in dB at a frequency of the filter that the envelope of the
    /// newest voice moves now, or `None` while no voice sounds.
    pub moved: Option<&'a dyn Fn(f32) -> f32>,
    /// The level of the output spectrum at a frequency and a band width, or `None`.
    pub spectrum: Option<&'a dyn Fn(f32, f32) -> f32>,
}

/// Show the filter display in `size` with a handle at the cutoff `cutoff`
/// (Hz) and the resonance `resonance` (0 to 1). Give the new cutoff and
/// resonance while the user drags the handle.
pub fn filter(
    ui: &mut Ui,
    id: Id,
    size: egui::Vec2,
    view: &FilterView<'_>,
    cutoff: f32,
    resonance: f32,
) -> Option<(f32, f32)> {
    let plot = graphs::FrequencyPlot {
        spectrum: view.spectrum,
        ..graphs::FrequencyPlot::new(size, FILTER_RANGE)
    };
    let (_, axes) = plot.show(ui, view.response);
    if let Some(moved) = view.moved {
        moved_curve(ui, &axes, moved);
    }
    let (low, high) = RESONANCE_SPAN;
    let rect = axes.rect;
    let y = rect.bottom() - rect.height() * (low + (high - low) * resonance.clamp(0.0, 1.0));
    let center = pos2(axes.x(cutoff), y);
    let handle = ui
        .interact(Rect::from_center_size(center, vec2(16.0, 16.0)), id, Sense::drag())
        .hint("Drag left and right for the cutoff, up and down for the resonance. The thin line: the filter that the envelope of the newest voice moves now.");
    let active = handle.hovered() || handle.dragged();
    ui.painter()
        .circle_filled(center, 5.0, graphs::handle_color(ui, active));
    let pointer = handle.interact_pointer_pos().filter(|_| handle.dragged())?;
    let fraction = (rect.bottom() - pointer.y) / rect.height();
    let value = ((fraction - low) / (high - low)).clamp(0.0, 1.0);
    Some((axes.hz(pointer.x), value))
}

/// Paint the thin line of the moved filter curve `curve` on `axes`.
pub fn moved_curve(ui: &Ui, axes: &FrequencyAxes, curve: &dyn Fn(f32) -> f32) {
    let rect = axes.rect;
    let points: Vec<egui::Pos2> = (0..=96)
        .map(|n| {
            let x = rect.left() + rect.width() * n as f32 / 96.0;
            let y = axes.y(curve(axes.hz(x))).clamp(rect.top(), rect.bottom());
            pos2(x, y)
        })
        .collect();
    let color = ui.visuals().strong_text_color().gamma_multiply(0.5);
    ui.painter_at(rect)
        .add(egui::Shape::line(points, egui::Stroke::new(1.0, color)));
}

/// Show the Mod page: the route list and the editors of the LFOs, envelopes
/// and lanes of the Mod kit. The source rail is at its left.
pub fn mod_page(ui: &mut Ui, kit: &KitView<'_>, actions: &mut Vec<Action>) {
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

/// The layout of the panel of a synth plugin: its pages.
pub struct SynthLayout {
    /// The pages in the order of the tabs.
    pub pages: &'static [Page],
}

/// One page of a synth layout: blocks side by side.
pub struct Page {
    /// The name of the tab.
    pub name: &'static str,
    /// The blocks of the page, from the left.
    pub blocks: &'static [Block],
}

/// One block of a page: a title, a display and a grid of knobs.
pub struct Block {
    /// The title above the block.
    pub title: &'static str,
    /// The display between the title and the knobs.
    pub display: Display,
    /// The parameter names of the knobs. A name that ends with ` *` stands
    /// for all parameters that start with the text before it (for example
    /// `Op 1 *`). A name that the synth does not have is left out.
    pub params: &'static [&'static str],
}

/// The display of a block. The parameters are names.
pub enum Display {
    /// No display.
    None,
    /// The cycle of an oscillator: the parameter of the wave (steps with
    /// wave names) and the parameter of the pulse width, if any.
    Wave {
        wave: &'static str,
        width: Option<&'static str>,
    },
    /// The cycle of a mixer of waves: the level parameter and the wave name
    /// of each source, and the parameter of the pulse width, if any.
    Mix {
        levels: &'static [(&'static str, &'static str)],
        width: Option<&'static str>,
    },
    /// The filter curve: the type (steps with "low", "band", "high" or
    /// "notch" in the names), the slope (a step name with "24" is steep),
    /// the cutoff in Hz, the resonance (0 to 1), and the envelope amount in
    /// octaves with the attack, decay, sustain and release of its envelope.
    Filter {
        kind: &'static str,
        slope: Option<&'static str>,
        cutoff: &'static str,
        resonance: &'static str,
        envelope: Option<(&'static str, [&'static str; 4])>,
    },
    /// An envelope: the attack, decay, sustain and release parameters.
    Envelope([&'static str; 4]),
    /// An LFO: the shape (the LFO shapes of Sounder, `None` for a sine),
    /// the free rate in Hz and the sync step parameter (the sync names of Sounder).
    Lfo {
        shape: Option<&'static str>,
        rate: &'static str,
        sync: Option<&'static str>,
    },
    /// The wavetable of a synth plugin with a user table (Supernova): the
    /// 3D view of the table of the step parameter `table` (the built-in
    /// tables, then "User") with the position parameter `position`, and the
    /// buttons of the user table.
    Table {
        table: &'static str,
        position: &'static str,
    },
    /// The routing page of FM6 (see [`super::fm_routing`]): the operator
    /// graph, the matrix and the output levels of the operators as `Bar`
    /// knobs. It shows the parameters of [`Display::params`].
    FmRouting,
    /// The note sequencer of Mono (see [`super::step_sequencer`]): the steps
    /// of its note lane in the Mod kit.
    Sequencer,
    /// The unison spread of Supernova (see [`super::synth_hero::unison`]),
    /// the hero of its first page: the wave, the detune and the mix of the
    /// side saws, the unison voices and their detune. The knobs of the
    /// block are the hero knobs: larger and at the right of the display.
    Unison {
        wave: &'static str,
        detune: &'static str,
        mix: &'static str,
        unison: &'static str,
        spread: &'static str,
    },
    /// The operator buttons of FM6 and the ratio and level of the selected
    /// operator (see [`super::synth_hero::operator_header`]).
    FmOperator,
    /// The envelopes of the operators of FM6 (see [`super::fm_envelopes`]).
    FmEnvelopes,
    /// The filter curve of Sketch (see [`super::sketch_filter`]), on its one page.
    SketchFilter,
    /// The home page of Workstation: the program list, the zone map and
    /// the part strips (see [`super::synth_hero::rompler`]).
    Rompler,
}

#[cfg(test)]
impl Display {
    /// Give the parameter names (as in [`Block::params`]) that the display
    /// shows and changes in place of knobs.
    pub fn params(&self) -> &'static [&'static str] {
        match self {
            Self::FmRouting => &[
                "FM *",
                "Out 1",
                "Out 2",
                "Out 3",
                "Out 4",
                "Out 5",
                "Out 6",
                "Out 7",
                "Out 8",
                "Op 1 output level",
                "Op 2 output level",
                "Op 3 output level",
                "Op 4 output level",
                "Op 5 output level",
                "Op 6 output level",
                "Op 7 output level",
                "Op 8 output level",
            ],
            _ => &[],
        }
    }
}

/// The output levels of the FM6 operators that [`Display::FmRouting`] shows
/// as `Bar` knobs under the graph.
const FM_LEVELS: [&str; 8] = [
    "Op 1 output level",
    "Op 2 output level",
    "Op 3 output level",
    "Op 4 output level",
    "Op 5 output level",
    "Op 6 output level",
    "Op 7 output level",
    "Op 8 output level",
];

/// The page that shows the Mod kit routes and modulators in a plugin panel.
pub const MOD_PAGE_NAME: &str = "Mod";

/// Show the panel of a synth plugin of `track` from `layout`: the page tabs,
/// then the blocks of the page. A synth with the Mod kit (`kit`) gets the
/// source rail at the left and a last page "Mod". `skin` sets the frames of
/// the blocks and the one-page form (see [`super::synth_skin::Tabs::None`]).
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
        actions.push(Action::InstrumentScope(Some(track)));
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
    if let Some(index) = super::knob_link::wanted_instrument(ui.ctx(), track) {
        page = param_page(ui.ctx(), track, layout, infos, page, index);
    }
    let voices = Voices::of(ui, controller, track);
    let one_page = skin.is_some_and(|skin| skin.tabs == Tabs::None);
    let hero = skin.and_then(|skin| skin.home);
    let capitals = skin.is_some_and(SynthSkin::capital_tabs);
    if hero == Some(Hero::Rompler) {
        super::synth_hero::lcd(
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

/// Show the button of a one-page synth that opens its Mod page (`Mod ▸`)
/// or goes back to the panel (`◂ Panel`).
fn one_page_button(ui: &mut Ui, page: &mut usize, mod_page: Option<usize>) {
    let Some(mod_page) = mod_page else { return };
    let on_mod = *page == mod_page;
    let (text, to, hint) = if on_mod {
        ("◂ Panel", 0, "Go back to the panel")
    } else {
        (
            "Mod ▸",
            mod_page,
            "Show the Mod page: the routes and the modulators",
        )
    };
    let response = ui.selectable_label(on_mod, RichText::new(text).strong());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Tab, true, on_mod, MOD_PAGE_NAME)
    });
    if response.hint(hint).clicked() {
        *page = to;
    }
}

/// The parts of a synth plugin panel that its pages need.
struct PageView<'a, 'k, L, A> {
    controller: &'a Controller,
    track: TrackId,
    infos: &'a [ParamInfo],
    knobs: &'a Knobs<'k, L, A>,
    voices: &'a Voices,
    /// A frame around each block in place of the separator.
    frames: bool,
    /// The one-page form: the display of a block goes into a free knob cell.
    one_page: bool,
    /// The hero view of the page (the first page of a synth with a hero).
    hero: Option<Hero>,
}

/// The knob rows of a block on the one page of Mono.
const ONE_PAGE_ROWS: usize = 3;

/// The height in points that the open sequencer of Mono needs under the knobs.
const SEQUENCER_HEIGHT: f32 = 175.0;

impl<L, A> PageView<'_, '_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the blocks of page `shown`. With `more`, a one-page synth shows
    /// the button `Mod ▸` after its blocks: give `true` when the user clicks it.
    fn show(&self, ui: &mut Ui, shown: &Page, more: bool, actions: &mut Vec<Action>) -> bool {
        if self.hero == Some(Hero::OnePage) {
            return self.hardware(ui, shown, more, actions);
        }
        let mut open = false;
        ui.horizontal_top(|ui| {
            self.blocks(ui, shown, actions);
            if more {
                let mut page = 0;
                one_page_button(ui, &mut page, Some(1));
                open = page == 1;
            }
        });
        open
    }

    /// Show the blocks of page `shown` side by side.
    fn blocks(&self, ui: &mut Ui, shown: &Page, actions: &mut Vec<Action>) {
        if self.one_page {
            // One page keeps the blocks close and the step menus narrow.
            let spacing = ui.spacing_mut();
            spacing.item_spacing.x = 4.0;
            spacing.button_padding.x = 2.0;
            spacing.icon_width = 8.0;
            spacing.icon_spacing = 2.0;
        }
        for (n, block) in shown.blocks.iter().enumerate() {
            if self.frames {
                egui::Frame::new()
                    .stroke(egui::Stroke::new(1.0, ui.visuals().selection.bg_fill))
                    .corner_radius(3)
                    .inner_margin(3)
                    .show(ui, |ui| self.block(ui, block, actions));
            } else {
                if n > 0 {
                    let gap = if self.one_page { 2.0 } else { 6.0 };
                    ui.add(egui::Separator::default().spacing(gap));
                }
                self.block(ui, block, actions);
            }
        }
    }

    /// Show the one page of Mono: the module frames in the signal order (a
    /// row that scrolls sideways when the panel is narrow) and the note
    /// sequencer under them. A panel that is too low for the open
    /// sequencer folds it into one row; a click on `SEQ` opens it in place
    /// of the modules. Give `true` when the user clicks `Mod ▸`.
    fn hardware(&self, ui: &mut Ui, shown: &Page, more: bool, actions: &mut Vec<Action>) -> bool {
        let id = Id::unique(("mono sequencer open", self.track.0));
        let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let rows_height = (KNOB_CELL.y * self.knobs.scale() + 2.0) * ONE_PAGE_ROWS as f32 + 24.0;
        let room = ui.available_height() >= rows_height + SEQUENCER_HEIGHT;
        let mut mod_page = false;
        if room || !open {
            egui::ScrollArea::horizontal()
                .id_salt(("mono modules", self.track.0))
                .max_width(super::synth_hero::visible_width(ui))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    // A row that starts low: `horizontal_top` would take
                    // the full height of the scroll area.
                    let row = egui::Layout::left_to_right(egui::Align::Min);
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), row, |ui| {
                        self.blocks(ui, shown, actions);
                    });
                });
        }
        ui.horizontal(|ui| {
            if super::step_sequencer::strip(ui, self.controller, self.track, open || room, actions)
            {
                open = !open;
            }
            if more {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut page = 0;
                    one_page_button(ui, &mut page, Some(1));
                    mod_page = page == 1;
                });
            }
        });
        if room || open {
            super::step_sequencer::show(ui, self.controller, self.track, actions);
        }
        ui.data_mut(|d| d.insert_temp(id, open));
        mod_page
    }

    /// Show one block: its title, its display and its knobs.
    fn block(&self, ui: &mut Ui, block: &Block, actions: &mut Vec<Action>) {
        let (infos, knobs) = (self.infos, self.knobs);
        let op = super::synth_hero::operator(ui.ctx(), self.track);
        let params = block_params_of(block, infos, op);
        let title = block.title.replace('#', &op.to_string());
        // The table view is tall: its knobs go in one row. The one page of
        // Mono has three rows.
        let rows = match block.display {
            Display::Table { .. } => 1,
            _ if self.hero == Some(Hero::OnePage) => ONE_PAGE_ROWS,
            _ => 2,
        };
        // A wide step menu takes more columns (see `params::step_span`).
        let spans: usize = params.iter().map(|&i| knobs.span(ui, i)).sum();
        let columns = spans.div_ceil(rows).clamp(1, MAX_COLUMNS);
        let names: Vec<&str> = params.iter().map(|&i| infos[i].name).collect();
        let prefix = common_words(&names);
        let section = if prefix.is_empty() {
            title.as_str()
        } else {
            prefix.as_str()
        };
        if let Display::Unison { .. } = block.display {
            self.unison_block(ui, block, &title, &params, section, actions);
            return;
        }
        let cell = KNOB_CELL * knobs.scale();
        ui.vertical(|ui| {
            let text = if self.hero == Some(Hero::OnePage) {
                RichText::new(title.to_uppercase())
                    .small()
                    .strong()
                    .monospace()
            } else {
                RichText::new(&title).small().strong()
            };
            // No wrap: a block right of the view has no width left.
            ui.add(egui::Label::new(text).extend());
            // One page: a small display in the free cell after the knobs.
            let small = self.one_page
                && matches!(
                    block.display,
                    Display::Wave { .. } | Display::Mix { .. } | Display::Lfo { .. }
                )
                && spans < rows * columns;
            if let Some(width) = picture_width(&block.display) {
                // The picture is as high as a display and the knobs, or as the knobs.
                let display = if self.one_page { 0.0 } else { DISPLAY_HEIGHT };
                let size = vec2(width, display + cell.y * 2.0 + 2.0);
                self.display(ui, block, size, actions);
            } else if !self.one_page {
                let width = (cell.x + 4.0) * columns.max(2) as f32;
                self.display(ui, block, vec2(width, DISPLAY_HEIGHT), actions);
            }
            let mut shown = params.clone();
            if small {
                shown.push(DISPLAY_CELL);
            }
            knobs.rows(ui, &shown, columns, 2.0, |ui, index| {
                if index == DISPLAY_CELL {
                    ui.allocate_ui(cell, |ui| {
                        ui.add_space(cell.y * 0.2);
                        self.display(ui, block, vec2(cell.x, cell.y * 0.6), actions);
                    });
                } else {
                    knobs.control(ui, index, section, actions);
                }
            });
        });
    }

    /// Show the hero block of Supernova: its title, the unison display and
    /// the hero knobs at the right of it.
    fn unison_block(
        &self,
        ui: &mut Ui,
        block: &Block,
        title: &str,
        params: &[usize],
        section: &str,
        actions: &mut Vec<Action>,
    ) {
        let hero = self.knobs.styled(
            sounder_ui::knob::KnobStyle::Ring,
            super::synth_skin::HERO_DENSITY,
        );
        let cell = KNOB_CELL * super::synth_skin::HERO_DENSITY;
        let columns = params.len().div_ceil(2).max(1);
        ui.vertical(|ui| {
            ui.label(
                RichText::new(format!("{} · UNISON", title.to_uppercase()))
                    .small()
                    .strong(),
            );
            ui.horizontal_top(|ui| {
                let size = vec2(UNISON_WIDTH, cell.y * 2.0 + 2.0);
                self.display(ui, block, size, actions);
                hero.rows(ui, params, columns, 2.0, |ui, index| {
                    hero.control(ui, index, section, actions);
                });
            });
        });
    }

    /// Show the display of `block` in `size`.
    fn display(&self, ui: &mut Ui, block: &Block, size: egui::Vec2, actions: &mut Vec<Action>) {
        display(
            ui,
            self.controller,
            self.track,
            block,
            size,
            self.infos,
            self.knobs,
            self.voices,
            actions,
        );
    }
}

/// Give the width in points of a display that is a block of its own without
/// knobs, or `None` for the other displays.
fn picture_width(display: &Display) -> Option<f32> {
    match display {
        Display::FmEnvelopes => Some(200.0),
        Display::SketchFilter => Some(190.0),
        _ => None,
    }
}

/// The width of the unison display of Supernova in points.
const UNISON_WIDTH: f32 = 250.0;

/// The parameter index that stands for the small display of a one-page
/// block in [`Knobs::rows`] (no parameter has it).
const DISPLAY_CELL: usize = usize::MAX;

/// Give the words that all `names` start with (more than one name), for
/// short knob labels: `Filter` for `Filter attack` and `Filter decay`.
fn common_words(names: &[&str]) -> String {
    let [first, rest @ ..] = names else {
        return String::new();
    };
    if rest.is_empty() {
        return String::new();
    }
    let mut words: Vec<&str> = first.split(' ').collect();
    words.pop();
    for name in rest {
        let theirs: Vec<&str> = name.split(' ').collect();
        let same = words
            .iter()
            .zip(&theirs)
            .take_while(|(a, b)| a == b)
            .count();
        words.truncate(same.min(theirs.len().saturating_sub(1)));
    }
    words.join(" ")
}

/// Give the parameter indices of the knobs of `block` (see
/// [`Block::params`]) with the selected FM6 operator `op` in place of `#`.
fn block_params_of(block: &Block, infos: &[ParamInfo], op: usize) -> Vec<usize> {
    block
        .params
        .iter()
        .map(|pattern| pattern.replace('#', &op.to_string()))
        .flat_map(|pattern| {
            (0..infos.len())
                .filter(|&i| matches(&pattern, infos[i].name))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Tell if a parameter `name` matches a name `pattern` of a block (see [`Block::params`]).
pub fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix(" *") {
        Some(prefix) => name.starts_with(prefix),
        None => name == pattern,
    }
}

/// Give the LFO shape of Sounder with the step name `name`, or a sine.
fn lfo_shape(name: &str) -> LfoShape {
    LfoShape::NAMES
        .iter()
        .position(|n| n.eq_ignore_ascii_case(name))
        .map_or(LfoShape::Sine, |step| LfoShape::from_step(step as f32))
}

/// Show the display of `block` in `size` (a filter display is higher).
#[expect(
    clippy::too_many_arguments,
    reason = "a display reads the synth, its parameters, its knobs and its voices"
)]
fn display<L, A>(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    block: &Block,
    size: egui::Vec2,
    infos: &[ParamInfo],
    knobs: &Knobs<'_, L, A>,
    voices: &Voices,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let find = |name: &str| infos.iter().position(|info| info.name == name);
    let step_name = |index: usize| {
        let steps = infos[index].steps;
        steps
            .get(knobs.value(index).max(0.0).round() as usize)
            .copied()
            .unwrap_or_default()
    };
    match &block.display {
        Display::None => {}
        Display::Wave { wave, width } => {
            let Some(wave) = find(wave) else { return };
            let name = step_name(wave).to_lowercase();
            let pulse = width.and_then(find).map_or(0.5, |i| knobs.position(i));
            let samples: Vec<f32> = (0..DISPLAY_POINTS)
                .map(|n| named_wave(&name, pulse, n as f32 / DISPLAY_POINTS as f32))
                .collect();
            wave_display(ui, size, &samples, &live_cycle(controller, track));
        }
        Display::Mix { levels, width } => {
            let pulse = width.and_then(find).map_or(0.5, |i| knobs.position(i));
            let sources: Vec<(f32, &str)> = levels
                .iter()
                .filter_map(|(level, name)| Some((knobs.value(find(level)?), *name)))
                .collect();
            let mut samples: Vec<f32> = (0..DISPLAY_POINTS)
                .map(|n| {
                    let phase = n as f32 / DISPLAY_POINTS as f32;
                    sources
                        .iter()
                        .map(|(level, name)| level * named_wave(name, pulse, phase))
                        .sum()
                })
                .collect();
            let peak = samples.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
            if peak > f32::EPSILON {
                samples.iter_mut().for_each(|s| *s /= peak);
            }
            wave_display(ui, size, &samples, &live_cycle(controller, track));
        }
        Display::Envelope(stages) => {
            if let Some(stages) = find_all(*stages, find) {
                envelope(ui, knobs, size, stages, voices, actions);
            }
        }
        Display::Lfo { shape, rate, sync } => {
            let value = |index: usize| knobs.value(index);
            let tempo = controller.settings().tempo;
            let (shape, hz) = lfo_settings(infos, &value, tempo, (*shape, rate, *sync));
            let samples: Vec<f32> = (0..DISPLAY_POINTS)
                .map(|n| Lfo::new(0.0, 1).value_at(shape, n as f32 / DISPLAY_POINTS as f32))
                .collect();
            let phases = hz
                .map(|hz| voices.lfo_phases(hz, false))
                .unwrap_or_default();
            lfo(ui, size, &samples, &phases);
        }
        Display::Filter {
            kind,
            slope,
            cutoff,
            resonance,
            envelope,
        } => {
            let (Some(cutoff), Some(resonance)) = (find(cutoff), find(resonance)) else {
                return;
            };
            let kind_name = find(kind).map_or("", step_name);
            let tap = filter_tap(kind_name);
            let steep = slope
                .and_then(find)
                .is_some_and(|index| step_name(index).contains("24"));
            // A type of the synth filters (phase 106) with its morph ("Filter
            // 2 type" has "Filter 2 morph"), "Off" is flat.
            let synth_type = FILTER_TYPES
                .iter()
                .position(|name| *name == kind_name)
                .map(FilterKind::from_step);
            let morph = find(&kind.replace("type", "morph")).map_or(0.0, |i| knobs.value(i));
            let off = kind_name == "Off";
            let rate = controller.sample_rate().unwrap_or(48_000) as f32;
            let (hz, res) = (knobs.value(cutoff), knobs.value(resonance));
            let curve = |cut: f32| {
                move |f: f32| match synth_type {
                    _ if off => 0.0,
                    Some(kind) => kind::response_db(kind, f, cut, res, morph, &[], rate),
                    None => StackedSvf::response_db(tap, steep, f, cut, res, rate),
                }
            };
            let response = curve(hz);
            let moved_hz = envelope.and_then(|(amount, stages)| {
                let amount = knobs.value(find(amount)?);
                let [a, d, s, r] = find_all(stages, find)?.map(|i| knobs.value(i));
                let level = voices.newest_level([a, d, r], s)?;
                Some((hz * 2_f32.powf(amount * level)).clamp(20.0, 20_000.0))
            });
            let moved = moved_hz.map(curve);
            let spectrum = controller.instrument_spectrum(track);
            let level = spectrum.map(|s| move |f: f32, w: f32| s.level_at(f, w, rate));
            let view = FilterView {
                response: &response,
                moved: moved.as_ref().map(|m| m as &dyn Fn(f32) -> f32),
                spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
            };
            let size = vec2(size.x.max(FILTER_SIZE[0] * 0.75), size.y * 1.5);
            let id = Id::unique(("synth plugin filter", track.0, block.title));
            if let Some((new_hz, new_res)) = filter(ui, id, size, &view, hz, res) {
                actions.push(Action::InstrumentParams(
                    track,
                    vec![(cutoff, new_hz), (resonance, new_res)],
                ));
            }
        }
        Display::Table { table, position } => {
            let (Some(table), Some(position)) = (find(table), find(position)) else {
                return;
            };
            let place = TablePlace {
                step: knobs.value(table),
                position,
                value: knobs.value(position),
            };
            table_display(ui, controller, track, size.x, &place, actions);
        }
        Display::FmRouting => {
            super::fm_routing::show(ui, track, &|index| knobs.value(index), actions);
            fm_levels(ui, infos, knobs, actions);
        }
        Display::Sequencer => super::step_sequencer::show(ui, controller, track, actions),
        Display::Unison {
            wave,
            detune,
            mix,
            unison,
            spread,
        } => {
            let (Some(wave), Some(detune), Some(mix), Some(unison), Some(spread)) = (
                find(wave),
                find(detune),
                find(mix),
                find(unison),
                find(spread),
            ) else {
                return;
            };
            let params = super::synth_hero::UnisonParams {
                wave,
                detune,
                mix,
                unison,
                spread,
            };
            let value = |index: usize| knobs.value(index);
            let sounding = voices.newest().is_some();
            super::synth_hero::unison(ui, track, size, &params, infos, &value, sounding, actions);
        }
        Display::FmOperator => {
            super::synth_hero::operator_header(ui, track, infos, &|index| knobs.value(index));
        }
        Display::FmEnvelopes => {
            super::fm_envelopes::show(ui, track, infos, &|i| knobs.value(i), size, actions);
        }
        Display::SketchFilter => {
            let value = |index: usize| knobs.value(index);
            super::sketch_filter::show(ui, controller, track, infos, &value, voices, size, actions);
        }
        Display::Rompler => {
            super::synth_hero::rompler(
                ui,
                controller,
                track,
                infos,
                &|index| knobs.value(index),
                actions,
            );
        }
    }
}

/// Show the output levels of the 8 FM6 operators as `Bar` knobs in one row.
fn fm_levels<L, A>(
    ui: &mut Ui,
    infos: &[ParamInfo],
    knobs: &Knobs<'_, L, A>,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let bars = knobs.styled(
        sounder_ui::knob::KnobStyle::Bar,
        super::synth_skin::LEVEL_DENSITY,
    );
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (n, name) in FM_LEVELS.iter().enumerate() {
            let Some(index) = infos.iter().position(|info| info.name == *name) else {
                continue;
            };
            bars.control_labeled(ui, index, &format!("Op {}", n + 1), actions);
        }
    });
}

/// The number of frames that the 3D view of a plugin table shows.
const TABLE_SLICES: usize = 24;

/// The height of the 3D view of a plugin table in points.
const TABLE_HEIGHT: f32 = 50.0;

/// The smallest width of the 3D view of a plugin table in points.
const TABLE_WIDTH: f32 = 220.0;

/// The table of a plugin table display: the table step, the position
/// parameter and its value.
struct TablePlace {
    step: f32,
    position: usize,
    value: f32,
}

/// Show the wavetable of the plugin of `track` in `width`: the buttons of
/// the user table (oscillator 1 of [`Controller::waves`]), the 3D view of
/// the table and its name. A drag on the view changes the position.
fn table_display(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    width: f32,
    place: &TablePlace,
    actions: &mut Vec<Action>,
) {
    let waves = controller
        .waves(crate::controller::mods::ModOwner::Track(track))
        .ok();
    let user = waves.as_deref().and_then(|w| w.tables[0].clone());
    user_table_buttons(ui, controller, track, user.is_some(), actions);
    let builtin = sounder_dsp::wavetable::tables().get(place.step.round().max(0.0) as usize);
    let key = super::wave_editor::view_key([place.step, 0.0], user.as_ref());
    let slices = || {
        (0..TABLE_SLICES)
            .map(|n| {
                let position = n as f32 / (TABLE_SLICES - 1) as f32;
                (0..DISPLAY_POINTS / 2)
                    .map(|i| {
                        let phase = i as f32 / (DISPLAY_POINTS / 2) as f32;
                        match (builtin, &user) {
                            (Some(table), _) => table.sample(phase, position, 0.0),
                            (None, Some(table)) => raw_sample(table, phase, position),
                            (None, None) => 0.0,
                        }
                    })
                    .collect()
            })
            .collect()
    };
    // The view is as wide as the buttons above it.
    let width = width.max(TABLE_WIDTH);
    let size = vec2(width, TABLE_HEIGHT);
    let response = super::wave_editor::table_view(
        ui,
        size,
        Id::unique(("plugin table view", track.0)),
        key,
        &slices,
        Some(place.value),
        &[],
    )
    .interact(Sense::drag())
    .hint("The frames of the table, the first in front. The bright line is the position now. Drag left or right: the position. The table step \"User\" plays the user table that the text names.");
    let name = match (builtin, &user) {
        (Some(_), _) => sounder_supernova::table::TABLE_NAMES
            .get(place.step.round().max(0.0) as usize)
            .copied()
            .unwrap_or_default()
            .to_owned(),
        (None, Some(table)) => format!("{} · {} frames", table.name, table.frame_count()),
        (None, None) => "User: no table".to_owned(),
    };
    ui.painter_at(response.rect).text(
        response.rect.left_top() + vec2(3.0, 1.0),
        egui::Align2::LEFT_TOP,
        name,
        super::small_font(ui.style()),
        ui.visuals().text_color(),
    );
    let delta = response.drag_delta().x / width;
    if response.dragged() && delta != 0.0 {
        let value = (place.value + delta).clamp(0.0, 1.0);
        actions.push(Action::InstrumentParam(track, place.position, value));
    }
}

/// Show the buttons of the user table of the plugin of `track`: import,
/// make from a clip, factory tables, edit and remove (`has_table`).
fn user_table_buttons(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    has_table: bool,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        if ui
            .small_button("Import…")
            .hint("Import a WAV wavetable as the user table: frames of 256 to 4096 samples (also with the clm chunk of Serum), one cycle, or a sample cut into 64 frames at its pitch")
            .clicked()
        {
            actions.push(Action::OpenWavetableDialog(track, 0));
        }
        ui.menu_button(RichText::new("Clip").small(), |ui| {
            let clips = controller.audio_clips();
            if clips.is_empty() {
                ui.label("The project has no audio clips");
            }
            for (clip, clip_track, name) in clips {
                if ui.button(format!("{name} (track {clip_track})")).clicked() {
                    actions.push(Action::WavetableFromClip(track, 0, clip));
                    ui.close();
                }
            }
        })
        .response
        .hint("Make the user table from an audio clip of the project: 64 frames cut at its pitch");
        super::wave_editor::factory_menu(ui, track, 0, actions);
        if ui
            .small_button("Edit…")
            .hint("Open the wavetable editor for the user table")
            .clicked()
        {
            actions.push(Action::OpenWaveEditor(track, 0));
        }
        if has_table && ui.small_button("✕").hint("Remove the user table").clicked() {
            actions.push(Action::ClearWavetable(track, 0));
        }
    });
}

/// Give the value of the frames of `table` at `phase` and `position` (the
/// nearest frame, a linear read in it), for a picture.
fn raw_sample(table: &sounder_core::wave::TableData, phase: f32, position: f32) -> f32 {
    let last = table.frame_count().saturating_sub(1);
    let frame = table.frame((position.clamp(0.0, 1.0) * last as f32).round() as usize);
    let x = phase.clamp(0.0, 1.0) * frame.len() as f32;
    let index = (x as usize).min(frame.len() - 1);
    let t = x - index as f32;
    frame[index] + (frame[(index + 1) % frame.len()] - frame[index]) * t
}

/// Show the wave display of a plugin with its hint.
fn wave_display(ui: &mut Ui, size: egui::Vec2, samples: &[f32], live: &[f32]) {
    wave(ui, size, samples, live).hint(
        "One cycle of the wave. The thin line behind it: the output of the synth while it sounds.",
    );
}

/// Give the indices of the four parameter `names`, or `None` if one is missing.
fn find_all(names: [&str; 4], find: impl Fn(&str) -> Option<usize>) -> Option<[usize; 4]> {
    let [a, d, s, r] = names.map(find);
    Some([a?, d?, s?, r?])
}

/// Give the filter output for a filter type name: low, band, high or notch.
fn filter_tap(name: &str) -> SvfTap {
    let name = name.to_lowercase();
    if name.contains("high") {
        SvfTap::High
    } else if name.contains("band") {
        SvfTap::Band
    } else if name.contains("notch") {
        SvfTap::Notch
    } else {
        SvfTap::Low
    }
}

/// The phase offsets of the six side saws of the supersaw picture: the saws
/// of a supersaw drift apart, so one cycle shows a ramp with small steps.
const SUPERSAW_PHASES: [f32; 6] = [0.13, 0.29, 0.41, 0.58, 0.72, 0.86];

/// Give the value (-1 to 1) at `phase` (0 to 1) of a wave from its name
/// (lower case): saw, supersaw, square or pulse (with the pulse `width` from
/// 0 to 1), triangle, sine or noise. Other names give a saw.
pub fn named_wave(name: &str, width: f32, phase: f32) -> f32 {
    let t = phase.rem_euclid(1.0);
    let saw = |t: f32| 1.0 - 2.0 * t.rem_euclid(1.0);
    if name.contains("supersaw") {
        let sides: f32 = SUPERSAW_PHASES.iter().map(|o| saw(t + o)).sum();
        0.7 * saw(t) + 0.3 * sides / SUPERSAW_PHASES.len() as f32
    } else if name.contains("noise") {
        // A fixed random line: the picture does not flicker.
        let n = (t * 64.0) as u32;
        let hashed = n.wrapping_mul(2_654_435_761).rotate_left(13) ^ 0x9e37_79b9;
        (hashed >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    } else if name.contains("square") || name.contains("pulse") {
        let width = if name.contains("pulse") {
            width.clamp(0.05, 0.95)
        } else {
            0.5
        };
        if t < width { 1.0 } else { -1.0 }
    } else if name.contains("tri") {
        1.0 - 4.0 * (t - 0.5).abs()
    } else if name.contains("sine") {
        (t * std::f32::consts::TAU).sin()
    } else {
        saw(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(on: f32, off: Option<f32>) -> VoiceTime {
        VoiceTime { pitch: 60, on, off }
    }

    #[test]
    fn a_voice_walks_through_the_envelope_segments() {
        let times = [0.1, 0.2, 0.5];
        assert_eq!(envelope_place(times, note(0.05, None)), Some((0, 0.5)));
        let (segment, part) = envelope_place(times, note(0.2, None)).unwrap();
        assert_eq!(segment, 1);
        assert!((part - 0.5).abs() < 1e-5);
        assert_eq!(envelope_place(times, note(5.0, None)), Some((2, 1.0)));
        assert_eq!(envelope_place(times, note(5.0, Some(0.25))), Some((3, 0.5)));
        // After the release the voice is silent: no dot.
        assert_eq!(envelope_place(times, note(5.0, Some(0.6))), None);
    }

    #[test]
    fn the_newest_voice_gives_the_envelope_level() {
        let voices = Voices {
            notes: vec![note(5.0, Some(0.25)), note(0.05, None)],
            time: 0.0,
            playing: false,
            tempo: 120.0,
        };
        let level = voices.newest_level([0.1, 0.2, 0.5], 0.6).unwrap();
        assert!((level - 0.5).abs() < 1e-5);
        assert_eq!(voices.envelope_places([0.1, 0.2, 0.5]).len(), 2);
        // A free LFO has one dot while a note is held, a retriggered LFO one for each held note.
        assert_eq!(voices.lfo_phases(2.0, false).len(), 1);
        assert_eq!(voices.lfo_phases(2.0, true), vec![0.1]);
        let quiet = Voices {
            notes: Vec::new(),
            time: 0.0,
            playing: false,
            tempo: 120.0,
        };
        assert!(quiet.lfo_phases(2.0, false).is_empty());
        assert!(quiet.newest_level([0.1, 0.2, 0.5], 0.6).is_none());
    }

    #[test]
    fn named_waves_have_their_shapes() {
        assert_eq!(named_wave("saw", 0.5, 0.0), 1.0);
        assert_eq!(named_wave("square", 0.1, 0.4), 1.0);
        assert_eq!(named_wave("pulse", 0.1, 0.4), -1.0);
        assert!((named_wave("triangle", 0.5, 0.5) - 1.0).abs() < 1e-6);
        assert!((named_wave("sine", 0.5, 0.25) - 1.0).abs() < 1e-6);
        let noise = named_wave("noise", 0.5, 0.3);
        assert!((-1.0..=1.0).contains(&noise));
        // The supersaw is a ramp with the steps of its side saws.
        let cycle: Vec<f32> = (0..128)
            .map(|n| named_wave("supersaw", 0.5, n as f32 / 128.0))
            .collect();
        let steps = cycle.windows(2).filter(|w| w[1] - w[0] > 0.05).count();
        assert_eq!(steps, 6);
        assert!(cycle[0] > 0.5 && cycle[120] < -0.5);
        assert_eq!(filter_tap("High pass"), SvfTap::High);
        assert_eq!(filter_tap("Low pass 24"), SvfTap::Low);
        assert_eq!(lfo_shape("saw down"), LfoShape::SawDown);
        assert_eq!(common_words(&["Filter attack", "Filter decay"]), "Filter");
        assert_eq!(common_words(&["Op 1 rate 1", "Op 1 level 1"]), "Op 1");
        assert_eq!(common_words(&["Amp attack", "Volume"]), "");
        assert_eq!(common_words(&["Cutoff"]), "");
        assert_eq!(lfo_shape("Wobble"), LfoShape::Sine);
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

    /// M-5: the way to a knob opens its page, and selects its operator in FM6.
    /// The page that shows the knob already stays.
    #[test]
    fn the_page_of_a_knob_opens_with_its_operator() {
        use super::super::{synth_hero, synth_layouts};
        let layout = synth_layouts::plugin_layout(sounder_fm6::ID).unwrap();
        let infos: Vec<ParamInfo> = sounder_fm6::PARAMS
            .iter()
            .map(|p| ParamInfo::linear(p.name, 0.0, 1.0, 0.0, sounder_dsp::param::Unit::None))
            .collect();
        let track = TrackId(1);
        let ctx = egui::Context::default();
        let index = infos
            .iter()
            .position(|info| info.name.starts_with("Op 5 "))
            .unwrap();
        let page = param_page(&ctx, track, layout, &infos, 0, index);
        let op = synth_hero::operator(&ctx, track);
        let blocks = layout.pages[page].blocks.iter();
        assert_eq!(op, 5);
        assert!(
            blocks
                .flat_map(|block| block_params_of(block, &infos, op))
                .any(|i| i == index)
        );
        assert_eq!(param_page(&ctx, track, layout, &infos, page, index), page);
    }
}
