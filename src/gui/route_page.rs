//! The Route page of the Synth v2 panel: the voice route as a graph.
//!
//! Each block of a voice is a box: the oscillators, the sub, the noise and
//! the ring modulation on the left, the two filters, the four insert effects
//! and the output on the right. An output port sits on the right edge of a
//! box, an input port on the left edge. A drag from an output port to a box
//! links the two blocks. The level of a link sits on its middle: a drag up
//! or down changes it, a right-click gives fixed levels and "Remove link".
//! Where links crowd, a dot takes the place of the level until the mouse is on it.
//! The links that read the frame before (feedback) are orange, the links
//! into an oscillator (phase modulation) are violet. Each change is one undo
//! step "Voice route". A click on a box selects it: the panel shows its knobs.
//!
//! A route without links plays the fixed flow (the "Filter routing"
//! parameter). The page then shows the links of the fixed flow, and the
//! first change starts from them.

use eframe::egui::{
    self, Align2, Color32, FontId, Id, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2,
};
use sounder_core::route::{LEVEL_RANGE, Link, Node, RoutePatch};
use sounder_dsp::synth2::route::Schedule;
use sounder_engine::TrackId;

use super::actions::{Action, SynthAction};
use crate::controller::mods::ModOwner;
use crate::controller::{Controller, RoutePreset};
use crate::gui::info::Hint;

/// The size of the graph in points.
pub const GRAPH_SIZE: [f32; 2] = [470.0, 168.0];

/// The name of the graph for the screen readers and the window tests.
pub const GRAPH_LABEL: &str = "Voice route";

/// The size of a node box in points.
const BOX: [f32; 2] = [64.0, 20.0];

/// The distance in points from a port that grabs it.
const PORT_GRAB: f32 = 9.0;

/// The change of a level for one point of a vertical drag.
const LEVEL_PER_POINT: f32 = 0.01;

/// The fixed levels of the right-click menu of a link.
const MENU_LEVELS: [f32; 6] = [2.0, 1.0, 0.5, 0.25, -0.5, -1.0];

/// The color of a link that reads the frame before.
const FEEDBACK_COLOR: Color32 = Color32::from_rgb(240, 150, 60);

/// The color of a link into an oscillator.
const PHASE_COLOR: Color32 = Color32::from_rgb(180, 120, 240);

/// Give the top left corner of the box of `node` in the graph, from the top left of the graph.
fn place(node: Node) -> [f32; 2] {
    match node {
        Node::Osc(n) => [8.0, 4.0 + 28.0 * f32::from(n)],
        Node::Sub => [8.0, 88.0],
        Node::Noise => [8.0, 116.0],
        Node::Ring => [8.0, 144.0],
        Node::Filter(n) => [136.0, 36.0 + 72.0 * f32::from(n)],
        Node::Insert(n) => [264.0, 4.0 + 44.0 * f32::from(n)],
        Node::Out => [394.0, 114.0],
    }
}

/// The places of the nodes of one graph on the screen.
struct Layout {
    origin: Pos2,
}

impl Layout {
    /// Give the box of `node` on the screen.
    fn rect(&self, node: Node) -> Rect {
        let [x, y] = place(node);
        Rect::from_min_size(self.origin + vec2(x, y), vec2(BOX[0], BOX[1]))
    }

    /// Give the output port of `node`: the middle of its right edge.
    fn output(&self, node: Node) -> Pos2 {
        self.rect(node).right_center()
    }

    /// Give the input port of `node`: the middle of its left edge.
    fn input(&self, node: Node) -> Pos2 {
        self.rect(node).left_center()
    }

    /// Give the node whose box (with a margin) holds `pos`.
    fn node_at(&self, pos: Pos2) -> Option<Node> {
        Node::ALL
            .into_iter()
            .find(|node| self.rect(*node).expand(4.0).contains(pos))
    }

    /// Give the points of the curve of a link from `from` to `to`.
    fn curve(&self, from: Node, to: Node) -> [Pos2; 4] {
        let (start, end) = (self.output(from), self.input(to));
        let reach = ((end.x - start.x).abs() * 0.5).max(40.0);
        // A link back to the left goes round below the boxes.
        let drop = if end.x <= start.x { 24.0 } else { 0.0 };
        [
            start,
            start + vec2(reach, drop),
            end - vec2(reach, -drop),
            end,
        ]
    }
}

