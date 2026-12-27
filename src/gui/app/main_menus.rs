//! The menus "Edit" and "View" of the transport bar.

use eframe::egui::{self, Key, Ui};

use super::edit_keys::key_events;
use crate::gui::actions::{Action, TrackAction, WindowAction};
use crate::gui::again;
use crate::gui::info::Hint;
use crate::gui::shortcuts::Shortcut;

/// Show the Edit menu. Give the key presses of the chosen item: the place
/// that has the edit keys (see the status bar) handles them in the next frame.
/// `last` is the command that "Again" repeats.
pub(super) fn edit_menu(
    ui: &mut Ui,
    last: Option<&again::Repeat>,
    actions: &mut Vec<Action>,
) -> Vec<egui::Event> {
    const ITEMS: [(&str, &str, Key, bool); 7] = [
        ("Undo", "Ctrl+Z", Key::Z, false),
        ("Redo", "Ctrl+Shift+Z", Key::Z, true),
        ("Copy", "Ctrl+C", Key::C, false),
        ("Paste", "Ctrl+V", Key::V, false),
        ("Duplicate", "Ctrl+D", Key::D, false),
        ("Select all", "Ctrl+A", Key::A, false),
        ("Delete", "Delete", Key::Delete, false),
    ];
    let mut events = Vec::new();
    ui.menu_button("Edit", |ui| {
        for (name, keys, key, shift) in ITEMS {
            if ui
                .add(egui::Button::new(name).shortcut_text(keys))
                .clicked()
            {
                events = key_events(key, key != Key::Delete, shift);
                ui.close();
            }
        }
        ui.separator();
        again_items(ui, last, actions);
        ui.separator();
        if ui
            .button("Freeze all MIDI tracks")
            .hint("Render each MIDI track into audio to save CPU, as one undo step")
            .clicked()
        {
            actions.push(TrackAction::FreezeAllMidi.into());
            ui.close();
        }
    })
    .response
    .hint("Undo, copy and paste. They act on the place that has the edit keys (status bar).");
    events
}

/// Show the items of "Again" in the Edit menu: the command that F4 repeats, and the list of
/// all commands that it can repeat.
fn again_items(ui: &mut Ui, last: Option<&again::Repeat>, actions: &mut Vec<Action>) {
    let name = last.map_or("nothing yet", again::Repeat::name);
    let items = [
        (
            format!("Again: {name}"),
            "F4",
            false,
            "Do the last command again, for the clip, the track or the device that you select",
        ),
        (
            "Again on the next".to_owned(),
            "Shift+F4",
            true,
            "Select the next clip or track, and do the last command there",
        ),
    ];
    for (text, keys, next, hint) in items {
        let button = egui::Button::new(text).shortcut_text(keys);
        if ui
            .add_enabled(last.is_some(), button)
            .hint(hint)
            .why(again::NOTHING_YET)
            .clicked()
        {
            actions.push(Action::Window(WindowAction::Again(next)));
            ui.close();
        }
    }
    ui.menu_button("What F4 repeats", |ui| {
        ui.set_width(340.0);
        for (object, commands) in again::REPEATS {
            ui.strong(object);
            ui.label(commands);
        }
        ui.separator();
        ui.label("F4 does not repeat: move, delete, copy, play, and the commands of the views and files.");
    });
}

/// Show the View menu: the full screen and the interface size. Give the
/// shortcut of the chosen item.
pub(super) fn view_menu(
    ui: &mut Ui,
    zoom: f32,
    (fullscreen, detail_shown, light): (bool, bool, bool),
) -> Option<Shortcut> {
    let mut chosen = None;
    ui.menu_button("View", |ui| {
        let full = egui::Button::new("Full screen")
            .shortcut_text("F11")
            .selected(fullscreen);
        if ui.add(full).clicked() {
            chosen = Some(Shortcut::FullScreen);
        }
        let detail = egui::Button::new("Detail area")
            .shortcut_text("Ctrl+Shift+D")
            .selected(detail_shown);
        if ui.add(detail).clicked() {
            chosen = Some(Shortcut::DetailArea);
        }
        let lines = egui::Button::new("Moving lines").selected(light);
        if ui
            .add(lines)
            .hint("The lines of the window move with the music. Settings → Appearance has the modes")
            .clicked()
        {
            chosen = Some(Shortcut::LineLight);
        }
        ui.separator();
        ui.weak(format!("Interface size {:.0} %", zoom * 100.0));
        for (label, keys, shortcut) in [
            ("Larger interface", "Ctrl+Alt+=", Shortcut::InterfaceLarger),
            (
                "Smaller interface",
                "Ctrl+Alt+-",
                Shortcut::InterfaceSmaller,
            ),
            (
                "Interface size 100 %",
                "Ctrl+Alt+0",
                Shortcut::InterfaceReset,
            ),
        ] {
            if ui
                .add(egui::Button::new(label).shortcut_text(keys))
                .clicked()
            {
                chosen = Some(shortcut);
            }
        }
        if chosen.is_some() {
            ui.close();
        }
    })
    .response
    .hint(
        "Full screen, the detail area and the size of the interface. Settings → Appearance has more.",
    );
    chosen
}
