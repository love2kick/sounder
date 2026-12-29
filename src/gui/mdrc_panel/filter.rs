//! The filter: its curve with a handle, and the cutoff that sounds now.

use eframe::egui::{CursorIcon, Role, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, vec2};
use sounder_mdrc::{FilterPicture, index};
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot, MAX_HZ, MIN_HZ};

use super::{GAP, MdrcPanel, block, row, row_height, title};
use crate::controller::LearnTarget;
use crate::gui::actions::{Action, InstrumentAction};
use crate::gui::info::Hint;
use crate::gui::picture::{self, FilterSpot, Spot};

/// The levels in dB at the top and at the bottom of the curve.
const RANGE: (f32, f32) = (18.0, -42.0);

/// The highest value of the cutoff register.
const REGISTER: f32 = 2_047.0;

impl<L, A> MdrcPanel<'_, '_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the filter in a block of `size`.
    pub(super) fn filter(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let line = row_height(ui);
        let picture = size.y - line - self.room.knob().y - 2.0 * GAP;
        block(ui, size, |ui| {
            row(ui, line, |ui| {
                title(ui, self.room.wide(40.0), "Filter");
                let outputs = [
                    ("Low", "The low-pass output of the filter", index::LOW_PASS),
                    (
                        "Band",
                        "The band-pass output of the filter",
                        index::BAND_PASS,
                    ),
                    (
                        "High",
                        "The high-pass output of the filter",
                        index::HIGH_PASS,
                    ),
                ];
                for (text, hint, place) in outputs {
                    self.switch(ui, (self.room.wide(44.0), text, hint), place, actions);
                }
            });
            self.curve(ui, vec2(size.x, picture), actions);
            let knobs = [
                (index::CUTOFF, "Cutoff"),
                (index::RESONANCE, "Reso"),
                (index::KEY_TRACK, "Key"),
                (index::VELOCITY_CUTOFF, "Velocity"),
            ];
            self.knob_row(ui, &knobs, actions);
        });
    }

    /// Give the curve of the filter at `cutoff` Hz with `resonance`.
    fn response(&self, cutoff: f32, resonance: f32) -> FilterPicture {
        let outputs = [index::LOW_PASS, index::BAND_PASS, index::HIGH_PASS];
        let outputs = outputs.map(|index| self.is_on(index));
        FilterPicture::new(self.version(), cutoff, resonance, outputs)
    }

    /// Give the cutoff in Hz of the knobs.
    fn cutoff_hz(&self) -> f32 {
        let register = (self.synth.value(index::CUTOFF) * REGISTER).round() as u16;
        let character = self.synth.value(index::CHARACTER);
        self.version().cutoff_hz(register, character) as f32
    }

    /// Show the curve with its handle and the live cutoff.
    fn curve(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let synth = &self.synth;
        let (hz, resonance) = (self.cutoff_hz(), synth.value(index::RESONANCE));
        let rate = synth.controller.sample_rate().unwrap_or(48_000) as f32;
        let spectrum = synth.controller.instrument_spectrum(synth.track);
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let plot = FrequencyPlot {
            sense: Sense::hover(),
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
            ..FrequencyPlot::new(size, RANGE)
        };
        let curve = self.response(hz, resonance);
        let (response, axes) = plot.show(ui, |at| curve.db(at));
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, "Filter picture"));
        if !ui.is_rect_visible(axes.rect) {
            return;
        }
        response.hint(
            "The curve of the filter from 20 Hz to 20 kHz over the spectrum of the synth. The mark at \
             the top and the thin curve: the cutoff of the newest note now, with the cutoff table and \
             the modulation.",
        );
        if let Some(live) = &self.live {
            let now = live.cutoff.clamp(MIN_HZ, MAX_HZ);
            picture::paint_now(ui, &axes, [now; 2], hz, |cutoff, at| {
                self.response(cutoff, live.resonance).db(at)
            });
            mark(ui, &axes, now);
        }
        self.handle(ui, &axes, (hz, resonance), actions);
    }

    /// Show the handle for the cutoff (left and right) and the resonance (up and down).
    fn handle(&self, ui: &Ui, axes: &FrequencyAxes, values: (f32, f32), actions: &mut Vec<Action>) {
        let synth = &self.synth;
        let at = FilterSpot::place(axes, values);
        let spot = Spot {
            name: "Filter handle",
            text: "F",
            at,
            index: index::CUTOFF,
            is_off: false,
            cursor: CursorIcon::Move,
        };
        let id = self.part_id("filter handle");
        let shown = picture::handle(ui, axes.rect, id, &spot, at, || values.1);
        let both = [index::CUTOFF, index::RESONANCE];
        synth.learn_menu(ui, &shown.response, &both, actions);
        let mut set = |cutoff: f32, resonance: f32| {
            let values = vec![(both[0], cutoff), (both[1], resonance)];
            actions.push(InstrumentAction::Params(synth.track, values).into());
        };
        if shown.response.double_clicked() {
            set(synth.infos[both[0]].default, synth.infos[both[1]].default);
        } else if let Some(place) = shown.place {
            let (hz, resonance) = FilterSpot::values(axes, values, place);
            let cutoff = if hz == values.0 {
                synth.value(both[0])
            } else {
                let character = synth.value(index::CHARACTER);
                let register = self.version().cutoff_register(f64::from(hz), character);
                synth.settle(ui, both[0], f32::from(register) / REGISTER)
            };
            set(cutoff, synth.settle(ui, both[1], resonance));
        }
        if shown.hot {
            let text = format!("{} · {}", hz_text(values.0), synth.text(both[1]));
            picture::tag(ui, axes.rect, shown.grip, text);
        }
        shown.response.hint(
            "Drag left and right for the cutoff, up and down for the resonance.\n\
             Shift: fine steps. Double-click: the default values.",
        );
    }
}

/// Paint the mark of the live cutoff: a line with an arrow at the top.
fn mark(ui: &Ui, axes: &FrequencyAxes, hz: f32) {
    let (x, top) = (axes.x(hz), axes.rect.top());
    let color = ui.visuals().strong_text_color();
    let painter = ui.painter_at(axes.rect);
    let line = Stroke::new(1.0, color.gamma_multiply(0.5));
    painter.vline(x, axes.rect.y_range(), line);
    let at = |dx: f32, dy: f32| eframe::egui::pos2(x + dx, top + dy);
    let arrow = vec![at(-4.0, 0.0), at(4.0, 0.0), at(0.0, 6.0)];
    painter.add(Shape::convex_polygon(arrow, color, Stroke::NONE));
}

/// Give a frequency as a short text.
fn hz_text(hz: f32) -> String {
    if hz < 1_000.0 {
        format!("{hz:.0} Hz")
    } else {
        format!("{:.1} kHz", hz / 1_000.0)
    }
}
