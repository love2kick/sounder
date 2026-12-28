//! The content of the window: the search field, the parts, the list and the lines below it.

use eframe::egui::{
    Align2, Button, Label, Rect, RichText, ScrollArea, TextStyle, Ui, UiBuilder, vec2,
};

use super::goal::SoundGoal;
use super::rows::Row;
use super::sounds::{Choice, Sound};
use super::{Open, Pick, Typing, search_id};
use crate::controller::Controller;
use crate::gui::info::Hint;
use crate::gui::mixer::cut_text;
use crate::gui::theme::Palette;
use crate::gui::{chooser, label_font};

/// The width of the cell with the tag of a sound in points.
const NOTE: f32 = 84.0;

/// The width of the cell with the button "▶" in points.
const PLAY: f32 = 22.0;

impl Open {
    /// Give the last line: what the keys do.
    fn keys_text(&self) -> String {
        let verb = match self.goal {
            SoundGoal::Add(_) => "add",
            SoundGoal::Replace(_) => "take it",
        };
        if self.typing == Typing::Notes {
            "A to L: play notes · Space: try · Enter: keep · Esc: take it back".to_owned()
        } else if self.tried.is_some() {
            "Down, then Space: try · Enter: keep · Esc: take it back".to_owned()
        } else if self.space_plays() {
            format!("Up, Down: select · Space: try · Enter: {verb} · Esc: close")
        } else {
            format!("Down, then Space: try · Enter: {verb} · Esc: close")
        }
    }

    /// Show the contents in the size of `ui`. Give what the user does with a sound.
    pub(super) fn contents(&mut self, ui: &mut Ui, controller: &Controller) -> Option<Pick> {
        let palette = Palette::of_ui(ui);
        let texts = self.goal.notes(controller);
        let mut notes: Vec<_> = texts
            .iter()
            .map(|note| (note.as_str(), palette.warning))
            .collect();
        if let Some(error) = &self.error {
            notes.push((error, palette.error));
        }
        let last = match self.chosen.as_ref().and(self.selected_sound()) {
            Some(sound) => format!("Loading {}…", sound.name),
            None => self.keys_text(),
        };
        let tried = controller.trying().filter(|_| self.tried.is_some());
        let title = match tried {
            Some(tried) => format!("Trying: {}", tried.request().name),
            None => self.goal.title(controller),
        };
        let places = chooser::frame(ui, &title, &notes, &last);
        let hint = "Search, for example \"bass\" or \"supernova pad\"";
        if self.typing == Typing::Notes {
            let field =
                chooser::search_field(ui, places.search, search_id(), &mut self.query, hint);
            if field.gained_focus() || field.clicked() {
                self.typing = Typing::Search;
            }
        } else if chooser::search(ui, places.search, search_id(), &mut self.query, hint) {
            self.search_changed();
        }
        self.parts(ui, places.parts);
        self.list(ui, places.list)
    }

