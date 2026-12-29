//! The display of a block: the picture of each kind of [`Display`] from the parameters of the synth.

use eframe::egui::{Id, Ui, Vec2, vec2};
use sounder_dsp::filter::{FILTER_TYPES, FilterKind, StackedSvf, SvfTap, kind};
use sounder_dsp::lfo::Lfo;
use sounder_ui::knob::KnobStyle;

use super::lfos::lfo_settings;
use super::table::{TablePlace, table_display};
use crate::controller::LearnTarget;
use crate::gui::actions::{Action, InstrumentAction};
use crate::gui::info::Hint;
use crate::gui::mdrc_panel::MdrcPanel;
use crate::gui::params::Knobs;
use crate::gui::synth_displays::{
    DISPLAY_POINTS, FILTER_SIZE, FilterView, envelope, filter, lfo, live_cycle, named_wave, wave,
};
use crate::gui::synth_layouts::{Block, Display, FilterNames, LfoNames, UnisonNames};
use crate::gui::synth_view::SynthView;
use crate::gui::{fm_envelopes, fm_routing, sketch_filter, step_sequencer, synth_hero, synth_skin};

/// The display of `block` in `size` (a filter display is higher).
pub(super) struct BlockDisplay<'a, 'k, L, A> {
    pub(super) synth: SynthView<'a>,
    pub(super) knobs: &'a Knobs<'k, L, A>,
    pub(super) block: &'a Block,
    pub(super) size: Vec2,
}

impl<L, A> BlockDisplay<'_, '_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the display.
    pub(super) fn show(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let synth = &self.synth;
        match &self.block.display {
            Display::None => {}
            Display::Wave { wave, width } => self.wave(ui, wave, *width),
            Display::Mix { levels, width } => self.mix(ui, levels, *width),
            Display::Envelope(stages) => {
                if let Some(stages) = synth.find_all(*stages) {
                    envelope(ui, self.knobs, self.size, stages, synth.voices, actions);
                }
            }
            Display::Lfo(names) => self.lfo(ui, names),
            Display::Filter(names) => self.filter(ui, names, actions),
            Display::Table { table, position } => self.table(ui, [table, position], actions),
            Display::FmRouting => {
                fm_routing::show(ui, synth, actions);
                self.fm_levels(ui, actions);
            }
            Display::Sequencer => {
                step_sequencer::show(ui, synth.controller, synth.track, actions);
            }
            Display::Unison(names) => self.unison(ui, names, actions),
            Display::FmOperator => synth_hero::operator_header(ui, synth),
            Display::FmEnvelopes => {
                fm_envelopes::show(ui, synth, self.size, actions);
            }
            Display::SketchFilter => sketch_filter::show(ui, synth, self.size, actions),
            Display::Rompler => synth_hero::rompler(ui, synth, actions),
            Display::Mdrc(page) => MdrcPanel::show(ui, *synth, self.knobs, *page, actions),
        }
    }

    /// Show one cycle of the wave with the name `wave`.
    fn wave(&self, ui: &mut Ui, wave: &str, width: Option<&str>) {
        let Some(wave) = self.synth.find(wave) else {
            return;
        };
        let name = self.synth.step_name(wave).to_lowercase();
        let pulse = self.pulse(width);
        let samples: Vec<f32> = (0..DISPLAY_POINTS)
            .map(|n| named_wave(&name, pulse, n as f32 / DISPLAY_POINTS as f32))
            .collect();
        self.cycle(ui, &samples);
    }

    /// Show one cycle of the sum of the sources with their `levels`: the
    /// parameter of the level and the name of the wave.
    fn mix(&self, ui: &mut Ui, levels: &[(&str, &str)], width: Option<&str>) {
        let synth = &self.synth;
        let pulse = self.pulse(width);
        let sources: Vec<(f32, &str)> = levels
            .iter()
            .filter_map(|(level, name)| Some((synth.value(synth.find(level)?), *name)))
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
        self.cycle(ui, &samples);
    }

    /// Give the pulse width from the parameter `width` (a half without it).
    fn pulse(&self, width: Option<&str>) -> f32 {
        let index = width.and_then(|name| self.synth.find(name));
        index.map_or(0.5, |index| self.synth.normalized(index))
    }

    /// Show the cycle `samples` with the live output behind it.
    fn cycle(&self, ui: &mut Ui, samples: &[f32]) {
        let live = live_cycle(self.synth.controller, self.synth.track);
        wave(ui, self.size, samples, &live).hint(
            "One cycle of the wave. The thin line behind it: the output of the synth while it sounds.",
        );
    }

    /// Show the cycle of an LFO with its dots.
    fn lfo(&self, ui: &mut Ui, names: &LfoNames) {
        let synth = &self.synth;
        let tempo = synth.controller.settings().tempo;
        let (shape, hz) = lfo_settings(synth.infos, &|index| synth.value(index), tempo, names);
        let samples: Vec<f32> = (0..DISPLAY_POINTS)
            .map(|n| Lfo::new(0.0, 1).value_at(shape, n as f32 / DISPLAY_POINTS as f32))
            .collect();
        let phases = hz.map(|hz| synth.voices.lfo_phases(hz, false));
        lfo(ui, self.size, &samples, &phases.unwrap_or_default());
    }

    /// Show the filter curve with its handle, the curve that the envelope of
    /// the newest voice moves and the spectrum of the synth.
    fn filter(&self, ui: &mut Ui, names: &FilterNames, actions: &mut Vec<Action>) {
        let synth = &self.synth;
        let Some([cutoff, resonance]) = synth.find_all([names.cutoff, names.resonance]) else {
            return;
        };
        let (hz, res) = (synth.value(cutoff), synth.value(resonance));
        let shape = FilterShape::of(synth, names, res);
        let response = |f: f32| shape.response_db(f, hz);
        let moved = self.moved_cutoff(names, hz);
        let moved = moved.map(|hz| {
            let shape = &shape;
            move |f: f32| shape.response_db(f, hz)
        });
        let rate = shape.rate;
        let spectrum = synth.controller.instrument_spectrum(synth.track);
        let level = spectrum.map(|s| move |f: f32, w: f32| s.level_at(f, w, rate));
        let view = FilterView {
            response: &response,
            moved: moved.as_ref().map(|m| m as &dyn Fn(f32) -> f32),
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
        };
        let size = vec2(self.size.x.max(FILTER_SIZE[0] * 0.75), self.size.y * 1.5);
        let id = Id::unique(("synth plugin filter", synth.track.0, self.block.title));
        let (handle, moved) = filter(ui, id, size, &view, hz, res);
        synth.learn_menu(ui, &handle, &[cutoff, resonance], actions);
        if let Some((new_hz, new_res)) = moved {
            let values = vec![
                (cutoff, synth.settle(ui, cutoff, new_hz)),
                (resonance, synth.settle(ui, resonance, new_res)),
            ];
            actions.push(InstrumentAction::Params(synth.track, values).into());
        }
    }

    /// Give the cutoff that the filter envelope of the newest voice moves
    /// `hz` to now, or `None` without an envelope or a voice.
    fn moved_cutoff(&self, names: &FilterNames, hz: f32) -> Option<f32> {
        let synth = &self.synth;
        let (amount, stages) = names.envelope?;
        let amount = synth.value(synth.find(amount)?);
        let [a, d, s, r] = synth.find_all(stages)?.map(|index| synth.value(index));
        let level = synth.voices.newest_level([a, d, r], s)?;
        Some((hz * 2_f32.powf(amount * level)).clamp(20.0, 20_000.0))
    }

    /// Show the wavetable with the parameters `names`: the table and the position.
    fn table(&self, ui: &mut Ui, names: [&str; 2], actions: &mut Vec<Action>) {
        let synth = &self.synth;
        let Some([table, position]) = synth.find_all(names) else {
            return;
        };
        let place = TablePlace {
            step: synth.value(table),
            position,
            value: synth.value(position),
        };
        table_display(ui, synth, self.size.x, &place, actions);
    }

    /// Show the unison spread of Supernova.
    fn unison(&self, ui: &mut Ui, names: &UnisonNames, actions: &mut Vec<Action>) {
        let names = [
            names.wave,
            names.detune,
            names.mix,
            names.unison,
            names.spread,
        ];
        let Some([wave, detune, mix, unison, spread]) = self.synth.find_all(names) else {
            return;
        };
        let params = synth_hero::UnisonParams {
            wave,
            detune,
            mix,
            unison,
            spread,
        };
        synth_hero::unison(ui, &self.synth, self.size, &params, actions);
    }

    /// Show the output levels of the 8 FM6 operators as `Bar` knobs in one row.
    fn fm_levels(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let bars = self.knobs.styled(KnobStyle::Bar, synth_skin::LEVEL_DENSITY);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (n, name) in FM_LEVELS.iter().enumerate() {
                if let Some(index) = self.synth.find(name) {
                    bars.control_labeled(ui, index, &format!("Op {}", n + 1), actions);
                }
            }
        });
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

