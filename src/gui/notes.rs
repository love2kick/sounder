//! The notes of the project in the window: the button in the top bar, the field that parks
//! an idea (Ctrl+Shift+N) and the window "Notes" (F3).
//!
//! Nothing here opens by itself. The keys of the field and of the window come out of the
//! input at the start of the frame ([`NotesUi::take_field_keys`],
//! [`NotesUi::take_window_keys`]), so no view reacts to them.

use eframe::egui::{
    self, Align, Area, Button, Checkbox, Color32, Context, CursorIcon, Frame, Id, Key, Layout,
    Modifiers, Order, Pos2, Rect, Response, Role, ScrollArea, Sense, Stroke, StrokeKind, TextEdit,
    TextFormat, TextStyle, Ui, UiBuilder, WidgetInfo, pos2, text::LayoutJob, vec2,
};
use sounder_model::{MAX_NOTE_CHARS, ProjectNote};

use super::actions::{Action, NoteAction};
use super::info::Hint;
use super::shortcuts::{KeyCommand, menu_button};
use super::theme::Palette;
use crate::controller::{Controller, NotePlace};
use crate::project_io::{last_work_text, local_time_text};

/// The title of the window.
pub const TITLE: &str = "Notes";

/// The text of the button with the most notes: it gives the width of the cell.
const WIDEST: &str = "Notes · 200";

/// The width of the field that parks an idea, in points.
const FIELD_WIDTH: f32 = 420.0;

/// The size of the window at its first open, in points.
const WINDOW_SIZE: [f32; 2] = [480.0, 420.0];

/// The width of the cell with the place of a note, in points.
const PLACE_WIDTH: f32 = 150.0;

/// The width of the button that removes a note, in points.
const REMOVE_WIDTH: f32 = 22.0;

/// The space between the parts of a row, in points.
const GAP: f32 = 6.0;

/// The text of the window without a note.
const EMPTY: &str = "No notes. Press Ctrl+Shift+N at any time to park an idea.";

/// The open field that parks an idea.
#[derive(Debug)]
struct Park {
    text: String,
    /// The place from the time when the field opened: a song that plays goes on.
    place: NotePlace,
    /// The widget that had the focus before, or `None`.
    back: Option<Id>,
    /// Tells if the field waits for the focus: egui gives none in the first frame of an area.
    start: bool,
    /// What the keys of this frame do.
    answer: Option<Answer>,
}

/// What Enter and Ctrl+Enter do in the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// Save the note with its place.
    Save,
    /// Save the note without a place.
    SaveWithoutPlace,
}

/// The field that changes the text of a note.
#[derive(Debug)]
struct Edit {
    id: u32,
    text: String,
    /// Tells if the field gets the focus in this frame.
    start: bool,
}

/// The state of the notes in the window.
#[derive(Debug, Default)]
pub struct NotesUi {
    /// Tells if the window "Notes" is open.
    pub open: bool,
    park: Option<Park>,
    /// The place of the field in the last frame.
    park_rect: Option<Rect>,
    /// The button in the top bar in the last frame.
    button: Option<Rect>,
    /// The number of the selected note.
    selected: Option<u32>,
    /// Tells if the list scrolls to the selected row in this frame.
    scroll: bool,
    edit: Option<Edit>,
    /// The text of the field "Add a note…", and the place from its first letter.
    new_text: String,
    new_place: Option<NotePlace>,
    /// The start marker during the last play, or `None` after a move of it: a stop then
    /// leaves the work at the play position.
    played_from: Option<f64>,
}

fn park_id() -> Id {
    Id::unique("field for a note")
}

fn edit_id() -> Id {
    Id::unique("edit a note")
}

fn new_id() -> Id {
    Id::unique("add a note")
}

/// Take a key press out of the input.
fn take(ctx: &Context, modifiers: Modifiers, key: Key) -> bool {
    ctx.input_mut(|i| i.consume_key(modifiers, key))
}

