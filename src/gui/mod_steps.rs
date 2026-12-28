//! The modulation of lists and switches (phase 185).
//!
//! A list has no dial, so its rings are bars below it: one bar for each route, in the
//! color of the source. A bar has one cell for each step of the list. The cells from
//! the first to the last step that the route reaches are filled, and the cell of the
//! step that plays now has the color of the texts. A click on a bar opens the card,
//! and the depth mode works as on a knob (see [`super::mod_card`]).
//!
//! A button of a panel has no room for cells: a line at its lower edge shows that a
//! source moves its parameter. The hint tells the steps in both cases.

use eframe::egui::{self, Id, Rect, Response, Sense, Ui, pos2, vec2};
use sounder_dsp::ParamInfo;

use super::knob_routes::{self, CardRoute};
use super::mod_kit::KitView;
use super::{knob_link, source_rail};
use crate::gui::info::Hint;

/// The distance of two bars, and of the first one from the list, in points.
const PITCH: f32 = 5.0;

/// The height of a bar in points.
const HEIGHT: f32 = 3.0;

/// The name of the area over a list or a button while its clicks and drags change the modulation.
pub const COVER: &str = "Modulation of this control";

/// The least width of a cell in points that has a gap to the next cell.
const GAP_WIDTH: f32 = 4.0;

/// The bars of the routes of a control.
pub struct Bars {
    rects: Vec<Rect>,
    /// The number of cells of a bar, or 0 for a line without cells.
    steps: usize,
    /// The bar that the user clicked in this frame.
    pub clicked: Option<usize>,
}

impl Bars {
    /// Make a bar for each of `count` routes of the list `control` with the ID `id`,
    /// in the free place down to `bottom`. The bars of a list without a free place
    /// are lines at its lower edge.
    pub fn of_list(
        ui: &Ui,
        id: Id,
        control: &Response,
        bottom: f32,
        (count, steps): (usize, usize),
    ) -> Self {
        let rect = control.rect;
        let room = bottom - rect.bottom();
        if count == 0 || room < PITCH + HEIGHT {
            return Self::of_button(rect, count);
        }
        let pitch = PITCH.min(room / count as f32);
        let height = HEIGHT.min(pitch - 1.0).max(1.0);
        let bar = |n: usize| {
            let top = rect.bottom() + pitch * n as f32 + PITCH - HEIGHT;
            Rect::from_x_y_ranges(rect.x_range(), top..=top + height)
        };
        let rects: Vec<Rect> = (0..count).map(bar).collect();
        let area = rect.with_min_y(rect.bottom()).with_max_y(bottom);
        let response = ui.interact(area, id.with("modulation bars"), Sense::click());
        let nearest = |x: egui::Pos2| (((x.y - area.top()) / pitch) as usize).min(count - 1);
        let clicked = response.clicked().then(|| response.interact_pointer_pos());
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response.hint("Click a bar to change its modulation");
        Self {
            rects,
            steps,
            clicked: clicked.flatten().map(nearest),
        }
    }

    /// Make the lines at the lower edge of a button in `rect`.
    pub fn of_button(rect: Rect, count: usize) -> Self {
        let line = |n: usize| {
            let bottom = rect.bottom() - 1.0 - 2.0 * n as f32;
            Rect::from_x_y_ranges(rect.x_range().shrink(2.0), bottom - 1.5..=bottom)
        };
        Self {
            rects: (0..count).map(line).collect(),
            steps: 0,
            clicked: None,
        }
    }

