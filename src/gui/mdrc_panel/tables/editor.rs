//! One frame table in the editor: its settings, its steps under their numbers, and their changes.

use eframe::egui::{
    self, Align2, Button, CursorIcon, Id, Rect, Response, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};
use sounder_engine::TrackId;
use sounder_mdrc::{FrameTables, MAX_SPEED, MAX_STEPS, Table, TableSettings, TableStep};
use sounder_ui::cell::small_value_text;

use super::super::room::Room;
use super::super::{GAP, menu, menu_cell, row_height};
use crate::controller::mods::ModOwner;
use crate::gui::actions::{Action, SynthAction};
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, menu_button};
use crate::gui::text::{small_font, small_mono};
use crate::gui::theme::Palette;

/// The height of the numbers over the steps as a part of a row of buttons.
const HEAD: f32 = 0.875;

/// The width of the names at the left of the steps in points.
const NAMES: f32 = 44.0;

/// The least and the largest width of a step in points: few steps are wider.
const STEP: (f32, f32) = (40.0, 78.0);

/// One table with its place in the four tables.
pub(super) struct Editor<'a, T> {
    pub(super) track: TrackId,
    pub(super) tables: &'a FrameTables,
    pub(super) place: fn(&mut FrameTables) -> &mut Table<T>,
    pub(super) table: Table<T>,
    /// The step that plays now.
    pub(super) playing: Option<usize>,
    /// The ID of the parts of this editor: the panel and the large window have their own.
    pub(super) id: Id,
    /// The size of the steps with their names and numbers in points.
    pub(super) size: Vec2,
    pub(super) room: Room,
}

