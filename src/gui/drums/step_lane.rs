//! The lane below the step grid: one value of each step of a pad.

use eframe::egui::{self, Align2, ComboBox, CornerRadius, Id, Pos2, Rect, Sense, Ui, Vec2};
use sounder_core::midi::OffsetKind;
use sounder_model::{Note, Step};

use super::COLUMN_GAP;
use super::step_cell::step_color;
use super::step_grid::{CellView, HANDLE_WIDTH, drag_span};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::mixer::cut_text;
use crate::gui::theme::Palette;

/// The height of the velocity lane under the step grid.
pub(super) const LANE_HEIGHT: f32 = 56.0;

/// The width of the lane menu at the left of the lane in points.
const LANE_MENU_WIDTH: f32 = 84.0;

/// The value that the lane under the steps shows and edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum StepLane {
    /// The velocity: a bar from the bottom.
    #[default]
    Velocity,
    /// A change against the pad: a bar from the middle line.
    Offset(OffsetKind),
}

impl StepLane {
    /// All lanes, in the order of the menu.
    const ALL: [Self; 4] = [
        Self::Velocity,
        Self::Offset(OffsetKind::Pitch),
        Self::Offset(OffsetKind::Pan),
        Self::Offset(OffsetKind::Decay),
    ];

    /// The name in the menu.
    fn name(self) -> &'static str {
        match self {
            Self::Velocity => "Velocity",
            Self::Offset(kind) => kind.name(),
        }
    }

    /// The name of the undo step.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Velocity => "Step velocity",
            Self::Offset(OffsetKind::Pitch) => "Step pitch",
            Self::Offset(OffsetKind::Pan) => "Step pan",
            Self::Offset(OffsetKind::Decay) => "Step decay",
        }
    }

    /// What the lane does, for the hint.
    fn hint(self) -> &'static str {
        match self {
            Self::Velocity => {
                "Drag on the bars to set the velocities. A drag over more steps draws a line. \
                 A double-click gives a step the velocity of new steps."
            }
            Self::Offset(OffsetKind::Pitch) => {
                "Drag to set the pitch of each step, at most 24 semitones up or down from the pad. \
                 A drag over more steps draws a line. A double-click resets a step."
            }
            Self::Offset(OffsetKind::Pan) => {
                "Drag to set the pan of each step against the pan of the pad: up is right, down is \
                 left. A drag over more steps draws a line. A double-click resets a step."
            }
            Self::Offset(OffsetKind::Decay) => {
                "Drag to set the decay of each step: from a quarter of the decay of the pad to 4 \
                 times. A drag over more steps draws a line. A double-click resets a step."
            }
        }
    }

    /// Give the value of a step.
    fn get(self, step: &Step) -> i8 {
        match self {
            Self::Velocity => step.velocity.min(127) as i8,
            Self::Offset(kind) => step.offsets.get(kind),
        }
    }

    /// Set the value of a note.
    pub(super) fn set(self, note: &mut Note, value: i8) {
        match self {
            Self::Velocity => note.velocity = value.max(1) as u8,
            Self::Offset(kind) => note.offsets = note.offsets.with(kind, value),
        }
    }

    /// Give the value at `part` of the lane height, from 0 at the bottom to 1 at the top.
    fn value_at(self, part: f32) -> i8 {
        match self {
            Self::Velocity => (part * 127.0).round().clamp(1.0, 127.0) as i8,
            Self::Offset(kind) => {
                let max = f32::from(kind.max());
                ((part * 2.0 - 1.0) * max).round().clamp(-max, max) as i8
            }
        }
    }

    /// Give the part of the lane height where a value is, from 0 to 1.
    fn part_of(self, value: i8) -> f32 {
        match self {
            Self::Velocity => f32::from(value) / 127.0,
            Self::Offset(kind) => 0.5 + 0.5 * f32::from(value) / f32::from(kind.max()),
        }
    }

    /// Give the text of a value.
    fn text(self, value: i8) -> String {
        match self {
            Self::Velocity => value.to_string(),
            Self::Offset(kind) => kind.text(value),
        }
    }
}

/// Show the menu of the lane under the grid. Give the lane.
fn lane_menu(ui: &mut Ui, rect: Rect) -> StepLane {
    let id = Id::unique("drum-step-lane");
    let mut lane = ui.data(|d| d.get_temp::<StepLane>(id)).unwrap_or_default();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    ComboBox::from_id_salt("drum-lane-menu")
        .width(LANE_MENU_WIDTH)
        .selected_text(lane.name())
        .show_ui(&mut child, |ui| {
            for choice in StepLane::ALL {
                ui.selectable_value(&mut lane, choice, choice.name());
            }
        })
        .response
        .hint(
            "What the lane under the steps sets: the velocity, the pitch, the pan or the decay of \
             each step of the selected row",
        );
    ui.data_mut(|d| d.insert_temp(id, lane));
    lane
}

