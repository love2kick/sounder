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

use std::path::{Path, PathBuf};

use eframe::egui::{
    Align2, Button, Context, Event, Id, Key, Label, Modifiers, Rect, RichText, ScrollArea,
    TextStyle, Ui, UiBuilder, vec2,
};
use sounder_engine::{InstrumentKind, TrackId};
use sounder_plugin::Owner;

use super::actions::Action;
use super::chooser::{self, Keys};
use super::info::Hint;
use super::label_font;
use super::mixer::cut_text;
use super::theme::Palette;
use crate::browser::{BrowserItem, Catalog, Category};
use crate::controller::{
    Controller, InstrumentChoice, NewTrack, Place, TryRequest, TrySound, TryView,
};
use crate::presets;

/// The number of last used sounds in "Usual".
const LAST_USED: usize = 5;

/// The width of the cell with the tag of a sound in points.
const NOTE: f32 = 84.0;

/// The width of the cell with the button "▶" in points.
const PLAY: f32 = 22.0;

/// What the chosen sound does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundGoal {
    /// It gets a new track next to a track, or at the end.
    Add(Option<TrackId>),
    /// It becomes the instrument of a MIDI track.
    Replace(TrackId),
}

/// The result of a row.
#[derive(Debug, Clone, PartialEq)]
enum Choice {
    /// The default MIDI track.
    Default,
    /// Take the own default MIDI track away. This adds no track.
    FactoryDefault,
    /// A MIDI track without an instrument.
    NoInstrument,
    /// An instrument, a preset, a track preset or a kit.
    Item(BrowserItem),
}

impl Choice {
    /// Give the sound that a try plays, or `None` for a row without a sound.
    fn sound(&self) -> Option<TrySound> {
        match self {
            Self::Default => Some(TrySound::Default),
            Self::Item(item) => Some(TrySound::Item(item.clone())),
            Self::FactoryDefault | Self::NoInstrument => None,
        }
    }
}

/// One sound of the window.
#[derive(Debug, Clone, PartialEq)]
struct Sound {
    /// The part at the left that lists it.
    page: usize,
    /// The instrument of a preset, or the kind of the sound.
    part: String,
    name: String,
    /// The text at the right: the first tag, or the kind.
    note: String,
    tags: Vec<String>,
    choice: Choice,
}

