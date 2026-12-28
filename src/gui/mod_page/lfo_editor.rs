//! The editor of an LFO of the kit: the drawn shape and the settings.

use eframe::egui::{
    Color32, ComboBox, DragValue, Id, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    vec2,
};
use sounder_modkit::Source;
use sounder_modkit::lfo::{LfoDef, LfoMode, MAX_POINTS, Point};
use sounder_ui::cell;

use super::editor_parts::{
    EDITOR_SIZE, editor_frame, from_screen, grid_menu, number, sync_menu, to_screen,
};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::mod_colors;
use crate::gui::mod_kit::KitView;

/// The radius of a point handle of the LFO editor in points.
const HANDLE: f32 = 4.0;

/// Show the editor of kit LFO `n`: the drawn shape and the settings.
///
/// Drag a point to move it. A double-click adds a point. A right-click on a
/// point removes it. A vertical drag with Alt on a segment changes its
/// curve. Shift+click on a point switches a step.
pub(super) fn lfo_editor(ui: &mut Ui, view: &KitView<'_>, n: usize, actions: &mut Vec<Action>) {
    let id = Id::unique(("kit lfo editor", view.owner, n));
    let grid = shape_buttons(ui, view, (n, id), actions);
    let (rect, response) = ui.allocate_exact_size(
        vec2(EDITOR_SIZE[0], EDITOR_SIZE[1]),
        Sense::click_and_drag(),
    );
    let response = response.hint(
        "Drag a point to move it. Double-click: a new point. Right-click on a point: remove it. \
         Shift+click: a step. Alt+drag on a line: its curve.",
    );
    editor_frame(ui, rect, grid, true);
    let source = Source::Lfo((view.place.kit.first_lfo + n) as u8);
    let color = mod_colors::kit(ui.visuals(), source);
    let shape = DrawnShape {
        view,
        n,
        points: &view.mods().lfos[n].points,
        rect,
        grid,
    };
    let held_id = id.with("held");
    let held: Option<usize> = ui.data(|d| d.get_temp(held_id)).flatten();
    shape.paint_line(ui, color);
    shape.paint_points(ui, color, held);
    let held = shape.drag(ui, &response, held, actions);
    ui.data_mut(|d| d.insert_temp(held_id, held));
    shape.clicks(ui, &response, actions);
    lfo_settings(ui, view, n, actions);
}

/// Show the grid menu and the buttons of the ready shapes for kit LFO `n`
/// with the editor `id`. Give the grid.
fn shape_buttons(
    ui: &mut Ui,
    view: &KitView<'_>,
    (n, id): (usize, Id),
    actions: &mut Vec<Action>,
) -> u32 {
    let row = ui.horizontal(|ui| {
        let grid = grid_menu(ui, id.with("grid"));
        for (name, points) in [
            ("Sine", LfoDef::sine()),
            ("Triangle", LfoDef::triangle()),
            ("Saw", LfoDef::saw()),
            ("Ramp", LfoDef::ramp_down()),
            ("Square", LfoDef::square()),
        ] {
            if ui.small_button(name).clicked() {
                view.edit(actions, |m| m.lfos[n].points = points);
            }
        }
        grid
    });
    row.inner
}

/// The drawn shape of kit LFO `n` in `rect`.
struct DrawnShape<'a, 'k> {
    view: &'a KitView<'k>,
    n: usize,
    points: &'a [Point],
    rect: Rect,
    /// The snap grid (see [`grid_menu`]).
    grid: u32,
}

impl DrawnShape<'_, '_> {
    /// Paint the line of one cycle.
    fn paint_line(&self, ui: &Ui, color: Color32) {
        let shape = sounder_modkit::lfo::Shape::new(self.points);
        let line: Vec<Pos2> = (0..=160)
            .map(|i| {
                let x = i as f32 / 160.0;
                to_screen(self.rect, x, shape.value_at(x.min(0.999_9)))
            })
            .collect();
        let painter = ui.painter_at(self.rect);
        painter.add(Shape::line(line, Stroke::new(1.5, color)));
    }

    /// Paint the handles of the points: a frame shows a step, and the point
    /// `held` has the color of a drag.
    fn paint_points(&self, ui: &Ui, color: Color32, held: Option<usize>) {
        let painter = ui.painter_at(self.rect);
        for (i, point) in self.points.iter().enumerate() {
            let center = to_screen(self.rect, point.x, point.y);
            let active = held == Some(i);
            painter.circle_filled(center, HANDLE, sounder_ui::graphs::handle_color(ui, active));
            if point.step {
                painter.rect_stroke(
                    Rect::from_center_size(center, vec2(HANDLE * 2.5, HANDLE * 2.5)),
                    0.0,
                    Stroke::new(1.0, color),
                    StrokeKind::Outside,
                );
            }
        }
    }

    /// Give the index of the point at the screen position `at`.
    fn point_at(&self, at: Pos2) -> Option<usize> {
        self.points
            .iter()
            .position(|p| to_screen(self.rect, p.x, p.y).distance(at) <= HANDLE * 2.0)
    }

    /// Give the index of the point that starts the segment at `at`.
    fn segment_at(&self, at: Pos2) -> Option<usize> {
        let phase = ((at.x - self.rect.left()) / self.rect.width()).clamp(0.0, 1.0);
        let before = self.points.iter().enumerate().filter(|(_, p)| p.x <= phase);
        before
            .max_by(|a, b| a.1.x.total_cmp(&b.1.x))
            .map(|(i, _)| i)
    }