/// Show a text field for one note.
fn text_field(text: &mut String, id: Id) -> TextEdit<'_> {
    TextEdit::singleline(text)
        .id(id)
        .char_limit(MAX_NOTE_CHARS)
        // Enter comes through the keys of the frame.
        .return_key(None)
        // Tab goes to no other control.
        .lock_focus(true)
}

impl NotesUi {
    /// Make the state. With `open`, the window is open at the start.
    pub fn with_open(open: bool) -> Self {
        Self {
            open,
            ..Self::default()
        }
    }

    /// Forget the state of the project before.
    pub fn new_project(&mut self) {
        // The person goes on to type, but the place was in the old project.
        if let Some(park) = &mut self.park {
            park.place = NotePlace::default();
        }
        self.selected = None;
        self.edit = None;
        self.new_place = None;
        self.played_from = None;
    }

    /// The position of the work while the transport is stopped: `marker` (the start
    /// marker of the timeline), or the play position after a play that began there.
    pub fn stopped_place(&self, marker: f64, position: f64) -> f64 {
        if self.played_from == Some(marker) {
            position
        } else {
            marker
        }
    }

    /// Follow the start marker for [`Self::stopped_place`]. Call it in each frame.
    pub fn follow_marker(&mut self, playing: bool, marker: f64) {
        if playing {
            self.played_from = Some(marker);
        } else if self.played_from != Some(marker) {
            self.played_from = None;
        }
    }

    /// Open the field at `place`, or give it the keys again. A dialog that waits for an
    /// answer keeps the keys.
    pub fn park(&mut self, ctx: &Context, place: NotePlace) {
        if ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        if self.park.is_none() {
            self.park = Some(Park {
                text: String::new(),
                place,
                back: ctx.memory(|m| m.focused()),
                start: true,
                answer: None,
            });
        }
        ctx.memory_mut(|m| m.request_focus(park_id()));
    }

    /// Close the field that parks an idea. The keys go back to where they were.
    fn close_park(&mut self, ctx: &Context) {
        let Some(park) = self.park.take() else {
            return;
        };
        self.park_rect = None;
        ctx.memory_mut(|m| {
            m.surrender_focus(park_id());
            if let Some(back) = park.back {
                m.request_focus(back);
            }
        });
    }

    /// Tell if the point is on the field that parks an idea: a click there takes no keys
    /// from a view.
    pub fn park_covers(&self, position: Pos2) -> bool {
        self.park_rect.is_some_and(|rect| rect.contains(position))
    }

    /// Take the keys of the text fields. Call it before all other parts of the window.
    pub fn take_field_keys(&mut self, ctx: &Context) {
        // egui takes the focus away on Esc before the frame: the state of the last frame
        // tells which field had it.
        let had = ctx.data(|d| d.get_temp::<Id>(focus_id()));
        if had == Some(park_id()) {
            if take(ctx, Modifiers::NONE, Key::Escape) {
                self.close_park(ctx);
            } else if let Some(park) = &mut self.park {
                if take(ctx, Modifiers::COMMAND, Key::Enter) {
                    park.answer = Some(Answer::SaveWithoutPlace);
                } else if take(ctx, Modifiers::NONE, Key::Enter) {
                    park.answer = Some(Answer::Save);
                }
            }
        } else if had == Some(edit_id()) && take(ctx, Modifiers::NONE, Key::Escape) {
            self.edit = None;
        } else if had == Some(new_id()) {
            // Esc leaves the field. The next Esc closes the window.
            take(ctx, Modifiers::NONE, Key::Escape);
        }
    }

