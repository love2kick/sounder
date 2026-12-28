//! The overview strip of the full song above the ruler.

use eframe::egui::{self, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use sounder_core::time::{TICKS_PER_QUARTER, TimeSignature};
use sounder_model::TrackModel;
use std::sync::Arc;

use super::ArrangementUi;
use crate::controller::Controller;
use crate::gui::info::Hint;
use crate::gui::menus;
use crate::gui::theme::Palette;

/// The height of the overview strip above the ruler in points.
pub(super) const OVERVIEW_HEIGHT: f32 = 22.0;

/// The distance in points from a frame edge of the overview that a drag
/// takes as an edge drag (a zoom).
const OVERVIEW_EDGE: f32 = 5.0;

/// What a drag on the overview strip changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum OverviewDrag {
    /// Move the view: the pointer tick minus this offset is the left edge.
    Move(f64),
    /// Move the left edge of the view: the right edge (ticks) stays.
    Start(f64),
    /// Move the right edge of the view: the left edge (ticks) stays.
    End(f64),
}

/// The values that the clip shapes of the overview depend on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct OverviewKey {
    revision: u64,
    tempo: f64,
    rect: Rect,
    length: f64,
}

/// The ruler: bar numbers, locators, time signature changes and the loop band.
/// A click locates, a drag sets the loop. The context menu adds a locator or
/// a time signature change.
/// Give the length in ticks that the overview strip shows: the song, the
/// visible range and some room after them.
fn overview_length(song_end: f64, view_end: f64, signature: TimeSignature) -> f64 {
    let bars = f64::from(signature.ticks_per_bar()) * 16.0;
    (song_end * 1.1).max(bars).max(view_end)
}

/// Make the clip shapes of the overview: one thin row for each shown track.
pub(super) fn overview_mesh(
    controller: &Controller,
    rect: Rect,
    length: f64,
    tempo: f64,
) -> egui::Mesh {
    let project = controller.project();
    let tracks: Vec<(usize, &TrackModel)> = project
        .tracks()
        .iter()
        .enumerate()
        .filter(|(_, t)| !project.is_hidden(t.id))
        .collect();
    let mut mesh = egui::Mesh::default();
    if tracks.is_empty() || length <= 0.0 {
        return mesh;
    }
    let inner = rect.shrink2(Vec2::new(0.0, 2.0));
    let row = (inner.height() / tracks.len() as f32).clamp(1.0, 6.0);
    let x_of = |tick: f64| rect.left() + (tick / length) as f32 * rect.width();
    for (row_index, (index, track)) in tracks.iter().enumerate() {
        let top = inner.top() + row_index as f32 * row;
        if top >= inner.bottom() {
            break;
        }
        let color = menus::track_color(track, *index);
        for clip in &track.clips {
            let left = x_of(clip.start());
            let right = x_of(clip.end(tempo)).max(left + 1.0);
            let color = clip.color.map_or(color, menus::palette_color);
            let height = (row - 1.0).max(1.0);
            mesh.add_colored_rect(
                Rect::from_x_y_ranges(left..=right, top..=top + height),
                color.gamma_multiply(0.8),
            );
        }
    }
    mesh
}

