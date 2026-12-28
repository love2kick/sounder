//! The step grid: one row for each pad, with the name, the menu and the length of the row.

use std::ops::Range;

use eframe::egui::{
    self, Align2, Button, CornerRadius, CursorIcon, DragValue, Id, Pos2, Rect, Response, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};
use sounder_dsp::drums::{PADS, PadMutes};
use sounder_model::{InstrumentModel, Note, Step, euclid_row, fill_row, random_row, shift_row};

use super::pads::{
    CLICK_VELOCITY, MARK_SIZE, mute_items, mute_marks, press_or_release, silent_reason,
};
use super::step_cell::step_cell;
use super::step_lane::{LANE_HEIGHT, step_lane};
use super::step_paint::{Pattern, StepPaint, step_paint};
use super::step_toolbar::{marks_width, names_width, page_row};
use super::step_view::{MAX_STEPS, PageState, StepView};
use super::{COLUMN_GAP, LIT_COLOR, SELECTED_COLOR, pad_name};
use crate::gui::actions::{Action, SampleAction};
use crate::gui::info::Hint;
use crate::gui::theme::{Palette, on_color};

/// The height of the header row of the step grid, in points.
const HEADER_HEIGHT: f32 = 14.0;

/// The width of the row length field of the step view.
const ROW_LENGTH_WIDTH: f32 = 40.0;

/// The height of a step row.
pub(super) const ROW_HEIGHT: f32 = 20.0;

/// The smallest and the largest width of a step cell. The page fits the
/// width with cells of at least `MIN_CELL` points, else it scrolls.
pub(super) const MIN_CELL: f32 = 14.0;
const MAX_CELL: f32 = 32.0;

/// The width of the step count handle at the end of the grid.
pub(super) const HANDLE_WIDTH: f32 = 12.0;

/// The data of all step cells of one view.
pub(super) struct CellView<'a> {
    pub(super) pattern: &'a Pattern<'a>,
    /// The steps of the page.
    pub(super) page: Range<usize>,
    /// The width of the row names in points.
    names: f32,
    /// The cell width in points.
    pub(super) width: f32,
    /// The velocity of a new step.
    pub(super) velocity: u8,
    /// The step that plays now (from 0, before the repeat of shorter rows), or `None`.
    pub(super) playing: Option<usize>,
    /// The mutes and the solos of the pads.
    mutes: PadMutes,
    /// The pads whose notes are silent.
    pub(super) silent: [bool; PADS],
    /// The pads that light now.
    lit: [bool; PADS],
    /// The drag over the cells, or `None`.
    pub(super) paint: Option<StepPaint>,
}

impl CellView<'_> {
    /// The distance from the left edge of a row to its first step.
    fn left(&self) -> f32 {
        self.names + ROW_LENGTH_WIDTH + 2.0 * COLUMN_GAP
    }

    /// The width of a row with a full page of `columns` steps.
    fn row_width(&self, columns: usize) -> f32 {
        self.left() + columns as f32 * self.width + HANDLE_WIDTH
    }
}

/// The step grid of a clip: what the view gives to it.
pub(super) struct StepGrid<'a> {
    pub(super) view: &'a StepView,
    pub(super) pattern: &'a Pattern<'a>,
    pub(super) instrument: &'a InstrumentModel,
    /// The pads that light now.
    pub(super) lit: [bool; PADS],
    /// The velocity of a new step.
    pub(super) velocity: u8,
}

/// The rows of the grid in one frame.
struct Rows<'a> {
    /// The names of the pads.
    names: &'a [String],
    /// The rows that show.
    shown: [bool; PADS],
    /// The step columns of a full page.
    columns: usize,
    /// The left edge of the first step of the page.
    left: f32,
    /// The largest height of all rows in points.
    height: f32,
}

