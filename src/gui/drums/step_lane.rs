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
    (pad, name): (usize, &str),
    steps_left: f32,
    actions: &mut Vec<Action>,
) {
    let pattern = cells.pattern;
    let left = ui.cursor().left();
    let right = steps_left + cells.page.len() as f32 * cells.width;
    let (row_rect, _) = ui.allocate_exact_size(
        Vec2::new(right - left + HANDLE_WIDTH, LANE_HEIGHT),
        Sense::hover(),
    );
    let rect = Rect::from_x_y_ranges(steps_left..=right, row_rect.y_range());
    let menu = Rect::from_min_max(row_rect.min, Pos2::new(steps_left, row_rect.bottom()));
    let lane = LaneView {
        cells,
        pad,
        kind: lane_menu(ui, menu),
        rect,
        row: (pattern.settings)
            .row_length(pattern.pitches[pad], pattern.count)
            .max(1),
    };
    lane.paint_back(ui, left, name);
    let response = ui
        .interact(
            rect,
            Id::unique(("drum-step-lane", pattern.track.0)),
            Sense::click_and_drag(),
        )
        .hint(lane.kind.hint());
    let pointer = response.interact_pointer_pos();
    // A click sets one step, like a drag that does not move.
    let span = drag_span(ui, &response)
        .or_else(|| pointer.filter(|_| response.clicked()).map(|at| (at, at)));
    // The new values while the drag runs: from the press to the pointer.
    let line = span.map(|(from, to)| lane.line(from, to));
    // The step whose value shows as text: over the narrow cells, more texts do not fit.
    let named = span.map(|(_, to)| lane.step_at(to.x));
    lane.paint_bars(ui, line.as_deref(), named);
    if response.double_clicked()
        && let Some(at) = pointer
    {
        lane.reset(at, actions);
    } else if (response.drag_stopped() || response.clicked())
        && let Some(line) = line
    {
        lane.set(line, actions);
    }
}

/// The lane of one pad in one frame.
struct LaneView<'a> {
    cells: &'a CellView<'a>,
    pad: usize,
    /// The value that the lane shows.
    kind: StepLane,
    /// The place of the bars.
    rect: Rect,
    /// The row length in steps.
    row: usize,
}