/// Give the point at `t` (0 to 1) of a cubic Bezier curve.
fn bezier(p: &[Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    let x = p.iter().zip(w).map(|(p, w)| p.x * w).sum();
    let y = p.iter().zip(w).map(|(p, w)| p.y * w).sum();
    pos2(x, y)
}

/// The size of the level label of a link in points.
const LABEL: [f32; 2] = [34.0, 14.0];

/// The places on a link curve where its level label can sit, the best first.
const LABEL_PLACES: [f32; 7] = [0.5, 0.38, 0.62, 0.26, 0.74, 0.15, 0.85];

/// Give the places of the level labels of `links` in their order: for
/// each link the center and `true` at the first place of [`LABEL_PLACES`]
/// where the label covers no box and no label before it. A link with no
/// such place gets the middle of its curve and `false`: its label shows
/// only under the mouse, so the texts never cover each other.
fn label_places(layout: &Layout, links: &[Link]) -> Vec<(Pos2, bool)> {
    let boxes: Vec<Rect> = Node::ALL.iter().map(|node| layout.rect(*node)).collect();
    let mut placed: Vec<Rect> = Vec::with_capacity(links.len());
    links
        .iter()
        .map(|link| {
            let points = layout.curve(link.from, link.to);
            let label =
                |t: f32| Rect::from_center_size(bezier(&points, t), vec2(LABEL[0], LABEL[1]));
            let free = |rect: &Rect| {
                !boxes
                    .iter()
                    .chain(&placed)
                    .any(|other| other.intersects(*rect))
            };
            match LABEL_PLACES.into_iter().map(label).find(free) {
                Some(rect) => {
                    placed.push(rect);
                    (rect.center(), true)
                }
                None => (bezier(&points, 0.5), false),
            }
        })
        .collect()
}

/// Give the text of a level: a percent.
pub fn level_text(level: f32) -> String {
    format!("{:.0}%", level * 100.0)
}

/// The state of a drag on the graph, in the memory of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    /// A new link from the output of a node.
    Link(Node),
    /// The level of a link (from, to, level now).
    Level(Node, Node, f32),
}

/// Give the ID of the drag state of the graph of `track`.
fn drag_id(track: TrackId) -> Id {
    Id::unique(("synth2 route drag", track.0))
}

/// Give the ID of the selected node of the graph of `track`.
fn selection_id(track: TrackId) -> Id {
    Id::unique(("synth2 route selection", track.0))
}

/// Give the selected node of the graph of `track` (FX 1 at the start).
pub fn selected(ui: &Ui, track: TrackId) -> Node {
    ui.data(|d| d.get_temp(selection_id(track)))
        .unwrap_or(Node::Insert(0))
}

/// Select `node` in the graph of `track`.
pub fn select(ui: &Ui, track: TrackId, node: Node) {
    ui.data_mut(|d| d.insert_temp(selection_id(track), node));
}

/// Show the preset buttons of the route of `track` in a column.
pub fn presets(ui: &mut Ui, controller: &Controller, track: TrackId, actions: &mut Vec<Action>) {
    let owner = ModOwner::Track(track);
    let empty = controller.route(owner).is_ok_and(|r| r.links.is_empty());
    ui.vertical(|ui| {
        for (preset, text, hint) in [
            (
                RoutePreset::Serial,
                "Serial",
                "The fixed flow: all sources into filter 1, filter 2 after filter 1. Removes the links.",
            ),
            (
                RoutePreset::Parallel,
                "Parallel",
                "The fixed flow: all sources into filter 1 and filter 2 next to each other. Removes the links.",
            ),
            (
                RoutePreset::FilterIntoFx,
                "Filter → FX",
                "The sources into filter 1, filter 2, FX 1 and FX 2. FX 1 and FX 2 get a drive and a delay when they are off.",
            ),
        ] {
            if ui.small_button(text).hint(hint).clicked() {
                actions.push(SynthAction::RoutePreset(owner, preset).into());
            }
        }
        if ui
            .add_enabled(!empty, egui::Button::new("Reset").small())
            .hint("Remove all links: the fixed flow of \"Filter routing\" plays. The drawn filter curves stay.")
            .on_disabled_hover_text("The route has no links: the fixed flow plays")
            .clicked()
        {
            actions.push(SynthAction::ClearRoute(owner).into());
        }
        let text = if empty {
            "Fixed flow"
        } else {
            "Drawn route"
        };
        ui.label(egui::RichText::new(text).small().weak());
    });
}