impl StepGrid<'_> {
    /// Show the page row, the step grid with the row names, the step count handle
    /// and the lane of the selected row.
    pub(super) fn show(&self, ui: &mut Ui, selected: &mut usize, actions: &mut Vec<Action>) {
        let pattern = self.pattern;
        let state_id = Id::unique(("drum-page", self.view.clip));
        let mut state = ui
            .data(|d| d.get_temp::<PageState>(state_id))
            .unwrap_or_default();
        let names: Vec<String> = (0..PADS)
            .map(|pad| format!("{} {}", pad + 1, pad_name(self.instrument, pad)))
            .collect();
        let names_width = names_width(ui, &names) + marks_width();
        let fixed = names_width + ROW_LENGTH_WIDTH + 2.0 * COLUMN_GAP + HANDLE_WIDTH;
        let room = ui.available_width() - fixed - ui.spacing().scroll.allocated_width();
        let (pages, only_used) = page_row(ui, self.view, pattern, room, &mut state);
        let columns = pages.columns();
        let width = (room / columns as f32).floor().clamp(MIN_CELL, MAX_CELL);
        let mut cells = self.cells(pages.steps(state.bar), names_width, width);
        for (shown, pitch) in state.rows.iter_mut().zip(&pattern.pitches) {
            *shown |= pattern.midi.notes().iter().any(|n| n.pitch == *pitch);
        }
        ui.data_mut(|d| d.insert_temp(state_id, state));
        let area = ui.available_rect_before_wrap();
        egui::ScrollArea::horizontal()
            .id_salt(("drum-grid", pattern.track.0))
            .show(ui, |ui| {
                let header = header_row(ui, names_width);
                let left = header.left() + cells.left();
                step_numbers(ui, header, left, &cells);
                cells.paint = step_paint(ui, &cells, left, actions);
                let height = area.height() - LANE_HEIGHT - HEADER_HEIGHT - 12.0;
                let rows = Rows {
                    names: &names,
                    shown: if only_used { state.rows } else { [true; PADS] },
                    columns,
                    left,
                    height: height.max(ROW_HEIGHT * 2.0),
                };
                self.rows(ui, &cells, &rows, selected, actions);
                let pad = *selected;
                let name = pad_name(self.instrument, pad);
                step_lane(ui, &cells, (pad, &name), left, actions);
            });
    }

    /// Give the data of the cells for the steps of `page`.
    fn cells(&self, page: Range<usize>, names: f32, width: f32) -> CellView<'_> {
        let mutes = PadMutes::of(&self.instrument.params);
        CellView {
            pattern: self.pattern,
            page,
            names,
            width,
            velocity: self.velocity,
            playing: (self.view.play)
                .map(|play| (play / self.pattern.settings.step).floor().max(0.0) as usize),
            mutes,
            silent: mutes.silent(),
            lit: self.lit,
            paint: None,
        }
    }

    /// Show the rows of the pads in a scroll area, and the step count handle after the last step.
    fn rows(
        &self,
        ui: &mut Ui,
        cells: &CellView<'_>,
        rows: &Rows<'_>,
        selected: &mut usize,
        actions: &mut Vec<Action>,
    ) {
        egui::ScrollArea::vertical()
            .id_salt(("drum-rows", self.pattern.track.0))
            .max_height(rows.height)
            // Start at the bottom: pad 1 (often the kick) is the lowest row.
            .stick_to_bottom(true)
            .show(ui, |ui| {
                let top = ui.cursor().top();
                for pad in (0..PADS).rev() {
                    if !rows.shown[pad] && pad != *selected {
                        continue;
                    }
                    let size = Vec2::new(cells.row_width(rows.columns), ROW_HEIGHT);
                    let rect = Rect::from_min_size(ui.cursor().min, size);
                    if ui.is_rect_visible(rect) {
                        let row = StepRow {
                            cells,
                            pad,
                            name: &rows.names[pad],
                            play_steps: self.view.play_steps,
                        };
                        row.show(ui, selected, actions);
                    } else {
                        ui.allocate_exact_size(size, Sense::hover());
                    }
                }
                let bottom = ui.cursor().top() - ui.spacing().item_spacing.y;
                if cells.page.end == self.pattern.count {
                    let right = rows.left + cells.page.len() as f32 * cells.width;
                    let grid = Rect::from_x_y_ranges(rows.left..=right, top..=bottom);
                    count_handle(ui, cells, grid, actions);
                }
            });
    }
}

/// Show the header of the step grid: "Row" and "Len" over the columns of
/// [`StepRow`]. Give the rectangle of the header for [`step_numbers`].
fn header_row(ui: &mut Ui, names: f32) -> Rect {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = COLUMN_GAP;
        ui.add_sized(
            [names - marks_width(), HEADER_HEIGHT],
            egui::Label::new("Row"),
        )
        .hint("Click a row name to play the pad. Right-click for the row menu.");
        ui.allocate_space(Vec2::new(marks_width() - COLUMN_GAP, HEADER_HEIGHT));
        ui.add_sized([ROW_LENGTH_WIDTH, HEADER_HEIGHT], egui::Label::new("Len"))
            .hint("The length of the row in steps. A shorter row repeats.");
        ui.allocate_space(Vec2::new(ui.available_width(), HEADER_HEIGHT));
    })
    .response
    .rect
}