/// Show the lane of the selected row under the grid with its menu. A drag
/// sets the values on a line from the press to the pointer, so one drag makes
/// a crescendo. A double-click resets one step. `steps_left` is the left edge
/// of the first step of the page.
pub(super) fn step_lane(
    ui: &mut Ui,
    cells: &CellView<'_>,
    pad: usize,
    name: &str,
    steps_left: f32,
    actions: &mut Vec<Action>,
) {
    let pattern = cells.pattern;
    let pitch = pattern.pitches[pad];
    let left = ui.cursor().left();
    let right = steps_left + cells.page.len() as f32 * cells.width;
    let (row_rect, _) = ui.allocate_exact_size(
        Vec2::new(right - left + HANDLE_WIDTH, LANE_HEIGHT),
        Sense::hover(),
    );
    let lane = Rect::from_x_y_ranges(steps_left..=right, row_rect.y_range());
    let kind = lane_menu(
        ui,
        Rect::from_min_max(row_rect.min, Pos2::new(steps_left, row_rect.bottom())),
    );
    let center =
        |index: usize| steps_left + ((index - cells.page.start) as f32 + 0.5) * cells.width;
    let y_of = |value: i8| lane.bottom() - lane.height() * kind.part_of(value);
    let painter = ui.painter();
    let palette = Palette::of_ui(ui);
    cut_text(
        ui,
        Rect::from_x_y_ranges(
            left + 4.0..=steps_left - COLUMN_GAP,
            lane.top()..=lane.bottom() - 2.0,
        ),
        &format!("{} · {name}", pad + 1),
        (crate::gui::label_font(ui.style()), palette.text),
        Align2::LEFT_BOTTOM,
    );
    painter.rect_filled(lane, CornerRadius::same(2), palette.lane);
    let response = ui
        .interact(
            lane,
            Id::unique(("drum-step-lane", pattern.track.0)),
            Sense::click_and_drag(),
        )
        .hint(kind.hint());
    let step_at = |x: f32| {
        let column = ((x - steps_left) / cells.width).max(0.0) as usize;
        cells.page.start + column.min(cells.page.len().saturating_sub(1))
    };
    let value_at = |y: f32| kind.value_at((lane.bottom() - y) / lane.height());
    let pointer = response.interact_pointer_pos();
    // A click sets one step, like a drag that does not move.
    let span = drag_span(ui, &response)
        .or_else(|| pointer.filter(|_| response.clicked()).map(|at| (at, at)));
    // The new values while the drag runs: from the press to the pointer.
    let line = span.map(|(from, to)| {
        let (start, end) = (step_at(from.x), step_at(to.x));
        let (low, high) = (start.min(end), start.max(end));
        (low..=high)
            .map(|index| {
                let x = center(index);
                let part = if (to.x - from.x).abs() < 1.0 {
                    1.0
                } else {
                    ((x - from.x) / (to.x - from.x)).clamp(0.0, 1.0)
                };
                (index, value_at(from.y + (to.y - from.y) * part))
            })
            .collect::<Vec<_>>()
    });
    let base = match kind {
        StepLane::Velocity => lane.bottom(),
        StepLane::Offset(_) => {
            painter.hline(
                lane.x_range(),
                y_of(0),
                palette.stroke(1.0, palette.grid_line),
            );
            y_of(0)
        }
    };
    let row = pattern.settings.row_length(pitch, pattern.count).max(1);
    let notes = pattern.midi.notes();
    // The step whose value shows as text: over the narrow cells, more texts do not fit.
    let named = span.map(|(_, to)| step_at(to.x));
    for index in cells.page.clone() {
        let Some(step) = pattern.settings.read(notes, pitch, index % row) else {
            continue;
        };
        let preview = line
            .as_ref()
            .and_then(|l| l.iter().find(|(i, _)| *i == index % row))
            .map(|(_, v)| *v);
        let value = preview.unwrap_or(kind.get(&step));
        // A step without a change shows a thin bar on the middle line.
        let (top, bottom) = (y_of(value).min(base - 1.0), y_of(value).max(base));
        let half = cells.width / 2.0 - 1.5;
        let bar = Rect::from_x_y_ranges(center(index) - half..=center(index) + half, top..=bottom);
        let alpha = if index >= row { 70 } else { 220 };
        let color = step_color(alpha, cells.silent[pad]);
        painter.rect_filled(bar, CornerRadius::same(1), color);
        let shows = match kind {
            StepLane::Velocity => preview.is_some() && index < row,
            StepLane::Offset(_) => named == Some(index),
        };
        if shows {
            // The text of an offset is on the other side of the middle line, in the lane.
            let (y, align) = match kind {
                StepLane::Velocity => (bar.top() - 1.0, Align2::CENTER_BOTTOM),
                StepLane::Offset(_) if value > 0 => (base + 2.0, Align2::CENTER_TOP),
                StepLane::Offset(_) => (base - 2.0, Align2::CENTER_BOTTOM),
            };
            painter.text(
                Pos2::new(center(index), y),
                align,
                kind.text(value),
                crate::gui::label_font(ui.style()),
                palette.strong,
            );
        }
    }
    if response.double_clicked()
        && let Some(at) = pointer
    {
        let value = match kind {
            StepLane::Velocity => cells.velocity.min(127) as i8,
            StepLane::Offset(_) => 0,
        };
        actions.push(pattern.set_lane(pitch, kind, &[(step_at(at.x) % row, value)]));
    } else if (response.drag_stopped() || response.clicked())
        && let Some(line) = line
    {
        // The copies of a shorter row change with their first step.
        let changes: Vec<(usize, i8)> = line.into_iter().filter(|(i, _)| *i < row).collect();
        if !changes.is_empty() {
            actions.push(pattern.set_lane(pitch, kind, &changes));
        }
    }
}
