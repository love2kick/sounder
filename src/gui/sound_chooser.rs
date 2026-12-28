//! "Add instrument": a small window that finds a sound for a new track, or for
//! the instrument of a track ("Replace instrument").
//!
//! The parts at the left are "Usual" (the default MIDI track, the last used
//! sounds, each instrument), the track presets, the drum kits, each instrument
//! with its presets, and the plugins. The search finds names, instruments and
//! tags: "supernova pad". The sounds come from the browser catalog.
//!
//! The window is the one of [`super::chooser`]. Enter or a double-click takes
//! the selected sound. The window closes after the track is there: a plugin that
//! does not load gives its message in the window ([`SoundChooser::refuse`]).
//!
//! Space or "▶" lets the person hear the selected sound in the song before the
//! choice (see [`crate::controller::Try`]). After that, the letters play notes: a
//! click on the search gives them back to it. In a search text, Space is a space
//! until Up, Down or a click selects a row.

use std::path::Path;

use eframe::egui::{Context, Event, Id, Key, Modifiers, Rect};

use super::actions::{Action, SoundAction};
use super::chooser::{self, Keys};
use crate::browser::Catalog;
use crate::controller::{Controller, TryRequest, TrySound, TryView};
use rows::{ListsKey, Row};
use sounds::{Choice, Sound, is_plugin};

mod goal;
mod rows;
mod sounds;
mod view;

pub use goal::SoundGoal;

/// What the person does with a sound.
#[derive(Debug, Clone, PartialEq)]
enum Pick {
    /// Take it: the window closes.
    Take(Choice),
    /// Hear it: the window stays.
    Try(TryRequest),
}

/// The state after the choice.
#[derive(Debug, Clone, PartialEq)]
enum Chosen {
    /// The plugin loads after this number of frames: the window shows it first.
    Loads(u8, Pick),
    /// The action runs: the window closes, or shows its message.
    Runs,
    /// The try starts: the window stays, or shows its message.
    Tries,
}

/// What the letters and Space do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Typing {
    /// They go to the search.
    Search,
    /// The letters go to the search, Space plays the selected row.
    List,
    /// The letters play notes, Space plays the selected row.
    Notes,
}

/// The open window.
#[derive(Debug)]
struct Open {
    goal: SoundGoal,
    /// The place that the window stands beside.
    anchor: Option<Rect>,
    /// The names of the parts at the left. The first one is "Usual".
    pages: Vec<String>,
    sounds: Vec<Sound>,
    key: Option<ListsKey>,
    page: usize,
    query: String,
    rows: Vec<Row>,
    /// The index of the selected row in `rows`.
    selected: usize,
    /// Tells if the list scrolls to the selected row in this frame.
    follow: bool,
    keys: Keys,
    typing: Typing,
    /// Space was pressed for a try.
    space: bool,
    /// The key events for the notes.
    notes: Vec<Event>,
    /// The sound that a try plays now.
    tried: Option<TrySound>,
    chosen: Option<Chosen>,
    /// The message of a sound that does not load.
    error: Option<String>,
}

/// The state of the window "Add instrument".
#[derive(Debug, Default)]
pub struct SoundChooser {
    open: Option<Open>,
}

/// Give the ID of the search field.
fn search_id() -> Id {
    Id::unique("sound search")
}

impl SoundChooser {
    /// Open the window beside `anchor`, or at the top of the program window.
    pub fn open(&mut self, goal: SoundGoal, anchor: Option<Rect>) {
        self.open = Some(Open {
            goal,
            anchor,
            pages: Vec::new(),
            sounds: Vec::new(),
            key: None,
            page: 0,
            query: String::new(),
            rows: Vec::new(),
            selected: 0,
            follow: true,
            keys: Keys::default(),
            typing: Typing::Search,
            space: false,
            notes: Vec::new(),
            tried: None,
            chosen: None,
            error: None,
        });
    }

    /// Tell if the window is open.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Put `text` into the search of the open window.
    pub fn search_for(&mut self, text: &str) {
        if let Some(open) = &mut self.open {
            open.type_text(text);
        }
    }

    /// Keep the window open with the message of the sound that failed. Give
    /// `false` if the window did not run the action.
    pub fn refuse(&mut self, text: &str) -> bool {
        match &mut self.open {
            Some(open) if matches!(open.chosen, Some(Chosen::Runs | Chosen::Tries)) => {
                open.chosen = None;
                open.error = Some(text.to_owned());
                true
            }
            _ => false,
        }
    }