    /// Paint the bars of `routes` for a control at `position` (0 to 1). `turned` is
    /// the route whose depth a drag changes.
    pub fn paint(
        &self,
        ui: &Ui,
        routes: &[CardRoute],
        position: f32,
        turned: Option<knob_routes::RouteId>,
    ) {
        let painter = ui.painter();
        let now = playing(routes, position);
        for (rect, route) in self.rects.iter().zip(routes) {
            let color = route.shown_color();
            let rect = if turned == Some(route.id) {
                rect.expand2(vec2(0.0, 0.5))
            } else {
                *rect
            };
            if self.steps == 0 {
                for (start, length) in knob_routes::ring_parts((0.0, 1.0), route.mark) {
                    let part = part_of(rect, start, start + length);
                    painter.rect_filled(part, 0.0, color);
                }
                continue;
            }
            let (low, high) = route.range(position);
            let (low, high) = (step_at(self.steps, low), step_at(self.steps, high));
            // The bar of a modulator that is off shows no movement.
            let playing = now.filter(|_| route.on).map(|now| step_at(self.steps, now));
            for step in 0..self.steps {
                let cell = self.cell(rect, step);
                if !(low..=high).contains(&step) {
                    painter.rect_filled(cell, 0.0, route.color.gamma_multiply(0.2));
                    continue;
                }
                for (start, length) in knob_routes::ring_parts((0.0, 1.0), route.mark) {
                    let part = part_of(cell, start, start + length);
                    painter.rect_filled(part, 0.0, color);
                }
                if playing == Some(step) {
                    let mark = cell.expand2(vec2(0.0, 1.0));
                    painter.rect_filled(mark, 1.0, ui.visuals().strong_text_color());
                }
            }
        }
    }

    /// Give the cell of `step` in the bar `rect`.
    fn cell(&self, rect: Rect, step: usize) -> Rect {
        let width = rect.width() / self.steps as f32;
        let gap = if width >= GAP_WIDTH { 1.0 } else { 0.0 };
        let left = rect.left() + width * step as f32;
        Rect::from_min_max(
            pos2(left, rect.top()),
            pos2(left + width - gap, rect.bottom()),
        )
    }
}

/// Give the part of `rect` between two places from 0 (left) to 1 (right).
fn part_of(rect: Rect, from: f32, to: f32) -> Rect {
    let x = |at: f32| rect.left() + rect.width() * at;
    Rect::from_x_y_ranges(x(from)..=x(to), rect.y_range())
}

/// Give the step at `position` (0 to 1) of a list of `steps`, as the engine does: a
/// step changes in the middle between two steps.
fn step_at(steps: usize, position: f32) -> usize {
    (position.clamp(0.0, 1.0) * steps.saturating_sub(1) as f32).round() as usize
}

/// Give the position that a control at `position` has now with all `routes`, or
/// `None` without a live value.
fn playing(routes: &[CardRoute], position: f32) -> Option<f32> {
    let mut live = routes.iter().filter_map(|route| route.now).peekable();
    live.peek()?;
    Some((position + live.sum::<f32>()).clamp(0.0, 1.0))
}

/// Give the hint of a list or a switch at `value` with its `routes`: the steps that each route
/// reaches and the step that plays now.
pub fn hint(info: &ParamInfo, value: f32, routes: &[CardRoute]) -> String {
    let position = info.to_normalized(value);
    let text_at = |position: f32| info.format(info.from_normalized(position));
    let mut text = knob_routes::route_lines(routes, position, &text_at);
    if let Some(now) = playing(routes, position) {
        text.push_str(&format!("Plays now: {}\n", text_at(now)));
    }
    text.push_str("Right-click → Modulation… or Alt + drag: change the depth.");
    text
}

/// Give a control that takes the clicks and the drags in place of the list or the button
/// `response`: in the map mode and in the depth mode, a click must not change the step.
pub fn cover(ui: &Ui, response: Response, id: Id) -> Response {
    if !response.enabled() {
        return response;
    }
    let cover = ui.interact(
        response.rect,
        id.with("modulation cover"),
        Sense::click_and_drag(),
    );
    cover.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, COVER));
    cover
}

/// Tell the user why a source of the Mod kit does not go onto a list: the voices of a
/// synth move only continuous values.
pub fn refuse_source(ui: &Ui, kit: &KitView<'_>, response: &Response) {
    let Some((source, color)) = source_rail::held_source(ui, kit) else {
        return;
    };
    if response.contains_pointer() {
        let text = format!("{source} moves knobs only. For a list: right-click → New LFO");
        knob_link::target_tag(ui.ctx(), response.rect, text, color);
    }
}

/// Give the word for a control in the texts: a knob, a list or a switch.
pub fn word(info: &ParamInfo) -> &'static str {
    match info.steps.len() {
        0 => "knob",
        1 | 2 => "switch",
        _ => "list",
    }
}

/// Give the text of the menu item that adds an LFO.
pub fn new_lfo_text(info: &ParamInfo) -> String {
    format!("New LFO on this {}", word(info))
}

#[cfg(test)]
mod tests;