/// Show the graph of the voice route of the Synth v2 of `track`.
pub fn graph(ui: &mut Ui, controller: &Controller, track: TrackId, actions: &mut Vec<Action>) {
    let owner = ModOwner::Track(track);
    let Ok(links) = controller.route_links(owner) else {
        return;
    };
    let delayed = Schedule::compile(&RoutePatch {
        links: links.clone(),
        ..RoutePatch::default()
    })
    .delayed_links();
    let (rect, response) =
        ui.allocate_exact_size(vec2(GRAPH_SIZE[0], GRAPH_SIZE[1]), Sense::click_and_drag());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, enabled, GRAPH_LABEL));
    let response = response.hint(
        "The voice route. Drag from the dot on the right of a box to another box: a link. \
         Drag the level of a link up or down, right-click it for more. Click a box: its knobs. \
         Orange: feedback (the frame before). Violet: phase modulation of an oscillator.",
    );
    let layout = Layout { origin: rect.min };
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals().clone();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let mut drag: Option<Drag> = ui.data(|d| d.get_temp(drag_id(track)));
    let pointer = response.interact_pointer_pos();

    // A press on an output port starts a new link. A press on a box selects it.
    let press = ui.input(|i| i.pointer.press_origin());
    if response.drag_started()
        && let Some(pos) = press.or(pointer)
    {
        drag = Node::ALL
            .into_iter()
            .filter(|n| n.gives_output())
            .find(|n| layout.output(*n).distance(pos) <= PORT_GRAB)
            .map(Drag::Link);
    }
    if response.clicked()
        && let Some(node) = pointer.and_then(|pos| layout.node_at(pos))
    {
        ui.data_mut(|d| d.insert_temp(selection_id(track), node));
    }
    let selected = selected(ui, track);

    // The links with their levels.
    let places = label_places(&layout, &links);
    for (link, (at, shown)) in links.iter().zip(places) {
        let level = match drag {
            Some(Drag::Level(from, to, level)) if from == link.from && to == link.to => level,
            _ => link.level,
        };
        let color = if matches!(link.to, Node::Osc(_)) {
            PHASE_COLOR
        } else if delayed.contains(&(link.from, link.to)) {
            FEEDBACK_COLOR
        } else {
            visuals.selection.stroke.color
        };
        let points = layout.curve(link.from, link.to);
        let width = 1.0 + 1.5 * level.abs().min(1.0);
        painter.add(Shape::CubicBezier(
            egui::epaint::CubicBezierShape::from_points_stroke(
                points,
                false,
                Color32::TRANSPARENT,
                Stroke::new(width, color),
            ),
        ));
        let label = Label { at, shown, level };
        level_label(ui, &painter, track, link, label, &mut drag, actions);
    }

    // The boxes and their ports.
    for node in Node::ALL {
        let node_rect = layout.rect(node);
        let fill = if node == selected {
            visuals.selection.bg_fill
        } else {
            visuals.widgets.inactive.bg_fill
        };
        painter.rect_filled(node_rect, 4.0, fill);
        painter.text(
            node_rect.center(),
            Align2::CENTER_CENTER,
            node.name(),
            FontId::proportional(11.0),
            visuals.strong_text_color(),
        );
        let port = visuals.widgets.active.fg_stroke.color;
        if node.takes_input() {
            painter.circle_filled(layout.input(node), 3.0, port);
        }
        if node.gives_output() {
            painter.circle_filled(layout.output(node), 3.5, port);
        }
    }

    // A new link follows the mouse, and the release on a box makes it.
    if let Some(Drag::Link(from)) = drag {
        if let Some(pos) = ui.ctx().pointer_latest_pos() {
            painter.line_segment(
                [layout.output(from), pos],
                Stroke::new(1.5, visuals.strong_text_color()),
            );
        }
        if response.drag_stopped() {
            let target = ui
                .ctx()
                .pointer_latest_pos()
                .and_then(|pos| layout.node_at(pos))
                .filter(|to| *to != from && to.takes_input());
            if let Some(to) = target {
                let level = links
                    .iter()
                    .find(|l| l.from == from && l.to == to)
                    .map_or(1.0, |l| l.level);
                actions.push(SynthAction::LinkNodes(owner, from, to, level).into());
            }
            drag = None;
        }
    }
    ui.data_mut(|d| match drag {
        Some(drag) => {
            d.insert_temp(drag_id(track), drag);
        }
        None => d.remove::<Drag>(drag_id(track)),
    });
}