    /// Take the keys of the window. Call it only while the window has the keys.
    pub fn take_window_keys(
        &mut self,
        ctx: &Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let notes = controller.notes();
        let row = notes.iter().position(|n| Some(n.id) == self.selected);
        let step = i32::from(take(ctx, Modifiers::NONE, Key::ArrowDown))
            - i32::from(take(ctx, Modifiers::NONE, Key::ArrowUp));
        let edit = take(ctx, Modifiers::SHIFT, Key::Enter);
        let go = take(ctx, Modifiers::NONE, Key::Enter);
        let toggle = take(ctx, Modifiers::NONE, Key::Space);
        let remove = take(ctx, Modifiers::NONE, Key::Delete);
        let Some(row) = row else {
            return;
        };
        if step != 0 {
            let next = row
                .saturating_add_signed(step as isize)
                .min(notes.len() - 1);
            self.select(notes[next].id);
            return;
        }
        let note = notes[row];
        if edit {
            self.start_edit(note);
        } else if go {
            actions.push(NoteAction::GoTo(note.id).into());
        } else if toggle {
            self.scroll = true;
            actions.push(NoteAction::Done(note.id, !note.done).into());
        } else if remove {
            // The row that takes the place gets the selection.
            let next = notes
                .get(row + 1)
                .or(row.checked_sub(1).and_then(|r| notes.get(r)));
            if let Some(next) = next {
                self.select(next.id);
            }
            actions.push(NoteAction::Remove(note.id).into());
        }
    }

    fn select(&mut self, id: u32) {
        self.selected = Some(id);
        self.scroll = true;
    }

    fn start_edit(&mut self, note: &ProjectNote) {
        self.selected = Some(note.id);
        self.edit = Some(Edit {
            id: note.id,
            text: note.text.clone(),
            start: true,
        });
    }

    /// The place of the button in the last frame.
    #[cfg(test)]
    pub fn button_rect(&self) -> Option<Rect> {
        self.button
    }

    /// Show the button in its fixed cell.
    pub fn button(&mut self, ui: &mut Ui, controller: &Controller) {
        let font = TextStyle::Button.resolve(ui.style());
        let widest = ui.painter();
        let widest = widest.layout_no_wrap(WIDEST.to_owned(), font, Color32::PLACEHOLDER);
        let width = (widest.size().x + ui.spacing().button_padding.x * 2.0).ceil();
        let size = vec2(width, ui.spacing().interact_size.y);
        let (text, state) = match controller.open_notes() {
            0 => (TITLE.to_owned(), "none is open".to_owned()),
            count => (format!("{TITLE} · {count}"), format!("{count} open")),
        };
        let response = ui
            .add_sized(size, Button::selectable(self.open, text))
            .hint(format!(
                "The notes of the project: {state}. Ideas that wait, with their place in the song, \
             and the last work (F3). Ctrl+Shift+N parks an idea at any time",
            ));
        if response.clicked() {
            self.open = !self.open;
        }
        self.button = Some(response.rect);
    }

