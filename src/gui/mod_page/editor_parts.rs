//! The common parts of the editors: their size, the grid with its menu, and the sync menu.

use std::ops::RangeInclusive;

use eframe::egui::{ComboBox, DragValue, Id, Pos2, Rect, Stroke, Ui, pos2};
use sounder_modkit::curve::snap;
use sounder_ui::cell;

use crate::gui::info::Hint;

/// The size of the LFO, envelope and lane editors in points.
pub(super) const EDITOR_SIZE: [f32; 2] = [320.0, 96.0];

/// The grid choices of the LFO and lane editors: the number of parts.
const GRIDS: [u32; 5] = [0, 4, 8, 16, 32];

/// The sync choices in quarter notes, with their names. 0 is the free rate.
const SYNCS: [(f32, &str); 9] = [
    (0.0, "Free"),
    (0.125, "1/32"),
    (0.25, "1/16"),
    (0.5, "1/8"),
    (1.0, "1/4"),
    (2.0, "1/2"),
    (4.0, "1 bar"),
    (8.0, "2 bars"),
    (16.0, "4 bars"),
];

/// Show the grid menu of an editor and give the grid (the number of parts, 0 for none).
pub(super) fn grid_menu(ui: &mut Ui, id: Id) -> u32 {
    let mut grid = ui.data(|d| d.get_temp::<u32>(id)).unwrap_or(8);
    ComboBox::from_id_salt(id)
        .width(64.0)
        .selected_text(if grid == 0 {
            "No snap".to_owned()
        } else {
            format!("Snap {grid}")
        })
        .show_ui(ui, |ui| {
            for choice in GRIDS {
                let name = if choice == 0 {
                    "No snap".to_owned()
                } else {
                    format!("Snap {choice}")
                };
                ui.selectable_value(&mut grid, choice, name);
            }
        })
        .response
        .hint("The snap grid of the editor: the points and the steps go to its lines");
    ui.data_mut(|d| d.insert_temp(id, grid));
    grid
}

/// Show a menu of the sync choices for `value` (quarter notes, 0 for free).
pub(super) fn sync_menu(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: f32,
    mut pick: impl FnMut(f32),
) {
    let name = SYNCS
        .iter()
        .find(|(beats, _)| *beats == value)
        .map_or_else(|| format!("{value} beats"), |(_, name)| (*name).to_owned());
    ComboBox::from_id_salt(id)
        .width(64.0)
        .selected_text(name)
        .show_ui(ui, |ui| {
            for (beats, name) in SYNCS {
                if ui.selectable_label(beats == value, name).clicked() {
                    pick(beats);
                }
            }
        });
}

/// Show the setting `name` with its `value`. Give the new value after a change.
pub(super) fn number(
    ui: &mut Ui,
    name: &str,
    value: f32,
    range: RangeInclusive<f32>,
    suffix: &str,
) -> Option<f32> {
    ui.label(name);
    let mut value = value;
    let drag = DragValue::new(&mut value)
        .range(range)
        .speed(0.005)
        .fixed_decimals(3)
        .suffix(suffix);
    // `30.000 s`.
    let changed = cell::drag_box(ui, drag, 8).changed();
    changed.then_some(value)
}

/// Paint the background of an editor: the frame, the middle line and the grid.
pub(super) fn editor_frame(ui: &Ui, rect: Rect, grid: u32, bipolar: bool) {
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    for n in 1..grid {
        let x = rect.left() + rect.width() * n as f32 / grid as f32;
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], line);
        let y = rect.top() + rect.height() * n as f32 / grid as f32;
        painter.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.0, line.color.gamma_multiply(0.5)),
        );
    }
    if bipolar {
        let y = rect.center().y;
        painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], line);
    }
}

/// Give the screen point of an LFO point (phase, value) in `rect`.
pub(super) fn to_screen(rect: Rect, x: f32, y: f32) -> Pos2 {
    pos2(
        rect.left() + rect.width() * x,
        rect.center().y - rect.height() * 0.5 * y,
    )
}

/// Give the phase and the value of a screen point in `rect`, on the grid.
pub(super) fn from_screen(rect: Rect, at: Pos2, grid: u32) -> (f32, f32) {
    let x = ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
    let y = ((rect.center().y - at.y) / (rect.height() * 0.5)).clamp(-1.0, 1.0);
    // The values snap on a grid from -1 to 1: half the parts on each side.
    (snap(x, grid), snap((y + 1.0) / 2.0, grid) * 2.0 - 1.0)
}
