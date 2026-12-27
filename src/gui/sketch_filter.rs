//! The picture of the filter of Sketch (phase 186): the curve of the real
//! filter with a handle for the cutoff and the resonance, the spectrum of the
//! synth behind it, and the curve that the envelope of the newest voice moves now.

use std::sync::Arc;

use eframe::egui::{self, CursorIcon, Id, Sense, Ui, Vec2, pos2};
use egui::cache::{ComputerMut, FrameCache};
use sounder_dsp::ParamInfo;
use sounder_engine::TrackId;
use sounder_sketch::index::{ATTACK, CUTOFF, DECAY, ENV_AMOUNT, RELEASE, RESONANCE, SUSTAIN};
use sounder_sketch::response::response_db;
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot, MAX_HZ, MIN_HZ};

use super::actions::Action;
use super::info::Hint;
use super::picture::{self, Spot};
use super::synth_ui::{Voices, moved_curve};
use crate::controller::Controller;

/// The levels in dB at the top and at the bottom.
const RANGE: (f32, f32) = (30.0, -48.0);

/// The lowest and the highest place of the handle: parts of the height for the
/// resonance 0 and 1.
const SPAN: (f32, f32) = (0.12, 0.88);

/// The curve of the filter: the gain in dB in the middle of each pixel column.
type Curve = Arc<[f32]>;

/// The values of a curve: the bits of the cutoff, the resonance and the sample
/// rate, and the number of columns.
type Key = (u32, u32, u32, usize);

/// Calculates a curve. The cache calls it only for new values.
#[derive(Default)]
struct Curves;

impl ComputerMut<Key, Curve> for Curves {
    fn compute(&mut self, (cutoff, resonance, rate, columns): Key) -> Curve {
        let [cutoff, resonance, rate] = [cutoff, resonance, rate].map(f32::from_bits);
        let hz = |n: usize| MIN_HZ * (MAX_HZ / MIN_HZ).powf((n as f32 + 0.5) / columns as f32);
        (0..columns)
            .map(|n| response_db(hz(n), cutoff, resonance, rate))
            .collect()
    }
}

/// Give the column of `columns` with the frequency `hz`.
fn column(hz: f32, columns: usize) -> usize {
    let part = (hz / MIN_HZ).ln() / (MAX_HZ / MIN_HZ).ln();
    ((part * columns as f32) as usize).min(columns - 1)
}

/// Show the filter of the Sketch of `track` in `size`. `value` gives the value
/// of a parameter.
#[expect(
    clippy::too_many_arguments,
    reason = "the picture reads the synth, its parameters and its voices"
)]
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    infos: &[ParamInfo],
    value: &dyn Fn(usize) -> f32,
    voices: &Voices,
    size: Vec2,
    actions: &mut Vec<Action>,
) {
    let rate = controller.sample_rate().unwrap_or(48_000) as f32;
    let (cutoff, resonance) = (value(CUTOFF), value(RESONANCE));
    let columns = size.x.max(1.0) as usize;
    let key = (
        cutoff.to_bits(),
        resonance.to_bits(),
        rate.to_bits(),
        columns,
    );
    let curve = ui.memory_mut(|memory| {
        let cache = memory.caches.cache::<FrameCache<Curve, Curves>>();
        Arc::clone(cache.get(key))
    });
    let spectrum = controller.instrument_spectrum(track);
    let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
    let plot = FrequencyPlot {
        sense: Sense::hover(),
        spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
        ..FrequencyPlot::new(size, RANGE)
    };
    let (response, axes) = plot.show(ui, |hz| curve[column(hz, columns)]);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Filter picture"));
    if !ui.is_rect_visible(axes.rect) {
        return;
    }
    response.hint(
        "The curve of the low-pass filter from 20 Hz to 20 kHz over the spectrum of the synth. \
         Thin line: the filter that the envelope of the newest voice moves now.",
    );
    let times = [ATTACK, DECAY, RELEASE].map(value);
    if let Some(level) = voices.newest_level(times, value(SUSTAIN)) {
        let moved = (cutoff * (level * value(ENV_AMOUNT)).exp2()).clamp(MIN_HZ, MAX_HZ);
        moved_curve(ui, &axes, &|hz| response_db(hz, moved, resonance, rate));
    }
    handle(ui, &axes, track, infos, value, actions);
}

/// Show the handle for the cutoff (left and right) and the resonance (up and down).
fn handle(
    ui: &Ui,
    axes: &FrequencyAxes,
    track: TrackId,
    infos: &[ParamInfo],
    value: &dyn Fn(usize) -> f32,
    actions: &mut Vec<Action>,
) {
    let (cutoff, resonance, rect) = (value(CUTOFF), value(RESONANCE), axes.rect);
    let part = SPAN.0 + (SPAN.1 - SPAN.0) * resonance;
    let at = pos2(axes.x(cutoff), rect.bottom() - rect.height() * part);
    let spot = Spot {
        name: "Filter handle",
        text: "F",
        at,
        index: CUTOFF,
        is_off: false,
        cursor: CursorIcon::Move,
    };
    let id = Id::unique(("sketch filter handle", track.0));
    let shown = picture::handle(ui, rect, id, &spot, at, || resonance);
    let mut set = |cutoff: f32, resonance: f32| {
        let values = vec![(CUTOFF, cutoff), (RESONANCE, resonance)];
        actions.push(Action::InstrumentParams(track, values));
    };
    if shown.response.double_clicked() {
        set(infos[CUTOFF].default, infos[RESONANCE].default);
    } else if let Some(place) = shown.place {
        // A drag along one axis keeps the other value to the last digit.
        let new_cutoff = if (place.x - at.x).abs() < 0.01 {
            cutoff
        } else {
            axes.hz(place.x).clamp(infos[CUTOFF].min, infos[CUTOFF].max)
        };
        let new_resonance = if (place.y - at.y).abs() < 0.01 {
            resonance
        } else {
            let part = (rect.bottom() - place.y) / rect.height();
            ((part - SPAN.0) / (SPAN.1 - SPAN.0)).clamp(infos[RESONANCE].min, infos[RESONANCE].max)
        };
        set(new_cutoff, new_resonance);
    }
    if shown.hot {
        let text = |index: usize| infos[index].format(value(index));
        let text = format!("{} · {}", text(CUTOFF), text(RESONANCE));
        picture::tag(ui, rect, shown.grip, text);
    }
    shown.response.hint(
        "Drag left and right for the cutoff, up and down for the resonance.\n\
         Shift: fine steps. Double-click: the default values.",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_column_reads_its_own_gain() {
        let columns = 210;
        let key = (
            1_000_f32.to_bits(),
            0.8_f32.to_bits(),
            48_000_f32.to_bits(),
            columns,
        );
        let curve = Curves.compute(key);
        for n in 0..columns {
            let hz = MIN_HZ * (MAX_HZ / MIN_HZ).powf((n as f32 + 0.5) / columns as f32);
            assert_eq!(column(hz, columns), n);
            assert!((curve[n] - response_db(hz, 1_000.0, 0.8, 48_000.0)).abs() < 1e-3);
        }
        assert_eq!(column(MAX_HZ, columns), columns - 1);
    }
}
