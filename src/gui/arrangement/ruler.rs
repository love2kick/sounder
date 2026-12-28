//! The ruler: bar numbers, the loop, the marks and the locators.

use eframe::egui::{
    self, Align2, Color32, FontId, Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui,
};

use super::locators::locators;
use super::ruler_menu::ruler_menu;
use super::{ArrangementUi, RULER_HEIGHT};
use crate::controller::Controller;
use crate::gui::actions::{Action, TransportAction};
use crate::gui::info::Hint;
use crate::gui::label_font;
use crate::gui::theme::Palette;

/// The corners of the insert marker in the ruler: right of its tick and up
/// from the bottom of the ruler, in points.
const INSERT_MARK: [(f32, f32); 3] = [(-5.0, 7.0), (5.0, 7.0), (0.0, 0.0)];

/// The corners of the start marker "▶" in the ruler: right of its tick and up
/// from the bottom of the ruler, in points.
const START_MARK: [(f32, f32); 3] = [(0.0, 16.0), (8.0, 11.5), (0.0, 7.0)];

/// Show the ruler: bar numbers, marks, locators, time signature changes and the loop band.
///
/// A click locates, a drag sets the loop, and Shift and a drag scrub. The context menu adds
/// a locator or a time signature change.
pub(super) fn ruler(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let timeline = state.view.timeline;
    let top = state.view.ruler_top;
    let rect = Rect::from_x_y_ranges(timeline.x_range(), top..=top + RULER_HEIGHT);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    paint_bars(ui, &painter, controller, state, rect);
    paint_marks(ui, &painter, state, rect);
    paint_signatures(ui, &painter, controller, state, rect);
    let shown_loop = shown_loop(ui, controller, state);
    paint_loop(ui, &painter, controller, state, (rect, shown_loop));

    let response = ui
        .interact(
            rect,
            Id::unique("arrangement ruler"),
            Sense::click_and_drag(),
        )
        .hint(
            "Click: go to the position. Space plays from the mark ▶. Drag: set the \
             loop range. Shift+drag: scrub (hear the audio under the pointer). Right-click: \
             add a locator or a time signature change.",
        );
    if response.clicked()
        && let Some(position) = response.interact_pointer_pos()
    {
        let signature = controller.settings().time_signature;
        let tick = (state.grid).snapped(state.view.tick_of(position.x), signature);
        actions.push(TransportAction::Locate(tick).into());
    }
    start_drag(ui, state, &response, actions);
    scrub(state, &response, actions);
    if response.drag_stopped() && state.drags.loop_start.take().is_some() {
        set_loop(controller, shown_loop, actions);
    }
    ruler_menu(controller, state, &response, actions);
    locators(ui, controller, state, rect, actions);
}

/// Give the ticks of one bar of the time signature at the start.
fn bar_ticks(controller: &Controller) -> f64 {
    f64::from(controller.settings().time_signature.ticks_per_bar())
}

/// Paint the bar lines and every n-th bar number, so the numbers do not touch.
fn paint_bars(
    ui: &Ui,
    painter: &Painter,
    controller: &Controller,
    state: &ArrangementUi,
    rect: Rect,
) {
    let tempo = controller.tempo_timeline_48k();
    let bar_points = (bar_ticks(controller) * state.view.points_per_tick()) as f32;
    let every = (40.0 / bar_points).ceil().max(1.0) as u64;
    for (tick, number) in tempo.bar_lines(state.view.scroll, state.view.tick_of(rect.right())) {
        let x = state.view.x_of(tick);
        painter.vline(
            x,
            rect.bottom() - 8.0..=rect.bottom(),
            Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
        );
        if (number - 1) % every == 0 {
            painter.text(
                Pos2::new(x + 3.0, rect.top() + 2.0),
                Align2::LEFT_TOP,
                number.to_string(),
                FontId::proportional(12.0),
                ui.visuals().text_color(),
            );
        }
    }
}

/// Paint the insert marker, a small triangle at the bottom of the ruler, and over it the
/// start marker, a small play mark.
fn paint_marks(ui: &Ui, painter: &Painter, state: &ArrangementUi, rect: Rect) {
    let mark = |tick: f64, corners: [(f32, f32); 3], color: Color32| {
        let x = state.view.x_of(tick);
        if (rect.left()..=rect.right()).contains(&x) {
            let corners = corners.map(|(dx, up)| Pos2::new(x + dx, rect.bottom() - up));
            let shape = egui::Shape::convex_polygon(corners.to_vec(), color, Stroke::NONE);
            painter.add(shape);
        }
    };
    if let Some(insert) = state.selection.insert {
        mark(insert, INSERT_MARK, ui.visuals().selection.stroke.color);
    }
    if state.marker.shows {
        mark(state.marker.tick, START_MARK, Palette::of_ui(ui).playhead);
    }
}