    /// Take the keys of the open window before the views read them. Call this
    /// at the start of each frame.
    pub fn take_keys(&mut self, ctx: &Context) {
        if matches!(&self.open, Some(open) if open.chosen == Some(Chosen::Runs)) {
            // The action of the frame before had no message.
            self.open = None;
        }
        let Some(open) = &mut self.open else {
            return;
        };
        if open.chosen == Some(Chosen::Tries) {
            open.chosen = None;
        }
        // Without rows the catalog loads: the try waits for it.
        open.space &= open.rows.is_empty();
        open.space |= open.space_plays() && take_space(ctx);
        let mut notes = Vec::new();
        if open.typing == Typing::Notes {
            // The focus of the search takes the letters.
            ctx.memory_mut(|memory| memory.surrender_focus(search_id()));
            notes = take_letters(ctx);
        }
        open.notes = notes;
        let (keys, typed) = Keys::take(ctx, search_id());
        open.keys = keys;
        if !typed.is_empty() {
            open.type_text(&typed);
        }
    }

    /// Give the key events for the notes of this frame, or `None` if the letters do
    /// not play notes.
    pub fn note_keys(&self) -> Option<&[Event]> {
        let open = self.open.as_ref()?;
        (open.typing == Typing::Notes).then_some(&open.notes)
    }

    /// Let the open window try its selected row, for a screenshot.
    pub fn try_selected(&mut self) {
        if let Some(open) = &mut self.open {
            open.space = true;
        }
    }

    /// Show the window if it is open. `catalog` is the browser catalog with its
    /// number, `recent` the keys of the last used browser items. A choice
    /// gives an action.
    pub fn show(
        &mut self,
        ctx: &Context,
        controller: &Controller,
        (catalog, generation): (&Catalog, u64),
        recent: &[String],
        actions: &mut Vec<Action>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        if open.is_gone(controller) || open.keys.escape && open.chosen.is_none() {
            self.open = None;
            return;
        }
        let key = ListsKey {
            generation,
            default_track: controller.default_midi_track().map(Path::to_owned),
            recent: recent.to_vec(),
        };
        open.read_sounds(catalog, key);
        open.follow_try(controller);
        open.use_keys();
        let id = Id::unique("add instrument");
        let (picked, closes) =
            chooser::window(ctx, id, open.anchor, |ui| open.contents(ui, controller));
        if matches!(open.chosen, Some(Chosen::Loads(..))) {
            open.load(actions);
            ctx.request_repaint();
        } else if let Some(pick) = picked {
            open.choose(pick, actions);
            ctx.request_repaint();
        } else if closes {
            self.open = None;
        }
    }
}

/// Take the presses of Space with their text. Tell if there was one.
fn take_space(ctx: &Context) -> bool {
    ctx.input_mut(|input| {
        let pressed = input.count_and_consume_key(Modifiers::NONE, Key::Space) > 0;
        input
            .events
            .retain(|event| !matches!(event, Event::Text(text) if text == " "));
        pressed
    })
}

/// Take the keys that the window does not use, and all text: no view gets a letter.
fn take_letters(ctx: &Context) -> Vec<Event> {
    let own = |key: &Key| {
        matches!(
            key,
            Key::ArrowUp | Key::ArrowDown | Key::Enter | Key::Escape | Key::Tab
        )
    };
    ctx.input_mut(|input| {
        let events = std::mem::take(&mut input.events);
        let (letters, rest): (Vec<_>, Vec<_>) = events
            .into_iter()
            .filter(|event| !matches!(event, Event::Text(_)))
            .partition(|event| matches!(event, Event::Key { key, .. } if !own(key)));
        input.events = rest;
        letters
    })
}

impl Open {
    /// Tell if Space plays the selected row: not while a person types words.
    fn space_plays(&self) -> bool {
        self.typing != Typing::Search || self.query.is_empty()
    }

    /// Tell if the track of the window is gone.
    fn is_gone(&self, controller: &Controller) -> bool {
        let track = match self.goal {
            SoundGoal::Add(track) => track,
            SoundGoal::Replace(track) => Some(track),
        };
        track.is_some_and(|id| controller.project().track(id).is_none())
    }

    /// Read the sounds and the rows again if something of `key` changed.
    fn read_sounds(&mut self, catalog: &Catalog, key: ListsKey) {
        if self.key.as_ref() != Some(&key) {
            self.make_sounds(catalog, &key);
            self.key = Some(key);
            self.make_rows();
        }
    }

