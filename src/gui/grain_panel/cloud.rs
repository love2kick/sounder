//! The picture of the time and the pitch: a field for each repeat, and the grains that play.
//!
//! A grain is a lens with the form of its window: over its line for the left side, under it for the
//! right side. A dot goes through it, backward in a reversed grain.

use eframe::egui::{self, Align2, CursorIcon, Pos2, Rect, Stroke, Ui, Vec2, pos2};
use sounder_dsp::Grain;
use sounder_dsp::effects::grain_delay::{PITCH, RANDOM_PITCH, Repeat, SPRAY, SYNC, TIME};
use sounder_ui::graphs::{TimeAxes, fill_between};
use sounder_ui::handle::GRIP;

use super::Panel;
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::picture::{self, Spot};
use crate::gui::{small_mono, time_grid};

/// The pitch at the top of the picture in semitones: the highest pitch with the random part.
const TOP: f32 = 38.0;

/// The pitches with a line in semitones.
const LINES: [f32; 7] = [0.0, 12.0, 24.0, 36.0, -12.0, -24.0, -36.0];

/// The gain of the last repeat on the time axis (-48 dB).
const LAST: f32 = 0.004;

/// The least half of the height of a field in points.
const FIELD: f32 = 3.0;

/// The half of the height of a grain as a part of the picture.
const LENS: f32 = 0.055;

/// The parts of a lens.
const PIECES: usize = 12;

/// The radius of the dot in a grain in points.
const DOT: f32 = 2.0;

/// The time and the pitch as places.
#[derive(Clone, Copy)]
struct Field(TimeAxes);

impl Field {
    fn y(self, semitones: f32) -> f32 {
        let rect = self.0.rect;
        rect.center().y - semitones / TOP * rect.height() / 2.0
    }

    fn semitones(self, y: f32) -> f32 {
        let rect = self.0.rect;
        (rect.center().y - y) / (rect.height() / 2.0) * TOP
    }

    fn at(self, seconds: f32, semitones: f32) -> Pos2 {
        pos2(self.0.x(seconds), self.y(semitones))
    }

    /// Give the area of a repeat whose grains have the length `length` in seconds.
    fn area(self, repeat: &Repeat, length: f32) -> Rect {
        let half = repeat.scatter;
        let area = Rect::from_two_pos(
            self.at(repeat.seconds.0, repeat.semitones + half),
            self.at(repeat.seconds.1 + length, repeat.semitones - half),
        );
        area.expand2(egui::vec2(0.0, FIELD))
    }
}