impl LaneView<'_> {
    /// The center of step `index` on the screen.
    fn center(&self, index: usize) -> f32 {
        let column = (index - self.cells.page.start) as f32;
        self.rect.left() + (column + 0.5) * self.cells.width
    }

    /// The height of `value` on the screen.
    fn y_of(&self, value: i8) -> f32 {
        self.rect.bottom() - self.rect.height() * self.kind.part_of(value)
    }

    /// The value at the height `y`.
    fn value_at(&self, y: f32) -> i8 {
        self.kind
            .value_at((self.rect.bottom() - y) / self.rect.height())
    }

    /// The step of the page at `x`, or the nearest one.
    fn step_at(&self, x: f32) -> usize {
        let page = &self.cells.page;
        let column = ((x - self.rect.left()) / self.cells.width).max(0.0) as usize;
        page.start + column.min(page.len().saturating_sub(1))
    }

    /// The line that no change has: the bottom for the velocity, else the middle.
    fn base(&self) -> f32 {
        match self.kind {
            StepLane::Velocity => self.rect.bottom(),
            StepLane::Offset(_) => self.y_of(0),
        }
    }

    /// Give the values of the steps on the line from `from` to `to`.
    fn line(&self, from: Pos2, to: Pos2) -> Vec<(usize, i8)> {
        let (start, end) = (self.step_at(from.x), self.step_at(to.x));
        (start.min(end)..=start.max(end))
            .map(|index| {
                let x = self.center(index);
                let part = if (to.x - from.x).abs() < 1.0 {
                    1.0
                } else {
                    ((x - from.x) / (to.x - from.x)).clamp(0.0, 1.0)
                };
                (index, self.value_at(from.y + (to.y - from.y) * part))
            })
            .collect()
    }

    /// Paint the name of the pad from `left` to the bars, and the ground of the bars.
    fn paint_back(&self, ui: &Ui, left: f32, name: &str) {
        let palette = Palette::of_ui(ui);
        let lane = self.rect;
        cut_text(
            ui,
            Rect::from_x_y_ranges(
                left + 4.0..=lane.left() - COLUMN_GAP,
                lane.top()..=lane.bottom() - 2.0,
            ),
            &format!("{} · {name}", self.pad + 1),
            (crate::gui::label_font(ui.style()), palette.text),
            Align2::LEFT_BOTTOM,
        );
        ui.painter()
            .rect_filled(lane, CornerRadius::same(2), palette.lane);
    }

    /// Paint the bars of the page with the values of `line` during a drag. `named` is
    /// the step under the pointer.
    fn paint_bars(&self, ui: &Ui, line: Option<&[(usize, i8)]>, named: Option<usize>) {
        if let StepLane::Offset(_) = self.kind {
            let palette = Palette::of_ui(ui);
            let stroke = palette.stroke(1.0, palette.grid_line);
            ui.painter().hline(self.rect.x_range(), self.base(), stroke);
        }
        let pattern = self.cells.pattern;
        let pitch = pattern.pitches[self.pad];
        let notes = pattern.midi.notes();
        for index in self.cells.page.clone() {
            let first = index % self.row;
            let Some(step) = pattern.settings.read(notes, pitch, first) else {
                continue;
            };
            let preview = line
                .and_then(|l| l.iter().find(|(i, _)| *i == first))
                .map(|(_, v)| *v);
            let value = preview.unwrap_or(self.kind.get(&step));
            let shows = match self.kind {
                StepLane::Velocity => preview.is_some() && index < self.row,
                StepLane::Offset(_) => named == Some(index),
            };
            self.paint_bar(ui, index, value, shows);
        }
    }

    /// Paint the bar of step `index`, with its value as a text if `shows`.
    fn paint_bar(&self, ui: &Ui, index: usize, value: i8, shows: bool) {
        let (x, y, base) = (self.center(index), self.y_of(value), self.base());
        // A step without a change shows a thin bar on the middle line.
        let (top, bottom) = (y.min(base - 1.0), y.max(base));
        let half = self.cells.width / 2.0 - 1.5;
        let bar = Rect::from_x_y_ranges(x - half..=x + half, top..=bottom);
        let alpha = if index >= self.row { 70 } else { 220 };
        let color = step_color(alpha, self.cells.silent[self.pad]);
        ui.painter().rect_filled(bar, CornerRadius::same(1), color);
        if shows {
            // The text of an offset is on the other side of the middle line, in the lane.
            let (y, align) = match self.kind {
                StepLane::Velocity => (bar.top() - 1.0, Align2::CENTER_BOTTOM),
                StepLane::Offset(_) if value > 0 => (base + 2.0, Align2::CENTER_TOP),
                StepLane::Offset(_) => (base - 2.0, Align2::CENTER_BOTTOM),
            };
            ui.painter().text(
                Pos2::new(x, y),
                align,
                self.kind.text(value),
                crate::gui::label_font(ui.style()),
                Palette::of_ui(ui).strong,
            );
        }
    }

    /// Give the step at `at` the velocity of new steps, or no change against the pad.
    fn reset(&self, at: Pos2, actions: &mut Vec<Action>) {
        let value = match self.kind {
            StepLane::Velocity => self.cells.velocity.min(127) as i8,
            StepLane::Offset(_) => 0,
        };
        let values = [(self.step_at(at.x) % self.row, value)];
        let pattern = self.cells.pattern;
        actions.push(pattern.set_lane(pattern.pitches[self.pad], self.kind, &values));
    }

    /// Give the steps the values of `line`.
    fn set(&self, line: Vec<(usize, i8)>, actions: &mut Vec<Action>) {
        // The copies of a shorter row change with their first step.
        let mut changes = line;
        changes.retain(|(index, _)| *index < self.row);
        if !changes.is_empty() {
            let pattern = self.cells.pattern;
            actions.push(pattern.set_lane(pattern.pitches[self.pad], self.kind, &changes));
        }
    }
}