/// Draw the overview strip of the full song above the ruler: the clips of
/// all tracks, the visible range as a frame and the play head.
///
/// A drag in the frame moves the view, a drag of a frame edge zooms, and a
/// click or a drag outside the frame centers the view on the pointer.
pub(super) fn overview(ui: &mut Ui, controller: &Controller, state: &mut ArrangementUi) {
    let rect = state.overview_rect;
    if !rect.is_positive() {
        return;
    }
    let settings = controller.settings();
    let tempo = settings.tempo;
    let song_end = controller.project().arrangement_end(tempo);
    let visible = state.visible_ticks();
    let length = overview_length(song_end, state.scroll + visible, settings.time_signature);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let key = OverviewKey {
        revision: controller.project().revision(),
        tempo,
        rect,
        length,
    };
    let mesh = match &state.overview_mesh {
        Some((old, mesh)) if *old == key => Arc::clone(mesh),
        _ => {
            let mesh = Arc::new(overview_mesh(controller, rect, length, tempo));
            state.overview_mesh = Some((key, Arc::clone(&mesh)));
            mesh
        }
    };
    painter.add(egui::Shape::Mesh(mesh));
    let x_of = |tick: f64| rect.left() + (tick / length) as f32 * rect.width();
    let tick_of = |x: f32| f64::from((x - rect.left()) / rect.width()) * length;
    let frame = Rect::from_x_y_ranges(
        x_of(state.scroll)..=x_of(state.scroll + visible).max(x_of(state.scroll) + 3.0),
        rect.y_range(),
    );
    let accent = ui.visuals().selection.stroke.color;
    painter.rect_filled(frame, 2.0, accent.gamma_multiply(0.12));
    painter.rect_stroke(frame, 2.0, Stroke::new(1.5, accent), StrokeKind::Inside);
    let play = x_of(settings.position);
    painter.vline(
        play,
        rect.y_range(),
        Stroke::new(1.0, Palette::of_ui(ui).playhead),
    );

    let response = ui
        .interact(
            rect,
            Id::unique("arrangement overview"),
            Sense::click_and_drag(),
        )
        .hint(
            "Overview of the song. Drag the frame: move the view. Drag a frame edge: zoom. \
             Click: show this place. Right-click: hide it.",
        );
    let near_edge = |x: f32| {
        (x - frame.left()).abs() <= OVERVIEW_EDGE || (x - frame.right()).abs() <= OVERVIEW_EDGE
    };
    if let Some(pointer) = response.hover_pos() {
        let icon = if near_edge(pointer.x)
            || state
                .overview_drag
                .is_some_and(|d| matches!(d, OverviewDrag::Start(_) | OverviewDrag::End(_)))
        {
            CursorIcon::ResizeHorizontal
        } else {
            CursorIcon::Grab
        };
        ui.ctx().set_cursor_icon(icon);
    }
    let press = ui.input(|input| input.pointer.press_origin());
    if response.drag_started()
        && let Some(position) = press.or_else(|| response.interact_pointer_pos())
    {
        let tick = tick_of(position.x);
        let end = state.scroll + visible;
        state.overview_drag = Some(if (position.x - frame.left()).abs() <= OVERVIEW_EDGE {
            OverviewDrag::Start(end)
        } else if (position.x - frame.right()).abs() <= OVERVIEW_EDGE {
            OverviewDrag::End(state.scroll)
        } else if frame.x_range().contains(position.x) {
            OverviewDrag::Move(tick - state.scroll)
        } else {
            OverviewDrag::Move(visible / 2.0)
        });
    }
    let pointer = response.interact_pointer_pos();
    if let (Some(drag), Some(pointer)) = (state.overview_drag, pointer) {
        let tick = tick_of(pointer.x).max(0.0);
        // The shortest view of a drag of an edge: one beat.
        let shortest = f64::from(TICKS_PER_QUARTER);
        match drag {
            OverviewDrag::Move(offset) => state.scroll = (tick - offset).max(0.0),
            OverviewDrag::Start(end) => {
                state.zoom_to_exact(tick.min(end - shortest).max(0.0), end);
            }
            OverviewDrag::End(start) => {
                state.zoom_to_exact(start, tick.max(start + shortest));
            }
        }
        state.follow = false;
    }
    if response.drag_stopped() {
        state.overview_drag = None;
    }
    if response.clicked()
        && let Some(pointer) = pointer
    {
        state.scroll = (tick_of(pointer.x) - visible / 2.0).max(0.0);
        state.follow = false;
    }
    response.context_menu(|ui| {
        if ui
            .button("Hide the overview")
            .hint("The ruler menu shows it again")
            .clicked()
        {
            state.overview = false;
            ui.close();
        }
    });
}