impl Panel<'_> {
    /// Give the time axis in seconds: the time to the last loud repeat.
    fn span(&self, ui: &Ui) -> f32 {
        let last = (self.response.repeats())
            .filter(|repeat| repeat.gain > LAST)
            .last()
            .map_or(0.0, |repeat| repeat.seconds.1);
        let first = self.response.time + self.parts.values[SPRAY];
        let length = self.response.length();
        let span = 1.05 * (last + length);
        let span = span.min(8.0 * first + length).max(2.5 * first + length);
        time_grid::held_span(ui, self.parts.part_id("span"), span)
    }

    /// Show the repeats and the grains over the time and the pitch, with the handles "T" (time and
    /// pitch) and "S" (spray and random pitch).
    pub(super) fn time_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let seconds = self.span(ui);
        let bpm = self.is_synced().then_some(self.bpm);
        let (response, axes) = time_grid::show(ui, size, seconds, bpm);
        response.widget_info(|| {
            let text = "Grain time picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        let field = Field(axes);
        if ui.is_rect_visible(axes.rect) {
            self.paint_field(ui, field);
        }
        self.turn_feedback(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        let repeat = (response.hover_pos()).and_then(|at| self.repeat_at(field, at));
        response.hint_with(|| {
            repeat.unwrap_or_else(|| {
                "The grains over the time after the dry sound and the pitch in semitones. Fields: \
                 where the grains of each repeat start and end. Lenses: the grains that play now, \
                 up for the left side and down for the right side, with a dot at their \
                 place.\nWheel: feedback. Right-click for the menu."
                    .to_owned()
            })
        });
        self.spray_handle(ui, field, actions);
        self.time_handle(ui, field, actions);
    }

    /// Give the text of the repeat under the pointer.
    fn repeat_at(&self, field: Field, at: Pos2) -> Option<String> {
        let length = self.response.length();
        let mut repeats = self.response.repeats();
        let repeat = repeats.find(|repeat| field.area(repeat, length).contains(at))?;
        let (from, to) = repeat.seconds;
        let random = if repeat.scatter > 0.0 {
            format!(" ± {:.1}", repeat.scatter)
        } else {
            String::new()
        };
        Some(format!(
            "Repeat {}: grains from {from:.3} s to {to:.3} s, {:.0} ms long, {:+.1}{random} st, \
             {:.1} dB",
            repeat.number,
            length * 1_000.0,
            repeat.semitones,
            20.0 * repeat.gain.log10(),
        ))
    }

    /// Paint the lines of the pitches, the fields and the grains.
    fn paint_field(&self, ui: &Ui, field: Field) {
        let rect = field.0.rect;
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let accent = visuals.selection.stroke.color;
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        let ink = visuals.text_color().gamma_multiply(0.8);
        for semitones in LINES {
            let y = field.y(semitones);
            let color = if semitones == 0.0 {
                line
            } else {
                line.gamma_multiply(0.5)
            };
            painter.hline(rect.x_range(), y, Stroke::new(1.0, color));
            // Two numbers in a low picture have no room for the ones between them.
            if semitones.abs() == 24.0 || semitones == 0.0 {
                let at = pos2(rect.right() - 3.0, y);
                let text = format!("{semitones:+.0}");
                let text = if semitones == 0.0 { "0 st" } else { &text };
                painter.text(at, Align2::RIGHT_CENTER, text, small_mono(ui.style()), ink);
            }
        }
        let length = self.response.length();
        for repeat in self.response.repeats() {
            let level = (1.0 + repeat.gain.log10() / 3.0).clamp(0.0, 1.0);
            let color = accent.gamma_multiply(0.06 + 0.3 * level);
            painter.rect_filled(field.area(&repeat, length), 2.0, color);
        }
        for grain in self.grains() {
            let color = accent.gamma_multiply(0.25 + 0.65 * grain.level());
            let [above, below] = lens(field, &grain);
            fill_between(&painter, &above, &below, color);
            let place = if grain.is_reversed() {
                1.0 - grain.age
            } else {
                grain.age
            };
            let at = field.at(grain.delay + place * grain.length, grain.semitones());
            painter.circle_filled(at, DOT, visuals.strong_text_color());
        }
    }

    /// Show the handle at the first grains: left and right moves the time, up and down the pitch.
    fn time_handle(&self, ui: &Ui, field: Field, actions: &mut Vec<Action>) {
        let parts = &self.parts;
        let pitch = parts.values[PITCH];
        let at = field.at(self.response.time, pitch);
        let spot = Spot {
            name: "Time handle",
            text: "T",
            at,
            index: TIME,
            is_off: false,
            cursor: CursorIcon::Move,
        };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let resets = [SYNC, TIME, PITCH];
        let shown = parts.handle_of(ui, field.0.rect, &spot, (at, &resets), actions, menu);
        if let Some(place) = shown.place {
            let mut changes = Vec::new();
            if (place.x - at.x).abs() > 0.01 {
                let seconds = field.0.seconds_at(place.x);
                changes.push(if self.is_synced() {
                    (SYNC, time_grid::nearest_step(seconds, self.bpm) as f32)
                } else {
                    (TIME, parts.infos[TIME].clamp(seconds))
                });
            }
            if (place.y - at.y).abs() > 0.01 {
                let free = field.semitones(place.y);
                let is_fine = ui.input(|i| i.modifiers.shift);
                let to = if is_fine { free } else { free.round() };
                changes.push((PITCH, parts.infos[PITCH].clamp(to)));
            }
            if !changes.is_empty() {
                actions.push(DeviceAction::Params(parts.id, changes).into());
            }
        }
        self.turn_feedback(ui, &shown.response, actions);
        let ms = format!("{:.0} ms", self.response.time * 1_000.0);
        let time = if self.is_synced() {
            format!("{} · {ms}", parts.text(SYNC))
        } else {
            ms
        };
        let text = format!("{time} · {}", parts.text(PITCH));
        if shown.hot {
            picture::tag(ui, field.0.rect, shown.grip, text.clone());
        }
        shown.response.hint_with(|| {
            format!(
                "Time and pitch: {text}\nDrag left and right for the time, up and down for the \
                 pitch in semitones. Shift: free and fine. Wheel: feedback. Double-click: the \
                 default values."
            )
        });
    }

    /// Show the handle at the corner of the first field: left and right moves the spray, up and down
    /// the random pitch.
    fn spray_handle(&self, ui: &Ui, field: Field, actions: &mut Vec<Action>) {
        let parts = &self.parts;
        let (spray, random) = (parts.values[SPRAY], parts.values[RANDOM_PITCH]);
        let (time, pitch) = (self.response.time, parts.values[PITCH]);
        let place = field.at(time + spray, pitch + random);
        // A short spray keeps the box next to the one of the time.
        let beside = field.0.x(time) + GRIP.x + 3.0;
        let spot = Spot {
            name: "Spray handle",
            text: "S",
            at: pos2(place.x.max(beside), place.y),
            index: SPRAY,
            is_off: spray == 0.0 && random == 0.0,
            cursor: CursorIcon::Move,
        };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let resets = [SPRAY, RANDOM_PITCH];
        let shown = parts.handle_of(ui, field.0.rect, &spot, (place, &resets), actions, menu);
        if let Some(to) = shown.place {
            let mut changes = Vec::new();
            if (to.x - place.x).abs() > 0.01 {
                let value = field.0.seconds_at(to.x) - time;
                changes.push((SPRAY, parts.infos[SPRAY].clamp(value)));
            }
            if (to.y - place.y).abs() > 0.01 {
                let value = field.semitones(to.y) - pitch;
                changes.push((RANDOM_PITCH, parts.infos[RANDOM_PITCH].clamp(value)));
            }
            if !changes.is_empty() {
                actions.push(DeviceAction::Params(parts.id, changes).into());
            }
        }
        self.turn_feedback(ui, &shown.response, actions);
        let text = format!("{} · ±{}", parts.text(SPRAY), parts.text(RANDOM_PITCH));
        if shown.hot {
            picture::tag(ui, field.0.rect, shown.grip, text.clone());
        }
        shown.response.hint_with(|| {
            format!(
                "Spray and random pitch: {text}\nDrag right for a longer random time, up for a \
                 larger random pitch of each grain. Shift: fine steps. Wheel: feedback. \
                 Double-click: the default values."
            )
        });
    }
}

/// Give the upper and the lower edge of a grain with the form of its window.
fn lens(field: Field, grain: &Grain) -> [Vec<Pos2>; 2] {
    let height = LENS * field.0.rect.height();
    let y = field.y(grain.semitones());
    let [left, right] = grain.sides();
    [-left, right].map(|gain| {
        (0..=PIECES)
            .map(|n| Grain {
                age: n as f32 / PIECES as f32,
                ..*grain
            })
            .map(|piece| {
                let x = field.0.x(piece.delay + piece.age * piece.length);
                pos2(x, y + gain * height * piece.level())
            })
            .collect()
    })
}