    /// Show the field that parks an idea, under the button.
    pub fn show_park(&mut self, ctx: &Context, controller: &Controller, actions: &mut Vec<Action>) {
        let (Some(park), Some(button)) = (&mut self.park, self.button) else {
            return;
        };
        let area = Area::new(park_id().with("area"))
            .order(Order::Foreground)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(button.right_bottom() + vec2(0.0, 4.0))
            .constrain_to(ctx.content_rect());
        let shown = area.show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(FIELD_WIDTH);
                let place = controller.note_place_text(park.place, true);
                let place = if place.is_empty() {
                    "A note without a place".to_owned()
                } else {
                    format!("At {place}")
                };
                ui.add(egui::Label::new(place).truncate());
                let field = text_field(&mut park.text, park_id()).hint_text("Your idea");
                let response = ui.add(field.desired_width(f32::INFINITY));
                ui.weak("Enter: save · Ctrl+Enter: save without the place · Esc: close");
                response
            })
        });
        self.park_rect = Some(shown.response.rect);
        let field = shown.inner.inner;
        let waits = park.start;
        if waits {
            park.start = !field.has_focus();
            field.request_focus();
        }
        let empty = park.text.trim().is_empty();
        match park.answer.take() {
            Some(answer) if !empty => {
                let place = match answer {
                    Answer::Save => park.place,
                    Answer::SaveWithoutPlace => NotePlace::default(),
                };
                // The answer of the controller closes the field: a refused note stays in it.
                actions.push(NoteAction::Add(park.text.clone(), place).into());
            }
            Some(_) => self.close_park(ctx),
            // A click outside: a text that waits stays, an empty field goes away.
            None if empty && !waits && field.lost_focus() => self.close_park(ctx),
            None => {}
        }
    }

    /// Show the window. `here` is the place of the work now, and `last` tells if the last
    /// work shows. `keys` tells if the window has the keys.
    pub fn window(
        &mut self,
        ctx: &Context,
        controller: &Controller,
        here: NotePlace,
        (last, keys): (bool, bool),
        actions: &mut Vec<Action>,
    ) {
        if self.open {
            let mut open = true;
            let corner = self.button.map_or(pos2(600.0, 60.0), |b| {
                pos2(b.right() - WINDOW_SIZE[0] - 20.0, b.bottom() + 60.0)
            });
            egui::Window::new(TITLE)
                .open(&mut open)
                .default_pos(corner)
                .default_size(WINDOW_SIZE)
                .min_width(360.0)
                .show(ctx, |ui| {
                    self.content(ui, controller, here, (last, keys), actions);
                });
            self.open = open;
        }
        if !self.open {
            self.edit = None;
        }
        // Which of the fields has the focus, for the keys of the next frame.
        let focus = ctx.memory(|m| m.focused());
        let fields = [park_id(), edit_id(), new_id()];
        let own = focus.filter(|id| fields.contains(id));
        ctx.data_mut(|d| match own {
            Some(id) => {
                d.insert_temp(focus_id(), id);
            }
            None => d.remove::<Id>(focus_id()),
        });
    }

    fn content(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        here: NotePlace,
        (last, keys): (bool, bool),
        actions: &mut Vec<Action>,
    ) {
        if let Some(edits) = controller.last_edits().filter(|_| last) {
            let text = last_work_text(edits);
            ui.add(egui::Label::new(text).wrap())
                .hint("The last edits before the last save, the newest first");
            ui.separator();
        }
        let notes = controller.notes();
        if !notes.iter().any(|n| Some(n.id) == self.selected) {
            self.selected = notes.first().map(|n| n.id);
        }
        let bottom = ui.spacing().interact_size.y + ui.spacing().item_spacing.y * 2.0 + 8.0;
        let height = (ui.available_height() - bottom).max(60.0);
        ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if notes.is_empty() {
                    ui.weak(EMPTY);
                }
                for note in &notes {
                    self.row(ui, controller, note, keys, actions);
                }
            });
        self.scroll = false;
        ui.separator();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let done = notes.iter().any(|n| n.done);
            if ui
                .add_enabled(done, Button::new("Delete all done notes"))
                .why("No note is done. Space, or a click on its box, sets a note to done")
                .hint("Remove all notes with a line through the text")
                .clicked()
            {
                actions.push(NoteAction::RemoveDone.into());
            }
            self.add_field(ui, here, actions);
        });
    }

    /// Show the field "Add a note…".
    fn add_field(&mut self, ui: &mut Ui, here: NotePlace, actions: &mut Vec<Action>) {
        let enter = ui.memory(|m| m.has_focus(new_id()))
            && (take(ui.ctx(), Modifiers::COMMAND, Key::Enter)
                || take(ui.ctx(), Modifiers::NONE, Key::Enter));
        let field = text_field(&mut self.new_text, new_id()).hint_text("Add a note…");
        ui.add(field.desired_width(f32::INFINITY)).hint(
            "A new note with the bar and the track of your work now. Enter saves it, Esc leaves \
             the field",
        );
        if self.new_text.trim().is_empty() {
            self.new_place = None;
            return;
        }
        // The place from the first letter: a song that plays goes on.
        let place = *self.new_place.get_or_insert(here);
        if enter {
            actions.push(NoteAction::Add(self.new_text.clone(), place).into());
        }
    }

    /// Tell that the controller has the note of an [`NoteAction::Add`] with this text.
    /// Gives `true` for the field that parks an idea.
    pub fn saved(&mut self, ctx: &Context, text: &str) -> bool {
        if self.park.as_ref().is_some_and(|p| p.text == text) {
            self.close_park(ctx);
            return true;
        }
        self.new_text.clear();
        self.new_place = None;
        false
    }

    /// Show one note: the check box, the text in two lines, the place and the maker.
    fn row(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        note: &ProjectNote,
        keys: bool,
        actions: &mut Vec<Action>,
    ) {
        let palette = Palette::of_ui(ui);
        let font = TextStyle::Body.resolve(ui.style());
        let line = ui.ctx().fonts_mut(|f| f.row_height(&font));
        let size = vec2(ui.available_width(), 2.0 * line + 8.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let selected = self.selected == Some(note.id);
        if selected && self.scroll {
            ui.scroll_to_rect(rect, None);
        }
        if !ui.is_rect_visible(rect) && self.edit.as_ref().is_none_or(|e| e.id != note.id) {
            return;
        }
        // Its own Ui: the parts of the row move no cursor of the list.
        let mut row = ui.new_child(UiBuilder::new().id_salt(("note", note.id)).max_rect(rect));
        let inner = rect.shrink2(vec2(GAP, 4.0));
        let check = Rect::from_min_size(inner.min, vec2(ui.spacing().icon_width, inner.height()));
        let remove = inner.with_min_x(inner.right() - REMOVE_WIDTH);
        let place_right = remove.left() - GAP;
        let place = Rect::from_x_y_ranges(place_right - PLACE_WIDTH..=place_right, inner.y_range());
        let text = Rect::from_x_y_ranges(check.right() + GAP..=place.left() - GAP, inner.y_range());
        if selected {
            // Without the keys, the frame is as quiet as a line of the grid.
            let color = if keys { palette.selected } else { palette.hint };
            let stroke = Stroke::new(palette.line_width, color);
            ui.painter()
                .rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
        }

        let mut done = note.done;
        let label = format!("Done: {}", note.text);
        let response_check = row.put(check, Checkbox::without_text(&mut done));
        response_check
            .widget_info(|| WidgetInfo::selected(Role::CheckBox, true, note.done, &label));
        if response_check.hint("Done or open (Space)").clicked() {
            self.selected = Some(note.id);
            actions.push(NoteAction::Done(note.id, done).into());
        }

        let label = format!("Delete the note: {}", note.text);
        let response_remove = row.put(remove, Button::new("✕").frame(false));
        response_remove.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        let hint = "Delete this note, open or done (Delete). The message has \"Undo\"";
        if response_remove.hint(hint).clicked() {
            actions.push(NoteAction::Remove(note.id).into());
        }

        if self.edit.as_ref().is_some_and(|e| e.id == note.id) {
            self.edit_field(&mut row, text, note, actions);
        } else {
            let color = if note.done {
                palette.hint
            } else {
                palette.text
            };
            let line_through = if note.done {
                Stroke::new(1.0, color)
            } else {
                Stroke::NONE
            };
            let format = TextFormat {
                font_id: font.clone(),
                color,
                strikethrough: line_through,
                ..TextFormat::default()
            };
            let mut job = LayoutJob::single_section(note.text.clone(), format);
            job.wrap.max_width = text.width();
            job.wrap.max_rows = 2;
            let galley = ui.painter().layout_job(job);
            let top = text.center().y - galley.size().y / 2.0;
            ui.painter().galley(pos2(text.left(), top), galley, color);
            let by = if note.by_agent { "An agent" } else { "You" };
            let state = if note.done { "done" } else { "open" };
            response
                .widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, &note.text));
            let time = local_time_text(note.time);
            let response = response.hint_with(|| {
                format!(
                    "{}\n{by}, {time} · {state}. Double-click or Shift+Enter: edit the text",
                    note.text
                )
            });
            if response.clicked() {
                self.selected = Some(note.id);
            }
            if response.double_clicked() {
                self.start_edit(note);
            }
            response.context_menu(|ui| self.row_menu(ui, note, actions));
        }

        let at = controller.place_of_note(note);
        let at = controller.note_place_text(at, false);
        // In the middle of the row, as the text. "agent" takes the second line.
        let lines = if note.by_agent { 2.0 } else { 1.0 };
        let top = place.center().y - line * lines / 2.0;
        let upper = Rect::from_min_size(pos2(place.left(), top), vec2(PLACE_WIDTH, line));
        if !at.is_empty() && link(&mut row, upper, &at, note.id).clicked() {
            self.selected = Some(note.id);
            actions.push(NoteAction::GoTo(note.id).into());
        }
        if note.by_agent {
            let lower = upper.translate(vec2(0.0, line));
            let small = super::label_font(ui.style());
            let align = egui::Align2::LEFT_CENTER;
            ui.painter()
                .text(lower.left_center(), align, "agent", small, palette.hint);
        }
    }

    /// Show the menu of a note.
    fn row_menu(&mut self, ui: &mut Ui, note: &ProjectNote, actions: &mut Vec<Action>) {
        self.selected = Some(note.id);
        let item = |ui: &mut Ui, text: &str, command: KeyCommand| {
            let clicked = ui.add(menu_button(text, command)).clicked();
            if clicked {
                ui.close();
            }
            clicked
        };
        if item(ui, "Edit the text", KeyCommand::EditNote) {
            self.start_edit(note);
        }
        let done = if note.done {
            "Set to open"
        } else {
            "Set to done"
        };
        if item(ui, done, KeyCommand::NoteDone) {
            actions.push(NoteAction::Done(note.id, !note.done).into());
        }
        ui.separator();
        if item(ui, "Delete the note", KeyCommand::Delete) {
            actions.push(NoteAction::Remove(note.id).into());
        }
    }

    /// Show the field for the text of a note in the place of the text.
    fn edit_field(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        note: &ProjectNote,
        actions: &mut Vec<Action>,
    ) {
        let Some(edit) = &mut self.edit else {
            return;
        };
        let enter = !edit.start && take(ui.ctx(), Modifiers::NONE, Key::Enter);
        let height = ui.spacing().interact_size.y;
        let line = Rect::from_center_size(rect.center(), vec2(rect.width(), height));
        let field = text_field(&mut edit.text, edit_id()).desired_width(rect.width());
        let response = ui.put(line, field);
        if std::mem::take(&mut edit.start) {
            response.request_focus();
            return;
        }
        let response =
            response.hint("The text of the note. Enter keeps it, Esc leaves the old text");
        if enter || response.lost_focus() {
            let text = edit.text.trim();
            if !text.is_empty() && text != note.text {
                actions.push(NoteAction::Text(note.id, text.to_owned()).into());
            }
            self.edit = None;
            ui.memory_mut(|m| m.surrender_focus(edit_id()));
        }
    }
}

/// The place in the memory of egui for the field that had the focus in the last frame.
fn focus_id() -> Id {
    Id::unique("focus of the note fields")
}

/// Show `text` as a link in the cell `rect`. A long text ends with "…".
fn link(ui: &mut Ui, rect: Rect, text: &str, id: u32) -> Response {
    let font = TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().hyperlink_color;
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap.max_width = rect.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    let rect = Rect::from_min_size(rect.min, vec2(galley.size().x, rect.height()));
    let response = ui.interact(rect, ui.scope_id().with(("place", id)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, text));
    ui.painter().galley(rect.min, galley, color);
    if response.hovered() {
        let stroke = Stroke::new(1.0, color);
        ui.painter().hline(rect.x_range(), rect.bottom(), stroke);
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .hint(format!("Go to {text} (Enter)"))
}
