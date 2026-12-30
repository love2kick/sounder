//! The tempo lane under the ruler.

use eframe::egui::{
    self, Color32, DragValue, Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2,
};
use sounder_core::time::{MAX_TEMPO, MIN_TEMPO, TempoTimeline};
use sounder_model::TempoPoint;

use super::{ArrangementUi, RULER_HEIGHT};
use crate::controller::Controller;
use crate::gui::actions::{Action, SongAction};
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, menu_button};
use crate::gui::theme::Palette;

/// The height of the tempo lane.
pub(super) const TEMPO_HEIGHT: f32 = 54.0;

/// The place of the lane and the tempo range that it shows.
struct TempoScale {
    rect: Rect,
    low: f64,
    high: f64,
}

impl TempoScale {
    /// Give the scale that shows `tempos` with some room.
    fn new(rect: Rect, tempos: impl Iterator<Item = f64> + Clone) -> Self {
        let low = tempos.clone().fold(f64::INFINITY, f64::min) - 10.0;
        let high = tempos.fold(f64::NEG_INFINITY, f64::max) + 10.0;
        let low = low.max(MIN_TEMPO);
        let high = high.min(MAX_TEMPO).max(low + 1.0);
        Self { rect, low, high }
    }

    /// The y position of a tempo.
    fn y_of(&self, bpm: f64) -> f32 {
        let part = ((bpm - self.low) / (self.high - self.low)) as f32;
        self.rect.bottom() - 4.0 - part * (self.rect.height() - 8.0)
    }

    /// The tempo at a y position, in steps of 0.1 BPM.
    fn bpm_at(&self, y: f32) -> f64 {
        let height = (self.rect.height() - 8.0).max(1.0);
        let part = f64::from((self.rect.bottom() - 4.0 - y) / height);
        ((self.low + part * (self.high - self.low)) * 10.0).round() / 10.0
    }
}

/// The tempo lane: the tempo map as a line, with the tempo points.
///
/// A double-click adds a point. A drag moves a point. A double-click on a
/// point removes it. The context menu of a point sets the ramp.
pub(super) fn tempo_lane(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let tempo = controller.tempo_timeline_48k();
    let points = &controller.project().song().tempo;
    let rect = Rect::from_min_max(
        Pos2::new(
            state.view.timeline.left(),
            state.view.ruler_top + RULER_HEIGHT,
        ),
        Pos2::new(state.view.timeline.right(), state.view.timeline.top()),
    );
    let start = std::iter::once(tempo.start().tempo);
    let scale = TempoScale::new(rect, points.iter().map(|p| p.tempo).chain(start));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let color = Palette::of_ui(ui).marker;
    let line = tempo_line(state, &tempo, &scale);
    painter.add(egui::Shape::line(line, Stroke::new(1.5, color)));

    let background = ui.interact(rect, Id::unique("tempo lane"), Sense::click());
    if background.double_clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        let signature = controller.settings().time_signature;
        let tick = (state.grid).snapped(state.view.tick_of(pointer.x), signature);
        actions.push(SongAction::AddTempoPoint(tick, scale.bpm_at(pointer.y), false).into());
    }
    background.hint(
        "Tempo map. Double-click to add a tempo point. Drag a point to move it. \
         Right-click a point for the ramp.",
    );
    for (index, point) in points.iter().enumerate() {
        let Some(response) = show_point(ui, state, &scale, (index, point), (&painter, color))
        else {
            continue;
        };
        move_point(
            controller,
            state,
            &scale,
            (index, point),
            &response,
            actions,
        );
        response.context_menu(|ui| point_menu(ui, index, point, actions));
    }
}

/// Give the line of the tempo map in the view: the constant tempo of each part of the map.
fn tempo_line(state: &ArrangementUi, tempo: &TempoTimeline, scale: &TempoScale) -> Vec<Pos2> {
    let start = state.view.scroll;
    let end = state.view.tick_of(scale.rect.right());
    let mut bpm = tempo.tempo_at(start);
    let mut line = vec![Pos2::new(scale.rect.left(), scale.y_of(bpm))];
    let changes = tempo.changes().iter();
    for change in changes.filter(|c| c.tick > start && c.tick <= end) {
        let x = state.view.x_of(change.tick);
        line.push(Pos2::new(x, scale.y_of(bpm)));
        bpm = change.state.tempo;
        line.push(Pos2::new(x, scale.y_of(bpm)));
    }
    line.push(Pos2::new(scale.rect.right(), scale.y_of(bpm)));
    line
}

/// Show a tempo point at its place or at the place of its drag. Give `None` if it is out of
/// the view.
fn show_point(
    ui: &Ui,
    state: &ArrangementUi,
    scale: &TempoScale,
    (index, point): (usize, &TempoPoint),
    (painter, color): (&Painter, Color32),
) -> Option<Response> {
    let drag = state.drags.tempo.filter(|(dragged, ..)| *dragged == index);
    let (tick, bpm) = drag.map_or((point.tick, point.tempo), |(_, tick, bpm)| (tick, bpm));
    let center = Pos2::new(state.view.x_of(tick), scale.y_of(bpm));
    if drag.is_none() && !scale.rect.expand(4.0).contains(center) {
        return None;
    }
    painter.circle_filled(center, 4.0, color);
    if point.ramp {
        painter.circle_stroke(center, 6.0, Stroke::new(1.0, color));
    }
    let response = ui.interact(
        Rect::from_center_size(center, Vec2::splat(12.0)),
        Id::unique(("tempo point", index)),
        Sense::click_and_drag(),
    );
    Some(response.hint_with(|| format!("{bpm:.1} BPM")))
}

/// Move a tempo point with a drag, or remove it with a double-click.
fn move_point(
    controller: &Controller,
    state: &mut ArrangementUi,
    scale: &TempoScale,
    (index, point): (usize, &TempoPoint),
    response: &Response,
    actions: &mut Vec<Action>,
) {
    if response.drag_started() {
        state.drags.tempo = Some((index, point.tick, point.tempo));
    }
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let signature = controller.settings().time_signature;
        let tick = state.grid.snapped(state.view.drag_tick(pointer), signature);
        let bpm = scale.bpm_at(pointer.y).clamp(MIN_TEMPO, MAX_TEMPO);
        state.drags.tempo = Some((index, tick, bpm));
    }
    if response.drag_stopped()
        && let Some((dragged, tick, bpm)) = state.drags.tempo.take()
    {
        actions.push(SongAction::MoveTempoPoint(dragged, tick, bpm).into());
    }
    if response.double_clicked() {
        actions.push(SongAction::RemoveTempoPoint(index).into());
    }
}

/// The menu of a tempo point: its value and its ramp.
fn point_menu(ui: &mut Ui, index: usize, point: &TempoPoint, actions: &mut Vec<Action>) {
    let mut value = point.tempo;
    let field = DragValue::new(&mut value)
        .range(MIN_TEMPO..=MAX_TEMPO)
        .speed(0.1)
        .suffix(" BPM");
    if ui.add(field).changed() {
        actions.push(SongAction::MoveTempoPoint(index, point.tick, value).into());
    }
    let mut ramp = point.ramp;
    if ui.checkbox(&mut ramp, "Ramp to the next point").changed() {
        actions.push(SongAction::SetTempoRamp(index, ramp).into());
    }
    if ui
        .add(menu_button("Remove tempo point", KeyCommand::RemovePoint))
        .clicked()
    {
        actions.push(SongAction::RemoveTempoPoint(index).into());
        ui.close();
    }
}
