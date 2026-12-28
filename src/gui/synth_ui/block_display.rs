//! The display of a block: the picture of each kind of [`Display`] from the parameters of the synth.

use eframe::egui::{self, Id, Ui, vec2};
use sounder_dsp::ParamInfo;
use sounder_dsp::filter::{FILTER_TYPES, FilterKind, StackedSvf, SvfTap, kind};
use sounder_dsp::lfo::Lfo;
use sounder_engine::TrackId;

use super::lfos::lfo_settings;
use super::table::{TablePlace, table_display};
use crate::controller::{Controller, LearnTarget};
use crate::gui::actions::{Action, InstrumentAction};
use crate::gui::info::Hint;
use crate::gui::params::Knobs;
use crate::gui::synth_displays::{
    DISPLAY_POINTS, FILTER_SIZE, FilterView, envelope, filter, lfo, live_cycle, named_wave, wave,
};
use crate::gui::synth_layouts::{Block, Display};
use crate::gui::synth_voices::Voices;
use crate::gui::{fm_envelopes, fm_routing, sketch_filter, step_sequencer, synth_hero, synth_skin};

/// Show the display of `block` in `size` (a filter display is higher).
#[expect(
    clippy::too_many_arguments,
    reason = "a display reads the synth, its parameters, its knobs and its voices"
)]
pub(super) fn display<L, A>(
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
                actions.push(Action::Instrument(InstrumentAction::Params(
                    track,
                    vec![(cutoff, new_hz), (resonance, new_res)],
                )));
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
            fm_routing::show(ui, track, &|index| knobs.value(index), actions);
            fm_levels(ui, infos, knobs, actions);
        }
        Display::Sequencer => step_sequencer::show(ui, controller, track, actions),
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
            let params = synth_hero::UnisonParams {
                wave,
                detune,
                mix,
                unison,
                spread,
            };
            let value = |index: usize| knobs.value(index);
            let sounding = voices.newest().is_some();
            synth_hero::unison(ui, track, size, &params, infos, &value, sounding, actions);
        }
        Display::FmOperator => {
            synth_hero::operator_header(ui, track, infos, &|index| knobs.value(index));
        }
        Display::FmEnvelopes => {
            fm_envelopes::show(ui, track, infos, &|i| knobs.value(i), size, actions);
        }
        Display::SketchFilter => {
            let value = |index: usize| knobs.value(index);
            sketch_filter::show(ui, controller, track, infos, &value, voices, size, actions);
        }
        Display::Rompler => {
            synth_hero::rompler(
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
    let bars = knobs.styled(sounder_ui::knob::KnobStyle::Bar, synth_skin::LEVEL_DENSITY);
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
pub(super) fn filter_tap(name: &str) -> SvfTap {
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