/// The filter of a block with all its values but the cutoff.
struct FilterShape {
    /// The type of the synth filters, or `None` for a plain low, band, high or notch filter.
    kind: Option<FilterKind>,
    tap: SvfTap,
    steep: bool,
    off: bool,
    resonance: f32,
    morph: f32,
    rate: f32,
}

impl FilterShape {
    /// Read the filter with the parameter `names` from `synth`.
    fn of(synth: &SynthView<'_>, names: &FilterNames, resonance: f32) -> Self {
        let kind_name = synth
            .find(names.kind)
            .map_or("", |index| synth.step_name(index));
        // A type of the synth filters (phase 106) with its morph ("Filter
        // 2 type" has "Filter 2 morph"), "Off" is flat.
        let step = FILTER_TYPES.iter().position(|name| *name == kind_name);
        let morph = synth.find(&names.kind.replace("type", "morph"));
        let slope = names.slope.and_then(|name| synth.find(name));
        Self {
            kind: step.map(FilterKind::from_step),
            tap: filter_tap(kind_name),
            steep: slope.is_some_and(|index| synth.step_name(index).contains("24")),
            off: kind_name == "Off",
            resonance,
            morph: morph.map_or(0.0, |index| synth.value(index)),
            rate: synth.controller.sample_rate().unwrap_or(48_000) as f32,
        }
    }

    /// Give the gain in dB at the frequency `f` with the cutoff `cut`.
    fn response_db(&self, f: f32, cut: f32) -> f32 {
        let (res, rate) = (self.resonance, self.rate);
        match self.kind {
            _ if self.off => 0.0,
            Some(kind) => kind::response_db(kind, f, cut, res, self.morph, &[], rate),
            None => StackedSvf::response_db(self.tap, self.steep, f, cut, res, rate),
        }
    }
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

#[cfg(test)]
mod tests;
