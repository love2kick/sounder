//! The LFOs of a synth plugin itself: their settings and their values now.

use sounder_dsp::ParamInfo;
use sounder_dsp::lfo::{Lfo, LfoShape};

use crate::gui::synth_layouts::{Display, LfoNames, SynthLayout};
use crate::gui::synth_voices::Voices;

/// Give the shape and the rate in Hz of an LFO of a synth from the names of
/// its shape, rate and sync parameters. `value` gives the value of a parameter.
/// A rate in other units than Hz (the 0 to 99 of FM6) gives `None`.
pub(super) fn lfo_settings(
    infos: &[ParamInfo],
    value: &dyn Fn(usize) -> f32,
    tempo: f64,
    names: &LfoNames,
) -> (LfoShape, Option<f32>) {
    let find = |name: &str| infos.iter().position(|info| info.name == name);
    let shape = names.shape.and_then(find).map_or(LfoShape::Sine, |index| {
        let step = value(index).max(0.0).round() as usize;
        lfo_shape(infos[index].steps.get(step).copied().unwrap_or_default())
    });
    let beats = names
        .sync
        .and_then(find)
        .and_then(|index| sounder_dsp::lfo::sync_beats(value(index)));
    let hz = match beats {
        Some(beats) => Some((tempo / 60.0 / beats) as f32),
        None => find(names.rate)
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
    let (_, tempo) = voices.clock();
    let value = |index: usize| values.get(index).copied().unwrap_or(infos[index].default);
    layout
        .pages
        .iter()
        .flat_map(|page| page.blocks)
        .filter_map(|block| match &block.display {
            Display::Lfo(names) => Some(names),
            _ => None,
        })
        .map(|names| {
            let (shape, hz) = lfo_settings(infos, &value, tempo, names);
            let phase = voices.lfo_phases(hz?, false).first().copied()?;
            Some(Lfo::new(0.0, 1).value_at(shape, phase))
        })
        .collect()
}

/// Give the LFO shape of Sounder with the step name `name`, or a sine.
fn lfo_shape(name: &str) -> LfoShape {
    LfoShape::NAMES
        .iter()
        .position(|n| n.eq_ignore_ascii_case(name))
        .map_or(LfoShape::Sine, |step| LfoShape::from_step(step as f32))
}

#[cfg(test)]
mod tests;
