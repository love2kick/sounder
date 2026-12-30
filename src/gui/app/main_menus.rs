//! The menus "Edit", "View" and "Help" of the transport bar.

use eframe::egui::{self, Key, Ui};

use super::edit_keys::key_events;
use crate::gui::actions::{Action, TrackAction, WindowAction};
use crate::gui::again;
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, Shortcut, menu_button};
use crate::gui::ui_driver::person_only;
use crate::gui::updates::NO_REQUESTS;

/// Show the Edit menu. Give the key presses of the chosen item: the place
/// that has the edit keys (see the status bar) handles them in the next frame.
/// `last` is the command that "Again" repeats.
pub(super) fn edit_menu(
    ui: &mut Ui,
    last: Option<&again::Repeat>,
    actions: &mut Vec<Action>,
) -> Vec<egui::Event> {
    const ITEMS: [(&str, KeyCommand, Key, bool); 7] = [
        ("Undo", KeyCommand::Global(Shortcut::Undo), Key::Z, false),
        ("Redo", KeyCommand::Global(Shortcut::Redo), Key::Z, true),
        ("Copy", KeyCommand::Copy, Key::C, false),
        ("Paste", KeyCommand::Paste, Key::V, false),
        ("Duplicate", KeyCommand::Duplicate, Key::D, false),
        ("Select all", KeyCommand::SelectAll, Key::A, false),
        ("Delete", KeyCommand::Delete, Key::Delete, false),
    ];
    let mut events = Vec::new();
    ui.menu_button("Edit", |ui| {
        for (name, command, key, shift) in ITEMS {
            if ui.add(menu_button(name, command)).clicked() {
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
            Shortcut::Again,
            false,
            "Do the last command again, for the clip, the track or the device that you select",
        ),
        (
            "Again on the next".to_owned(),
            Shortcut::AgainNext,
            true,
            "Select the next clip or track, and do the last command there",
        ),
    ];
    for (text, shortcut, next, hint) in items {
        let button = menu_button(text, shortcut);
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
        let full = menu_button("Full screen", Shortcut::FullScreen).selected(fullscreen);
        if ui.add(full).clicked() {
            chosen = Some(Shortcut::FullScreen);
        }
        let detail = menu_button("Detail area", Shortcut::DetailArea).selected(detail_shown);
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
        for (label, shortcut) in [
            ("Larger interface", Shortcut::InterfaceLarger),
            (
                "Smaller interface",
                Shortcut::InterfaceSmaller,
            ),
            (
                "Interface size 100 %",
                Shortcut::InterfaceReset,
            ),
        ] {
            if ui
                .add(menu_button(label, shortcut))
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

/// What the user chose in the Help menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HelpChoice {
    /// Open the window of a shortcut: the cheat sheet or the Help window.
    Window(Shortcut),
    /// Show the window "What's new".
    WhatsNew,
    /// Ask GitHub for a new version.
    CheckVersion,
}

/// Show the Help menu, and give the chosen item. `online` tells if this run can ask for a new
/// version.
pub(super) fn help_menu(ui: &mut Ui, online: bool) -> Option<HelpChoice> {
    let mut chosen = None;
    ui.menu_button("Help", |ui| {
        let sheet = menu_button("Keyboard shortcuts", Shortcut::Sheet);
        if ui
            .add(sheet)
            .hint("All keys and mouse gestures on one page. It can stay open while you work")
            .clicked()
        {
            chosen = Some(HelpChoice::Window(Shortcut::Sheet));
        }
        if ui
            .add(menu_button("Help window", Shortcut::Help))
            .hint("The keys with their long texts, and the console commands")
            .clicked()
        {
            chosen = Some(HelpChoice::Window(Shortcut::Help));
        }
        let guide = user_guide_page();
        if ui
            .button("User guide")
            .hint(format!("Open {guide} in the browser of the system"))
            .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(guide));
            ui.close();
        }
        ui.separator();
        if ui.button("What's new").clicked() {
            chosen = Some(HelpChoice::WhatsNew);
        }
        person_only(ui, |ui| {
            if ui
                .add_enabled(online, egui::Button::new("Check for a new version"))
                .why(NO_REQUESTS)
                .hint("Ask GitHub now. The answer shows in the Help window")
                .clicked()
            {
                chosen = Some(HelpChoice::CheckVersion);
            }
        });
        if chosen.is_some() {
            ui.close();
        }
    })
    .response
    .hint("The keyboard shortcuts, the user guide and the check for a new version");
    chosen
}

/// Give the page of the user guide of this version.
fn user_guide_page() -> String {
    let version = env!("CARGO_PKG_VERSION");
    format!("https://github.com/love2kick/sounder/blob/v{version}/docs/user-guide.md")
}