/// Paint the numbers of the steps at each beat in the header, over the step
/// cells from `left`: the numbers stay over their cells.
fn step_numbers(ui: &Ui, header: Rect, left: f32, cells: &CellView<'_>) {
    let text = ui.visuals().text_color();
    for (column, index) in cells.page.clone().enumerate() {
        if !index.is_multiple_of(4) {
            continue;
        }
        ui.painter().text(
            Pos2::new(left + column as f32 * cells.width + 2.0, header.center().y),
            Align2::LEFT_CENTER,
            (index + 1).to_string(),
            crate::gui::label_font(ui.style()),
            text,
        );
    }
}

/// One row of the step grid.
struct StepRow<'a> {
    cells: &'a CellView<'a>,
    pad: usize,
    name: &'a str,
    /// Tells if a click that sets a step also plays the pad.
    play_steps: bool,
}

impl StepRow<'_> {
    /// Show the name of the pad with the row menu, the row length and the steps of the page.
    fn show(&self, ui: &mut Ui, selected: &mut usize, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = COLUMN_GAP;
            let label = self.label(ui, self.pad == *selected);
            let marks = self.marks(ui);
            self.play(ui, &label, selected, actions);
            label
                .union(marks)
                .context_menu(|ui| row_menu(ui, self.cells, self.pad, actions));
            let row = self.length(ui, actions);
            ui.spacing_mut().item_spacing.x = 0.0;
            self.steps(ui, row, actions);
            // The room for the step count handle.
            ui.add_space(HANDLE_WIDTH);
        });
    }

    /// Show the button with the name of the pad.
    fn label(&self, ui: &mut Ui, selected: bool) -> Response {
        let (cells, pad, name) = (self.cells, self.pad, self.name);
        let palette = Palette::of_ui(ui);
        let silent = cells.silent[pad];
        let button = if cells.lit[pad] {
            let text = RichText::new(name).color(on_color(LIT_COLOR));
            Button::new(text).fill(LIT_COLOR)
        } else if silent {
            let text = RichText::new(name).color(palette.pad_silent_text);
            Button::new(text).fill(palette.pad_silent)
        } else {
            Button::new(name).selected(selected)
        };
        let size = [cells.names - marks_width(), ROW_HEIGHT];
        let label = ui.add_sized(size, button.truncate()).hint(format!(
            "{name}. {}Click to play the pad and select the row. Right-click for the row menu.",
            silent_reason(&cells.mutes, pad)
                .map_or_else(String::new, |reason| format!("{reason} "))
        ));
        if (silent || cells.lit[pad]) && selected {
            let frame = Stroke::new(2.0, ui.visuals().selection.bg_fill);
            ui.painter()
                .rect_stroke(label.rect, 2.0, frame, StrokeKind::Inside);
        }
        label
    }

    /// Show the marks "M" and "S" after the name.
    fn marks(&self, ui: &mut Ui) -> Response {
        let size = Vec2::new(marks_width() - COLUMN_GAP, ROW_HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let corner = Pos2::new(rect.right() + 1.0, rect.center().y - MARK_SIZE[0] / 2.0);
        mute_marks(
            ui.painter(),
            corner,
            MARK_SIZE[0],
            &self.cells.mutes,
            self.pad,
        );
        response
    }

    /// Play the pad while the button of the name is down.
    fn play(&self, ui: &Ui, label: &Response, selected: &mut usize, actions: &mut Vec<Action>) {
        let (track, pad) = (self.cells.pattern.track, self.pad);
        let held_id = Id::unique(("drum-row-held", track.0));
        let mut held = ui.data(|d| d.get_temp::<Option<usize>>(held_id)).flatten();
        match press_or_release(ui, label, pad, &mut held) {
            Some(true) => {
                *selected = pad;
                let shift = ui.input(|i| i.modifiers.shift);
                let velocity = if shift { 127 } else { CLICK_VELOCITY };
                actions.push(SampleAction::PreviewPad(track, pad, velocity).into());
            }
            // The release ends the note: with note repeat on, the pad repeats until then (D85).
            Some(false) => actions.push(SampleAction::PreviewPad(track, pad, 0).into()),
            None => {}
        }
        ui.data_mut(|d| d.insert_temp(held_id, held));
    }

    /// Show the field with the row length. Give the length of the row in this frame.
    fn length(&self, ui: &mut Ui, actions: &mut Vec<Action>) -> usize {
        let pattern = self.cells.pattern;
        let (settings, length) = (&pattern.settings, pattern.length);
        let pitch = pattern.pitches[self.pad];
        let row = settings.row_length(pitch, pattern.count);
        let mut new_row = row;
        ui.add_sized(
            [ROW_LENGTH_WIDTH, ROW_HEIGHT],
            DragValue::new(&mut new_row).range(1..=pattern.count),
        )
        .hint("The row length in steps. A shorter row repeats (polymeter).");
        if new_row != row {
            let mut new = settings.clone();
            new.set_row_length(pitch, new_row, pattern.count);
            let notes = settings.convert(pattern.midi.notes(), &[pitch], length, &new, length);
            actions.push(pattern.replace(notes, length, new, "Row length"));
        }
        row
    }

    /// Show the steps of the page. `row` is the row length in steps.
    fn steps(&self, ui: &mut Ui, row: usize, actions: &mut Vec<Action>) {
        let (cells, pad) = (self.cells, self.pad);
        let (pattern, track) = (cells.pattern, cells.pattern.track);
        let pitch = pattern.pitches[pad];
        // The cells read only the notes of their row: a long clip has many notes.
        let notes: Vec<Note> = pattern
            .midi
            .notes()
            .iter()
            .filter(|n| n.pitch == pitch)
            .copied()
            .collect();
        for index in cells.page.clone() {
            let step = pattern.settings.read(&notes, pitch, index);
            // A copy in a shorter row changes at the release.
            let step = (cells.paint.filter(|_| index < row))
                .map_or(step, |p| p.step((pad, index), step, cells.velocity));
            let set = step_cell(ui, cells, (pad, index, row), step, actions);
            if let Some(velocity) = set.filter(|_| self.play_steps) {
                // A step click is short: the release follows at once, so a
                // note repeat stops after its first hit (D85).
                actions.push(SampleAction::PreviewPad(track, pad, velocity).into());
                actions.push(SampleAction::PreviewPad(track, pad, 0).into());
            }
        }
    }
}

