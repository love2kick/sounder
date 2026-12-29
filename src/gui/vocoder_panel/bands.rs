//! The picture of the bands over the frequency: the level of the modulator and of the output in
//! each band, the gains that the user draws, and the handles.

use eframe::egui::{
    self, CursorIcon, Id, Painter, PointerButton, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2,
    pos2, vec2,
};
use sounder_dsp::effects::vocoder::{
    CONSONANT_FREQ, CONSONANTS, FORMANT, GATE, GATE_OFF_DB, HIGH, LOW, MAX_GAIN_DB, SILENT_DB,
    WIDTH,
};
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot};
use sounder_ui::handle::{self, GRIP};
use sounder_ui::wheel;

use super::Panel;
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Drag, LfoHandle, at_bottom};
use crate::gui::picture::{self, Spot};
use crate::gui::small_mono;
use crate::gui::theme::Palette;

/// The row of the handles at the top and at the bottom of the picture in points.
const ROW: f32 = GRIP.y + 3.0;

/// The change of the width for each point of a wheel turn.
const WIDTH_PER_POINT: f32 = 0.002;

/// The levels in dB with a line and a number.
const GRID_DB: [f32; 4] = [0.0, -12.0, -24.0, -36.0];

/// Give the range of the whole picture in dB: the gains have the room between the two rows.
fn range_db(height: f32) -> (f32, f32) {
    let row = ROW * (MAX_GAIN_DB - SILENT_DB) / (height - 2.0 * ROW).max(1.0);
    (MAX_GAIN_DB + row, SILENT_DB - row)
}

/// Give the range of the bands in the picture without the rows of the handles.
fn room(axes: &FrequencyAxes) -> Rect {
    axes.rect.shrink2(vec2(0.0, ROW))
}

/// Give the place of a level in dB: the range goes from [`GATE_OFF_DB`] to 0 dB.
fn level_y(room: Rect, db: f32) -> f32 {
    room.top() + room.height() * (db / GATE_OFF_DB).clamp(0.0, 1.0)
}

/// Give the value from 0 to 1 at a height.
fn part_at(room: Rect, y: f32) -> f32 {
    ((room.bottom() - y) / room.height()).clamp(0.0, 1.0)
}

