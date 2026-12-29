//! The picture of the impulse over the time, with the handles of its shape.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Rect, Response, Sense, Stroke, Ui, Vec2, pos2,
};
use sounder_dsp::effects::convolution::{
    COLUMNS, FADE_IN, FADE_OUT, ImpulsePicture, LENGTH, START, STRETCH,
};
use sounder_plugin::Owner;
use sounder_ui::graphs::{TimeAxes, TimePlot};
use sounder_ui::handle::GRIP;
use sounder_ui::wheel;

use super::super::{label_font, small_mono};
use super::Panel;
use crate::controller::Place;
use crate::gui::actions::Action;
use crate::gui::browser;
use crate::gui::info::Hint;
use crate::gui::picture::{self, Spot};

/// The level in dB on the middle line of the picture.
const FLOOR_DB: f32 = -72.0;

/// The time axis as a factor of the whole impulse: room for a longer stretch.
const MARGIN: f32 = 1.15;

/// The octaves of the stretch for one point of the wheel: 2 % for a step.
const STRETCH_PER_POINT: f32 = 0.0007;

/// The end of the impulse as a part of it from which a drag means all of it.
const WHOLE: f32 = 0.998;

/// The places of the shape on the time axis, in seconds.
struct Places {
    /// The length of the impulse before the stretch.
    source: f32,
    whole: f32,
    start: f32,
    end: f32,
}

/// A handle of the picture: its texts and its place.
struct Handle {
    spot: Spot,
    /// The text of the value under the pointer.
    text: String,
    /// What a drag does.
    help: &'static str,
}

impl Panel<'_> {
    /// Give the places of the values of now. The picture can still be an older one.
    fn places(&self, picture: Option<&ImpulsePicture>) -> Places {
        let source = picture.map_or(1.0, |picture| picture.source_seconds);
        let whole = source * self.parts.values[STRETCH];
        Places {
            source,
            whole,
            start: whole * self.parts.values[START],
            end: whole * self.end(),
        }
    }

    /// The end of the part that sounds, as a part of the impulse.
    fn end(&self) -> f32 {
        (self.parts.values[START] + self.parts.values[LENGTH]).min(1.0)
    }

    /// Give the time axis in seconds. While a button of the mouse is down the
    /// axis stays, so a handle follows the pointer.
    fn span(&self, ui: &Ui, places: &Places) -> f32 {
        let id = self.parts.part_id("span");
        let is_down = ui.input(|i| i.pointer.any_down());
        if is_down && let Some(span) = ui.data(|d| d.get_temp::<f32>(id)) {
            return span;
        }
        let span = MARGIN * places.whole;
        ui.data_mut(|d| d.insert_temp(id, span));
        span
    }

    /// Show the impulse with the handles "S" (start), "E" (end), "I" and "O"
    /// (fade in and out) and "T" (stretch).
    pub(super) fn time_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let picture = self.parts.controller.impulse_picture(self.parts.id);
        let places = self.places(picture.as_deref());
        let plot = TimePlot {
            size,
            seconds: self.span(ui, &places),
            bend: 1.0,
            range_db: (0.0, FLOOR_DB),
            levels: &[],
            grid: None,
            sense: Sense::click(),
            font: small_mono(ui.style()),
        };
        let (response, axes) = plot.show(ui);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Impulse picture")
        });
        if ui.is_rect_visible(axes.rect) {
            self.paint_impulse(ui, &axes, picture.as_ref());
        }
        let place = Place::Replace(Owner::Device(self.parts.id));
        browser::accept_drop(ui, &response, self.parts.controller, place, actions);
        self.turn_stretch(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The impulse: the left side goes up, the right side down (0 to -72 dB). Strong: the \
             part that sounds. Weak: the whole impulse. Left bar: the wet level now. Right bar: \
             the ducking now.\nWheel: stretch. Right-click for the menu.",
        );

        let mut tags = Vec::new();
        for handle in self.time_handles(&axes, &places) {
            let index = handle.spot.index;
            let at = handle.spot.at;
            let shown = self.handle(ui, axes.rect, &handle.spot, at, actions);
            self.turn_stretch(ui, &shown.response, actions);
            if let Some(place) = shown.place {
                let seconds = axes.seconds_at(place.x);
                actions.extend(self.move_to(ui, index, seconds, &places));
            }
            if shown.hot {
                tags.push((shown.grip, handle.text.clone()));
            }
            shown.response.hint_with(|| {
                format!(
                    "{}: {}\nDrag: {}. Wheel: stretch. Shift: fine steps. Double-click: {}.",
                    handle.spot.name.trim_end_matches(" handle"),
                    handle.text,
                    handle.help,
                    self.default_text(index),
                )
            });
        }
        for (grip, text) in tags {
            picture::tag(ui, axes.rect, grip, text);
        }
    }

    /// Give the handles. The fades are at the top, the stretch at the bottom:
    /// so no handle covers another one.
    fn time_handles(&self, axes: &TimeAxes, places: &Places) -> [Handle; 5] {
        let rect = axes.rect;
        let (top, bottom) = (rect.top() + GRIP.y / 2.0, rect.bottom() - GRIP.y / 2.0);
        let middle = rect.center().y;
        let length = places.end - places.start;
        let fade = |index: usize| {
            let time = time_text(self.parts.values[index] * length);
            format!("{} ({time})", self.parts.text(index))
        };
        let handle = |name, text, index, time, y, value, help| Handle {
            spot: Spot {
                name,
                text,
                at: pos2(axes.x(time), y),
                index,
                is_off: false,
                cursor: CursorIcon::ResizeHorizontal,
            },
            text: value,
            help,
        };
        [
            handle(
                "Stretch handle",
                "T",
                STRETCH,
                places.whole,
                bottom,
                format!("{} ({})", self.parts.text(STRETCH), time_text(places.whole)),
                "a longer and darker, or a shorter and brighter space",
            ),
            handle(
                "Fade in handle",
                "I",
                FADE_IN,
                places.start + self.parts.values[FADE_IN] * length,
                top,
                fade(FADE_IN),
                "the length of the fade",
            ),
            handle(
                "Fade out handle",
                "O",
                FADE_OUT,
                places.end - self.parts.values[FADE_OUT] * length,
                top,
                fade(FADE_OUT),
                "the length of the fade",
            ),
            handle(
                "Start handle",
                "S",
                START,
                places.start,
                middle,
                format!("{} ({})", self.parts.text(START), time_text(places.start)),
                "the start, the end stays",
            ),
            handle(
                "End handle",
                "E",
                LENGTH,
                places.end,
                middle,
                format!("length {} ({})", self.parts.text(LENGTH), time_text(length)),
                "the end",
            ),
        ]
    }

    /// Give the action that brings the handle of `index` to a time in seconds.
    fn move_to(&self, ui: &Ui, index: usize, seconds: f32, places: &Places) -> Option<Action> {
        let part = seconds / places.whole;
        let length = (places.end - places.start).max(1e-6);
        match index {
            START => {
                let end = self.end();
                let last = end - self.parts.infos[LENGTH].min;
                let start = self
                    .parts
                    .settle(ui, START, part.clamp(0.0, last))
                    .min(last);
                // An end at the limit stays there also with the same length.
                let length = if end >= 1.0 {
                    self.parts.values[LENGTH].max(1.0 - start)
                } else {
                    end - start
                };
                Some(self.set_both([(START, start), (LENGTH, length)]))
            }
            LENGTH if part >= WHOLE => Some(self.parts.set(LENGTH, 1.0)),
            LENGTH => self
                .parts
                .drag_to(ui, LENGTH, part - self.parts.values[START]),
            FADE_IN => self
                .parts
                .drag_to(ui, FADE_IN, (seconds - places.start) / length),
            FADE_OUT => self
                .parts
                .drag_to(ui, FADE_OUT, (places.end - seconds) / length),
            _ => self.parts.drag_to(ui, STRETCH, seconds / places.source),
        }
    }

    /// Change the stretch with the wheel over `response`.
    fn turn_stretch(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let wheel = wheel::turn_points(ui, response, self.parts.part_id("wheel"));
        let value = self.parts.values[STRETCH] * (wheel * STRETCH_PER_POINT).exp2();
        actions.extend(self.parts.roll_to(ui, STRETCH, value));
    }

    /// Paint the whole impulse, the part that sounds and the live bars.
    fn paint_impulse(&self, ui: &Ui, axes: &TimeAxes, picture: Option<&Arc<ImpulsePicture>>) {
        let rect = axes.rect;
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let (accent, ink) = (visuals.selection.stroke.color, visuals.text_color());
        let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        painter.hline(rect.x_range(), rect.center().y, line);
        let Some(picture) = picture else {
            let text = if self.parts.device.impulse.is_some() {
                "The impulse file is not loaded"
            } else {
                "Loading"
            };
            let font = label_font(ui.style());
            painter.text(rect.center(), Align2::CENTER_CENTER, text, font, ink);
            return;
        };
        for (levels, color) in [
            (&picture.whole, ink.gamma_multiply(0.25)),
            (&picture.sound, accent),
        ] {
            paint_levels(ui, axes, picture.seconds, levels, color);
        }
        for time in [picture.range.0, picture.range.1] {
            painter.vline(axes.x(time), rect.y_range(), Stroke::new(1.0, ink));
        }
        picture::live_bars(ui, self.parts.controller, self.parts.id, rect, |db| {
            axes.y(db)
        });
    }
}

