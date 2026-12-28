//! The rows of the list: the usual sounds, the parts and the search results.

use std::path::PathBuf;

use super::Open;
use super::sounds::{Choice, Sound};
use crate::gui::chooser;

/// The number of last used sounds in "Usual".
const LAST_USED: usize = 5;

/// One row of the list.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Row {
    Heading(&'static str),
    /// The sound with this index, and the text of the row.
    Sound(usize, String),
}

/// What the lists come from. A change makes them again.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ListsKey {
    /// The number of the browser catalog.
    pub(super) generation: u64,
    pub(super) default_track: Option<PathBuf>,
    pub(super) recent: Vec<String>,
}

impl Open {
    /// Make the rows of the search or of the part. The selection stays on a sound.
    pub(super) fn make_rows(&mut self) {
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
    pub(super) fn path_row(&self, index: usize) -> Row {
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
}
