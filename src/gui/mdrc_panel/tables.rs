//! The page "Tables": the editor of the frame tables.
//!
//! The first row selects a table and has its settings. Under it are the steps: buttons for the waves
//! ([`waves`]), or bars that a drag draws ([`bars`]). At the right are the other tables as small
//! pictures over one time axis ([`lanes`]), in the large window all four. The last row has the steps as text, in the form
//! of the console and the MCP tools. One drag is one undo step.

use eframe::egui::{
    self, Align2, Id, Rect, RichText, Sense, StrokeKind, TextEdit, Ui, Vec2, pos2, vec2,
};
use sounder_mdrc::{FrameTables, Table, TableStep, index};

use self::editor::Editor;
use super::{GAP, MdrcPanel, block, row, row_height};
use crate::controller::LearnTarget;
use crate::controller::mods::ModOwner;
use crate::controller::table_edit::{TableEdit, TableName};
use crate::gui::actions::{Action, SynthAction};
use crate::gui::info::Hint;
use crate::gui::text::{small_font, small_mono};
use crate::gui::theme::Palette;

mod bars;
mod editor;
mod keys;
mod lanes;
mod waves;

/// The part of the page that the small pictures take in the large window, and their width in points
/// in the smallest page.
const LANES: (f32, f32) = (0.46, 240.0);

/// The names of the tables on their buttons with their hints.
const TABS: [(&str, &str); 4] = [
    (
        "Wave",
        "The wave table: the waves of the oscillators in each step",
    ),
    (
        "Pitch",
        "The pitch table: semitones from the note, fixed keys or held keys",
    ),
    (
        "Pulse",
        "The pulse table: the pulse width, set or in a slow movement",
    ),
    (
        "Cutoff",
        "The cutoff table: the cutoff of the filter, set or in a slow movement",
    ),
];

