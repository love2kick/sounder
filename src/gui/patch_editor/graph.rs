//! The graph of a patch: its picture.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, pos2, vec2,
};
use sounder_patch::ModuleId;
use sounder_patch::library::Rate;
use sounder_patch::model::{BOX_TITLE, BOX_WIDTH, Cable, Module};

use super::cache::{Ports, path_prefix};
use super::interact::Interaction;
use super::layout::{Layout, curve, signal_stroke, signal_text};
use super::menus::context_menu;
use super::{AUDIO_COLOR, CONTROL_COLOR, Drag, GRAPH_LABEL, Hit, OpenGraph, State, hover_id, zoom};
use crate::gui::actions::Action;
use crate::gui::info::Hint;

/// The color of a cable or a module with an error.
pub(super) const ERROR_COLOR: Color32 = Color32::from_rgb(230, 70, 70);

/// Paint a cable or a line of `points`: solid for each voice, dashed for all voices.
pub(super) fn paint_line(painter: &egui::Painter, points: Vec<Pos2>, stroke: Stroke, solid: bool) {
    if solid {
        painter.add(Shape::line(points, stroke));
    } else {
        painter.extend(Shape::dashed_line(&points, stroke, 6.0, 3.0));
    }
}

/// Show the graph of the open level in a canvas of `size`.
pub(super) fn graph(
    ui: &mut Ui,
    open: OpenGraph<'_>,
    state: &mut State,
    size: Vec2,
    actions: &mut Vec<Action>,
) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, enabled, GRAPH_LABEL));
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals().clone();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    // A window over the graph takes the wheel and the keys.
    let hovered = ui.rect_contains_pointer(rect);
    let selected = state.selected.clone();
    let layout = take_view(
        ui,
        open,
        state,
        (rect, &selected),
        pointer.filter(|_| hovered),
    );

    zoom::paint_grid(&painter, rect, state.camera, visuals.faint_bg_color);
    Interaction {
        open,
        layout: &layout,
        response: &response,
        path: state.path.clone(),
        state,
        actions,
    }
    .run(ui);
    let hit = pointer.filter(|_| hovered).and_then(|p| layout.hit(p));
    let picture = Picture {
        painter,
        visuals,
        rect,
        open,
        layout: &layout,
        state,
        response: &response,
        pointer,
        hit,
    };
    picture.cables();
    picture.boxes(ui);
    picture.drag();
    picture.texts(hovered);

    let menu_place = layout.to_graph(pointer.unwrap_or(rect.center()));
    if response.secondary_clicked() {
        state.menu = Some((menu_place, pointer.and_then(|p| layout.hit(p))));
    }
    let menu = state.menu;
    response.context_menu(|ui| {
        if let Some((place, target)) = menu {
            context_menu(ui, open, state, (place, target), actions);
        }
    });
}

/// Take the wheel and the zoom buttons, and give the places of the modules in `rect`
/// with the new view. `over` is the pointer over the graph, or `None`.
fn take_view<'a>(
    ui: &Ui,
    open: OpenGraph<'a>,
    state: &mut State,
    (rect, selected): (Rect, &'a [ModuleId]),
    over: Option<Pos2>,
) -> Layout<'a> {
    let mut request = state.zoom.take();
    if ui.rect_contains_pointer(rect) {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp(hover_id(), pass));
        request = zoom::take_input(ui, rect, &mut state.camera).or(request);
    }
    let moved = match &state.drag {
        Some(Drag::Move(delta)) => *delta,
        _ => Vec2::ZERO,
    };
    let mut layout = Layout {
        corner: rect.min,
        camera: state.camera,
        graph: open.graph,
        cache: open.cache,
        moved,
        selected,
    };
    if let Some(request) = request {
        let all = layout.area(open.graph.modules.iter().map(|m| m.id));
        let chosen = layout.area(selected.iter().copied());
        let anchor = over.unwrap_or(rect.center()) - rect.min;
        state
            .camera
            .apply(request, rect.size(), anchor, (all, chosen));
        layout.camera = state.camera;
    }
    layout
}

/// The picture of the graph in one frame.
struct Picture<'a> {
    painter: egui::Painter,
    visuals: egui::Visuals,
    /// The canvas on the screen.
    rect: Rect,
    open: OpenGraph<'a>,
    layout: &'a Layout<'a>,
    state: &'a State,
    /// The response of the canvas: it shows the hints.
    response: &'a Response,
    pointer: Option<Pos2>,
    /// The thing under the pointer.
    hit: Option<Hit>,
}

