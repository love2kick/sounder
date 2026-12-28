//! The repeats of a clip in its line: the button on a slot and the items of the slot menu.

use std::f32::consts::TAU;

use eframe::egui::{self, Color32, Id, Pos2, Rect, Response, Sense, Stroke, Ui, vec2};
use sounder_model::{ClipRepeat, SlotModel};

use super::Cell;
use super::cell_paint::{CORNER, info_area};
use super::edits::block_cells;
use super::full_slot::FullSlot;
use super::selection::SlotSelection;
use super::slot_cell::Slot;
use crate::gui::actions::{Action, SlotAction};
use crate::gui::info::Hint;
use crate::gui::small_font;
use crate::gui::theme::Palette;

/// The width of the button at the right end of the second line of a slot, in points.
const BUTTON_WIDTH: f32 = 18.0;

/// The free space between the button and the text or the picture left of it, in points.
const GAP: f32 = 2.0;

/// The radius of the loop sign in points.
const RADIUS: f32 = 3.5;

/// The numbers of times that the menu shows.
const TIMES: [u32; 6] = [1, 2, 3, 4, 8, 16];

/// Give the area of the button in the body of a slot.
fn button_area(body: Rect) -> Rect {
    let line = info_area(body);
    Rect::from_min_max(
        Pos2::new(line.right() - BUTTON_WIDTH, line.top()),
        Pos2::new(line.right() + 2.0, body.bottom() - 1.0),
    )
}

/// Give the part of the second line of a slot that the button leaves free.
pub(super) fn free_part(line: Rect) -> Rect {
    line.with_max_x(line.right() - BUTTON_WIDTH - GAP)
}

/// Give the text for people of how often a clip plays.
pub(super) fn repeat_text(repeat: ClipRepeat) -> String {
    match repeat {
        ClipRepeat::Once => "Plays one time after a launch".to_owned(),
        ClipRepeat::Times(1) => "Plays one time in each pass of the line".to_owned(),
        ClipRepeat::Times(times) => format!("Plays {times} times in each pass of the line"),
        ClipRepeat::Fill => "Repeats to the end of the line".to_owned(),
        ClipRepeat::Loop => "Repeats with its own length until a stop".to_owned(),
    }
}

/// Give the slots that a change of `cell` changes: the selected block with it, or only it.
fn changed_cells(at: Slot<'_>, selection: &SlotSelection) -> Vec<Cell> {
    match selection.block_with(at.cell()) {
        Some((tracks, rows)) => block_cells(at.controller, &tracks, &rows),
        None => vec![at.cell()],
    }
}

/// Show the button that tells if the clip repeats. A click changes between "repeats" and "plays
/// one time", for all selected slots when this slot is one of them. Give its response.
pub(super) fn repeat_button(
    ui: &Ui,
    full: &FullSlot<'_>,
    selection: &SlotSelection,
    actions: &mut Vec<Action>,
) -> Response {
    let slot = full.model;
    let cell = full.at.cell();
    let area = button_area(full.body);
    let repeat = slot.repeat();
    let id = Id::unique(("session slot repeat", cell.0.0, cell.1));
    let button = ui.interact(area, id, Sense::click()).hint_with(|| {
        let click = if slot.plays_on() {
            "play one time"
        } else {
            "repeat in the line"
        };
        format!(
            "{}. A click: {click}. The menu of the slot has a number of times under \"Loop\".",
            repeat_text(repeat)
        )
    });
    button.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            slot.plays_on(),
            format!("Repeat: {}", repeat_text(repeat)),
        )
    });
    let ink = Palette::of_ui(ui).cell_text;
    if button.hovered() {
        let stroke = Stroke::new(1.0, ink);
        ui.painter()
            .rect_stroke(area, CORNER, stroke, egui::StrokeKind::Inside);
    }
    paint_sign(ui, area.center(), repeat, ink);
    if button.clicked() {
        let cells = changed_cells(full.at, selection);
        actions.push(SlotAction::LoopAll(cells, !slot.plays_on()).into());
    }
    button
}

/// Paint the sign of `repeat` with its middle at `at`: a ring with an arrow for a loop, a number
/// for a number of times, an arrow to a line for one time.
fn paint_sign(ui: &Ui, at: Pos2, repeat: ClipRepeat, ink: Color32) {
    let painter = ui.painter();
    let line = Stroke::new(1.2, ink);
    match repeat {
        ClipRepeat::Times(times) => {
            painter.text(
                at,
                egui::Align2::CENTER_CENTER,
                format!("×{times}"),
                small_font(ui.style()),
                ink,
            );
        }
        ClipRepeat::Once => {
            let end = at + vec2(3.0, 0.0);
            painter.line_segment([at - vec2(5.0, 0.0), end], line);
            for side in [-2.5, 2.5] {
                painter.line_segment([end + vec2(-2.5, side), end], line);
            }
            painter.vline(end.x + 2.0, at.y - 3.5..=at.y + 3.5, line);
        }
        ClipRepeat::Fill | ClipRepeat::Loop => {
            // The ring is open at the top right. The arrow is at the end of its line.
            let point = |part: f32| at + RADIUS * egui::Vec2::angled(TAU * part);
            let ring = (0..=12).map(|n| point(n as f32 / 12.0 * 0.8)).collect();
            painter.add(egui::Shape::line(ring, line));
            let end = point(0.8);
            painter.line_segment([end + vec2(-2.5, -2.0), end], line);
            painter.line_segment([end + vec2(-2.0, 2.5), end], line);
        }
    }
}

/// Show the choices of how often the clip of a slot plays, for all selected slots when this slot
/// is one of them.
pub(super) fn repeat_items(
    ui: &mut Ui,
    at: Slot<'_>,
    slot: &SlotModel,
    selection: &SlotSelection,
    actions: &mut Vec<Action>,
) {
    let now = slot.repeat();
    let mut set = |ui: &mut Ui, repeat: ClipRepeat| {
        let cells = changed_cells(at, selection);
        actions.push(SlotAction::RepeatAll(cells, repeat).into());
        ui.close();
    };
    for (text, hint, repeat) in [
        (
            "Fill the line",
            "The clip repeats to the end of the line, on the beats or the bars of the line. A clip \
             without whole beats has silence between its repeats.",
            ClipRepeat::Fill,
        ),
        (
            "One time after a launch",
            "The clip is silent then, also when the line plays on in a loop.",
            ClipRepeat::Once,
        ),
        (
            "Own length, until a stop",
            "The clip repeats without silence, also when it leaves the grid of the line.",
            ClipRepeat::Loop,
        ),
    ] {
        if ui.radio(now == repeat, text).hint(hint).clicked() {
            set(ui, repeat);
        }
    }
    ui.separator();
    ui.label("Times in each pass of the line");
    let other = match now {
        ClipRepeat::Times(times) => Some(times).filter(|times| !TIMES.contains(times)),
        _ => None,
    };
    ui.horizontal(|ui| {
        for times in TIMES.into_iter().chain(other) {
            let repeat = ClipRepeat::Times(times);
            let button = ui.selectable_label(now == repeat, format!("×{times}"));
            if button.hint(repeat_text(repeat)).clicked() {
                set(ui, repeat);
            }
        }
    });
}
