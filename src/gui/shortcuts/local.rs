//! The table of the shortcuts of the views.
//!
//! The views read these keys on their own: the table has the texts for the Help list and
//! for the menus.

mod panels;
mod views;

use super::KeyCommand;

/// The keys or the mouse gesture of a function in one part of the window.
#[derive(Debug)]
pub struct ViewKeys {
    /// The name of the function, if a menu shows its keys.
    pub command: Option<KeyCommand>,
    /// The part of the window.
    pub place: &'static str,
    /// The short label for the cheat sheet, or an empty text in a line that only the Help list
    /// shows. Two lines without a command never have the same label.
    pub label: &'static str,
    /// The keys for people, for example `Ctrl+C`.
    pub keys: &'static str,
    /// What the keys do.
    pub text: &'static str,
}

/// A line that only the Help list shows.
const fn row(place: &'static str, keys: &'static str, text: &'static str) -> ViewKeys {
    ViewKeys {
        command: None,
        place,
        label: "",
        keys,
        text,
    }
}

/// A line without a name for menus. The cheat sheet shows its `label`.
const fn short(
    place: &'static str,
    label: &'static str,
    keys: &'static str,
    text: &'static str,
) -> ViewKeys {
    ViewKeys {
        command: None,
        place,
        label,
        keys,
        text,
    }
}

/// A line that has a name: a menu can show its keys.
const fn named(
    command: KeyCommand,
    place: &'static str,
    label: &'static str,
    keys: &'static str,
    text: &'static str,
) -> ViewKeys {
    ViewKeys {
        command: Some(command),
        place,
        label,
        keys,
        text,
    }
}

/// Give the lines of the table in the order of the Help list.
pub fn local() -> impl Iterator<Item = &'static ViewKeys> {
    panels::KEYS.iter().chain(views::KEYS)
}
