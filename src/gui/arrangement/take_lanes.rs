//! The take lanes of a track: comping.

use eframe::egui::{Align2, Color32, FontId, Id, Pos2, Rect, Response, Sense, Ui, Vec2};
use sounder_engine::TrackId;
use sounder_model::{TakeLane, TimelineClip};

use super::ArrangementUi;
use super::rows::{TAKE_HEIGHT, TrackRow, lanes_height};
use crate::controller::Controller;
use crate::gui::actions::{Action, EditAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// A take lane with its place.
struct Take<'a> {
    lane: &'a TakeLane,
    track: TrackId,
    /// The number of the lane in the track.
    number: usize,
    rect: Rect,
}

impl Take<'_> {
    /// Give the action that uses the range from `start` to `end` (ticks) of the take.
    fn comp(&self, start: f64, end: f64) -> Action {
        Action::Edit(EditAction::Comp(self.track, self.number, start, end))
    }
}

/// Show the take lanes of a track under its automation lanes.
///
/// A click on a take clip copies it to the timeline. A drag over a lane
/// copies that range (comping). The menu of a lane copies the full lane or
/// removes it.
pub(super) fn take_lanes(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    row: TrackRow<'_>,
    actions: &mut Vec<Action>,
) {
    let timeline = state.view.timeline;
    let height = state.rows.clip_height(row.index);
    let first = state.rows.top(row.index) + height + lanes_height(row.track, height);
    for (number, lane) in row.track.takes.iter().enumerate() {
        let top = first + number as f32 * TAKE_HEIGHT;
        let take = Take {
            lane,
            track: row.track.id,
            number,
            rect: Rect::from_min_max(
                Pos2::new(timeline.left(), top + 1.0),
                Pos2::new(timeline.right(), top + TAKE_HEIGHT - 1.0),
            ),
        };
        if !take.rect.intersects(timeline) {
            continue;
        }
        paint(ui, controller, state, &take, row.color);
        let response = ui
            .interact(
                take.rect.intersect(timeline),
                Id::unique(("take lane", take.track, number)),
                Sense::click_and_drag(),
            )
            .hint(
                "Drag over a range to use it on the timeline. Click a take clip to use all of it.",
            );
        use_range(ui, controller, state, &take, &response, actions);
        take_menu(controller, &take, &response, actions);
    }
}

/// Paint the clips and the name of a take lane.
fn paint(ui: &Ui, controller: &Controller, state: &ArrangementUi, take: &Take<'_>, color: Color32) {
    let tempo = controller.settings().tempo;
    let rect = take.rect;
    let painter = ui.painter_at(rect.intersect(state.view.timeline));
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    for clip in &take.lane.clips {
        let block = Rect::from_min_max(
            Pos2::new(state.view.x_of(clip.start()), rect.top() + 2.0),
            Pos2::new(state.view.x_of(clip.end(tempo)), rect.bottom() - 2.0),
        );
        painter.rect_filled(block, 2.0, color.gamma_multiply(0.45));
    }
    painter.text(
        rect.left_center() + Vec2::new(4.0, 0.0),
        Align2::LEFT_CENTER,
        &take.lane.name,
        FontId::proportional(11.0),
        ui.visuals().strong_text_color(),
    );
}

/// Use the range of a drag, or the take clip of a click.
fn use_range(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    take: &Take<'_>,
    response: &Response,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let (press, pointer) = ui.input(|i| (i.pointer.press_origin(), i.pointer.hover_pos()));
    if response.drag_started() {
        state.drags.comp = press.map(|press| state.view.tick_of(press.x));
    }
    if let (Some(from), Some(to)) = (state.drags.comp, pointer)
        && (response.dragged() || response.drag_stopped())
    {
        let to = state.view.drag_tick(to);
        let snapped = |tick: f64| state.grid.snapped(tick, settings.time_signature);
        let (a, b) = (snapped(from.min(to)), snapped(from.max(to)));
        let marked = Rect::from_min_max(
            Pos2::new(state.view.x_of(a), take.rect.top()),
            Pos2::new(state.view.x_of(b), take.rect.bottom()),
        );
        let painter = ui.painter_at(take.rect.intersect(state.view.timeline));
        painter.rect_filled(marked, 0.0, Palette::of_ui(ui).ink(40));
        if response.drag_stopped() {
            state.drags.comp = None;
            if b > a {
                actions.push(take.comp(a, b));
            }
        }
    } else if response.clicked()
        && let Some(at) = response.interact_pointer_pos()
    {
        let tick = state.view.tick_of(at.x);
        let mut clips = take.lane.clips.iter();
        let hit = clips.find(|c| c.start() <= tick && c.end(settings.tempo) > tick);
        actions.extend(hit.map(|clip| take.comp(clip.start(), clip.end(settings.tempo))));
    }
}

/// Show the menu of a take lane after a right-click.
fn take_menu(
    controller: &Controller,
    take: &Take<'_>,
    response: &Response,
    actions: &mut Vec<Action>,
) {
    response.context_menu(|ui| {
        if ui.button("Use the full take").clicked() {
            let tempo = controller.settings().tempo;
            let clips = &take.lane.clips;
            let start = clips.first().map_or(0.0, TimelineClip::start);
            let end = clips.iter().map(|c| c.end(tempo)).fold(start, f64::max);
            actions.push(take.comp(start, end));
            ui.close();
        }
        if ui.button("Remove take").clicked() {
            actions.push(Action::Edit(EditAction::RemoveTake(
                take.track,
                take.number,
            )));
            ui.close();
        }
    });
}
