//! The places of the modules, the ports and the cables of a graph on the screen.

use eframe::egui::{Color32, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use sounder_patch::ModuleId;
use sounder_patch::library::Rate;
use sounder_patch::model::{BOX_TITLE, BOX_WIDTH, Graph, PORT_ROW};

use super::cache::Cache;
use super::zoom::Camera;
use super::{AUDIO_COLOR, CONTROL_COLOR, Hit};

/// The distance in points from a port that grabs it.
const PORT_GRAB: f32 = 7.0;

/// The distance in points from a cable that grabs it.
const CABLE_GRAB: f32 = 5.0;

/// The points of a drawn cable curve.
const CURVE_POINTS: usize = 16;

/// The places of the modules of the open graph on the screen.
pub(super) struct Layout<'a> {
    /// The top left of the view on the screen.
    pub(super) corner: Pos2,
    pub(super) camera: Camera,
    pub(super) graph: &'a Graph,
    pub(super) cache: &'a Cache,
    /// The move of the selected modules in graph points while a drag moves them.
    pub(super) moved: Vec2,
    pub(super) selected: &'a [ModuleId],
}

impl Layout<'_> {
    /// Give the box of module `id` on the screen.
    pub(super) fn rect(&self, id: ModuleId) -> Option<Rect> {
        let module = self.graph.module(id)?;
        let ports = self.cache.ports.get(&id)?;
        let rows = ports.inputs.len().max(ports.outputs.len()).max(1);
        let mut min = pos2(module.position.0, module.position.1);
        if self.selected.contains(&id) {
            min += self.moved;
        }
        Some(Rect::from_min_size(
            self.camera.to_screen(self.corner, min),
            vec2(BOX_WIDTH, BOX_TITLE + PORT_ROW * rows as f32 + 4.0) * self.camera.zoom(),
        ))
    }

    /// Give the graph place under the screen place `pos`.
    pub(super) fn to_graph(&self, pos: Pos2) -> Pos2 {
        self.camera.to_graph(self.corner, pos)
    }

    /// Give the area of the modules `ids` in graph points, or `None` without modules.
    pub(super) fn area(&self, ids: impl Iterator<Item = ModuleId>) -> Option<Rect> {
        ids.filter_map(|id| self.rect(id))
            .reduce(|a, b| a.union(b))
            .map(|r| Rect::from_min_max(self.to_graph(r.min), self.to_graph(r.max)))
    }

    /// Give the height of port row `port` of the box `rect`.
    pub(super) fn port_y(&self, rect: Rect, port: u8) -> f32 {
        rect.top() + (BOX_TITLE + PORT_ROW * (f32::from(port) + 0.5)) * self.camera.zoom()
    }

    /// Give the place of input port `port` of `id`.
    pub(super) fn input(&self, id: ModuleId, port: u8) -> Option<Pos2> {
        let rect = self.rect(id)?;
        Some(pos2(rect.left(), self.port_y(rect, port)))
    }

    /// Give the place of output port `port` of `id`.
    pub(super) fn output(&self, id: ModuleId, port: u8) -> Option<Pos2> {
        let rect = self.rect(id)?;
        Some(pos2(rect.right(), self.port_y(rect, port)))
    }

    /// Give the points of the curve of cable `index`.
    pub(super) fn cable(&self, index: usize) -> Option<Vec<Pos2>> {
        let cable = self.graph.cables.get(index)?;
        let from = self.output(cable.from, cable.output)?;
        let to = self.input(cable.to, cable.input)?;
        Some(curve(from, to, self.camera.zoom()))
    }

    /// Give the port of module `id` at `pos`: the nearest one. The ports of a
    /// small graph are close together.
    fn port_hit(&self, id: ModuleId, pos: Pos2) -> Option<Hit> {
        let ports = self.cache.ports.get(&id)?;
        let outputs = (0..ports.outputs.len() as u8)
            .filter_map(|port| Some((self.output(id, port)?, Hit::Output(id, port))));
        let inputs = (0..ports.inputs.len() as u8)
            .filter_map(|port| Some((self.input(id, port)?, Hit::Input(id, port))));
        outputs
            .chain(inputs)
            .map(|(at, hit)| (at.distance(pos), hit))
            .filter(|(distance, _)| *distance <= self.port_grab())
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, hit)| hit)
    }

    /// Give the distance in points from a port that grabs it: it leaves room
    /// for the box in a small graph.
    fn port_grab(&self) -> f32 {
        (PORT_GRAB * self.camera.zoom()).clamp(3.0, 10.0)
    }

    /// Give the thing at `pos`: a port first, then a box, then a cable.
    pub(super) fn hit(&self, pos: Pos2) -> Option<Hit> {
        for module in self.graph.modules.iter().rev() {
            let Some(rect) = self.rect(module.id) else {
                continue;
            };
            if !rect.expand(self.port_grab()).contains(pos) {
                continue;
            }
            if let Some(hit) = self.port_hit(module.id, pos) {
                return Some(hit);
            }
            if rect.contains(pos) {
                return Some(Hit::Module(module.id));
            }
        }
        (0..self.graph.cables.len()).find_map(|index| {
            let points = self.cable(index)?;
            let near = points
                .windows(2)
                .any(|w| distance_to_segment(pos, w[0], w[1]) <= CABLE_GRAB);
            near.then_some(Hit::Cable(index))
        })
    }
}

/// Give the points of a cable curve from an output to an input: a cubic
/// Bezier curve that leaves to the right and comes in from the left. It has the
/// same form at each `zoom`.
pub(super) fn curve(from: Pos2, to: Pos2, zoom: f32) -> Vec<Pos2> {
    let reach = ((to.x - from.x).abs() * 0.5).clamp(30.0 * zoom, 160.0 * zoom);
    let p = [from, from + vec2(reach, 0.0), to - vec2(reach, 0.0), to];
    (0..=CURVE_POINTS)
        .map(|n| {
            let t = n as f32 / CURVE_POINTS as f32;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            let x = p.iter().zip(w).map(|(p, w)| p.x * w).sum();
            let y = p.iter().zip(w).map(|(p, w)| p.y * w).sum();
            pos2(x, y)
        })
        .collect()
}

/// Give the distance from `pos` to the segment from `a` to `b`.
pub(super) fn distance_to_segment(pos: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let length = ab.length_sq();
    if length <= f32::EPSILON {
        return pos.distance(a);
    }
    let t = ((pos - a).dot(ab) / length).clamp(0.0, 1.0);
    pos.distance(a + ab * t)
}

/// Give the stroke of a signal: the color of its rate, wider for each voice.
pub(super) fn signal_stroke(signal: Option<(Rate, bool)>) -> (Stroke, bool) {
    match signal {
        Some((rate, poly)) => {
            let color = match rate {
                Rate::Audio => AUDIO_COLOR,
                Rate::Control => CONTROL_COLOR,
            };
            (Stroke::new(if poly { 2.4 } else { 1.6 }, color), poly)
        }
        None => (Stroke::new(1.4, Color32::GRAY), true),
    }
}

/// Give the text of a signal for people.
pub(super) fn signal_text(signal: Option<(Rate, bool)>) -> &'static str {
    match signal {
        Some((Rate::Audio, true)) => "audio, each voice",
        Some((Rate::Audio, false)) => "audio, one for all voices",
        Some((Rate::Control, true)) => "control, each voice",
        Some((Rate::Control, false)) => "control, one for all voices",
        None => "no signal (an error)",
    }
}
