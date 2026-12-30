//! The names of the functions with keys, and the menu entries that show the keys.
//!
//! The tables have the key texts. A menu gives only the name of the function.

use std::borrow::Cow;

use eframe::egui::{Atom, Button, Checkbox, IntoAtoms, Response, RichText, Ui};

use super::{GLOBAL, Shortcut, local};

/// The stable name of a function that has keys or a mouse gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCommand {
    /// A shortcut of the full window.
    Global(Shortcut),
    /// Copy the selected objects.
    Copy,
    /// Cut the selected objects.
    Cut,
    /// Paste the copy.
    Paste,
    /// Duplicate the selected objects.
    Duplicate,
    /// Select all objects.
    SelectAll,
    /// Delete the selected objects.
    Delete,
    /// Change the name of a track or a scene.
    Rename,
    /// Open a clip in the clip editor.
    OpenClip,
    /// Launch the selected slot or scene.
    Launch,
    /// Make a clip in the selected slot.
    NewClip,
    /// Record into the selected slot.
    RecordSlot,
    /// Turn the warp of the audio clips on or off.
    Warp,
    /// Join the clips in the range of the clip.
    Consolidate,
    /// Delete the time selection and close the gap.
    DeleteTime,
    /// Loop a section.
    LoopSection,
    /// Copy a section.
    CopySection,
    /// Remove a point of an automation lane or of the tempo lane.
    RemovePoint,
    /// Put the device into a new rack.
    GroupDevice,
    /// The main switch of the device under the pointer.
    PanelSwitch,
    /// Add a step to a table.
    AddStep,
    /// Add a point to a picture.
    AddPoint,
    /// Set the default value of a control.
    ResetControl,
    /// Quantize the notes.
    Quantize,
    /// Open the quantize settings.
    QuantizeSettings,
    /// Split the notes at the insert marker.
    SplitNotes,
    /// Move the notes one octave up.
    OctaveUp,
    /// Move the notes one octave down.
    OctaveDown,
    /// Loop the selected notes.
    LoopNotes,
    /// Mute notes.
    MuteNotes,
    /// Use the selected item of the browser.
    UseItem,
    /// Hear the selected item of the browser.
    PreviewItem,
    /// Add the selected row to the candidates.
    AddCandidate,
    /// Remove the selected row from the candidates.
    RemoveCandidate,
    /// Edit the text of a note of the project.
    EditNote,
    /// Set a note of the project to done or open.
    NoteDone,
}

impl From<Shortcut> for KeyCommand {
    fn from(shortcut: Shortcut) -> Self {
        Self::Global(shortcut)
    }
}

impl From<Shortcut> for Option<KeyCommand> {
    fn from(shortcut: Shortcut) -> Self {
        Some(KeyCommand::Global(shortcut))
    }
}

/// Give the keys of `command` as the table has them, or an empty text for a function
/// without keys.
pub(super) fn table_keys(command: KeyCommand) -> &'static str {
    match command {
        KeyCommand::Global(action) => GLOBAL
            .iter()
            .find(|binding| binding.action == action)
            .map_or("", |binding| binding.keys),
        _ => local()
            .find(|line| line.command == Some(command))
            .map_or("", |line| line.keys),
    }
}

/// Give a text with the names of the keys on this system: on macOS, "Cmd" in place of "Ctrl".
pub fn system_keys(text: &str) -> Cow<'_, str> {
    keys_on(text, cfg!(target_os = "macos"))
}

/// Give a text with the names of the keys, on macOS (`mac`) or on other systems.
pub(super) fn keys_on(text: &str, mac: bool) -> Cow<'_, str> {
    if mac && text.contains("Ctrl") {
        Cow::Owned(text.replace("Ctrl", "Cmd"))
    } else {
        Cow::Borrowed(text)
    }
}

/// Make a menu entry. It shows the keys of `command` at the right side.
pub fn menu_button<'a>(
    text: impl IntoAtoms<'a>,
    command: impl Into<Option<KeyCommand>>,
) -> Button<'a> {
    let button = Button::new(text);
    match command.into().map(table_keys) {
        None | Some("") => button,
        Some(keys) => button.shortcut_text(system_keys(keys)),
    }
}

/// Show a menu entry with a check mark and the keys of `command`.
pub fn menu_check(
    ui: &mut Ui,
    enabled: bool,
    on: &mut bool,
    (text, command): (&str, KeyCommand),
) -> Response {
    let keys = RichText::new(system_keys(table_keys(command))).weak();
    ui.add_enabled(enabled, Checkbox::new(on, (text, Atom::grow(), keys)))
}