/// Give a time as a text: `250 ms` or `1.20 s`.
fn time_text(seconds: f32) -> String {
    if seconds < 1.0 {
        format!("{:.0} ms", seconds * 1_000.0)
    } else {
        format!("{seconds:.2} s")
    }
}

/// Paint levels over `seconds` seconds: the left side up from the middle
/// line, the right side down. Each point of the width shows the highest level of its columns.
fn paint_levels(ui: &Ui, axes: &TimeAxes, seconds: f32, levels: &[[f32; 2]], color: Color32) {
    let rect = axes.rect;
    let mut mesh = egui::Mesh::default();
    let half = rect.height() / 2.0;
    let column = |x: f32| (axes.seconds_at(x) / seconds * COLUMNS as f32) as usize;
    let height = |db: f32| half * (1.0 - db / FLOOR_DB).clamp(0.0, 1.0);
    for step in 0..rect.width() as usize {
        let x = rect.left() + step as f32;
        let first = column(x);
        if first >= levels.len() {
            break;
        }
        let last = column(x + 1.0).clamp(first + 1, levels.len());
        let highest = |side: usize| {
            let columns = levels[first..last].iter();
            height(columns.fold(FLOOR_DB, |most, column| most.max(column[side])))
        };
        let (up, down) = (highest(0), highest(1));
        if up + down > 0.0 {
            let middle = rect.center().y;
            let bar = Rect::from_min_max(pos2(x, middle - up), pos2(x + 1.0, middle + down));
            mesh.add_colored_rect(bar, color);
        }
    }
    ui.painter_at(rect).add(egui::Shape::mesh(mesh));
}