impl Panel<'_> {
    /// Show the bands with their gains and the handles.
    pub(super) fn bands_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let plot = FrequencyPlot {
            sense: Sense::click_and_drag(),
            labels: Some(small_mono(ui.style())),
            levels: &GRID_DB,
            foot: ROW,
            ..FrequencyPlot::new(size, range_db(size.y))
        };
        // The plot has no curve: its line is over the picture.
        let (response, axes) = plot.show(ui, |_| 1_000.0);
        response.widget_info(|| {
            let text = "Vocoder bands picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        self.turn_width(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        let room = room(&axes);
        if ui.is_rect_visible(axes.rect) {
            self.paint(ui, &axes, room);
        }
        self.draw_gains(ui, &response, &axes, actions);
        let response = response.on_hover_cursor(CursorIcon::Crosshair);
        response.hint(
            "Filled bars: the level of the modulator in each band. Short lines: the level of the \
             output. Strong lines: the gain of each band. The lowest gain is silence.\nDrag over \
             the bands to draw the gains. Double-click a band: 0 dB. Handles: L lowest band, H \
             highest band, F formant, C consonants, G gate. Shift: fine steps. Wheel: width. \
             Right-click for the menu.",
        );
        self.handles(ui, &axes, room, actions);
    }

    fn turn_width(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let points = wheel::turn_points(ui, response, self.parts.part_id("wheel"));
        let value = self.parts.values[WIDTH] + points * WIDTH_PER_POINT;
        actions.extend(self.parts.roll_to(ui, WIDTH, value));
    }

    /// Give half of the width of a band in the picture.
    fn half_width(&self, axes: &FrequencyAxes) -> f32 {
        let bands = &self.bands;
        (axes.x(bands.high) - axes.x(bands.low)) / (bands.count - 1) as f32 / 2.0
    }

    fn paint(&self, ui: &Ui, axes: &FrequencyAxes, room: Rect) {
        let painter = ui.painter_at(axes.rect);
        let visuals = ui.visuals();
        let accent = visuals.selection.stroke.color;
        let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        for hz in [self.bands.low, self.bands.high] {
            painter.vline(axes.x(hz), axes.rect.y_range(), line);
        }
        let half = self.half_width(axes);
        let bar = (half - 1.0).max(1.0);
        if let Some(now) = &self.now {
            for (n, level) in now.bank.modulator[..self.bands.count].iter().enumerate() {
                let x = axes.x(self.bands.hz(n));
                let top = level_y(room, level.db());
                let filled = Rect::from_min_max(pos2(x - bar, top), pos2(x + bar, room.bottom()));
                painter.rect_filled(filled, 0.0, accent.gamma_multiply(0.35));
            }
            self.paint_output(ui, &painter, axes, room, bar);
            // The level of the whole modulator next to the handle of the gate.
            let top = level_y(room, now.modulator);
            let right = axes.rect.right();
            let from = pos2(right - picture::BAR, top);
            let level = Rect::from_min_max(from, pos2(right, room.bottom()));
            painter.rect_filled(level, 0.0, accent);
        }
        let edge = Palette::of_ui(ui).line_width.max(1.0) + 1.0;
        let gain = Stroke::new(edge, visuals.strong_text_color());
        for (n, db) in self.bands.gains_db()[..self.bands.count].iter().enumerate() {
            let x = axes.x(self.bands.hz(n));
            painter.hline(x - bar..=x + bar, axes.y(*db), gain);
        }
        let middle = self.bands.middle();
        let range = [middle, middle * self.bands.shift];
        picture::paint_range(ui, axes, GRIP.y, range, accent);
    }

    /// Paint the level of the output of each band at the frequency of its carrier band.
    fn paint_output(
        &self,
        ui: &Ui,
        painter: &Painter,
        axes: &FrequencyAxes,
        room: Rect,
        half: f32,
    ) {
        let Some(now) = &self.now else {
            return;
        };
        let stroke = Stroke::new(2.0, Palette::of_ui(ui).warning);
        for (n, level) in now.bank.output[..self.bands.count].iter().enumerate() {
            let hz = self.bands.hz(n) * self.bands.shift;
            if level.db() > GATE_OFF_DB && (20.0..20_000.0).contains(&hz) {
                let x = axes.x(hz);
                let half = half * 0.6;
                painter.hline(x - half..=x + half, level_y(room, level.db()), stroke);
            }
        }
    }

    fn drawn_id(&self) -> Id {
        self.parts.part_id("drawn")
    }

    /// Take a drag over the bands: each band under the way of the pointer gets the gain there.
    fn draw_gains(
        &self,
        ui: &Ui,
        response: &Response,
        axes: &FrequencyAxes,
        actions: &mut Vec<Action>,
    ) {
        let bands = &self.bands;
        let pointer = response.interact_pointer_pos().or(response.hover_pos());
        let Some(pointer) = pointer else {
            return;
        };
        if response.double_clicked() {
            let changes: Vec<_> = bands.set(bands.at(axes.hz(pointer.x)), 0.0).collect();
            if !changes.is_empty() {
                actions.push(DeviceAction::Edit(self.parts.id, "Reset band gain", changes).into());
            }
            return;
        }
        let mut shown = None;
        if response.dragged_by(PointerButton::Primary) {
            let start = ui.input(|input| input.pointer.press_origin());
            let start = start.unwrap_or(pointer);
            if let Some(place) = handle::drag_place(ui, response, start) {
                // The pointer selects the band. Shift makes only the gain fine.
                let to = pos2(pointer.x, place.y);
                let last = ui.data(|data| data.get_temp::<Pos2>(self.drawn_id()));
                let from = (last.filter(|_| !response.drag_started())).unwrap_or(start);
                ui.data_mut(|data| data.insert_temp(self.drawn_id(), to));
                let changes = self.drawn(axes, from, to);
                if !changes.is_empty() {
                    let action =
                        Action::Device(DeviceAction::Draw(self.parts.id, "Band gains", changes));
                    actions.push(action);
                }
            }
            shown = Some(pointer);
        } else if response.hovered() {
            shown = Some(pointer);
        }
        if let Some(at) = shown {
            let n = bands.at(axes.hz(at.x));
            let grip = Rect::from_center_size(pos2(at.x, at.y), GRIP);
            picture::tag(ui, axes.rect, grip, self.band_text(n));
        }
    }

    /// Give the changes of a stroke from one place to the next one. A fast pointer does not leave
    /// a band out.
    fn drawn(&self, axes: &FrequencyAxes, from: Pos2, to: Pos2) -> Vec<(usize, f32)> {
        let bands = &self.bands;
        let [first, last] = [from, to].map(|at| bands.at(axes.hz(at.x)));
        let gain = |y: f32| {
            let db = axes.db(y).clamp(SILENT_DB, MAX_GAIN_DB);
            (db * 10.0).round() / 10.0
        };
        (first.min(last)..=first.max(last))
            .flat_map(|n| {
                let y = if n == last || from.x == to.x {
                    to.y
                } else {
                    let part = (axes.x(bands.hz(n)) - from.x) / (to.x - from.x);
                    from.y + (to.y - from.y) * part.clamp(0.0, 1.0)
                };
                bands.set(n, gain(y))
            })
            .collect()
    }

    /// Tell the frequency and the gain of a band.
    fn band_text(&self, n: usize) -> String {
        let hz = self.parts.infos[LOW].format(self.bands.hz(n));
        let db = self.bands.gains_db()[n];
        if db <= SILENT_DB {
            format!("Band {} · {hz} · silent", n + 1)
        } else {
            format!("Band {} · {hz} · {db:+.1} dB", n + 1)
        }
    }

    fn handles(&self, ui: &Ui, axes: &FrequencyAxes, room: Rect, actions: &mut Vec<Action>) {
        let (rect, values) = (axes.rect, &self.parts.values);
        let top = rect.top() + GRIP.y / 2.0;
        let middle = self.bands.middle();
        let hz = |x: f32| axes.hz(x);
        let formant = |x: f32| 12.0 * (axes.hz(x) / middle).log2();
        let gate = |y: f32| GATE_OFF_DB * (y - room.top()) / room.height();
        let list = [
            LfoHandle {
                name: "Vocoder low handle",
                text: "L",
                index: LOW,
                at: pos2(axes.x(values[LOW]), top),
                is_off: false,
                help: "the frequency of the lowest band",
                drag: Drag::Along(&hz),
            },
            LfoHandle {
                name: "Vocoder high handle",
                text: "H",
                index: HIGH,
                at: pos2(axes.x(values[HIGH]), top),
                is_off: false,
                help: "the frequency of the highest band",
                drag: Drag::Along(&hz),
            },
            LfoHandle {
                name: "Vocoder formant handle",
                text: "F",
                index: FORMANT,
                at: at_bottom(rect, axes.x(middle * self.bands.shift)),
                is_off: false,
                help: "moves the bands of the carrier up (a smaller voice) or down (a larger voice)",
                drag: Drag::Along(&formant),
            },
            LfoHandle {
                name: "Vocoder gate handle",
                text: "G",
                index: GATE,
                at: pos2(
                    rect.right() - picture::BAR - GRIP.x / 2.0,
                    level_y(room, values[GATE]),
                ),
                is_off: values[GATE] <= GATE_OFF_DB,
                help: "a modulator under this level does not open the bands. The bar at the right \
                       edge is its level. The lowest value is off",
                drag: Drag::Up(&gate),
            },
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, &self.parts, rect, &list, actions, menu);
        self.consonant_handle(ui, axes, room, actions);
    }

    /// Show the handle "C": the frequency and the level of the consonants.
    fn consonant_handle(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        room: Rect,
        actions: &mut Vec<Action>,
    ) {
        let parts = &self.parts;
        let values = (parts.values[CONSONANT_FREQ], parts.values[CONSONANTS]);
        let at = pos2(axes.x(values.0), room.bottom() - room.height() * values.1);
        let is_off = values.1 == 0.0;
        let spot = Spot {
            name: "Vocoder consonants handle",
            text: "C",
            at,
            index: CONSONANTS,
            is_off,
            cursor: CursorIcon::Move,
        };
        let both = [CONSONANT_FREQ, CONSONANTS];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let shown = parts.handle_of(ui, axes.rect, &spot, (at, &both), actions, menu);
        if let Some(place) = shown.place {
            let hz = parts.settle(ui, CONSONANT_FREQ, axes.hz(place.x));
            let part = parts.settle(ui, CONSONANTS, part_at(room, place.y));
            // Both values in each step: the drag is one undo step.
            let changes = vec![(CONSONANT_FREQ, hz), (CONSONANTS, part)];
            actions.push(DeviceAction::Params(parts.id, changes).into());
        }
        if let Some(now) = self.now.filter(|now| now.bank.consonant > 0.05) {
            // The box has a frame while a consonant sounds.
            let color = Palette::of_ui(ui)
                .warning
                .gamma_multiply(now.bank.consonant);
            let frame = shown.grip.expand(2.0);
            let stroke = Stroke::new(2.0, color);
            let painter = ui.painter_at(axes.rect);
            painter.rect_stroke(frame, 2.0, stroke, egui::StrokeKind::Inside);
        }
        let text = format!(
            "{} · {}",
            parts.text(CONSONANTS),
            parts.text(CONSONANT_FREQ)
        );
        if shown.hot {
            picture::tag(ui, axes.rect, shown.grip, format!("Consonants {text}"));
        }
        shown.response.hint_with(|| {
            format!(
                "Consonants: {text}\nDrag up for louder s, t and f, left and right for the \
                 frequency over which a sound is a consonant. Shift: fine steps. Double-click: \
                 the default values."
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gains_have_the_room_between_the_rows() {
        for height in [80.0, 170.0, 400.0] {
            let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(500.0, height));
            let (top_db, bottom_db) = range_db(height);
            let axes = FrequencyAxes {
                rect,
                top_db,
                bottom_db,
            };
            let room = room(&axes);
            assert!((axes.y(MAX_GAIN_DB) - room.top()).abs() < 0.01);
            assert!((axes.y(SILENT_DB) - room.bottom()).abs() < 0.01);
            assert_eq!(level_y(room, 0.0), room.top());
            assert_eq!(level_y(room, -120.0), room.bottom());
            assert_eq!(part_at(room, room.bottom()), 0.0);
        }
    }
}