impl Picture<'_> {
    /// Paint the cables: they are under the boxes.
    fn cables(&self) {
        for (index, cable) in self.open.graph.cables.iter().enumerate() {
            if self.is_taken(cable) {
                continue;
            }
            let Some(points) = self.layout.cable(index) else {
                continue;
            };
            let bounds = Rect::from_points(&points);
            if !bounds.intersects(self.rect) {
                continue;
            }
            let signal = self.signal(cable.from, cable.output);
            let (mut stroke, solid) = signal_stroke(signal);
            let error = self.open.cache.bad_cables.get(&index);
            if error.is_some() {
                stroke.color = ERROR_COLOR;
            }
            let hovered = self.hit == Some(Hit::Cable(index));
            if self.state.cable == Some(index) || hovered {
                stroke.width += 1.5;
            }
            paint_line(&self.painter, points, stroke, solid);
            if hovered {
                let text = self.cable_text(cable, signal, error);
                self.response.clone().hint(text);
            }
        }
    }

    /// Give the signal of output `output` of module `id`.
    fn signal(&self, id: ModuleId, output: u8) -> Option<(Rate, bool)> {
        self.open.cache.signal(self.open.graph, id, output)
    }

    /// Tell if the drag took `cable` off its input: it follows the pointer.
    fn is_taken(&self, cable: &Cable) -> bool {
        matches!(&self.state.drag, Some(Drag::Cable { from, taken: Some(taken) })
            if *from == (cable.from, cable.output) && *taken == (cable.to, cable.input))
    }

    /// Give the hint of a cable: its error, its ends and its `signal`.
    fn cable_text(
        &self,
        cable: &Cable,
        signal: Option<(Rate, bool)>,
        error: Option<&String>,
    ) -> String {
        let title = |id: ModuleId| self.open.title(id);
        let ports = |id: ModuleId| self.open.cache.ports.get(&id);
        let output = ports(cable.from)
            .and_then(|p| p.outputs.get(usize::from(cable.output)))
            .map_or("?", |p| p.0.as_str());
        let input = ports(cable.to)
            .and_then(|p| p.inputs.get(usize::from(cable.input)))
            .map_or("?", |p| p.0.as_str());
        let text = format!(
            "{}.{output} → {}.{input}: {}. Click to select it, Delete removes it, \
             right-click for more.",
            title(cable.from),
            title(cable.to),
            signal_text(signal)
        );
        match error {
            Some(error) => format!("{error}\n{text}"),
            None => text,
        }
    }

    /// Paint the boxes with their titles and their ports.
    fn boxes(&self, ui: &Ui) {
        for module in &self.open.graph.modules {
            let Some(rect) = self.layout.rect(module.id) else {
                continue;
            };
            if !rect.intersects(self.rect) {
                continue;
            }
            let small = crate::gui::small_font(ui.style());
            let port_text = self.state.camera.text_size(small.size);
            let problems = self.open.cache.problems.get(&module.id);
            let title_rect = self.frame(module, rect, port_text.is_some());
            self.title(module, title_rect, port_text.is_some());
            let port_font = port_text.map(|size| FontId::new(size, small.family.clone()));
            let ports = &self.open.cache.ports[&module.id];
            self.ports(module.id, rect, ports, port_font);
            if let Some(problems) = problems
                && self.hit == Some(Hit::Module(module.id))
            {
                self.response.clone().hint(problems.join("\n"));
            }
        }
    }

    /// Paint the box of `module` in `rect` with its outline. Give the place of the title.
    /// `names` tells if the ports show their names.
    fn frame(&self, module: &Module, rect: Rect, names: bool) -> Rect {
        let visuals = &self.visuals;
        let selected = self.state.selected.contains(&module.id);
        let fill = if selected {
            visuals.selection.bg_fill
        } else {
            visuals.widgets.inactive.bg_fill
        };
        self.painter.rect_filled(rect, 4.0, fill);
        // Without the port names, the title gets the whole box.
        let title_rect = if names {
            let size = vec2(BOX_WIDTH, BOX_TITLE) * self.state.camera.zoom();
            Rect::from_min_size(rect.min, size)
        } else {
            rect
        };
        // A selected box keeps its color when the title has the whole box.
        if names || !selected {
            let fill = visuals.widgets.active.bg_fill;
            self.painter.rect_filled(title_rect, 4.0, fill);
        }
        let outline = match self.open.cache.problems.get(&module.id) {
            Some(_) => Stroke::new(2.0, ERROR_COLOR),
            None if self.hit == Some(Hit::Module(module.id)) => visuals.widgets.hovered.fg_stroke,
            None => Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color),
        };
        self.painter
            .rect_stroke(rect, 4.0, outline, StrokeKind::Inside);
        title_rect
    }

    /// Paint the title of `module` in `rect`, and "≡" for a module of each voice. A title
    /// without room shows as a hint.
    fn title(&self, module: &Module, rect: Rect, names: bool) {
        let cache = self.open.cache;
        let mut title = module.title();
        if module.sub.is_some() {
            title = format!("▣ {title}");
        }
        let font = zoom::title_size(self.state.camera, rect);
        if let Some(size) = font {
            self.painter.text(
                rect.left_center() + vec2(5.0, 0.0),
                Align2::LEFT_CENTER,
                fit(&title, zoom::chars_in(rect.width() - 10.0, size)),
                FontId::proportional(size),
                self.visuals.strong_text_color(),
            );
        } else if self.hit == Some(Hit::Module(module.id))
            && !cache.problems.contains_key(&module.id)
        {
            self.response.clone().hint(title);
        }
        let poly = cache
            .analysis
            .signals
            .get(&format!("{}{}", path_prefix(&self.state.path), module.id))
            .is_some_and(|s| s.poly);
        if let Some(size) = font.filter(|_| poly && names) {
            self.painter.text(
                rect.right_center() - vec2(4.0, 0.0),
                Align2::RIGHT_CENTER,
                "≡",
                FontId::proportional(size),
                self.visuals.weak_text_color(),
            );
        }
    }

    /// Paint the ports of module `id` at the edges of its box `rect`, with their names in `font`.
    fn ports(&self, id: ModuleId, rect: Rect, ports: &Ports, font: Option<FontId>) {
        let zoom = self.state.camera.zoom();
        let radius = (3.5 * zoom).max(1.5);
        let port_name = |at: Pos2, align: Align2, name: &str| {
            let Some(font) = &font else { return };
            let side = if align == Align2::LEFT_CENTER {
                6.0
            } else {
                -6.0
            };
            self.painter.text(
                at + vec2(side * zoom, 0.0),
                align,
                fit(name, 11),
                font.clone(),
                self.visuals.text_color(),
            );
        };
        for (port, (name, rate)) in ports.inputs.iter().enumerate() {
            let at = pos2(rect.left(), self.layout.port_y(rect, port as u8));
            let color = match rate {
                Rate::Audio => AUDIO_COLOR,
                Rate::Control => CONTROL_COLOR,
            };
            self.painter.circle_filled(at, radius, color);
            port_name(at, Align2::LEFT_CENTER, name);
        }
        for (port, (name, _)) in ports.outputs.iter().enumerate() {
            let at = pos2(rect.right(), self.layout.port_y(rect, port as u8));
            let (stroke, _) = signal_stroke(self.signal(id, port as u8));
            self.painter.circle_filled(at, radius, stroke.color);
            port_name(at, Align2::RIGHT_CENTER, name);
        }
    }

    /// Paint the drag: a new cable follows the pointer, a selection rectangle shows its area.
    fn drag(&self) {
        let camera = self.state.camera;
        match &self.state.drag {
            Some(Drag::Cable {
                from: (from, output),
                ..
            }) => {
                let start = self.layout.output(*from, *output);
                if let (Some(start), Some(end)) = (start, self.pointer) {
                    let (stroke, solid) = signal_stroke(self.signal(*from, *output));
                    let points = curve(start, end, camera.zoom());
                    paint_line(&self.painter, points, stroke, solid);
                }
            }
            Some(Drag::Select(start)) => {
                if let Some(end) = self.pointer {
                    let area = Rect::from_two_pos(camera.to_screen(self.rect.min, *start), end);
                    let stroke = self.visuals.selection.stroke;
                    self.painter
                        .rect_stroke(area, 2.0, stroke, StrokeKind::Inside);
                }
            }
            _ => {}
        }
    }

    /// Show the text of an empty graph, and the hint of the free area.
    fn texts(&self, hovered: bool) {
        if self.open.graph.modules.is_empty() {
            self.painter.text(
                self.rect.center(),
                Align2::CENTER_CENTER,
                "Right-click or \"+ Module\" to add a module",
                FontId::proportional(13.0),
                self.visuals.weak_text_color(),
            );
        }
        if hovered && self.hit.is_none() && self.state.drag.is_none() {
            self.response.clone().hint(
                "The modules of the patch. Drag from an output (right) to an input (left): a cable. \
                 Drag a box to move it, drag the empty graph or turn the wheel to move the view. \
                 Shift+drag: select. Ctrl+wheel: zoom. \
                 Orange: audio, blue: control. Solid: each voice, dashed: one for all voices.",
            );
        }
    }
}

/// Give `text` with at most `chars` characters, with "…" at a cut.
pub(super) fn fit(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        text.to_owned()
    } else {
        let cut: String = text.chars().take(chars.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}