    /// Show the list of the parts in `rect`.
    fn parts(&mut self, ui: &mut Ui, rect: Rect) {
        let mut chosen = None;
        let searches = !self.query.trim().is_empty();
        let body = UiBuilder::new().id_salt("sound parts").max_rect(rect);
        ui.scope_builder(body, |ui| {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (page, name) in self.pages.iter().enumerate() {
                        let selected = !searches && page == self.page;
                        let response = chooser::part_row(ui, name, selected, 4.0);
                        let hint = match name.as_str() {
                            "Usual" => {
                                "The default track, the last used sounds and each instrument"
                            }
                            "Tracks" => "The track presets: an instrument with its effects",
                            "Drum kits" => "The drum machine with the samples of a kit",
                            "Plugins" => "The CLAP and VST3 instruments",
                            _ => "The default sound and the presets of this instrument",
                        };
                        if response.hint(hint).clicked() {
                            chosen = Some(page);
                        }
                    }
                });
        });
        if let Some(page) = chosen {
            self.go_to(page);
        }
    }

    /// Show the sounds in `rect`. Give what the user does with a sound.
    fn list(&mut self, ui: &mut Ui, rect: Rect) -> Option<Pick> {
        let follow = std::mem::take(&mut self.follow);
        if self.rows.is_empty() {
            self.empty_list(ui, rect);
            return None;
        }
        let above = self.selected.checked_sub(1);
        let above = above.filter(|i| matches!(self.rows.get(*i), Some(Row::Heading(_))));
        let follow = follow.then(|| (above.unwrap_or(self.selected), self.selected));
        let (mut clicked, mut taken) = (None, self.keys.enter);
        let mut tries = std::mem::take(&mut self.space);
        chooser::list(
            ui,
            rect,
            "sound list",
            self.rows.len(),
            follow,
            |ui, index| {
                let response = self.row(ui, index, &mut tries);
                if response.as_ref().is_some_and(|r| r.clicked()) {
                    clicked = Some(index);
                }
                taken |= response.is_some_and(|r| r.double_clicked());
            },
        );
        if let Some(row) = clicked {
            self.selected = row;
            self.use_list();
        }
        let sound = self.selected_sound()?;
        if taken {
            return Some(Pick::Take(sound.choice.clone()));
        }
        tries.then(|| self.try_pick()).flatten()
    }

    /// Give the try of the selected row, or `None` for a row without a sound.
    fn try_pick(&self) -> Option<Pick> {
        let Row::Sound(index, _) = self.rows.get(self.selected)? else {
            return None;
        };
        let Row::Sound(_, name) = self.path_row(*index) else {
            return None;
        };
        let sound = self.sounds.get(*index)?;
        let request = self.goal.try_request(&sound.choice, &name, &sound.tags);
        request.map(Pick::Try)
    }

    /// Show the text of a search without a result, with a way out of it.
    fn empty_list(&mut self, ui: &mut Ui, rect: Rect) {
        let line = |row: f32| {
            let top = rect.top() + 4.0 + row * (chooser::ROW + 4.0);
            Rect::from_min_size(
                eframe::egui::pos2(rect.left(), top),
                vec2(rect.width(), chooser::ROW),
            )
        };
        let font = label_font(ui.style());
        if self.query.trim().is_empty() {
            let text = if self.key.as_ref().is_none_or(|key| key.generation == 0) {
                "Sounder reads the presets now."
            } else {
                "This part is empty."
            };
            ui.put(line(0.0), Label::new(RichText::new(text).font(font)));
            return;
        }
        let text = format!("No instrument or preset has \"{}\".", self.query.trim());
        let text = Label::new(RichText::new(text).font(font)).truncate();
        ui.put(line(0.0), text);
        let clear = ui
            .put(line(1.0), Button::new("Clear the search"))
            .hint("Show the sounds of the part again");
        if clear.clicked() {
            self.go_to(self.page);
        }
    }

    /// Show row `index`, and "▶" on the selected row: a click sets `tries`. Give the
    /// response of a sound.
    fn row(&self, ui: &mut Ui, index: usize, tries: &mut bool) -> Option<eframe::egui::Response> {
        let (sound, name) = match &self.rows[index] {
            Row::Heading(text) => {
                chooser::heading_row(ui, text);
                return None;
            }
            Row::Sound(sound, name) => (&self.sounds[*sound], name),
        };
        let (rect, response) = chooser::row_base(ui, name, index == self.selected);
        // The button has its own cell in each row: the texts never move.
        let button = rect.with_min_x(rect.right() - PLAY);
        if index == self.selected && sound.choice.sound().is_some() {
            let play = Button::new(RichText::new("▶").small()).frame(false);
            let play = ui.put(button, play);
            let hint = "Hear this sound in the song before you choose it (Space)";
            *tries |= play.hint(hint).clicked();
        }
        paint_texts(ui, rect.with_max_x(button.left()), name, sound);
        Some(response.hint(self.row_hint(sound, name)))
    }

    /// Give the hint of the row `name` with `sound`.
    fn row_hint(&self, sound: &Sound, name: &str) -> String {
        match &sound.choice {
            Choice::Default => "The track of Ctrl+Shift+T".to_owned(),
            Choice::FactoryDefault => {
                "Each new MIDI track has the instrument Synth again. The preset file stays"
                    .to_owned()
            }
            Choice::NoInstrument => "The notes go only to the MIDI output".to_owned(),
            Choice::Item(_) => {
                let tags: Vec<&str> = sound.tags.iter().map(String::as_str).collect();
                let tags = tags.iter().filter(|t| !t.is_empty()).copied();
                let tags = tags.collect::<Vec<_>>().join(", ");
                let verb = match self.goal {
                    SoundGoal::Add(_) => "add a track with it",
                    SoundGoal::Replace(_) => "put it on the track",
                };
                format!("{name}. Space: hear it. Double-click: {verb}\n{tags}")
            }
        }
    }
}

/// Paint the name and the note of `sound` in the row `rect`.
fn paint_texts(ui: &Ui, rect: Rect, name: &str, sound: &Sound) {
    let text = rect.with_min_x(rect.left() + 8.0);
    let note = Rect::from_min_max(
        eframe::egui::pos2(rect.right() - NOTE, rect.top()),
        eframe::egui::pos2(rect.right() - 2.0, rect.bottom()),
    );
    // A row without a note has the full width for its name.
    let text = if sound.note.is_empty() {
        text
    } else {
        text.with_max_x(note.left() - 4.0)
    };
    let color = match sound.choice {
        Choice::NoInstrument => ui.visuals().text_color(),
        _ => ui.visuals().strong_text_color(),
    };
    let look = (TextStyle::Body.resolve(ui.style()), color);
    cut_text(ui, text, name, look, Align2::LEFT_CENTER);
    let look = (label_font(ui.style()), ui.visuals().text_color());
    cut_text(ui, note, &sound.note, look, Align2::RIGHT_CENTER);
}
