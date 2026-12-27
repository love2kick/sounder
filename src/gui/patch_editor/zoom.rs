//! The zoom of the graph of a Sounder Patch.
//!
//! A [`Camera`] turns the places of the graph into places on the screen and
//! back. It is a state of the window: the project does not have it. The wheel
//! with Ctrl zooms at the pointer. The keys are the zoom keys of the
//! Arrangement view: they go to the graph while the pointer is on it
//! ([`ask`]).

use eframe::egui::{self, Context, Id, Pos2, Rect, Ui, Vec2, vec2};
use sounder_ui::cell;

use super::has_keys;
use crate::gui::info::Hint;

/// The smallest zoom: a large patch fits a small panel.
pub const MIN_ZOOM: f32 = 0.1;

/// The largest zoom.
pub const MAX_ZOOM: f32 = 3.0;

/// The largest zoom of "Zoom to the selection".
const MAX_SELECTION_ZOOM: f32 = 2.0;

/// The factor of one zoom key, as in the Arrangement view.
const KEY_FACTOR: f32 = 1.5;

/// The free space around the modules after "Fit", in points.
const MARGIN: f32 = 16.0;

/// The smallest font size that people can read, in points.
const READABLE: f32 = 7.0;

/// The size of a module title at 100 %, in points.
const TITLE_SIZE: f32 = 11.0;

/// The fewest characters of a title that still tell something.
const MIN_CHARS: usize = 5;

/// The characters of the zoom value: `300 %`.
const VALUE_CHARS: usize = 5;

/// A change of the zoom that the user asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// One step nearer.
    In,
    /// One step away.
    Out,
    /// Show all modules.
    Fit,
    /// Show the selected modules.
    Selection,
    /// Go to 100 %.
    Full,
}

/// The part of a graph that its view shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// The place of the graph origin from the top left of the view, in points.
    pub pan: Vec2,
    zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 1.0,
        }
    }
}

impl Camera {
    /// Give the zoom: 1.0 is 100 %.
    pub fn zoom(self) -> f32 {
        self.zoom
    }

    /// Give the place on the screen of the graph place `pos` in a view at `corner`.
    pub fn to_screen(self, corner: Pos2, pos: Pos2) -> Pos2 {
        corner + self.pan + pos.to_vec2() * self.zoom
    }

    /// Give the graph place under the screen place `pos` in a view at `corner`.
    pub fn to_graph(self, corner: Pos2, pos: Pos2) -> Pos2 {
        ((pos - corner - self.pan) / self.zoom).to_pos2()
    }

    /// Change the zoom by `factor`. The graph place at `anchor` (from the top
    /// left of the view) stays there.
    pub fn zoom_by(&mut self, factor: f32, anchor: Vec2) {
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.pan = anchor - (anchor - self.pan) * (zoom / self.zoom);
        self.zoom = zoom;
    }

    /// Show `area` of the graph in the middle of a view of `size`, with a zoom
    /// of at most `largest`.
    pub fn show_area(&mut self, area: Rect, size: Vec2, largest: f32) {
        let room = (size - Vec2::splat(2.0 * MARGIN)).max(Vec2::splat(1.0));
        let whole = area.size().max(Vec2::splat(1.0));
        let zoom = (room.x / whole.x).min(room.y / whole.y);
        self.zoom = zoom.clamp(MIN_ZOOM, largest);
        self.pan = size * 0.5 - area.center().to_vec2() * self.zoom;
    }

    /// Do `request` in a view of `size`. `anchor` stays at its place. `all`
    /// and `selected` are the areas of the modules, if there are some.
    pub fn apply(
        &mut self,
        request: Request,
        size: Vec2,
        anchor: Vec2,
        (all, selected): (Option<Rect>, Option<Rect>),
    ) {
        match request {
            Request::In => self.zoom_by(KEY_FACTOR, anchor),
            Request::Out => self.zoom_by(1.0 / KEY_FACTOR, anchor),
            Request::Full => self.zoom_by(1.0 / self.zoom, size * 0.5),
            Request::Fit | Request::Selection => {
                let selected = selected.filter(|_| request == Request::Selection);
                match (selected, all) {
                    (Some(area), _) => self.show_area(area, size, MAX_SELECTION_ZOOM),
                    (None, Some(area)) => self.show_area(area, size, 1.0),
                    (None, None) => *self = Self::default(),
                }
            }
        }
    }

    /// Give the font size of a text of `size` points in the graph, or `None`
    /// if nobody can read it at this zoom.
    pub fn text_size(self, size: f32) -> Option<f32> {
        let size = size * self.zoom;
        (size >= READABLE).then_some(font_step(size))
    }