impl<T: TableStep> Editor<'_, T> {
    /// Put new steps and settings into the table. Changes with the same `stroke` are one undo step.
    pub(super) fn set(
        &self,
        steps: &[T],
        settings: TableSettings,
        stroke: Option<u64>,
        actions: &mut Vec<Action>,
    ) {
        let table = Table::new(steps, settings);
        if table == self.table {
            return;
        }
        let mut tables = Box::new(*self.tables);
        *(self.place)(&mut tables) = table;
        let merge = stroke.map(|stroke| format!("draw frame table {stroke}"));
        actions.push(SynthAction::SetFrameTables(self.owner(), tables, merge).into());
    }

    fn owner(&self) -> ModOwner {
        ModOwner::Track(self.track)
    }

    /// Put a copy of the step `at` after it, or the first step into an empty table.
    pub(super) fn insert(&self, at: usize, actions: &mut Vec<Action>) {
        let mut steps = self.table.steps().to_vec();
        if steps.len() >= MAX_STEPS {
            return;
        }
        let new = steps.get(at).copied().unwrap_or_default();
        steps.insert((at + 1).min(steps.len()), new);
        let moved = |step: Option<u8>| step.map(|s| s + u8::from(usize::from(s) > at));
        self.set(&steps, self.moved_marks(moved), None, actions);
    }

    /// Remove the step `at`.
    pub(super) fn remove(&self, at: usize, actions: &mut Vec<Action>) {
        let mut steps = self.table.steps().to_vec();
        if at < steps.len() {
            steps.remove(at);
            let moved = |step: Option<u8>| step.map(|s| s - u8::from(usize::from(s) > at));
            self.set(&steps, self.moved_marks(moved), None, actions);
        }
    }

    /// Give the settings with the loop and the release at new steps.
    fn moved_marks(&self, moved: impl Fn(Option<u8>) -> Option<u8>) -> TableSettings {
        let settings = self.table.settings();
        TableSettings {
            loop_step: moved(settings.loop_step),
            release: moved(settings.release),
            ..settings
        }
    }

    /// Show the oscillators, the number of steps, the speed, the loop and the release.
    pub(super) fn settings(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let settings = self.table.settings();
        let steps = self.table.steps();
        let mut set = |new: TableSettings| self.set(steps, new, None, actions);
        let is_off = steps.is_empty();
        ui.add_enabled_ui(!is_off, |ui| {
            if T::HAS_OSCILLATORS {
                for osc in 0..3 {
                    let text = ["1", "2", "3"][osc];
                    let hint = format!("Oscillator {text} follows this table");
                    let button = Button::new(RichText::new(text).small())
                        .selected(!is_off && self.table.has_oscillator(osc));
                    let size = vec2(self.room.wide(18.0), row_height(ui));
                    if ui.add_sized(size, button).hint(hint).clicked() {
                        let oscillators = settings.oscillators ^ 1 << osc;
                        // A table for no oscillator does nothing: the last one stays.
                        if oscillators != 0 {
                            set(TableSettings {
                                oscillators,
                                ..settings
                            });
                        }
                    }
                }
            } else {
                // The controls after it stay at their places.
                ui.add_space(3.0 * self.room.wide(18.0) + 2.0 * GAP);
            }
            let speed = settings.speed.to_string();
            let cell = menu_cell(ui, self.room.wide(58.0), "Speed", &speed, "Table speed")
                .hint("The frames of one move. 1 is the fastest speed.");
            let speeds = (1..=MAX_SPEED).map(|speed| speed.to_string());
            if let Some(n) = menu(&cell, true, usize::from(settings.speed) - 1, speeds) {
                let speed = n as u8 + 1;
                set(TableSettings { speed, ..settings });
            }
            let mark = |ui: &mut Ui, texts: [&str; 3], width: f32, now: Option<u8>| {
                let value = now.map_or("Off".to_owned(), |step| (step + 1).to_string());
                let cell = menu_cell(ui, self.room.wide(width), texts[0], &value, texts[1]).hint(texts[2]);
                let names = std::iter::once("Off".to_owned())
                    .chain((1..=steps.len()).map(|step| format!("Step {step}")));
                let now = now.map_or(0, |step| usize::from(step) + 1);
                // The table has at most 64 steps.
                menu(&cell, true, now, names).map(|n| n.checked_sub(1).map(|step| step as u8))
            };
            let hint = "The step that comes after the last one (mark L). Off: the last step holds.";
            let new = mark(ui, ["Loop", "Table loop", hint], 56.0, settings.loop_step);
            if let Some(loop_step) = new {
                set(TableSettings {
                    loop_step,
                    ..settings
                });
            }
            let hint = "The step that the end of the note jumps to (mark R). While the key is down, \
                        the steps from here on do not play.";
            let texts = ["Release", "Table release", hint];
            if let Some(release) = mark(ui, texts, 68.0, settings.release) {
                set(TableSettings { release, ..settings });
            }
        });
        self.count(ui, actions);
    }

    /// Show the number of steps with a button for less and one for more.
    fn count(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let count = self.table.steps().len();
        let size = vec2(self.room.wide(18.0), row_height(ui));
        let button = |text: &str| Button::new(RichText::new(text).small());
        let less = ui.add_enabled_ui(count > 0, |ui| ui.add_sized(size, button("−")));
        if less.inner.hint("Remove the last step").clicked() {
            self.remove(count - 1, actions);
        }
        small_value_text(ui, &format!("{count} steps"), 8);
        let more = ui.add_enabled_ui(count < MAX_STEPS, |ui| ui.add_sized(size, button("+")));
        let hint = "Add a step after the last one. A right-click on a step has more.";
        if more.inner.hint(hint).clicked() {
            self.insert(count.saturating_sub(1), actions);
        }
    }

    /// Show the steps with a scroll bar for many steps. `names` paints the names
    /// at the left, and `body` shows the steps under their numbers.
    pub(super) fn grid(
        &self,
        ui: &mut Ui,
        names: impl FnOnce(&Ui, Rect),
        body: impl FnOnce(&mut Ui, Rect, &mut Vec<Action>),
        actions: &mut Vec<Action>,
    ) {
        let count = self.table.steps().len();
        if count == 0 {
            self.empty(ui, actions);
            return;
        }
        let head = self.head(ui);
        let height = self.size.y;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let left = self.room.wide(NAMES).floor();
            let (rect, _) = ui.allocate_exact_size(vec2(left, height), Sense::hover());
            names(ui, rect.with_min_y(rect.top() + head));
            let room = self.size.x - left;
            let step = (STEP.0 * self.room.step.text, STEP.1 * self.room.step.text);
            let width = (room / count as f32).clamp(step.0, step.1).floor();
            let is_long = count as f32 * width > room;
            // The scroll bar needs a place of its own.
            let height = if is_long { height - 10.0 } else { height };
            ScrollArea::horizontal()
                .id_salt(self.id.with("steps"))
                .max_width(room)
                .show(ui, |ui| {
                    let size = vec2(count as f32 * width, height);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let (heads, steps) = rect.split_top_bottom_at_y(rect.top() + head);
                    self.heads(ui, heads, actions);
                    body(ui, steps, actions);
                    if let Some(playing) = self.playing.filter(|step| *step < count) {
                        let stroke = Stroke::new(2.0, ui.visuals().strong_text_color());
                        let column = column(rect, count, playing);
                        ui.painter()
                            .rect_stroke(column, 2.0, stroke, StrokeKind::Inside);
                    }
                    self.show_selection(ui, rect);
                });
            let free = room - count as f32 * width;
            if free >= 1.0 {
                self.free_places(ui, vec2(free, height), width, actions);
            }
        });
    }

    /// Give the height of the numbers over the steps in points.
    fn head(&self, ui: &Ui) -> f32 {
        (row_height(ui) * HEAD).round()
    }

    /// Show the free places after the last step: a click adds a step.
    fn free_places(&self, ui: &mut Ui, size: egui::Vec2, width: f32, actions: &mut Vec<Action>) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Next step of the table")
        });
        let visuals = ui.visuals();
        let painter = ui.painter_at(rect);
        let color = visuals.extreme_bg_color.gamma_multiply(0.35);
        let places = rect.with_min_y(rect.top() + self.head(ui));
        for n in 0..(size.x / width).ceil() as usize {
            let left = places.left() + n as f32 * width + 1.0;
            let place = Rect::from_x_y_ranges(left..=left + width - 2.0, places.y_range());
            painter.rect_filled(place, 2.0, color);
        }
        let text = if response.hovered() {
            visuals.strong_text_color()
        } else {
            Palette::of_ui(ui).hint
        };
        let at = pos2(places.left() + width.min(size.x) / 2.0, places.center().y);
        painter.text(at, Align2::CENTER_CENTER, "+", small_mono(ui.style()), text);
        if response
            .hint("Click: add a step after the last one")
            .clicked()
        {
            self.insert(self.table.steps().len() - 1, actions);
        }
    }

    /// Show the place of a table without steps.
    fn empty(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let (rect, response) = ui.allocate_exact_size(self.size, Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "First step of the table")
        });
        let visuals = ui.visuals();
        (ui.painter()).rect_filled(rect, 3.0, visuals.extreme_bg_color);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "This table is off. Click here for the first step.",
            small_font(ui.style()),
            visuals.text_color(),
        );
        if response.clicked() {
            self.insert(0, actions);
        }
    }

    /// Show the numbers of the steps with the marks of the loop and the release. A drag moves a
    /// mark.
    fn heads(&self, ui: &mut Ui, rect: Rect, actions: &mut Vec<Action>) {
        self.paint_heads(ui, rect);
        let settings = self.table.settings();
        if let Some(step) = settings.loop_step {
            let to = self.mark(ui, rect, (usize::from(step), "Loop"), 0.0);
            if let Some((step, stroke)) = to {
                let loop_step = Some(step);
                let new = TableSettings {
                    loop_step,
                    ..settings
                };
                self.set(self.table.steps(), new, Some(stroke), actions);
            }
        }
        if let Some(step) = settings.release {
            let to = self.mark(ui, rect, (usize::from(step), "Release"), 0.5);
            if let Some((step, stroke)) = to {
                let release = Some(step);
                let new = TableSettings {
                    release,
                    ..settings
                };
                self.set(self.table.steps(), new, Some(stroke), actions);
            }
        }
    }

    /// Take the drag of the mark `name` at `step`: it is in the half of its number that starts at
    /// the part `left`. Give the step under the pointer and the number of the drag.
    fn mark(
        &self,
        ui: &Ui,
        rect: Rect,
        (step, name): (usize, &str),
        left: f32,
    ) -> Option<(u8, u64)> {
        let count = self.table.steps().len();
        let cell = column(rect, count, step.min(count - 1));
        let half = vec2(cell.width() / 2.0, cell.height());
        let place = Rect::from_min_size(cell.min + vec2(cell.width() * left, 0.0), half);
        let id = self.id.with(("mark", name));
        let response = ui.interact(place, id, Sense::drag());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Slider, true, format!("{name} mark"))
        });
        if response.drag_started() {
            let stroke = ui.ctx().cumulative_frame_nr();
            ui.data_mut(|d| d.insert_temp(id, stroke));
        }
        let at = response
            .interact_pointer_pos()
            .filter(|_| response.dragged());
        let stroke = ui.data(|d| d.get_temp::<u64>(id));
        response
            .on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal)
            .hint_with(|| format!("{name}: drag the mark to another step"));
        // The table has at most 64 steps.
        Some((step_at(rect, count, at?.x) as u8, stroke?))
    }

    /// Paint the numbers of the steps, the marks and the line of the loop.
    fn paint_heads(&self, ui: &Ui, rect: Rect) {
        let settings = self.table.settings();
        let count = self.table.steps().len();
        let (loop_step, release) = (settings.loop_step, settings.release);
        let (loop_step, release) = (loop_step.map(usize::from), release.map(usize::from));
        let font = small_mono(ui.style());
        let accent = ui.visuals().selection.stroke.color;
        let warning = Palette::of_ui(ui).warning;
        let painter = ui.painter();
        for step in 0..count {
            let cell = column(rect, count, step);
            let center = Align2::CENTER_CENTER;
            let color = ui.visuals().text_color();
            let number = (step + 1).to_string();
            painter.text(cell.center(), center, number, font.clone(), color);
            if loop_step == Some(step) {
                let at = cell.left_center() + vec2(3.0, 0.0);
                painter.text(at, Align2::LEFT_CENTER, "L", font.clone(), accent);
            }
            if release == Some(step) {
                let at = cell.right_center() - vec2(3.0, 0.0);
                painter.text(at, Align2::RIGHT_CENTER, "R", font.clone(), warning);
            }
        }
        if let Some(from) = loop_step {
            // The release step ends the loop of the held note.
            let end = release.filter(|release| *release > from).unwrap_or(count);
            let line = column(rect, count, from).left()..=column(rect, count, end - 1).right();
            let line = Rect::from_x_y_ranges(line, rect.bottom() - 2.0..=rect.bottom());
            painter.rect_filled(line, 0.0, accent);
        }
        if let Some(step) = release {
            let left = column(rect, count, step).left();
            let line = Rect::from_x_y_ranges(left..=left + 2.0, rect.y_range());
            painter.rect_filled(line, 0.0, warning);
        }
    }

    /// Show the menu of a step after a right-click in `rect`. `kinds` are the kinds of a step: a
    /// click on one gives the step and the kind.
    pub(super) fn step_menu(
        &self,
        response: &Response,
        rect: Rect,
        kinds: &[&str],
        actions: &mut Vec<Action>,
    ) -> Option<(usize, usize)> {
        let id = response.id.with("menu step");
        if response.secondary_clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            let step = step_at(rect, self.table.steps().len(), at.x);
            response.ctx.data_mut(|d| d.insert_temp(id, step));
        }
        let mut selected = None;
        response.context_menu(|ui| {
            let step = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
            ui.strong(format!("Step {}", step + 1));
            for (kind, name) in kinds.iter().enumerate() {
                if ui.button(*name).clicked() {
                    selected = Some((step, kind));
                }
            }
            if ui
                .add(menu_button("Add a step after it", KeyCommand::AddStep))
                .clicked()
            {
                self.insert(step, actions);
            }
            if ui.add(menu_button("Remove", KeyCommand::Delete)).clicked() {
                self.remove(step, actions);
            }
            let settings = self.table.settings();
            let at = Some(step as u8);
            for (name, is_loop) in [("Loop from here", true), ("Release from here", false)] {
                if ui.button(name).clicked() {
                    let new = if is_loop {
                        TableSettings {
                            loop_step: at,
                            ..settings
                        }
                    } else {
                        TableSettings {
                            release: at,
                            ..settings
                        }
                    };
                    self.set(self.table.steps(), new, None, actions);
                }
            }
        });
        selected
    }
}

/// Give the column of the step `step` in the area of all `count` steps.
pub(super) fn column(rect: Rect, count: usize, step: usize) -> Rect {
    let width = rect.width() / count as f32;
    let left = rect.left() + step as f32 * width;
    Rect::from_x_y_ranges(left..=left + width, rect.y_range())
}

/// Give the step at `x` in the area of `count` steps.
pub(super) fn step_at(rect: Rect, count: usize, x: f32) -> usize {
    let step = (x - rect.left()) / rect.width() * count as f32;
    (step.max(0.0) as usize).min(count.saturating_sub(1))
}