    /// Note the sound of the try. The letters play notes when a try starts, and go
    /// back to the search when it ends.
    fn follow_try(&mut self, controller: &Controller) {
        let tried = controller.trying().map(|t| t.request());
        let tried = tried.filter(|request| request.view == TryView::Window);
        let tried = tried.map(|request| request.sound.clone());
        if tried != self.tried {
            self.typing = match tried {
                Some(_) => Typing::Notes,
                None => Typing::Search,
            };
            self.tried = tried;
        }
    }

    /// Tell if `pick` loads a plugin, which can take long.
    fn loads_plugin(&self, pick: &Pick) -> bool {
        let sound = match pick {
            Pick::Take(choice) => choice.sound(),
            Pick::Try(request) => Some(request.sound.clone()),
        };
        sound != self.tried && matches!(&sound, Some(TrySound::Item(item)) if is_plugin(item))
    }

    /// Take a new choice. A plugin loads after the window showed that it loads.
    fn choose(&mut self, pick: Pick, actions: &mut Vec<Action>) {
        self.error = None;
        if self.loads_plugin(&pick) {
            self.chosen = Some(Chosen::Loads(1, pick));
        } else {
            self.run(pick, actions);
        }
    }

    /// Count the frames before a plugin loads, then load it.
    fn load(&mut self, actions: &mut Vec<Action>) {
        match self.chosen.take() {
            Some(Chosen::Loads(0, pick)) => self.run(pick, actions),
            Some(Chosen::Loads(frames, pick)) => {
                self.chosen = Some(Chosen::Loads(frames - 1, pick));
            }
            other => self.chosen = other,
        }
    }

    /// Give the actions of `pick`.
    fn run(&mut self, pick: Pick, actions: &mut Vec<Action>) {
        self.chosen = Some(Chosen::Runs);
        match pick {
            Pick::Try(request) => {
                actions.push(SoundAction::Try(request).into());
                self.chosen = Some(Chosen::Tries);
            }
            // The list changes, the window stays.
            Pick::Take(Choice::FactoryDefault) => {
                actions.push(self.goal.action(Choice::FactoryDefault));
                self.chosen = None;
            }
            Pick::Take(choice) if self.tried.is_some() && choice.sound() == self.tried => {
                actions.push(SoundAction::KeepTry.into());
            }
            Pick::Take(choice) => {
                if self.tried.is_some() {
                    actions.push(SoundAction::DropTry.into());
                }
                actions.push(self.goal.action(choice));
            }
        }
    }

    /// Add typed text to the search.
    fn type_text(&mut self, text: &str) {
        self.query.push_str(text);
        self.search_changed();
    }

    /// Read the rows again after a change of the search: the first one is selected.
    fn search_changed(&mut self) {
        self.selected = 0;
        self.make_rows();
        self.follow = true;
        self.error = None;
        if self.typing == Typing::List {
            self.typing = Typing::Search;
        }
    }

    /// Use the arrow keys and Tab.
    fn use_keys(&mut self) {
        if self.keys.page != 0 {
            let count = self.pages.len() as isize;
            self.go_to((self.page as isize + self.keys.page).rem_euclid(count) as usize);
        }
        for _ in 0..self.keys.step.unsigned_abs() {
            let next = self.next_sound(self.keys.step > 0);
            self.selected = next.unwrap_or(self.selected);
            self.follow = true;
        }
        if self.keys.step != 0 {
            self.use_list();
        }
    }

    /// Let Space play the row that the person selected.
    fn use_list(&mut self) {
        if self.typing == Typing::Search {
            self.typing = Typing::List;
        }
    }

    /// Show the sounds of the part `page` and clear the search.
    fn go_to(&mut self, page: usize) {
        self.page = page;
        self.query.clear();
        self.search_changed();
    }

    /// Give the next row with a sound below or above the selected row.
    fn next_sound(&self, down: bool) -> Option<usize> {
        let is_sound = |index: &usize| matches!(self.rows[*index], Row::Sound(..));
        if down {
            (self.selected + 1..self.rows.len()).find(is_sound)
        } else {
            (0..self.selected.min(self.rows.len())).rev().find(is_sound)
        }
    }

    /// Give the sound of the selected row.
    fn selected_sound(&self) -> Option<&Sound> {
        match self.rows.get(self.selected)? {
            Row::Sound(index, _) => self.sounds.get(*index),
            Row::Heading(_) => None,
        }
    }
}

#[cfg(test)]
mod tests;
