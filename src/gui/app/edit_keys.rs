//! The keys before the views get them: the edit keys, the Tab key and the mapped keys.

use eframe::egui::{self, Key};
use sounder_engine::ChannelTarget;

use super::SounderApp;
use super::tabs_view::{View, view_name};
use super::toasts::StatusNote;
use crate::controller::Controller;
use crate::gui::{monitor, notes};

/// The seconds of the status bar text for an edit key that did nothing.
const KEY_NOTE_SECONDS: f64 = 2.0;

impl SounderApp {
    /// Give the place that gets the edit keys (see [`key_owner`]).
    pub(super) fn edit_key_owner(&self, ctx: &egui::Context) -> &'static str {
        let browser_keys = self.browser.takes_keys() && !self.settings.saved().browser_window;
        key_owner(
            ctx.egui_wants_keyboard_input(),
            [notes::TITLE, monitor::TITLE]
                .iter()
                .any(|title| self.windows.has_focus(title)),
            browser_keys,
            self.editor.takes_keys(),
            self.devices.has_selection(),
            self.view,
        )
    }

    /// Show a status bar text for an edit key that did nothing in this frame:
    /// the frame made no action and a view or the device panel has the keys.
    pub(super) fn note_idle_keys(&mut self, ctx: &egui::Context, controller: &Controller) {
        let browser_keys = self.browser.takes_keys() && !self.settings.saved().browser_window;
        if ctx.egui_wants_keyboard_input() || browser_keys || self.editor.takes_keys() {
            return;
        }
        let pressed = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } => edit_key(*key, modifiers.command),
                _ => None,
            })
        });
        let full = controller.clipboard_text().is_some() || controller.has_slot_clipboard();
        let text = pressed.and_then(|key| match (key, self.selection.bus()) {
            (EditKey::Delete, Some(ChannelTarget::Return(_))) => {
                Some("Delete: right-click the return track to delete it.")
            }
            (EditKey::Delete, Some(_)) => Some("Delete: the master stays."),
            _ => idle_key_text(key, full),
        });
        if let Some(text) = text {
            self.status_note = Some(StatusNote {
                text: text.to_owned(),
                warns: true,
                until: ctx.input(|input| input.time) + KEY_NOTE_SECONDS,
            });
        }
    }
}

/// Tell if a text field has the keyboard focus.
pub(super) fn text_field_focused(ctx: &egui::Context) -> bool {
    ctx.memory(|memory| memory.focused())
        .is_some_and(|id| egui::text_edit::TextEditState::load(ctx, id).is_some())
}

pub(super) fn tab_keys_id() -> egui::Id {
    egui::Id::unique("sounder held tab keys")
}

/// Hold the Tab keys of the next frame back from egui when no text field has
/// the focus, and remove the focus of another widget.
///
/// egui moves the keyboard focus with Tab, and then the next Tab does not
/// reach the views (D18 in the plan). The frame gives the keys back to the
/// input after egui moved the focus. The input hook of the app and the window
/// tools of agents call this function.
pub(in crate::gui) fn hold_tab_keys(ctx: &egui::Context, events: &mut Vec<egui::Event>) {
    if text_field_focused(ctx)
        || !events
            .iter()
            .any(|event| matches!(event, egui::Event::Key { key: Key::Tab, .. }))
    {
        return;
    }
    let (tab, other): (Vec<_>, Vec<_>) = std::mem::take(events)
        .into_iter()
        .partition(|event| matches!(event, egui::Event::Key { key: Key::Tab, .. }));
    *events = other;
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Vec<egui::Event>>(tab_keys_id())
            .extend(tab);
    });
    if let Some(id) = ctx.memory(|memory| memory.focused()) {
        ctx.memory_mut(|memory| memory.surrender_focus(id));
    }
}

