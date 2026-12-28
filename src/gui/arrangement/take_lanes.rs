//! The take lanes of a track: comping.

use eframe::egui::{Align2, Color32, FontId, Id, Pos2, Rect, Sense, Ui, Vec2};
use sounder_model::{TimelineClip, TrackModel};

use super::ArrangementUi;
use super::rows::{TAKE_HEIGHT, lanes_height};
use crate::controller::Controller;
use crate::gui::actions::{Action, EditAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// Show the take lanes of a track under its automation lanes.
///
/// A click on a take clip copies it to the timeline. A drag over a lane
/// copies that range (comping). The menu of a lane copies the full lane or
/// removes it.
pub(super) fn take_lanes(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    track: &TrackModel,
    index: usize,
    color: Color32,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let (tempo, signature) = (settings.tempo, settings.time_signature);
    let row_top = state.rows.get(index).map_or(0.0, |(_, row)| row.top());
    let row = state.clip_row(index);
    let first = row_top + row + lanes_height(track, row);
    for (number, lane) in track.takes.iter().enumerate() {
        let top = first + number as f32 * TAKE_HEIGHT;
        let rect = Rect::from_min_max(
            Pos2::new(state.timeline.left(), top + 1.0),
            Pos2::new(state.timeline.right(), top + TAKE_HEIGHT - 1.0),
        );
        if !rect.intersects(state.timeline) {
            continue;
        }
        let painter = ui.painter_at(rect.intersect(state.timeline));
        painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
        for clip in &lane.clips {
            let block = Rect::from_min_max(
                Pos2::new(state.x_of(clip.start()), rect.top() + 2.0),
                Pos2::new(state.x_of(clip.end(tempo)), rect.bottom() - 2.0),
            );
            painter.rect_filled(block, 2.0, color.gamma_multiply(0.45));
        }
        painter.text(
            rect.left_center() + Vec2::new(4.0, 0.0),
            Align2::LEFT_CENTER,
            &lane.name,
            FontId::proportional(11.0),
            ui.visuals().strong_text_color(),
        );
        let response = ui
            .interact(
                rect.intersect(state.timeline),
                Id::unique(("take lane", track.id, number)),
                Sense::click_and_drag(),
            )
            .hint(
                "Drag over a range to use it on the timeline. Click a take clip to use all of it.",
            );
        let (press, pointer) = ui.input(|i| (i.pointer.press_origin(), i.pointer.hover_pos()));
        if response.drag_started() {
            state.comp_drag = press.map(|press| state.tick_of(press.x));
        }
        if let (Some(from), Some(to)) = (state.comp_drag, pointer)
            && (response.dragged() || response.drag_stopped())
        {
            let to = state.drag_tick(to);
            let (a, b) = (from.min(to), from.max(to));
            let (a, b) = (state.snapped(a, signature), state.snapped(b, signature));
            let marked = Rect::from_min_max(
                Pos2::new(state.x_of(a), rect.top()),
                Pos2::new(state.x_of(b), rect.bottom()),
            );
            painter.rect_filled(marked, 0.0, Palette::of_ui(ui).ink(40));
            if response.drag_stopped() {
                state.comp_drag = None;
                if b > a {
                    actions.push(Action::Edit(EditAction::Comp(track.id, number, a, b)));
                }
            }
        } else if response.clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            let tick = state.tick_of(at.x);
            if let Some(clip) = lane
                .clips
                .iter()
                .find(|c| c.start() <= tick && c.end(tempo) > tick)
            {
                actions.push(Action::Edit(EditAction::Comp(
                    track.id,
                    number,
                    clip.start(),
                    clip.end(tempo),
                )));
            }
        }
        response.context_menu(|ui| {
            if ui.button("Use the full take").clicked() {
                let start = lane.clips.first().map_or(0.0, TimelineClip::start);
                let end = lane
                    .clips
                    .iter()
                    .map(|c| c.end(tempo))
                    .fold(start, f64::max);
                actions.push(Action::Edit(EditAction::Comp(track.id, number, start, end)));
                ui.close();
            }
            if ui.button("Remove take").clicked() {
                actions.push(Action::Edit(EditAction::RemoveTake(track.id, number)));
                ui.close();
            }
        });
    }
}
