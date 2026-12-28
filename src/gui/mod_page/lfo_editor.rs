//! The editor of an LFO of the kit: the drawn shape and the settings.

use eframe::egui::{
    ComboBox, DragValue, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, vec2,
};
use sounder_modkit::Source;
use sounder_modkit::lfo::{LfoDef, LfoMode, MAX_POINTS, Point};
use sounder_ui::cell;

use super::editor_parts::{
    EDITOR_SIZE, editor_frame, from_screen, grid_menu, sync_menu, to_screen,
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
    let lfo = &view.mods().lfos[n];
    let id = Id::unique(("kit lfo editor", view.owner, n));
    let grid = ui
        .horizontal(|ui| {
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
        })
        .inner;
    let (rect, response) = ui.allocate_exact_size(
        vec2(EDITOR_SIZE[0], EDITOR_SIZE[1]),
        Sense::click_and_drag(),
    );
    let response = response.hint(
        "Drag a point to move it. Double-click: a new point. Right-click on a point: remove it. \
         Shift+click: a step. Alt+drag on a line: its curve.",
    );
    editor_frame(ui, rect, grid, true);
    let shape = sounder_modkit::lfo::Shape::new(&lfo.points);
    let line: Vec<Pos2> = (0..=160)
        .map(|i| {
            let x = i as f32 / 160.0;
            to_screen(rect, x, shape.value_at(x.min(0.999_9)))
        })
        .collect();
    let source = Source::Lfo((view.place.kit.first_lfo + n) as u8);
    let color = mod_colors::kit(ui.visuals(), source);
    let painter = ui.painter_at(rect);
    painter.add(Shape::line(line, Stroke::new(1.5, color)));
    let points = &lfo.points;
    let near = |at: Pos2| {
        points
            .iter()
            .position(|p| to_screen(rect, p.x, p.y).distance(at) <= HANDLE * 2.0)
    };
    let held_id = id.with("held");
    let mut held: Option<usize> = ui.data(|d| d.get_temp(held_id)).flatten();
    for (i, point) in points.iter().enumerate() {
        let center = to_screen(rect, point.x, point.y);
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
    let pointer = response.interact_pointer_pos();
    let alt = ui.input(|i| i.modifiers.alt);
    if response.drag_started() {
        held = pointer.and_then(near);
    }
    if response.dragged()
        && let Some(at) = pointer
    {
        if let Some(i) = held {
            let (x, y) = from_screen(rect, at, grid);
            view.edit(actions, |m| {
                let point = &mut m.lfos[n].points[i];
                point.x = x;
                point.y = y;
            });
        } else if alt {
            // The curve of the segment that starts before the pointer.
            let phase = ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            if let Some(i) = points
                .iter()
                .enumerate()
                .filter(|(_, p)| p.x <= phase)
                .max_by(|a, b| a.1.x.total_cmp(&b.1.x))
                .map(|(i, _)| i)
            {
                let curve = (points[i].curve - response.drag_delta().y / 60.0).clamp(-1.0, 1.0);
                view.edit(actions, |m| m.lfos[n].points[i].curve = curve);
            }
        }
    }
    if response.drag_stopped() {
        held = None;
        // The points stay in phase order after a move.
        if points.windows(2).any(|w| w[0].x > w[1].x) {
            view.edit(actions, |m| {
                m.lfos[n].points.sort_by(|a, b| a.x.total_cmp(&b.x));
            });
        }
    }
    ui.data_mut(|d| d.insert_temp(held_id, held));
    if let Some(at) = response.interact_pointer_pos().or(response.hover_pos()) {
        if response.double_clicked() && near(at).is_none() && points.len() < MAX_POINTS {
            let (x, y) = from_screen(rect, at, grid);
            view.edit(actions, |m| {
                let lfo = &mut m.lfos[n];
                lfo.points.push(Point::new(x, y));
                lfo.points.sort_by(|a, b| a.x.total_cmp(&b.x));
            });
        }
        if response.secondary_clicked()
            && let Some(i) = near(at)
            && points.len() > 1
        {
            view.edit(actions, |m| {
                m.lfos[n].points.remove(i);
            });
        }
        if response.clicked()
            && ui.input(|i| i.modifiers.shift)
            && let Some(i) = near(at)
        {
            view.edit(actions, |m| m.lfos[n].points[i].step ^= true);
        }
    }
    lfo_settings(ui, view, n, actions);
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
        let mode = settings.mode;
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
        let fields: [(&str, f32, f32, &str); 4] = [
            ("Phase", settings.phase, 1.0, ""),
            ("Delay", settings.delay, 30.0, " s"),
            ("Rise", settings.rise, 30.0, " s"),
            ("Sustain", settings.sustain, 1.0, ""),
        ];
        for (field, (name, value, max, suffix)) in fields.into_iter().enumerate() {
            ui.label(name);
            let mut value = value;
            let drag = DragValue::new(&mut value)
                .range(0.0..=max)
                .speed(0.005)
                .fixed_decimals(3)
                .suffix(suffix);
            // `30.000 s`.
            if cell::drag_box(ui, drag, 8).changed() {
                view.edit(actions, |m| {
                    let s = &mut m.lfos[n].settings;
                    *[&mut s.phase, &mut s.delay, &mut s.rise, &mut s.sustain][field] = value;
                });
            }
        }
    });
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