/// The place and the level of the level label of a link.
#[derive(Debug, Clone, Copy)]
struct Label {
    at: Pos2,
    /// Tells if the label has room: else it shows only under the mouse.
    shown: bool,
    level: f32,
}

/// Show the level label of `link`: a drag changes it (one undo step at
/// the release), a right-click gives fixed levels and the removal.
fn level_label(
    ui: &mut Ui,
    painter: &egui::Painter,
    track: TrackId,
    link: &Link,
    label: Label,
    drag: &mut Option<Drag>,
    actions: &mut Vec<Action>,
) {
    let owner = ModOwner::Track(track);
    let level = label.level;
    let rect = Rect::from_center_size(label.at, vec2(LABEL[0], LABEL[1]));
    let id = Id::unique(("synth2 route level", track.0, link.from, link.to));
    let response = ui
        .interact(rect, id, Sense::click_and_drag())
        .hint(format!(
            "{} → {}: level {}. Drag up or down to change it, double-click for 100 %, right-click for more.",
            link.from,
            link.to,
            level_text(level)
        ));
    let visuals = ui.visuals();
    let active = response.hovered() || response.dragged();
    if label.shown || active {
        let fill = if active {
            visuals.widgets.hovered.bg_fill
        } else {
            visuals.widgets.noninteractive.bg_fill
        };
        painter.rect_filled(rect, 3.0, fill);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            level_text(level),
            super::small_font(ui.style()),
            visuals.text_color(),
        );
    } else {
        painter.circle_filled(rect.center(), 3.0, visuals.widgets.inactive.fg_stroke.color);
    }
    if response.drag_started() {
        *drag = Some(Drag::Level(link.from, link.to, link.level));
    }
    if response.dragged()
        && let Some(Drag::Level(_, _, value)) = drag
    {
        *value = (*value - response.drag_delta().y * LEVEL_PER_POINT)
            .clamp(LEVEL_RANGE.0, LEVEL_RANGE.1);
    }
    if response.drag_stopped()
        && let Some(Drag::Level(from, to, value)) = drag.take()
    {
        actions
            .push(SynthAction::LinkNodes(owner, from, to, (value * 100.0).round() / 100.0).into());
    }
    if response.double_clicked() {
        actions.push(SynthAction::LinkNodes(owner, link.from, link.to, 1.0).into());
    }
    response.context_menu(|ui| {
        for value in MENU_LEVELS {
            if ui.button(format!("Level {}", level_text(value))).clicked() {
                actions.push(SynthAction::LinkNodes(owner, link.from, link.to, value).into());
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Remove link").clicked() {
            actions.push(SynthAction::UnlinkNodes(owner, link.from, link.to).into());
            ui.close();
        }
    });
}

/// Give the output port (`output`) or the input port of `node` and the
/// level label of the link from `from` to `to` among `links`, from the top
/// left of the graph.
#[cfg(test)]
pub fn test_points(
    node: Node,
    output: bool,
    link: (Node, Node),
    links: &[Link],
) -> (egui::Vec2, egui::Vec2) {
    let layout = Layout { origin: Pos2::ZERO };
    let port = if output {
        layout.output(node)
    } else {
        layout.input(node)
    };
    let middle = links
        .iter()
        .position(|l| (l.from, l.to) == link)
        .map_or(Pos2::ZERO, |n| label_places(&layout, links)[n].0);
    (port.to_vec2(), middle.to_vec2())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_fit_in_the_graph_and_do_not_overlap() {
        let layout = Layout { origin: Pos2::ZERO };
        let graph = Rect::from_min_size(Pos2::ZERO, vec2(GRAPH_SIZE[0], GRAPH_SIZE[1]));
        for (n, a) in Node::ALL.iter().enumerate() {
            assert!(graph.contains_rect(layout.rect(*a)), "{a}");
            for b in &Node::ALL[n + 1..] {
                assert!(!layout.rect(*a).intersects(layout.rect(*b)), "{a} {b}");
            }
            assert_eq!(layout.node_at(layout.rect(*a).center()), Some(*a));
        }
        assert_eq!(level_text(-0.5), "-50%");
        let curve = layout.curve(Node::Osc(0), Node::Filter(0));
        assert_eq!(bezier(&curve, 0.0), layout.output(Node::Osc(0)));
        assert_eq!(bezier(&curve, 1.0), layout.input(Node::Filter(0)));
    }
}
