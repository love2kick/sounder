//! The graph of a patch: its picture.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2,
};
use sounder_patch::library::Rate;
use sounder_patch::model::{BOX_TITLE, BOX_WIDTH};
use sounder_patch::{ModuleId, Patch};

use super::cache::{Cache, path_prefix};
use super::interact::interact;
use super::layout::{Layout, curve, signal_stroke, signal_text};
use super::menus::context_menu;
use super::{AUDIO_COLOR, CONTROL_COLOR, Drag, GRAPH_LABEL, Hit, State, hover_id, zoom};
use crate::controller::PatchOwner;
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
    owner: PatchOwner,
    patch: &Patch,
    cache: &Cache,
    state: &mut State,
    size: Vec2,
    actions: &mut Vec<Action>,
) {
    let Some(graph) = patch.graph.graph_at(&state.path) else {
        return;
    };
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, enabled, GRAPH_LABEL));
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals().clone();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    // A window over the graph takes the wheel and the keys.
    let hovered = ui.rect_contains_pointer(rect);
    let mut request = state.zoom.take();
    if hovered {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp(hover_id(), pass));
        request = zoom::take_input(ui, rect, &mut state.camera).or(request);
    }
    let moved = match &state.drag {
        Some(Drag::Move(delta)) => *delta,
        _ => Vec2::ZERO,
    };
    let selected = state.selected.clone();
    let mut layout = Layout {
        corner: rect.min,
        camera: state.camera,
        graph,
        cache,
        moved,
        selected: &selected,
    };
    if let Some(request) = request {
        let all = layout.area(graph.modules.iter().map(|m| m.id));
        let chosen = layout.area(selected.iter().copied());
        let anchor = pointer.filter(|_| hovered).unwrap_or(rect.center()) - rect.min;
        state
            .camera
            .apply(request, rect.size(), anchor, (all, chosen));
        layout.camera = state.camera;
    }
    let layout = layout;
    let zoom = state.camera.zoom();

    zoom::paint_grid(&painter, rect, state.camera, visuals.faint_bg_color);
    interact(ui, owner, patch, graph, &layout, &response, state, actions);
    let hit = pointer.filter(|_| hovered).and_then(|p| layout.hit(p));

    // The cables under the boxes.
    for (index, cable) in graph.cables.iter().enumerate() {
        let Some(points) = layout.cable(index) else {
            continue;
        };
        let bounds = Rect::from_points(&points);
        if !bounds.intersects(rect) {
            continue;
        }
        let signal = cache.signal(graph, cable.from, cable.output);
        let (mut stroke, solid) = signal_stroke(signal);
        let error = cache.bad_cables.get(&index);
        if error.is_some() {
            stroke.color = ERROR_COLOR;
        }
        if state.cable == Some(index) || hit == Some(Hit::Cable(index)) {
            stroke.width += 1.5;
        }
        paint_line(&painter, points, stroke, solid);
        if hit == Some(Hit::Cable(index)) {
            let title = |id: ModuleId| graph.module(id).map(|m| m.title()).unwrap_or_default();
            let ports = |id: ModuleId| cache.ports.get(&id);
            let output = ports(cable.from)
                .and_then(|p| p.outputs.get(usize::from(cable.output)))
                .map_or("?", |p| p.0.as_str());
            let input = ports(cable.to)
                .and_then(|p| p.inputs.get(usize::from(cable.input)))
                .map_or("?", |p| p.0.as_str());
            let mut text = format!(
                "{}.{output} → {}.{input}: {}. Click to select it, Delete removes it, \
                 right-click for more.",
                title(cable.from),
                title(cable.to),
                signal_text(signal)
            );
            if let Some(error) = error {
                text = format!("{error}\n{text}");
            }
            response.clone().hint(text);
        }
    }

    // The boxes with their ports.
    for module in &graph.modules {
        let Some(module_rect) = layout.rect(module.id) else {
            continue;
        };
        if !module_rect.intersects(rect) {
            continue;
        }
        let ports = &cache.ports[&module.id];
        let selected = state.selected.contains(&module.id);
        let problems = cache.problems.get(&module.id);
        let fill = if selected {
            visuals.selection.bg_fill
        } else {
            visuals.widgets.inactive.bg_fill
        };
        painter.rect_filled(module_rect, 4.0, fill);
        let small = crate::gui::small_font(ui.style());
        let port_text = state.camera.text_size(small.size);
        // Without the port names, the title gets the whole box.
        let title_rect = match port_text {
            Some(_) => Rect::from_min_size(module_rect.min, vec2(BOX_WIDTH, BOX_TITLE) * zoom),
            None => module_rect,
        };
        // A selected box keeps its color when the title has the whole box.
        if port_text.is_some() || !selected {
            painter.rect_filled(title_rect, 4.0, visuals.widgets.active.bg_fill);
        }
        let outline = match problems {
            Some(_) => Stroke::new(2.0, ERROR_COLOR),
            None if hit == Some(Hit::Module(module.id)) => visuals.widgets.hovered.fg_stroke,
            None => Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color),
        };
        painter.rect_stroke(module_rect, 4.0, outline, egui::StrokeKind::Inside);
        let mut title = module.title();
        if module.sub.is_some() {
            title = format!("▣ {title}");
        }
        let title_font = zoom::title_size(state.camera, title_rect);
        if let Some(size) = title_font {
            painter.text(
                title_rect.left_center() + vec2(5.0, 0.0),
                Align2::LEFT_CENTER,
                fit(&title, zoom::chars_in(title_rect.width() - 10.0, size)),
                FontId::proportional(size),
                visuals.strong_text_color(),
            );
        } else if hit == Some(Hit::Module(module.id)) && problems.is_none() {
            response.clone().hint(title);
        }
        let poly = cache
            .analysis
            .signals
            .get(&format!("{}{}", path_prefix(&state.path), module.id))
            .is_some_and(|s| s.poly);
        if let Some(size) = title_font.filter(|_| poly && port_text.is_some()) {
            painter.text(
                title_rect.right_center() - vec2(4.0, 0.0),
                Align2::RIGHT_CENTER,
                "≡",
                FontId::proportional(size),
                visuals.weak_text_color(),
            );
        }
        let radius = (3.5 * zoom).max(1.5);
        let port_name = |at: Pos2, align: Align2, name: &str| {
            let Some(size) = port_text else { return };
            let side = if align == Align2::LEFT_CENTER {
                6.0
            } else {
                -6.0
            };
            painter.text(
                at + vec2(side * zoom, 0.0),
                align,
                fit(name, 11),
                FontId::new(size, small.family.clone()),
                visuals.text_color(),
            );
        };
        for (port, (name, rate)) in ports.inputs.iter().enumerate() {
            let at = pos2(module_rect.left(), layout.port_y(module_rect, port as u8));
            let color = match rate {
                Rate::Audio => AUDIO_COLOR,
                Rate::Control => CONTROL_COLOR,
            };
            painter.circle_filled(at, radius, color);
            port_name(at, Align2::LEFT_CENTER, name);
        }
        for (port, (name, _)) in ports.outputs.iter().enumerate() {
            let at = pos2(module_rect.right(), layout.port_y(module_rect, port as u8));
            let (stroke, _) = signal_stroke(cache.signal(graph, module.id, port as u8));
            painter.circle_filled(at, radius, stroke.color);
            port_name(at, Align2::RIGHT_CENTER, name);
        }
        if let Some(problems) = problems
            && hit == Some(Hit::Module(module.id))
        {
            response.clone().hint(problems.join("\n"));
        }
    }

    // A new cable follows the pointer. A selection rectangle shows its area.
    match &state.drag {
        Some(Drag::Cable(from, output)) => {
            if let (Some(start), Some(end)) = (layout.output(*from, *output), pointer) {
                let (stroke, solid) = signal_stroke(cache.signal(graph, *from, *output));
                paint_line(
                    &painter,
                    curve(start, end, state.camera.zoom()),
                    stroke,
                    solid,
                );
            }
        }
        Some(Drag::Select(start)) => {
            if let Some(end) = pointer {
                let area = Rect::from_two_pos(state.camera.to_screen(rect.min, *start), end);
                painter.rect_stroke(
                    area,
                    2.0,
                    visuals.selection.stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        _ => {}
    }
    if graph.modules.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Right-click or \"+ Module\" to add a module",
            FontId::proportional(13.0),
            visuals.weak_text_color(),
        );
    }
    if hovered && hit.is_none() && state.drag.is_none() {
        response.clone().hint(
            "The modules of the patch. Drag from an output (right) to an input (left): a cable. \
             Drag a box to move it, drag the empty graph or turn the wheel to move the view. \
             Shift+drag: select. Ctrl+wheel: zoom. \
             Orange: audio, blue: control. Solid: each voice, dashed: one for all voices.",
        );
    }
    let menu_place = layout.to_graph(pointer.unwrap_or(rect.center()));
    if response.secondary_clicked() {
        state.menu = Some((menu_place, pointer.and_then(|p| layout.hit(p))));
    }
    let menu = state.menu;
    response.context_menu(|ui| {
        if let Some((place, target)) = menu {
            context_menu(ui, owner, patch, graph, state, place, target, actions);
        }
    });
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
