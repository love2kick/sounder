//! The overview strip of the full song above the ruler.

use eframe::egui::{self, CursorIcon, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};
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
struct OverviewKey {
    revision: u64,
    tempo: f64,
    rect: Rect,
    length: f64,
}

/// The overview strip of the full song.
pub(super) struct Overview {
    /// Tells if the strip shows above the ruler.
    pub(super) shows: bool,
    /// The place of the strip in this frame. It has no height if the strip does not show.
    pub(super) rect: Rect,
    /// A drag on the strip.
    pub(super) drag: Option<OverviewDrag>,
    /// The clip shapes, made again after an edit.
    mesh: Option<(OverviewKey, Arc<egui::Mesh>)>,
}

impl Default for Overview {
    fn default() -> Self {
        Self {
            shows: true,
            rect: Rect::NOTHING,
            drag: None,
            mesh: None,
        }
    }
}

impl Overview {
    /// Give the clip shapes for `key`: the ones of the last frame if nothing changed.
    fn mesh_for(&mut self, controller: &Controller, key: OverviewKey) -> Arc<egui::Mesh> {
        if let Some((old, mesh)) = &self.mesh
            && *old == key
        {
            return Arc::clone(mesh);
        }
        let mesh = Arc::new(overview_mesh(controller, key.rect, key.length, key.tempo));
        self.mesh = Some((key, Arc::clone(&mesh)));
        mesh
    }
}

/// The time axis of the strip: the full song in its width.
#[derive(Clone, Copy)]
struct Strip {
    rect: Rect,
    /// The length in ticks that the strip shows.
    length: f64,
}

impl Strip {
    fn x_of(&self, tick: f64) -> f32 {
        self.rect.left() + (tick / self.length) as f32 * self.rect.width()
    }

    fn tick_of(&self, x: f32) -> f64 {
        f64::from((x - self.rect.left()) / self.rect.width()) * self.length
    }
}

/// Give the length in ticks that the overview strip shows: the song, the
/// visible range and some room after them.
fn overview_length(song_end: f64, view_end: f64, signature: TimeSignature) -> f64 {
    let bars = f64::from(signature.ticks_per_bar()) * 16.0;
    (song_end * 1.1).max(bars).max(view_end)
}

/// Make the clip shapes of the overview: one thin row for each shown track.
fn overview_mesh(controller: &Controller, rect: Rect, length: f64, tempo: f64) -> egui::Mesh {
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
pub(super) fn overview(ui: &Ui, controller: &Controller, state: &mut ArrangementUi) {
    let rect = state.overview.rect;
    if !rect.is_positive() {
        return;
    }
    let settings = controller.settings();
    let song_end = controller.project().arrangement_end(settings.tempo);
    let view_end = state.view.scroll + state.view.visible_ticks();
    let strip = Strip {
        rect,
        length: overview_length(song_end, view_end, settings.time_signature),
    };
    let frame = Rect::from_x_y_ranges(
        strip.x_of(state.view.scroll)
            ..=(strip.x_of(view_end)).max(strip.x_of(state.view.scroll) + 3.0),
        rect.y_range(),
    );
    paint(ui, controller, state, strip, frame);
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
    show_cursor(ui, state.overview.drag, frame, &response);
    move_view(ui, state, strip, frame, &response);
    response.context_menu(|ui| {
        if ui
            .button("Hide the overview")
            .hint("The ruler menu shows it again")
            .clicked()
        {
            state.overview.shows = false;
            ui.close();
        }
    });
}

/// Paint the clips, the `frame` of the visible range and the play head.
fn paint(ui: &Ui, controller: &Controller, state: &mut ArrangementUi, strip: Strip, frame: Rect) {
    let Strip { rect, length } = strip;
    let settings = controller.settings();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let key = OverviewKey {
        revision: controller.project().revision(),
        tempo: settings.tempo,
        rect,
        length,
    };
    let mesh = state.overview.mesh_for(controller, key);
    painter.add(egui::Shape::Mesh(mesh));
    let accent = ui.visuals().selection.stroke.color;
    painter.rect_filled(frame, 2.0, accent.gamma_multiply(0.12));
    painter.rect_stroke(frame, 2.0, Stroke::new(1.5, accent), StrokeKind::Inside);
    painter.vline(
        strip.x_of(settings.position),
        rect.y_range(),
        Stroke::new(1.0, Palette::of_ui(ui).playhead),
    );
}

/// Show with the cursor if a drag at the pointer zooms or moves the view.
fn show_cursor(ui: &Ui, drag: Option<OverviewDrag>, frame: Rect, response: &Response) {
    let Some(pointer) = response.hover_pos() else {
        return;
    };
    let near_edge = [frame.left(), frame.right()]
        .iter()
        .any(|edge| (pointer.x - edge).abs() <= OVERVIEW_EDGE);
    let zooms = matches!(drag, Some(OverviewDrag::Start(_) | OverviewDrag::End(_)));
    ui.ctx().set_cursor_icon(if near_edge || zooms {
        CursorIcon::ResizeHorizontal
    } else {
        CursorIcon::Grab
    });
}

/// Give what a drag with the press at `x` changes.
fn drag_at(state: &ArrangementUi, strip: Strip, frame: Rect, x: f32) -> OverviewDrag {
    let visible = state.view.visible_ticks();
    if (x - frame.left()).abs() <= OVERVIEW_EDGE {
        OverviewDrag::Start(state.view.scroll + visible)
    } else if (x - frame.right()).abs() <= OVERVIEW_EDGE {
        OverviewDrag::End(state.view.scroll)
    } else if frame.x_range().contains(x) {
        OverviewDrag::Move(strip.tick_of(x) - state.view.scroll)
    } else {
        OverviewDrag::Move(visible / 2.0)
    }
}

/// Move and zoom the view with the drags and the clicks on the strip.
fn move_view(ui: &Ui, state: &mut ArrangementUi, strip: Strip, frame: Rect, response: &Response) {
    let visible = state.view.visible_ticks();
    let press = ui.input(|input| input.pointer.press_origin());
    if response.drag_started()
        && let Some(position) = press.or_else(|| response.interact_pointer_pos())
    {
        state.overview.drag = Some(drag_at(state, strip, frame, position.x));
    }
    let pointer = response.interact_pointer_pos();
    if let (Some(drag), Some(pointer)) = (state.overview.drag, pointer) {
        let tick = strip.tick_of(pointer.x).max(0.0);
        // The shortest view of a drag of an edge: one beat.
        let shortest = f64::from(TICKS_PER_QUARTER);
        match drag {
            OverviewDrag::Move(offset) => state.view.scroll = (tick - offset).max(0.0),
            OverviewDrag::Start(end) => {
                (state.view).zoom_to_exact(tick.min(end - shortest).max(0.0), end);
            }
            OverviewDrag::End(start) => {
                (state.view).zoom_to_exact(start, tick.max(start + shortest));
            }
        }
        state.view.follow = false;
    }
    if response.drag_stopped() {
        state.overview.drag = None;
    }
    if response.clicked()
        && let Some(pointer) = pointer
    {
        state.view.scroll = (strip.tick_of(pointer.x) - visible / 2.0).max(0.0);
        state.view.follow = false;
    }
}
