//! The tempo lane under the ruler.

use eframe::egui::{self, DragValue, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use sounder_core::time::{MAX_TEMPO, MIN_TEMPO};

use super::{ArrangementUi, RULER_HEIGHT};
use crate::controller::Controller;
use crate::gui::actions::{Action, SongAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// The height of the tempo lane.
pub(super) const TEMPO_HEIGHT: f32 = 54.0;

/// The tempo lane: the tempo map as a line, with the tempo points.
///
/// A double-click adds a point. A drag moves a point. A double-click on a
/// point removes it. The context menu of a point sets the ramp.
pub(super) fn tempo_lane(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let signature = controller.settings().time_signature;
    let tempo = controller.tempo_timeline_48k();
    let points = controller.project().song().tempo.clone();
    let rect = Rect::from_min_max(
        Pos2::new(state.timeline.left(), state.ruler_top + RULER_HEIGHT),
        Pos2::new(state.timeline.right(), state.timeline.top()),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let values = points
        .iter()
        .map(|p| p.tempo)
        .chain(std::iter::once(tempo.start().tempo));
    let low = values.clone().fold(f64::INFINITY, f64::min) - 10.0;
    let high = values.fold(f64::NEG_INFINITY, f64::max) + 10.0;
    let (low, high) = (low.max(MIN_TEMPO), high.min(MAX_TEMPO).max(low + 1.0));
    let y_of = |bpm: f64| {
        rect.bottom() - 4.0 - ((bpm - low) / (high - low)) as f32 * (rect.height() - 8.0)
    };
    let bpm_at = |y: f32| {
        let part = f64::from((rect.bottom() - 4.0 - y) / (rect.height() - 8.0).max(1.0));
        ((low + part * (high - low)) * 10.0).round() / 10.0
    };
    // The line: the constant tempo of each part of the map.
    let end = state.tick_of(rect.right());
    let mut line = Vec::new();
    let start = state.scroll;
    let mut bpm = tempo.tempo_at(start);
    line.push(Pos2::new(rect.left(), y_of(bpm)));
    for change in tempo
        .changes()
        .iter()
        .filter(|c| c.tick > start && c.tick <= end)
    {
        let x = state.x_of(change.tick);
        line.push(Pos2::new(x, y_of(bpm)));
        bpm = change.state.tempo;
        line.push(Pos2::new(x, y_of(bpm)));
    }
    line.push(Pos2::new(rect.right(), y_of(bpm)));
    let color = Palette::of_ui(ui).marker;
    painter.add(egui::Shape::line(line, Stroke::new(1.5, color)));

    let background = ui.interact(rect, Id::unique("tempo lane"), Sense::click());
    if background.double_clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        actions.push(Action::Song(SongAction::AddTempoPoint(
            state.snapped(state.tick_of(pointer.x), signature),
            bpm_at(pointer.y),
            false,
        )));
    }
    background.hint(
        "Tempo map. Double-click to add a tempo point. Drag a point to move it. \
         Right-click a point for the ramp.",
    );
    for (index, point) in points.iter().enumerate() {
        let (tick, bpm) = match state.tempo_drag {
            Some((dragged, tick, bpm)) if dragged == index => (tick, bpm),
            _ => (point.tick, point.tempo),
        };
        let center = Pos2::new(state.x_of(tick), y_of(bpm));
        let dragged = state.tempo_drag.is_some_and(|(at, ..)| at == index);
        if !dragged && !rect.expand(4.0).contains(center) {
            continue;
        }
        painter.circle_filled(center, 4.0, color);
        if point.ramp {
            painter.circle_stroke(center, 6.0, Stroke::new(1.0, color));
        }
        let response = ui
            .interact(
                Rect::from_center_size(center, Vec2::splat(12.0)),
                Id::unique(("tempo point", index)),
                Sense::click_and_drag(),
            )
            .hint_with(|| format!("{bpm:.1} BPM"));
        if response.drag_started() {
            state.tempo_drag = Some((index, point.tick, point.tempo));
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let tick = state.snapped(state.drag_tick(pointer), signature);
            state.tempo_drag = Some((index, tick, bpm_at(pointer.y).clamp(MIN_TEMPO, MAX_TEMPO)));
        }
        if response.drag_stopped()
            && let Some((dragged, tick, bpm)) = state.tempo_drag.take()
        {
            actions.push(SongAction::MoveTempoPoint(dragged, tick, bpm).into());
        }
        if response.double_clicked() {
            actions.push(SongAction::RemoveTempoPoint(index).into());
        }
        response.context_menu(|ui| {
            let mut value = point.tempo;
            let changed = ui
                .add(
                    DragValue::new(&mut value)
                        .range(MIN_TEMPO..=MAX_TEMPO)
                        .speed(0.1)
                        .suffix(" BPM"),
                )
                .changed();
            if changed {
                actions.push(SongAction::MoveTempoPoint(index, point.tick, value).into());
            }
            let mut ramp = point.ramp;
            if ui.checkbox(&mut ramp, "Ramp to the next point").changed() {
                actions.push(SongAction::SetTempoRamp(index, ramp).into());
            }
            if ui.button("Remove tempo point").clicked() {
                actions.push(SongAction::RemoveTempoPoint(index).into());
                ui.close();
            }
        });
    }
}
