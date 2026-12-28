//! The lines behind the rows, and what shows while the timeline is silent or empty.

use eframe::egui::{self, Color32, Id, Rect, Sense, Stroke, Ui, Vec2};
use sounder_core::time::TempoTimeline;
use sounder_engine::EngineSettings;

use super::ArrangementUi;
use crate::controller::Controller;
use crate::gui::actions::{Action, TransportAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// The smallest distance in points between two drawn beat lines.
const MIN_LINE_SPACING: f32 = 6.0;

/// The height of the notice of a play of the grid in points.
pub(super) const GRID_NOTICE_HEIGHT: f32 = 28.0;

/// Tell if the arrangement is silent and waits, because the grid of the
/// Session view plays. A recording of the grid moves the play head.
pub(super) fn silent(controller: &Controller) -> bool {
    controller.is_grid_playing() && !controller.is_arrangement_recording()
}

/// Dim the rows that do not play while the transport runs: all rows during a
/// play of the grid, or the tracks that left the arrangement.
pub(super) fn dim_silent_rows(ui: &Ui, controller: &Controller, state: &ArrangementUi) {
    if !controller.settings().playing {
        return;
    }
    let veil = ui.visuals().extreme_bg_color.gamma_multiply(0.6);
    let painter = ui.painter_at(state.timeline);
    if controller.is_grid_playing() {
        painter.rect_filled(state.timeline, 0.0, veil);
        return;
    }
    for (track, row) in &state.rows {
        if (controller.lane_status(*track)).is_some_and(|lane| !lane.arrangement) {
            painter.rect_filled(*row, 0.0, veil);
        }
    }
}

/// Show the notice of a play of the grid over the lower end of the timeline.
/// It moves no track.
pub(super) fn grid_notice(ui: &mut Ui, timeline: Rect, actions: &mut Vec<Action>) {
    let rect = timeline.with_min_y(timeline.bottom() - GRID_NOTICE_HEIGHT);
    // The clips under the notice get no clicks.
    ui.interact(
        rect,
        Id::unique("arrangement grid notice"),
        Sense::click_and_drag(),
    );
    let visuals = ui.visuals();
    let (fill, line) = (visuals.panel_fill, visuals.selection.stroke.color);
    ui.painter().rect_filled(rect, 0.0, fill);
    ui.painter()
        .hline(rect.x_range(), rect.top(), Stroke::new(1.0, line));
    let inner = rect.shrink2(Vec2::new(8.0, 2.0));
    let builder = egui::UiBuilder::new()
        .max_rect(inner)
        .layout(egui::Layout::left_to_right(egui::Align::Center));
    ui.scope_builder(builder, |ui| {
        if ui
            .button("Back to the Arrangement")
            .hint("Stop the clips of the grid. The song plays on from its play head.")
            .clicked()
        {
            actions.push(TransportAction::BackToArrangement.into());
        }
        let text = "The Session grid plays. The arrangement is silent.";
        ui.add(egui::Label::new(text).truncate());
    });
}

/// Draw the row backgrounds and the bar and beat lines.
pub(super) fn draw_grid(
    painter: &egui::Painter,
    state: &ArrangementUi,
    settings: &EngineSettings,
    tempo: &TempoTimeline,
) {
    let timeline = state.timeline;
    let palette = Palette::of_ctx(painter.ctx());
    for (index, (_, row)) in state.rows.iter().enumerate() {
        let rect = row.intersect(timeline);
        if row.height() <= 0.0 {
            continue;
        }
        if index % 2 == 1 && rect.is_positive() {
            painter.rect_filled(rect, 0.0, palette.ink(6));
        }
        painter.hline(
            timeline.x_range(),
            row.bottom(),
            palette.stroke(1.0, palette.grid_line),
        );
    }
    let end = state.tick_of(timeline.right());
    let bars = tempo.bar_lines(state.scroll, end);
    for (number, &(tick, _)) in bars.iter().enumerate() {
        let signature = tempo.state_at(tick).signature;
        let beat = f64::from(signature.ticks_per_beat());
        let next = bars
            .get(number + 1)
            .map_or(tick + f64::from(signature.ticks_per_bar()), |b| b.0);
        let beat_points = (beat * state.points_per_tick()) as f32;
        let mut line = tick;
        while line < next - 1e-6 {
            let x = state.x_of(line);
            let alpha = if line == tick { 40 } else { 14 };
            if x >= timeline.left() {
                painter.vline(
                    x,
                    timeline.top()..=timeline.bottom(),
                    Stroke::new(1.0, palette.ink(alpha)),
                );
            }
            if beat_points < MIN_LINE_SPACING {
                break;
            }
            line += beat;
        }
    }
    if settings.loop_enabled {
        let left = state.x_of(settings.loop_range.start()).max(timeline.left());
        let right = state.x_of(settings.loop_range.end()).min(timeline.right());
        if right > left {
            let rect = Rect::from_x_y_ranges(left..=right, timeline.y_range());
            painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(90, 140, 255, 10));
        }
    }
}

/// Give the next step for an empty timeline, or `None` if a track has a clip.
pub(super) fn empty_text(controller: &Controller) -> Option<&'static str> {
    let tracks = controller.project().tracks();
    if tracks.is_empty() {
        Some(
            "No tracks. Ctrl+Shift+T adds a MIDI track, Ctrl+T an audio track, Ctrl+I loads files.",
        )
    } else if tracks.iter().all(|t| t.clips.is_empty()) {
        Some(
            "The timeline is empty. Double-click a MIDI track row to make a clip, \
             drop audio files here, or record with Ctrl+R.",
        )
    } else {
        None
    }
}