/// Show the right-click menu of the row of a pad: mute, solo, copy, paste,
/// clear, shift, fill, random and Euclid.
fn row_menu(ui: &mut Ui, cells: &CellView<'_>, pad: usize, actions: &mut Vec<Action>) {
    let pattern = cells.pattern;
    mute_items(ui, (pattern.track, pad), &cells.mutes, actions);
    let pitch = pattern.pitches[pad];
    let row = pattern
        .settings
        .row(pattern.midi.notes(), pitch, pattern.length);
    let new_step = Step {
        velocity: cells.velocity,
        ..Step::default()
    };
    let mut set = |ui: &mut Ui, steps: &[Option<Step>], label: &'static str| {
        actions.push(pattern.set_row(pitch, steps, label));
        ui.close();
    };
    copy_items(ui, &row, &mut set);
    ui.separator();
    if ui.button("Shift left").clicked() {
        set(ui, &shift_row(&row, -1), "Shift row");
    }
    if ui.button("Shift right").clicked() {
        set(ui, &shift_row(&row, 1), "Shift row");
    }
    ui.separator();
    for every in [2, 3, 4] {
        if ui
            .button(format!("Fill every {every}"))
            .hint("Set each step of this number, from the first step. The other steps clear.")
            .clicked()
        {
            set(ui, &fill_row(row.len(), every, new_step), "Fill row");
        }
    }
    random_item(ui, row.len(), new_step, &mut set);
    ui.menu_button("Euclid…", |ui| {
        euclid_items(ui, row.len(), new_step, &mut set);
    });
}

