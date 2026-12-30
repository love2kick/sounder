//! The first row: the places of the bands, the pages and the oversampling.

use eframe::egui::{
    self, Align2, Button, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use sounder_dsp::effects::distortion::{BANDS, STATE_BYPASS, STATE_MUTE, STATE_ON};
use sounder_ui::handle::{self, Grip};

use super::{PAGES, Panel, rate};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::theme::Palette;
use crate::gui::track_controls::SOLO_COLOR;
use crate::gui::{label_font, panel_window};

/// The size of the box of a place in the first row in points.
pub(super) const CHIP: Vec2 = vec2(22.0, 18.0);

/// The size of the button of a page in points.
const TAB: Vec2 = vec2(70.0, 18.0);

impl Panel<'_> {
    /// Show the 4 places: a number for each band, "+" for the next one.
    pub(super) fn places(&self, ui: &mut Ui, width: f32, actions: &mut Vec<Action>) {
        let selected = self.selected(ui.ctx());
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            for n in 0..BANDS {
                if n > self.count() {
                    // The place stays: the text after it does not move.
                    ui.allocate_exact_size(CHIP, Sense::hover());
                } else if n == self.count() {
                    if self.add_chip(ui, n + 1).clicked() {
                        self.split(ui.ctx(), self.center(n - 1), actions);
                    }
                } else {
                    let response = self.chip(ui, n, n == selected);
                    if response.clicked() {
                        self.select(ui.ctx(), n);
                    }
                    let hz = self.center(n);
                    response.context_menu(|ui| self.band_menu(ui, (n, hz), None, actions));
                }
            }
            ui.add_space(8.0);
            if !self.both {
                let page = self.page(ui.ctx());
                for (n, (name, hint)) in PAGES.into_iter().enumerate() {
                    let button = Button::selectable(n == page, name).min_size(TAB);
                    if ui.add_sized(TAB, button).hint(hint).clicked() {
                        self.open_page(ui.ctx(), n);
                    }
                }
                ui.add_space(3.0);
            }
            ui.label(
                RichText::new("Double-click a band to split it")
                    .weak()
                    .font(label_font(ui.style())),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // After the large button: `rate::show` changes the spacing of the row.
                if !self.parts.large {
                    panel_window::button(ui, self.parts.id);
                }
                rate::show(ui, &self.parts, actions);
            });
        });
    }

    /// Show the box that splits the highest band.
    fn add_chip(&self, ui: &mut Ui, number: usize) -> Response {
        let (rect, response) = ui.allocate_exact_size(CHIP, Sense::click());
        response.widget_info(|| {
            let text = format!("Add band {number}");
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        let palette = Palette::of_ui(ui);
        let color = if response.hovered() {
            palette.text
        } else {
            ui.visuals().weak_text_color()
        };
        let edge = Stroke::new(1.0, palette.grid_line);
        let painter = ui.painter();
        painter.rect_stroke(rect, 3.0, edge, StrokeKind::Inside);
        let font = label_font(ui.style());
        painter.text(rect.center(), Align2::CENTER_CENTER, "+", font, color);
        response.hint("Split the highest band in its middle")
    }

    /// Show the box of band `n`.
    fn chip(&self, ui: &mut Ui, n: usize, selected: bool) -> Response {
        let (rect, response) = ui.allocate_exact_size(CHIP, Sense::click());
        let number = n + 1;
        response.widget_info(|| {
            let text = format!("Band {number}");
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        self.band_box(ui, ui.painter(), rect, n, (selected, response.hovered()));
        response.hint_with(|| {
            let state = match self.state(n) {
                STATE_BYPASS => "bypassed",
                STATE_MUTE => "muted",
                _ => "on",
            };
            let solo = if self.is_solo(n) {
                " Only this band sounds: click Solo to hear all bands."
            } else {
                ""
            };
            format!("Band {number} is {state}.{solo} Click to select it. Right-click for the menu.")
        })
    }

    /// Paint the box with the number of a band: weak for a bypass, with a line
    /// through it for a mute.
    pub(super) fn band_box(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        n: usize,
        (selected, hot): (bool, bool),
    ) {
        let edge = if hot { 2.0 } else { 1.0 };
        let look = Grip {
            filled: selected,
            off: self.state(n) != STATE_ON,
            edge: Palette::of_ui(ui).line_width.max(edge),
        };
        let text = (n + 1).to_string();
        if self.is_solo(n) {
            // The color of each solo in the program. A frame shows the selection.
            let ink = egui::Color32::BLACK;
            painter.rect_filled(rect, 3.0, SOLO_COLOR);
            if selected || hot {
                let edge = Stroke::new(edge + 0.5, ui.visuals().text_color());
                painter.rect_stroke(rect, 3.0, edge, StrokeKind::Inside);
            }
            let font = label_font(ui.style());
            painter.text(rect.center(), Align2::CENTER_CENTER, text, font, ink);
            return;
        }
        handle::grip(ui, painter, rect, &text, label_font(ui.style()), look);
        if self.state(n) == STATE_MUTE {
            let color = if selected {
                ui.visuals().panel_fill
            } else {
                sounder_ui::widgets::dim_color(ui.visuals())
            };
            let line = rect.shrink(3.0);
            painter.line_segment([line.left_bottom(), line.right_top()], (1.5, color));
        }
    }
}