/// Write the time signature changes at their places.
fn paint_signatures(
    ui: &Ui,
    painter: &Painter,
    controller: &Controller,
    state: &ArrangementUi,
    rect: Rect,
) {
    for change in &controller.project().song().signatures {
        let x = state.view.x_of(change.tick);
        if (rect.left()..=rect.right()).contains(&x) {
            painter.text(
                Pos2::new(x + 3.0, rect.top() + 13.0),
                Align2::LEFT_TOP,
                format!("{}/{}", change.numerator, change.denominator),
                label_font(ui.style()),
                Palette::of_ui(ui).marker,
            );
        }
    }
}

/// Give the start and the end of the loop in ticks: full bars under a drag, else the loop
/// of the transport.
fn shown_loop(ui: &Ui, controller: &Controller, state: &ArrangementUi) -> (f64, f64) {
    let Some(start) = state.drags.loop_start else {
        let range = &controller.settings().loop_range;
        return (range.start(), range.end());
    };
    let bar = bar_ticks(controller);
    let pointer = ui
        .input(|i| i.pointer.hover_pos())
        .map_or(start, |p| state.view.drag_tick(p));
    let a = (start / bar).floor() * bar;
    let b = ((pointer / bar).ceil() * bar).max(a + bar);
    (a.min(b - bar), b)
}

/// Paint the band of the loop at the bottom of the ruler.
fn paint_loop(
    ui: &Ui,
    painter: &Painter,
    controller: &Controller,
    state: &ArrangementUi,
    (rect, (start, end)): (Rect, (f64, f64)),
) {
    let band = Rect::from_x_y_ranges(
        state.view.x_of(start).max(rect.left())..=state.view.x_of(end).min(rect.right()),
        rect.bottom() - 6.0..=rect.bottom(),
    );
    if band.is_positive() {
        let palette = Palette::of_ui(ui);
        let on = controller.settings().loop_enabled || state.drags.loop_start.is_some();
        let color = if on {
            palette.loop_on
        } else {
            palette.loop_off
        };
        painter.rect_filled(band, 1.0, color);
    }
}

/// Start a loop drag, or a scrub with Shift.
fn start_drag(ui: &Ui, state: &mut ArrangementUi, response: &Response, actions: &mut Vec<Action>) {
    let (press, shift) = ui.input(|input| (input.pointer.press_origin(), input.modifiers.shift));
    if response.drag_started()
        && let Some(position) = press.or_else(|| response.interact_pointer_pos())
    {
        let tick = state.view.tick_of(position.x).max(0.0);
        if shift {
            state.drags.scrub = Some(tick);
            actions.push(TransportAction::Scrub(tick).into());
        } else {
            state.drags.loop_start = Some(tick);
        }
    }
}

/// Let a scrub follow the pointer: a new scrub after each move of one point.
fn scrub(state: &mut ArrangementUi, response: &Response, actions: &mut Vec<Action>) {
    if let Some(last) = state.drags.scrub
        && response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let tick = state.view.tick_of(pointer.x).max(0.0);
        if (state.view.x_of(tick) - state.view.x_of(last)).abs() >= 1.0 {
            state.drags.scrub = Some(tick);
            actions.push(TransportAction::Scrub(tick).into());
        }
    }
    if response.drag_stopped() && state.drags.scrub.take().is_some() {
        actions.push(TransportAction::ScrubEnd.into());
    }
}

/// Set the loop to the range (ticks) of a drag and turn it on.
fn set_loop(controller: &Controller, (start, end): (f64, f64), actions: &mut Vec<Action>) {
    let bar = bar_ticks(controller);
    let start_bar = (start / bar).round() as u64 + 1;
    let bars = ((end - start) / bar).round().max(1.0) as u64;
    actions.push(TransportAction::LoopRange { start_bar, bars }.into());
    if !controller.settings().loop_enabled {
        actions.push(TransportAction::LoopEnabled(true).into());
    }
}