/// Change the clipboard events of the window system into the keys Ctrl+C,
/// Ctrl+X and Ctrl+V, for the views and the device panel.
///
/// The window system gives Ctrl+C, Ctrl+X and Ctrl+V as clipboard events, not
/// as keys, and Ctrl+V only while the system clipboard has content. Text
/// fields need the clipboard events: call this only when no text field has
/// the keys.
pub(super) fn clipboard_events_to_keys(events: &mut Vec<egui::Event>) {
    let old = std::mem::take(events);
    for event in old {
        match event {
            egui::Event::Copy => events.extend(key_events(Key::C, true, false)),
            egui::Event::Cut => events.extend(key_events(Key::X, true, false)),
            egui::Event::Paste(_) | egui::Event::PasteImage(_) => {
                events.extend(key_events(Key::V, true, false));
            }
            other => events.push(other),
        }
    }
}

/// The press and the release of `key` with Ctrl (`command`) and Shift.
pub(in crate::gui) fn key_events(key: Key, command: bool, shift: bool) -> Vec<egui::Event> {
    let modifiers = egui::Modifiers {
        command,
        ctrl: command,
        shift,
        ..Default::default()
    };
    [true, false]
        .into_iter()
        .map(|pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
        .collect()
}

/// The name of the place that gets the edit keys (Delete, Ctrl+C, Ctrl+V):
/// a text field, the window "Notes", the browser list (Up, Down, Enter, Space), the clip editor,
/// the device panel, or the view.
pub(super) fn key_owner(
    text: bool,
    notes: bool,
    browser: bool,
    editor: bool,
    device: bool,
    view: View,
) -> &'static str {
    if text {
        "text field"
    } else if notes {
        "notes"
    } else if browser {
        "browser"
    } else if editor {
        "clip editor"
    } else if device {
        "device"
    } else {
        view_name(view)
    }
}

/// An edit key that acts on the selection or the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EditKey {
    Copy,
    Cut,
    Paste,
    Duplicate,
    Delete,
}

/// Give the edit key of a key press, or `None`. `command` tells if Ctrl (Cmd) is held.
pub(super) fn edit_key(key: Key, command: bool) -> Option<EditKey> {
    match (key, command) {
        (Key::C, true) => Some(EditKey::Copy),
        (Key::X, true) => Some(EditKey::Cut),
        (Key::V, true) => Some(EditKey::Paste),
        (Key::D, true) => Some(EditKey::Duplicate),
        (Key::Delete | Key::Backspace, false) => Some(EditKey::Delete),
        _ => None,
    }
}

/// Give the status bar text for an edit key that did nothing. `clipboard`
/// tells if something is copied. `None`: no text (a paste with a full
/// clipboard that did nothing has no known reason).
pub(super) fn idle_key_text(key: EditKey, clipboard: bool) -> Option<&'static str> {
    match key {
        EditKey::Paste if clipboard => None,
        EditKey::Paste => Some("Ctrl+V: nothing to paste. Copy a clip, a slot or a device first."),
        EditKey::Copy => {
            Some("Ctrl+C: nothing is selected. Select a clip, a slot or a device first.")
        }
        EditKey::Cut => {
            Some("Ctrl+X: nothing is selected. Select a clip, a slot or a device first.")
        }
        EditKey::Duplicate => Some("Ctrl+D: select a clip, a slot or a device first."),
        EditKey::Delete => Some("Delete: select a clip, a slot or a device first."),
    }
}

/// Give the names of the keys that were pressed in this frame without a
/// modifier and that have a key mapping, or all such keys while a key
/// mapping waits. The keys are taken out of the input: the shortcuts and the
/// piano do not get them. Esc is never mapped: it stops the wait.
pub(super) fn mapped_keys(ctx: &egui::Context, controller: &Controller) -> Vec<String> {
    let waiting = controller.key_learn_waiting().is_some();
    let pressed: Vec<Key> = ctx.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.is_none() && *key != Key::Escape => Some(*key),
                _ => None,
            })
            .collect()
    });
    let mut keys = Vec::new();
    for key in pressed {
        let name = key.name();
        let mapped = controller.key_mappings().iter().any(|(k, _)| k == name);
        if waiting || mapped {
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
            keys.push(name.to_owned());
        }
    }
    keys
}