    /// Move the point `held` with a drag, or change the curve of a segment
    /// with Alt. Give the point that the drag holds now.
    fn drag(
        &self,
        ui: &Ui,
        response: &Response,
        mut held: Option<usize>,
        actions: &mut Vec<Action>,
    ) -> Option<usize> {
        let (view, n) = (self.view, self.n);
        let pointer = response.interact_pointer_pos();
        // A fast drag starts far from the point: the press tells what it moves.
        let press = ui.input(|i| i.pointer.press_origin());
        if response.drag_started() {
            held = press.or(pointer).and_then(|at| self.point_at(at));
        }
        if let Some(at) = pointer.filter(|_| response.dragged()) {
            if let Some(i) = held {
                let (x, y) = from_screen(self.rect, at, self.grid);
                view.edit(actions, |m| {
                    let point = &mut m.lfos[n].points[i];
                    (point.x, point.y) = (x, y);
                });
            } else if ui.input(|i| i.modifiers.alt)
                && let Some(i) = self.segment_at(press.unwrap_or(at))
            {
                let way = response.drag_delta().y / 60.0;
                let curve = (self.points[i].curve - way).clamp(-1.0, 1.0);
                view.edit(actions, |m| m.lfos[n].points[i].curve = curve);
            }
        }
        if response.drag_stopped() {
            held = None;
            // The points stay in phase order after a move.
            if self.points.windows(2).any(|w| w[0].x > w[1].x) {
                view.edit(actions, |m| {
                    m.lfos[n].points.sort_by(|a, b| a.x.total_cmp(&b.x));
                });
            }
        }
        held
    }

    /// Take the clicks: a double-click adds a point, a right-click removes
    /// one and Shift+click switches its step.
    fn clicks(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let (view, n) = (self.view, self.n);
        let Some(at) = response.interact_pointer_pos().or(response.hover_pos()) else {
            return;
        };
        let point = self.point_at(at);
        if response.double_clicked() && point.is_none() && self.points.len() < MAX_POINTS {
            let (x, y) = from_screen(self.rect, at, self.grid);
            view.edit(actions, |m| {
                let lfo = &mut m.lfos[n];
                lfo.points.push(Point::new(x, y));
                lfo.points.sort_by(|a, b| a.x.total_cmp(&b.x));
            });
        }
        if response.secondary_clicked()
            && let Some(i) = point
            && self.points.len() > 1
        {
            view.edit(actions, |m| {
                m.lfos[n].points.remove(i);
            });
        }
        if response.clicked()
            && ui.input(|i| i.modifiers.shift)
            && let Some(i) = point
        {
            view.edit(actions, |m| m.lfos[n].points[i].step ^= true);
        }
    }
}

/// Show the settings of kit LFO `n`: the rate or the sync, the mode, the
/// start phase, the delay, the rise and the sustain phase.
fn lfo_settings(ui: &mut Ui, view: &KitView<'_>, n: usize, actions: &mut Vec<Action>) {
    let settings = view.mods().lfos[n].settings;
    ui.horizontal_wrapped(|ui| {
        ui.label("Sync");
        sync_menu(ui, ("kit lfo sync", view.owner, n), settings.sync, |sync| {
            view.edit(actions, |m| m.lfos[n].settings.sync = sync);
        });
        if settings.sync == 0.0 {
            let mut rate = settings.rate;
            let drag = DragValue::new(&mut rate)
                .range(0.01..=100.0)
                .speed(0.02)
                .fixed_decimals(2)
                .suffix(" Hz");
            // `100.00 Hz`.
            if cell::drag_box(ui, drag, 9).changed() {
                view.edit(actions, |m| m.lfos[n].settings.rate = rate);
            }
        }
        mode_menu(ui, view, (n, settings.mode), actions);
        lfo_numbers(ui, view, n, actions);
    });
}

/// Show the menu of the mode of kit LFO `n`: `mode` now.
fn mode_menu(
    ui: &mut Ui,
    view: &KitView<'_>,
    (n, mode): (usize, LfoMode),
    actions: &mut Vec<Action>,
) {
    ComboBox::from_id_salt(("kit lfo mode", view.owner, n))
        .width(84.0)
        .selected_text(mode_name(mode))
        .show_ui(ui, |ui| {
            for choice in [
                LfoMode::Retrigger,
                LfoMode::Free,
                LfoMode::OneShot,
                LfoMode::Envelope,
            ] {
                if ui
                    .selectable_label(mode == choice, mode_name(choice))
                    .clicked()
                {
                    view.edit(actions, |m| m.lfos[n].settings.mode = choice);
                }
            }
        });
}

/// Show the start phase, the delay, the rise and the sustain phase of kit LFO `n`.
fn lfo_numbers(ui: &mut Ui, view: &KitView<'_>, n: usize, actions: &mut Vec<Action>) {
    let settings = view.mods().lfos[n].settings;
    let fields: [(&str, f32, f32, &str); 4] = [
        ("Phase", settings.phase, 1.0, ""),
        ("Delay", settings.delay, 30.0, " s"),
        ("Rise", settings.rise, 30.0, " s"),
        ("Sustain", settings.sustain, 1.0, ""),
    ];
    for (field, (name, value, max, suffix)) in fields.into_iter().enumerate() {
        if let Some(value) = number(ui, name, value, 0.0..=max, suffix) {
            view.edit(actions, |m| {
                let s = &mut m.lfos[n].settings;
                *[&mut s.phase, &mut s.delay, &mut s.rise, &mut s.sustain][field] = value;
            });
        }
    }
}

/// Give the name of an LFO mode.
fn mode_name(mode: LfoMode) -> &'static str {
    match mode {
        LfoMode::Retrigger => "Retrigger",
        LfoMode::Free => "Free",
        LfoMode::OneShot => "One shot",
        LfoMode::Envelope => "Envelope",
    }
}