    /// Give the distance of the lines of the background for lines at each
    /// `step` of the graph: the lines never come close together.
    pub fn grid(self, step: f32) -> f32 {
        let mut distance = step * self.zoom;
        while distance < step * 0.5 {
            distance *= 2.0;
        }
        distance
    }
}

/// Give `size` in half points: a zoom with the wheel then makes few font sizes,
/// and the font texture stays small.
fn font_step(size: f32) -> f32 {
    (size * 2.0).round() * 0.5
}

/// Give the font size of the title of a module in the bar `bar`: at least a
/// size that people can read. `None` if the bar has no room for it.
pub(super) fn title_size(camera: Camera, bar: Rect) -> Option<f32> {
    let size = font_step((TITLE_SIZE * camera.zoom()).max(READABLE + 1.0));
    (bar.height() >= size && chars_in(bar.width() - 10.0, size) >= MIN_CHARS).then_some(size)
}

/// Give the characters of a font of `size` points that fit into `width` points.
pub fn chars_in(width: f32, size: f32) -> usize {
    (width / (size * 0.5)).max(1.0) as usize
}

/// The ID of the request of the keys in the egui memory.
fn request_id() -> Id {
    Id::unique("patch graph zoom request")
}

/// Give the zoom `request` of the keys to the graph under the pointer. Give
/// `false` if the pointer is not on a graph: the keys belong to another view.
pub fn ask(ctx: &Context, request: Request) -> bool {
    let on_graph = has_keys(ctx);
    if on_graph {
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(request_id(), (pass, request)));
    }
    on_graph
}

/// Take the request of the keys. The graph under the pointer calls this.
pub(super) fn take(ctx: &Context) -> Option<Request> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let request = d.get_temp::<(u64, Request)>(request_id());
        d.remove::<(u64, Request)>(request_id());
        request.filter(|(asked, _)| asked + 1 >= pass)
    })
    .map(|(_, request)| request)
}

/// Show "Fit", "100 %" and the value of the zoom. Give the request of a click.
pub(super) fn buttons(ui: &mut Ui, camera: Camera) -> Option<Request> {
    let mut request = None;
    if ui
        .small_button("Fit")
        .hint("Show all modules (Ctrl+0 with the pointer on the graph)")
        .clicked()
    {
        request = Some(Request::Fit);
    }
    if ui
        .small_button("100 %")
        .hint("Show the graph at 100 %")
        .clicked()
    {
        request = Some(Request::Full);
    }
    let value = format!("{:.0} %", camera.zoom() * 100.0);
    cell::small_value_text(ui, &value, VALUE_CHARS).hint(
        "The zoom of the graph. Ctrl+wheel: zoom at the pointer. Ctrl+= and Ctrl+-: larger and \
         smaller, with the pointer on the graph.",
    );
    request
}

/// Take the wheel and the keys for the graph in `rect` under the pointer:
/// Ctrl with the wheel zooms at the pointer, the wheel moves the view.
/// Give the request of the keys.
pub(super) fn take_input(ui: &Ui, rect: Rect, camera: &mut Camera) -> Option<Request> {
    let (pointer, scroll, factor) =
        ui.input(|i| (i.pointer.hover_pos(), i.smooth_scroll_delta, i.zoom_delta()));
    camera.pan += scroll;
    if factor != 1.0
        && let Some(pointer) = pointer
    {
        camera.zoom_by(factor, pointer - rect.min);
    }
    take(ui.ctx())
}

/// Paint the lines of the background of the view `rect`: they move and zoom
/// with the graph.
pub(super) fn paint_grid(
    painter: &egui::Painter,
    rect: Rect,
    camera: Camera,
    color: egui::Color32,
) {
    let grid = camera.grid(40.0);
    let stroke = egui::Stroke::new(1.0, color);
    let mut x = rect.left() + camera.pan.x.rem_euclid(grid);
    while x < rect.right() {
        painter.vline(x, rect.y_range(), stroke);
        x += grid;
    }
    let mut y = rect.top() + camera.pan.y.rem_euclid(grid);
    while y < rect.bottom() {
        painter.hline(rect.x_range(), y, stroke);
        y += grid;
    }
}

/// Give the place where the top left of a new module goes: near the top left of the view.
pub(super) fn new_module_place(camera: Camera) -> Pos2 {
    camera.to_graph(Pos2::ZERO, vec2(160.0, 120.0).to_pos2())
}

#[cfg(test)]
mod tests;