impl Sound {
    /// Tell if it is an instrument with its default sound.
    fn is_instrument(&self) -> bool {
        matches!(self.choice, Choice::Item(BrowserItem::Instrument(_)))
    }
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    Heading(&'static str),
    /// The sound with this index, and the text of the row.
    Sound(usize, String),
}

/// What the lists come from. A change makes them again.
#[derive(Debug, Clone, PartialEq)]
struct ListsKey {
    /// The number of the browser catalog.
    generation: u64,
    default_track: Option<PathBuf>,
    recent: Vec<String>,
}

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
        let start = match open.goal {
            SoundGoal::Add(track) => track,
            SoundGoal::Replace(track) => Some(track),
        };
        let gone = start.is_some_and(|id| controller.project().track(id).is_none());
        if gone || open.keys.escape && open.chosen.is_none() {
            self.open = None;
            return;
        }
        let key = ListsKey {
            generation,
            default_track: controller.default_midi_track().map(Path::to_owned),
            recent: recent.to_vec(),
        };
        if open.key.as_ref() != Some(&key) {
            open.make_sounds(catalog, &key);
            open.key = Some(key);
            open.make_rows();
        }
        open.follow_try(controller);
        open.use_keys();
        let id = Id::unique("add instrument");
        let (picked, closes) =
            chooser::window(ctx, id, open.anchor, |ui| open.contents(ui, controller));
        if let Some(Chosen::Loads(frames, pick)) = &mut open.chosen {
            ctx.request_repaint();
            if *frames > 0 {
                *frames -= 1;
                return;
            }
            let pick = pick.clone();
            open.run(pick, actions);
        } else if let Some(pick) = picked {
            open.error = None;
            if open.loads_plugin(&pick) {
                open.chosen = Some(Chosen::Loads(1, pick));
            } else {
                open.run(pick, actions);
            }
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

/// Tell if `item` loads a plugin, which can take long.
fn is_plugin(item: &BrowserItem) -> bool {
    match item {
        BrowserItem::Instrument(InstrumentChoice::Plugin(_)) => true,
        BrowserItem::Preset { device, .. } => presets::builtin_label(device).is_none(),
        _ => false,
    }
}

impl SoundGoal {
    /// Give the action of `choice`.
    fn action(self, choice: Choice) -> Action {
        let after = match self {
            Self::Add(after) => after,
            Self::Replace(track) => Some(track),
        };
        match choice {
            Choice::Default => Action::AddDefaultMidiTrack(after),
            Choice::FactoryDefault => Action::DefaultMidiTrack(None),
            Choice::NoInstrument => Action::AddTrack(NewTrack::Midi(None), after),
            Choice::Item(item) => {
                let place = match self {
                    Self::Add(None) => Place::NewTrack,
                    Self::Add(Some(track)) => Place::After(track),
                    Self::Replace(track) => Place::Replace(Owner::Instrument(track)),
                };
                Action::UseItem(item, place)
            }
        }
    }

    /// Give the request to hear `choice`, or `None` for a row without a sound.
    fn try_request(self, choice: &Choice, name: &str, tags: &[String]) -> Option<TryRequest> {
        let sound = choice.sound()?;
        let place = match self {
            Self::Add(None) => Place::NewTrack,
            Self::Add(Some(track)) => Place::After(track),
            Self::Replace(track) => Place::Replace(Owner::Instrument(track)),
        };
        Some(TryRequest {
            sound,
            name: name.to_owned(),
            place,
            view: TryView::Window,
            chord: tags.iter().any(|tag| tag == "pad"),
        })
    }

    /// Give the title of the window: what it does and where.
    fn title(self, controller: &Controller) -> String {
        let project = controller.project();
        let name = |id: TrackId| {
            let track = project.track(id);
            track.map_or_else(|| id.to_string(), |t| format!("{id} {}", t.name))
        };
        match self {
            Self::Replace(id) => {
                let track = project.track(id);
                let verb = match track.is_some_and(|t| t.instrument.is_some()) {
                    true => "Replace",
                    false => "Set",
                };
                format!("{verb} instrument · {}", name(id))
            }
            Self::Add(None) => "Add instrument · at the end".to_owned(),
            Self::Add(Some(id)) => {
                let place = controller.place_next_to(Some(id)).ok();
                let group = place.and_then(|p| p.group);
                let mut title = "Add instrument".to_owned();
                if group != Some(id) {
                    title.push_str(&format!(" · after {}", name(id)));
                }
                if let Some(group) = group.and_then(|g| project.track(g)) {
                    title.push_str(&format!(" · in {}", group.name));
                }
                title
            }
        }
    }

    /// Give the notes: why the person does not hear the new track.
    fn notes(self, controller: &Controller) -> Vec<String> {
        let mut notes = Vec::new();
        let pinned = controller.keys_track().filter(|_| controller.keys_pinned());
        if let Some(track) = pinned.and_then(|id| controller.project().track(id))
            && self != Self::Replace(track.id)
        {
            notes.push(format!(
                "The keys are pinned to {} {}.",
                track.id, track.name
            ));
        }
        if controller.try_is_silent() {
            notes.push("This sound has no samples: it is silent.".to_owned());
        }
        let Self::Add(after) = self else {
            return notes;
        };
        let project = controller.project();
        let soloed = |id: TrackId| project.track(id).is_some_and(|t| t.channel.solo);
        let place = controller.place_next_to(after).ok();
        // A solo of a group around the new track plays it too.
        let mut groups =
            std::iter::successors(place.and_then(|p| p.group), |g| project.group_of(*g));
        if project.tracks().iter().any(|t| t.channel.solo) && !groups.any(soloed) {
            notes.push("A solo is on: you do not hear the new track.".to_owned());
        }
        notes
    }
}

impl Open {
    /// Tell if Space plays the selected row: not while a person types words.
    fn space_plays(&self) -> bool {
        self.typing != Typing::Search || self.query.is_empty()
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

    /// Give the actions of `pick`.
    fn run(&mut self, pick: Pick, actions: &mut Vec<Action>) {
        self.chosen = Some(Chosen::Runs);
        match pick {
            Pick::Try(request) => {
                actions.push(Action::TrySound(request));
                self.chosen = Some(Chosen::Tries);
            }
            // The list changes, the window stays.
            Pick::Take(Choice::FactoryDefault) => {
                actions.push(self.goal.action(Choice::FactoryDefault));
                self.chosen = None;
            }
            Pick::Take(choice) if self.tried.is_some() && choice.sound() == self.tried => {
                actions.push(Action::KeepTry);
            }
            Pick::Take(choice) => {
                if self.tried.is_some() {
                    actions.push(Action::DropTry);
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

    /// Read the parts and the sounds from the catalog.
    fn make_sounds(&mut self, catalog: &Catalog, key: &ListsKey) {
        let adds = matches!(self.goal, SoundGoal::Add(_));
        let sound = |page: usize, part: &str, name: &str, note: &str, choice: Choice| Sound {
            page,
            part: part.to_owned(),
            name: name.to_owned(),
            note: note.to_owned(),
            tags: Vec::new(),
            choice,
        };
        self.pages = vec!["Usual".to_owned()];
        self.sounds.clear();
        if adds {
            let own = key.default_track.as_deref().and_then(Path::file_stem);
            let name = own.map_or("Synth".into(), |stem| stem.to_string_lossy());
            let name = format!("Default: {name}");
            self.sounds
                .push(sound(0, "", &name, "Ctrl+Shift+T", Choice::Default));
            if own.is_some() {
                let name = "Use the factory default again";
                self.sounds
                    .push(sound(0, "", name, "", Choice::FactoryDefault));
            }
            self.sounds
                .push(sound(0, "", "No instrument", "", Choice::NoInstrument));
        }
        let files = [
            (Category::Tracks, "Tracks", "Tracks", "track"),
            (
                Category::Kits,
                "Drum kits",
                crate::browser::instrument_name(InstrumentKind::Drums),
                "kit",
            ),
        ];
        for (category, page, part, note) in files {
            // A track preset makes a track: it does not replace an instrument.
            if category == Category::Tracks && !adds {
                continue;
            }
            self.pages.push(page.to_owned());
            let page = self.pages.len() - 1;
            self.sounds.extend(catalog.category(category).map(|entry| {
                let choice = Choice::Item(entry.item.clone());
                Sound {
                    tags: entry.tags.clone(),
                    ..sound(page, part, &entry.name, note, choice)
                }
            }));
        }
        // The preset ID, the part and the name of each instrument.
        let mut devices: Vec<(String, usize, String)> = Vec::new();
        let own_page = catalog.category(Category::Instruments);
        let plugins = catalog.category(Category::Plugins);
        let mut plugin_page = None;
        for entry in own_page.chain(plugins) {
            let device = match &entry.item {
                BrowserItem::Instrument(InstrumentChoice::Builtin(InstrumentKind::Plugin)) => {
                    continue;
                }
                BrowserItem::Instrument(InstrumentChoice::Builtin(kind)) => {
                    presets::builtin_id(kind.label())
                }
                BrowserItem::Instrument(InstrumentChoice::Plugin(id)) => id.clone(),
                _ => continue,
            };
            let page = if entry.category == Category::Plugins {
                *plugin_page.get_or_insert_with(|| {
                    self.pages.push("Plugins".to_owned());
                    self.pages.len() - 1
                })
            } else {
                self.pages.push(entry.name.clone());
                self.pages.len() - 1
            };
            devices.push((device, page, entry.name.clone()));
            let choice = Choice::Item(entry.item.clone());
            self.sounds.push(Sound {
                tags: vec![entry.detail.clone(), entry.badge.to_owned()],
                ..sound(page, &entry.name, &entry.name, entry.badge, choice)
            });
        }
        for entry in catalog.category(Category::Presets) {
            let BrowserItem::Preset { device, .. } = &entry.item else {
                continue;
            };
            let Some((_, page, part)) = devices.iter().find(|(id, ..)| id == device) else {
                continue;
            };
            let note = entry.tags.first().map_or("", String::as_str);
            let choice = Choice::Item(entry.item.clone());
            self.sounds.push(Sound {
                tags: entry.tags.clone(),
                ..sound(*page, part, &entry.name, note, choice)
            });
        }
        self.page = self.page.min(self.pages.len() - 1);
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

    /// Make the rows of the search or of the part. The selection stays on a sound.
    fn make_rows(&mut self) {
        let words = chooser::words(&self.query);
        self.rows = if !words.is_empty() {
            self.found_rows(&words)
        } else if self.page == 0 {
            self.usual_rows()
        } else {
            self.part_rows()
        };
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
        if matches!(self.rows.get(self.selected), Some(Row::Heading(_))) {
            let next = self.next_sound(true).or_else(|| self.next_sound(false));
            self.selected = next.unwrap_or(0);
        }
    }

    /// Give the row of a sound with the name of its instrument.
    fn path_row(&self, index: usize) -> Row {
        let sound = &self.sounds[index];
        let name = if sound.part.is_empty() || sound.is_instrument() {
            sound.name.clone()
        } else {
            format!("{} · {}", sound.part, sound.name)
        };
        Row::Sound(index, name)
    }

    /// Give the rows of "Usual": the default, the last used sounds, then each
    /// instrument with its default sound.
    fn usual_rows(&self) -> Vec<Row> {
        let find = |test: &dyn Fn(&Sound) -> bool| -> Vec<Row> {
            let sounds = self.sounds.iter().enumerate();
            let found = sounds.filter(|(_, sound)| test(sound));
            found.map(|(index, _)| self.path_row(index)).collect()
        };
        let keys = self.key.iter().flat_map(|key| &key.recent);
        let last = keys
            .filter_map(|key| {
                let has_key =
                    |s: &Sound| matches!(&s.choice, Choice::Item(item) if item.key() == *key);
                self.sounds.iter().position(has_key)
            })
            .take(LAST_USED)
            .map(|index| self.path_row(index))
            .collect();
        let mut rows = Vec::new();
        let parts = [
            (
                "Default",
                find(&|s| matches!(s.choice, Choice::Default | Choice::FactoryDefault)),
            ),
            ("Last used", last),
            ("Instruments", find(&Sound::is_instrument)),
        ];
        for (heading, sounds) in parts {
            if !sounds.is_empty() {
                rows.push(Row::Heading(heading));
                rows.extend(sounds);
            }
        }
        rows.extend(find(&|s| s.choice == Choice::NoInstrument));
        rows
    }

    /// Give the rows of one part: an instrument first has its default sound.
    fn part_rows(&self) -> Vec<Row> {
        let sounds = self.sounds.iter().enumerate();
        let own = sounds.filter(|(_, sound)| sound.page == self.page);
        let row = |(index, sound): (usize, &Sound)| {
            if self.pages[self.page] == "Plugins" {
                self.path_row(index)
            } else if sound.is_instrument() {
                Row::Sound(index, "Default sound".to_owned())
            } else {
                Row::Sound(index, sound.name.clone())
            }
        };
        own.map(row).collect()
    }

    /// Give the sounds that have all `words`, the best first. An instrument
    /// comes before the presets of the same rank.
    fn found_rows(&self, words: &[String]) -> Vec<Row> {
        let mut found: Vec<(u8, bool, usize)> = Vec::new();
        for (index, sound) in self.sounds.iter().enumerate() {
            if matches!(sound.choice, Choice::Default | Choice::FactoryDefault) {
                continue;
            }
            let tags: Vec<&str> = sound.tags.iter().map(String::as_str).collect();
            if let Some(rank) = chooser::rank(words, &sound.name, &sound.part, &tags) {
                found.push((rank, !sound.is_instrument(), index));
            }
        }
        found.sort_unstable();
        let rows = found.into_iter();
        rows.map(|(_, _, index)| self.path_row(index)).collect()
    }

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
    fn contents(&mut self, ui: &mut Ui, controller: &Controller) -> Option<Pick> {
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
        let request = || {
            let Row::Sound(index, _) = self.rows.get(self.selected)? else {
                return None;
            };
            let Row::Sound(_, name) = self.path_row(*index) else {
                return None;
            };
            self.goal.try_request(&sound.choice, &name, &sound.tags)
        };
        tries.then(request).flatten().map(Pick::Try)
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
        let rect = rect.with_max_x(button.left());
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
        let hint = match &sound.choice {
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
        };
        Some(response.hint(hint))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::{ScanInput, scan};

    fn catalog() -> Catalog {
        scan(&ScanInput {
            factory_presets: presets::factory_root(),
            demo: crate::demo::find_dir(),
            ..ScanInput::default()
        })
    }

    /// Make the window for `goal` with the last used items `recent`.
    fn chooser(goal: SoundGoal, default: Option<&str>, recent: &[&str]) -> Open {
        let mut chooser = SoundChooser::default();
        chooser.open(goal, None);
        let mut open = chooser.open.unwrap();
        let key = ListsKey {
            generation: 1,
            default_track: default.map(PathBuf::from),
            recent: recent.iter().map(|key| (*key).to_owned()).collect(),
        };
        open.make_sounds(&catalog(), &key);
        open.key = Some(key);
        open.make_rows();
        open
    }

    fn texts(open: &Open) -> Vec<&str> {
        let text = |row| match row {
            &Row::Heading(text) => text,
            Row::Sound(_, text) => text.as_str(),
        };
        open.rows.iter().map(text).collect()
    }

    #[test]
    fn usual_has_the_default_the_last_used_and_each_instrument() {
        let recent = ["effect:reverb", "instrument:sampler"];
        let open = chooser(SoundGoal::Add(None), None, &recent);
        let rows = texts(&open);
        assert_eq!(rows[..2], ["Default", "Default: Synth"]);
        // An effect is no sound for a track.
        assert_eq!(rows[2..4], ["Last used", "Sampler"]);
        assert_eq!(rows[4..6], ["Instruments", "Synth"]);
        assert_eq!(rows.last(), Some(&"No instrument"));
        assert!(!rows.contains(&"Plugin"), "it needs a plugin");
        let open = chooser(
            SoundGoal::Add(None),
            Some("/x/Hyper lead.soundertrack"),
            &[],
        );
        let rows = texts(&open);
        assert_eq!(
            rows[1..3],
            ["Default: Hyper lead", "Use the factory default again"]
        );
        // To replace an instrument, only sounds for a track that exists.
        let open = chooser(SoundGoal::Replace(TrackId(1)), None, &[]);
        assert_eq!(texts(&open)[0], "Instruments");
        assert!(!texts(&open).contains(&"No instrument"));
        assert!(!open.pages.contains(&"Tracks".to_owned()));
    }

    #[test]
    fn the_parts_are_the_tracks_the_kits_and_each_instrument() {
        let mut open = chooser(SoundGoal::Add(None), None, &[]);
        assert_eq!(open.pages[..4], ["Usual", "Tracks", "Drum kits", "Synth"]);
        open.go_to(1);
        assert!(texts(&open).contains(&"Acid bass"));
        open.go_to(3);
        assert_eq!(texts(&open)[0], "Default sound");
        assert!(texts(&open).len() > 5, "the presets of the synth");
    }

    #[test]
    fn the_search_finds_the_instrument_with_a_tag() {
        let mut open = chooser(SoundGoal::Add(None), None, &[]);
        open.type_text("drum machine");
        assert_eq!(texts(&open)[0], "Drum machine");
        open.go_to(0);
        open.type_text("synth pad");
        let sound = open.selected_sound().unwrap();
        assert_eq!(sound.part, "Synth");
        let named = sound.name.to_lowercase().contains("pad");
        assert!(named || sound.tags.iter().any(|t| t.starts_with("pad")));
        open.go_to(0);
        open.type_text("xyzzy");
        assert!(open.rows.is_empty());
        assert!(open.selected_sound().is_none());
    }

    /// A sound that does not load keeps the window open with its message.
    #[test]
    fn a_failed_sound_gives_its_message_in_the_window() {
        let ctx = Context::default();
        let mut chooser = SoundChooser::default();
        assert!(!chooser.refuse("The plugin does not load."));
        chooser.open(SoundGoal::Add(None), None);
        assert!(!chooser.refuse("Another action failed."), "no choice yet");
        chooser.open.as_mut().unwrap().chosen = Some(Chosen::Runs);
        assert!(chooser.refuse("The plugin does not load."));
        chooser.take_keys(&ctx);
        let error = chooser.open.as_ref().unwrap().error.as_deref();
        assert_eq!(error, Some("The plugin does not load."));
        // Without a message, the window closes after the action.
        chooser.open.as_mut().unwrap().chosen = Some(Chosen::Runs);
        chooser.take_keys(&ctx);
        assert!(!chooser.is_open());
    }

    #[test]
    fn the_title_names_the_place() {
        let mut c = crate::controller::offline_controller();
        let a = c.add_track(NewTrack::Audio, None).unwrap();
        c.rename_track(a, "Bass").unwrap();
        let title = |c: &Controller, goal: SoundGoal| goal.title(c);
        let add = SoundGoal::Add(Some(a));
        assert_eq!(title(&c, add), format!("Add instrument · after {a} Bass"));
        let group = c.group_tracks(&[a]).unwrap();
        c.rename_track(group, "Bus").unwrap();
        let after = format!("Add instrument · after {a} Bass · in Bus");
        assert_eq!(title(&c, add), after);
        let add = SoundGoal::Add(Some(group));
        assert_eq!(title(&c, add), "Add instrument · in Bus");
        // A solo of the group plays the new track in it.
        use sounder_engine::ChannelParam;
        use sounder_model::ChannelTarget;
        c.set_channel(ChannelTarget::Track(group), ChannelParam::Solo(true))
            .unwrap();
        assert!(add.notes(&c).is_empty());
        assert_eq!(SoundGoal::Add(None).notes(&c).len(), 1);
    }
}