/// Show the menu items "Copy row", "Paste row" and "Clear row". `set` writes the row.
fn copy_items(
    ui: &mut Ui,
    row: &[Option<Step>],
    set: &mut impl FnMut(&mut Ui, &[Option<Step>], &'static str),
) {
    let clipboard_id = Id::unique("drum-row-clipboard");
    if ui.button("Copy row").clicked() {
        ui.data_mut(|d| d.insert_temp(clipboard_id, row.to_vec()));
        ui.close();
    }
    if let Some(copy) = ui.data(|d| d.get_temp::<Vec<Option<Step>>>(clipboard_id))
        && ui.button("Paste row").clicked()
    {
        set(ui, &copy, "Paste row");
    }
    if ui.button("Clear row").clicked() {
        set(ui, &[], "Clear row");
    }
}

/// Show the menu item "Random" with its chance for a row of `len` steps. `set` writes the row.
fn random_item(
    ui: &mut Ui,
    len: usize,
    new_step: Step,
    set: &mut impl FnMut(&mut Ui, &[Option<Step>], &'static str),
) {
    let chance_id = Id::unique("drum-row-random-chance");
    let mut chance = ui.data(|d| d.get_temp::<u8>(chance_id)).unwrap_or(50);
    ui.horizontal(|ui| {
        if ui
            .button("Random")
            .hint("Set each step with this chance. The other steps clear.")
            .clicked()
        {
            let seed = (ui.input(|i| i.time) * 1000.0) as u64;
            set(ui, &random_row(len, chance, seed, new_step), "Random row");
        }
        ui.add(DragValue::new(&mut chance).range(1..=100).suffix(" %"));
    });
    ui.data_mut(|d| d.insert_temp(chance_id, chance));
}

/// Show the hits and the rotation of a Euclid row of `len` steps. `set` writes the row.
fn euclid_items(
    ui: &mut Ui,
    len: usize,
    new_step: Step,
    set: &mut impl FnMut(&mut Ui, &[Option<Step>], &'static str),
) {
    let euclid_id = Id::unique("drum-row-euclid");
    let (mut pulses, mut rotation) = ui
        .data(|d| d.get_temp::<(usize, usize)>(euclid_id))
        .unwrap_or((4, 0));
    ui.add(DragValue::new(&mut pulses).range(1..=len).prefix("Hits "));
    ui.add(
        DragValue::new(&mut rotation)
            .range(0..=len.saturating_sub(1))
            .prefix("Rotation "),
    );
    ui.data_mut(|d| d.insert_temp(euclid_id, (pulses, rotation)));
    if ui
        .button("Apply")
        .hint("Spread the hits as evenly as possible over the steps of the row")
        .clicked()
    {
        set(
            ui,
            &euclid_row(len, pulses, rotation, new_step),
            "Euclid row",
        );
    }
}

/// Give the press position and the pointer position of a drag of `response`, also
/// in the frame of the release: egui has no press position there any more.
pub(super) fn drag_span(ui: &Ui, response: &egui::Response) -> Option<(Pos2, Pos2)> {
    let id = response.id.with("press");
    if response.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        ui.data_mut(|d| d.insert_temp(id, origin));
    }
    if !response.dragged() && !response.drag_stopped() {
        return None;
    }
    let from = ui.data(|d| d.get_temp::<Pos2>(id))?;
    Some((from, ui.input(|i| i.pointer.interact_pos())?))
}

/// Show the handle at the end of the grid: a drag changes the step count in
/// steps of 4.
fn count_handle(ui: &mut Ui, cells: &CellView<'_>, grid: Rect, actions: &mut Vec<Action>) {
    if !grid.is_positive() {
        return;
    }
    let pattern = cells.pattern;
    let rect = Rect::from_min_max(
        Pos2::new(grid.right() + 3.0, grid.top()),
        Pos2::new(grid.right() + HANDLE_WIDTH - 1.0, grid.bottom()),
    );
    let response = ui
        .interact(
            rect,
            Id::unique(("drum-count-handle", pattern.track.0)),
            Sense::drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .hint("Drag to change the number of steps in steps of 4");
    let column = cells.width;
    let dragged = drag_span(ui, &response).map(|(from, to)| {
        let groups = ((to.x - from.x) / (column * 4.0)).round() as isize;
        // A longer clip keeps its steps when the drag does not move.
        let most = MAX_STEPS.max(pattern.count) as isize;
        (pattern.count as isize + groups * 4).clamp(4, most) as usize
    });
    let painter = ui.painter();
    let active = response.hovered() || response.dragged();
    let palette = Palette::of_ui(ui);
    painter.rect_filled(
        rect,
        CornerRadius::same(2),
        palette.ink(if active { 150 } else { 80 }),
    );
    if let Some(new_count) = dragged {
        // An end before the page shows at the left edge.
        let x = grid.left() + new_count.saturating_sub(cells.page.start) as f32 * column;
        painter.vline(x, grid.y_range(), Stroke::new(2.0, SELECTED_COLOR));
        painter.text(
            Pos2::new(x + 4.0, grid.top()),
            Align2::LEFT_TOP,
            format!("{new_count} steps"),
            egui::FontId::proportional(12.0),
            palette.strong,
        );
        if response.drag_stopped() && new_count != pattern.count {
            actions.push(pattern.resize(new_count, "Step count"));
        }
    }
}