impl<L, A> MdrcPanel<'_, '_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the page in `height` points.
    pub(super) fn tables(&self, ui: &mut Ui, height: f32, actions: &mut Vec<Action>) {
        let track = self.synth.track;
        let Ok(tables) = self.synth.controller.frame_tables(ModOwner::Track(track)) else {
            return;
        };
        let line = row_height(ui);
        let left = vec2(self.steps_width(), height - 2.0 * (line + GAP));
        block(ui, vec2(self.room.page(), height), |ui| {
            let name = self.selected(ui, &tables);
            match name {
                TableName::Wave => {
                    let editor = self.editor(&tables, name, left, |tables| &mut tables.wave);
                    self.first_row(ui, &tables, name, &editor, actions);
                    self.lower(ui, &tables, name, actions, |ui, actions| {
                        editor.wave_grid(ui, actions);
                    });
                }
                TableName::Pitch => {
                    let editor = self.editor(&tables, name, left, |tables| &mut tables.pitch);
                    self.first_row(ui, &tables, name, &editor, actions);
                    self.lower(ui, &tables, name, actions, |ui, actions| {
                        editor.bar_grid(ui, actions);
                    });
                }
                TableName::Pulse => {
                    let editor = self.editor(&tables, name, left, |tables| &mut tables.pulse);
                    self.first_row(ui, &tables, name, &editor, actions);
                    self.lower(ui, &tables, name, actions, |ui, actions| {
                        editor.bar_grid(ui, actions);
                    });
                }
                TableName::Cutoff => {
                    let editor = self.editor(&tables, name, left, |tables| &mut tables.cutoff);
                    self.first_row(ui, &tables, name, &editor, actions);
                    self.lower(ui, &tables, name, actions, |ui, actions| {
                        editor.bar_grid(ui, actions);
                    });
                }
            }
        });
    }

    /// Give the width of the steps with their names. The pictures of the tables have the rest.
    fn steps_width(&self) -> f32 {
        let page = self.room.page();
        let lanes = if self.is_large {
            page * LANES.0
        } else {
            self.room.wide(LANES.1)
        };
        (page - lanes).floor() - 2.0 * GAP
    }

    /// Show the part under the first row: the steps (`grid`) with their text, and the pictures of
    /// the tables at the right.
    fn lower(
        &self,
        ui: &mut Ui,
        tables: &FrameTables,
        name: TableName,
        actions: &mut Vec<Action>,
        grid: impl FnOnce(&mut Ui, &mut Vec<Action>),
    ) {
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0 * GAP;
            ui.vertical(|ui| {
                ui.set_max_width(self.steps_width());
                ui.spacing_mut().item_spacing.x = GAP;
                grid(ui, actions);
                self.text_row(ui, tables, name, actions);
            });
            let size = vec2(ui.available_width(), height);
            let mut names = TableName::ALL.to_vec();
            names.retain(|table| self.is_large || *table != name);
            if let Some(table) = self.lanes(ui, size, tables, (&names, name)) {
                ui.data_mut(|d| d.insert_temp(self.selected_id(), table));
            }
        });
    }

    fn editor<'t, T: TableStep>(
        &self,
        tables: &'t FrameTables,
        name: TableName,
        size: Vec2,
        place: fn(&mut FrameTables) -> &mut Table<T>,
    ) -> Editor<'t, T> {
        let mut copy = *tables;
        Editor {
            track: self.synth.track,
            tables,
            place,
            table: *place(&mut copy),
            playing: self.playing(name),
            id: self.part_id("table").with(name.name()),
            size,
            room: self.room,
        }
    }

    /// Give the step of the table `name` that plays now.
    fn playing(&self, name: TableName) -> Option<usize> {
        let step = self.live.as_ref()?.steps[name as usize]?;
        Some(usize::from(step))
    }

    /// Give the table that the user selected last, or the first one with steps.
    fn selected(&self, ui: &Ui, tables: &FrameTables) -> TableName {
        let selected = ui.data(|d| d.get_temp::<TableName>(self.selected_id()));
        selected.unwrap_or_else(|| {
            let has_steps = |name: &TableName| step_count(tables, *name) > 0;
            let first = TableName::ALL.into_iter().find(has_steps);
            first.unwrap_or(TableName::Wave)
        })
    }

    fn selected_id(&self) -> Id {
        self.part_id("selected table")
    }

    /// Show the buttons of the tables, the settings of the shown one, and the controls of all tables.
    fn first_row<T: TableStep>(
        &self,
        ui: &mut Ui,
        tables: &FrameTables,
        name: TableName,
        editor: &Editor<'_, T>,
        actions: &mut Vec<Action>,
    ) {
        row(ui, row_height(ui), |ui| {
            for table in TableName::ALL {
                let count = step_count(tables, table);
                if self.tab(ui, table, count, table == name) {
                    ui.data_mut(|d| d.insert_temp(self.selected_id(), table));
                }
            }
            ui.add_space(8.0);
            editor.settings(ui, actions);
            ui.add_space(8.0);
            self.steps(
                ui,
                (self.room.wide(88.0), "Frame"),
                index::FRAME_CLOCK,
                actions,
            );
            self.steps(
                ui,
                (self.room.wide(96.0), "Start"),
                index::TABLE_START,
                actions,
            );
            self.steps(
                ui,
                (self.room.wide(118.0), "Hard restart"),
                index::HARD_RESTART,
                actions,
            );
        });
    }

    /// Show the button of a table with its number of steps and a line at the step that plays. Give
    /// `true` for a click.
    fn tab(&self, ui: &mut Ui, table: TableName, count: usize, is_shown: bool) -> bool {
        let (name, hint) = TABS[table as usize];
        let size = vec2(self.room.wide(64.0), row_height(ui));
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, is_shown, format!("{name} table"))
        });
        let visuals = ui.visuals();
        let look = ui.style().interact(&response);
        let (fill, color) = if is_shown {
            (visuals.selection.bg_fill, visuals.strong_text_color())
        } else {
            (look.weak_bg_fill, look.text_color())
        };
        let painter = ui.painter_at(rect);
        painter.rect(
            rect,
            look.corner_radius,
            fill,
            look.bg_stroke,
            StrokeKind::Inside,
        );
        let font = small_font(ui.style());
        let at = rect.left_center() + vec2(4.0, 0.0);
        painter.text(at, Align2::LEFT_CENTER, name, font, color);
        let text = if count == 0 {
            "off".to_owned()
        } else {
            count.to_string()
        };
        let at = rect.right_center() - vec2(4.0, 0.0);
        let mono = small_mono(ui.style());
        painter.text(at, Align2::RIGHT_CENTER, text, mono, color);
        if let Some(step) = self.playing(table).filter(|step| *step < count) {
            let part = rect.width() / count as f32;
            let left = rect.left() + part * step as f32;
            let line = Rect::from_min_max(
                pos2(left, rect.bottom() - 2.0),
                pos2(left + part.max(3.0), rect.bottom()),
            );
            painter.rect_filled(line, 0.0, visuals.strong_text_color());
        }
        response.hint(hint).clicked()
    }

    /// Show the steps of the table `name` as a text that the user can change, and the error of the
    /// last text.
    fn text_row(
        &self,
        ui: &mut Ui,
        tables: &FrameTables,
        name: TableName,
        actions: &mut Vec<Action>,
    ) {
        /// The part of the row for the text field. The error comes after it.
        const FIELD: f32 = 0.65;
        let id = self.part_id("table text").with(name.name());
        let error_id = id.with("error");
        let width = (ui.available_width() * FIELD).floor();
        row(ui, row_height(ui), |ui| {
            let steps = name.read(tables).steps.unwrap_or_default().join(", ");
            let typed = ui.data(|d| d.get_temp::<String>(id));
            let is_typed = typed.is_some();
            let mut text = typed.unwrap_or_else(|| steps.clone());
            let field = TextEdit::singleline(&mut text)
                .id(id.with("field"))
                .font(small_mono(ui.style()))
                .margin(vec2(4.0, 1.0))
                .hint_text("The steps as text");
            let field = ui.add_sized(vec2(width, row_height(ui)), field);
            let field = field.hint(format!(
                "The steps as text. {} Enter: use the text.",
                text_help(name)
            ));
            if field.changed() {
                ui.data_mut(|d| d.insert_temp(id, text.clone()));
            }
            // The field tells the loss of the focus in two frames: only the first one has a new text.
            if field.lost_focus() && (is_typed || field.changed()) {
                ui.data_mut(|d| d.remove::<String>(id));
                let is_dropped = ui.input(|i| i.key_pressed(egui::Key::Escape));
                let error = if is_dropped || text == steps {
                    None
                } else {
                    self.set_text(tables, name, &text, actions).err()
                };
                ui.data_mut(|d| d.insert_temp(error_id, error.unwrap_or_default()));
            }
            let error = ui.data(|d| d.get_temp::<String>(error_id));
            if let Some(error) = error.filter(|error| !error.is_empty()) {
                let text = RichText::new(&error).small();
                let color = Palette::of_ui(ui).error;
                ui.add(egui::Label::new(text.color(color)).truncate())
                    .hint(error);
            }
        });
    }

    /// Replace the steps of the table `name` with those of `text`.
    fn set_text(
        &self,
        tables: &FrameTables,
        name: TableName,
        text: &str,
        actions: &mut Vec<Action>,
    ) -> Result<(), String> {
        let words = text.split(|c: char| c == ',' || c.is_whitespace());
        let edit = TableEdit {
            steps: Some(words.filter(|w| !w.is_empty()).map(str::to_owned).collect()),
            ..TableEdit::default()
        };
        let mut new = Box::new(*tables);
        edit.apply(name, &mut new).map_err(|errors| {
            let first = errors.into_iter().next();
            first.map_or_else(String::new, |(_, message)| message)
        })?;
        let owner = ModOwner::Track(self.synth.track);
        actions.push(SynthAction::SetFrameTables(owner, new, None).into());
        Ok(())
    }
}

/// Give the number of steps of the table `name`.
fn step_count(tables: &FrameTables, name: TableName) -> usize {
    match name {
        TableName::Wave => tables.wave.steps().len(),
        TableName::Pitch => tables.pitch.steps().len(),
        TableName::Pulse => tables.pulse.steps().len(),
        TableName::Cutoff => tables.cutoff.steps().len(),
    }
}

/// Give the help for the text form of the steps of the table `name`.
fn text_help(name: TableName) -> &'static str {
    match name {
        TableName::Wave => {
            "T S P N (triangle, saw, pulse, noise), - (no wave), . (the wave of the knobs), then \
             r y t (ring, sync, test)."
        }
        TableName::Pitch => "+7 -12 (semitones), =36 (a key), k1 to k8 (held keys, mode Mono).",
        TableName::Pulse => "=2048 (set, 0 to 4095), +24*40 (add 24 at each of 40 moves).",
        TableName::Cutoff => "=1024 (set, 0 to 2047), -60*8 (subtract 60 at each of 8 moves).",
    }
}
