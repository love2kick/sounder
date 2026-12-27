//! The windows of the application that have no module of their own.

use eframe::egui::{self, Key};
use sounder_engine::TrackId;

use super::SounderApp;
use super::edit_keys::text_field_focused;
use super::startup::window_size_from_env;
use super::tabs_view::View;
use crate::controller::{
    ArrangeError, ArrangePlace, ClipRef, Controller, GridPart, Notice, NoticeKind,
};
use crate::gui::actions::Action;
use crate::gui::file::FileRequest;
use crate::gui::info::Hint;
use crate::gui::{again, browser, commands, monitor, notes, palette, window_state};
use crate::settings::DetailTab;

/// The "What's new" text: the first line names the version, each other line is one change.
pub(in crate::gui) const WHATS_NEW: &str = include_str!("../whats_new.txt");

/// The lines of the "What's new" window before "More…".
pub(in crate::gui) const WHATS_NEW_SHORT: usize = 5;

/// The object of the rename window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RenameTarget {
    Track(TrackId),
    Scene(usize),
    Clip(ClipRef),
    /// The name of a new user preset of a plugin.
    Preset(sounder_plugin::Owner),
    /// The name of a new track preset.
    TrackPreset(TrackId),
}

/// The question of "Make song".
pub(in crate::gui) struct MakeSong {
    /// The chosen place.
    pub(in crate::gui) place: ArrangePlace,
    /// Why the copy before a "Replace" cannot be written: the window then asks again.
    pub(super) no_copy: Option<String>,
}

impl SounderApp {
    /// Give the open flag of the floating window with the title `title`.
    fn window_flag(&mut self, title: &str) -> Option<&mut bool> {
        match title {
            "Help" => Some(&mut self.help.open),
            "Messages" => Some(&mut self.show_log),
            "Settings" => Some(&mut self.settings.open),
            "Undo history" => Some(&mut self.show_history),
            notes::TITLE => Some(&mut self.notes.open),
            monitor::TITLE => Some(&mut self.monitor.open),
            "Mappings" => Some(&mut self.show_mappings),
            "MIDI" => Some(&mut self.show_midi),
            _ => None,
        }
    }

    /// Close the floating window with the focus on Escape. The focus is on
    /// the window that opened last, or that got the last click. A click
    /// outside the floating windows takes the focus away from them.
    pub(super) fn escape_closes_window(&mut self, ctx: &egui::Context) {
        let open: Vec<&'static str> = FLOATING_WINDOWS
            .into_iter()
            .filter(|title| self.window_flag(title).is_some_and(|open| *open))
            .collect();
        if let Some(new) = open.iter().find(|title| !self.open_windows.contains(title)) {
            self.window_focus = Some(new);
        }
        let press = ctx.input(|i| {
            i.pointer
                .primary_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        // "Undo" in a message is an answer to the window: its keys must not go to a view.
        let toast = egui::Id::unique("toast");
        if let Some(position) = press
            && let layer = ctx.layer_id_at(position)
            && layer.is_none_or(|l| l.id != toast)
        {
            self.window_focus = open
                .iter()
                .copied()
                .find(|title| layer.is_some_and(|l| l.id == window_id(title)));
        }
        self.window_focus = self.window_focus.filter(|title| open.contains(title));
        if let Some(title) = self.window_focus
            && !text_field_focused(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
            && let Some(flag) = self.window_flag(title)
        {
            *flag = false;
            self.window_focus = None;
        }
        self.open_windows = FLOATING_WINDOWS
            .into_iter()
            .filter(|title| self.window_flag(title).is_some_and(|open| *open))
            .collect();
    }

    /// Show the browser in its own window. Closing the window puts the
    /// browser back at the left of the main window.
    pub(super) fn browser_window(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let saved = self.settings.saved().browser_window_state;
        let enabled = window_size_from_env().is_none();
        let watch = self
            .browser_watch
            .get_or_insert_with(|| window_state::WindowWatch::new(enabled, saved, false));
        // The builder stays the same while the window is open: another
        // builder would resize the window.
        let builder = window_state::builder("Sounder browser");
        let builder = match watch.opened() {
            Some(state) => window_state::restore(builder, &state, window_state::BROWSER_SIZE),
            None => builder.with_inner_size(window_state::BROWSER_SIZE),
        };
        let settings = self.settings.saved();
        let (track, channel) = (self.selected_track, self.devices.channel());
        let browser = &mut self.browser;
        let mut save = None;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("sounder browser window"),
            builder,
            |ui, _| {
                // The window has its own keys: the list always has them there.
                browser.set_keys(true);
                egui::CentralPanel::default().show(ui, |ui| {
                    browser::show(
                        ui, controller, browser, settings, track, channel, true, actions,
                    );
                });
                save = watch.update(ui.ctx());
                if ui.input(|i| i.viewport().close_requested()) {
                    save = save.or_else(|| watch.take_unsaved());
                    actions.push(Action::BrowserWindow(false));
                }
            },
        );
        if let Some(state) = save {
            self.update_settings(move |s| s.browser_window_state = Some(state));
        }
    }

    /// Show the window that renames a track or a scene. Enter or OK applies the name.
    pub(super) fn rename_window(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some((target, name)) = &mut self.rename else {
            return;
        };
        let mut done = false;
        let mut apply = false;
        egui::Modal::new(egui::Id::unique("rename")).show(ctx, |ui| {
            ui.heading(match target {
                RenameTarget::Track(track) => format!("Rename track {track}"),
                RenameTarget::Scene(scene) => format!("Rename scene {}", *scene + 1),
                RenameTarget::Clip(_) => "Rename clip".to_owned(),
                RenameTarget::Preset(_) => "Save preset".to_owned(),
                RenameTarget::TrackPreset(track) => format!("Save track {track} as a preset"),
            });
            let field = ui.text_edit_singleline(name);
            if matches!(target, RenameTarget::Preset(_)) {
                ui.horizontal(|ui| {
                    ui.label("Tags");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.preset_tags)
                            .hint_text("bass, warm"),
                    )
                    .hint("Words for the browser, separated by commas. The first tag is the category.");
                });
            } else {
                field.request_focus();
            }
            let enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if let RenameTarget::Scene(scene) = *target {
                ui.horizontal(|ui| {
                    for line in sounder_model::LINE_NAMES {
                        let hint = "Take this name. A name that another line has gets a number.";
                        if ui.small_button(line).hint(hint).clicked() {
                            actions.push(Action::NameScene(scene, line.to_owned()));
                            done = true;
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                apply = ui.button("OK").clicked() || enter;
                done |= ui.button("Cancel").clicked()
                    || ui.input(|input| input.key_pressed(Key::Escape));
            });
        });
        if apply {
            actions.push(match *target {
                RenameTarget::Track(track) => Action::RenameTrack(track, name.clone()),
                RenameTarget::Scene(scene) => Action::RenameScene(scene, name.clone()),
                RenameTarget::Clip(clip) => Action::RenameClip(clip, name.clone()),
                RenameTarget::TrackPreset(track) => Action::SaveTrackPreset(track, name.clone()),
                RenameTarget::Preset(owner) => Action::SavePreset(
                    owner,
                    name.clone(),
                    self.preset_tags
                        .split(',')
                        .map(|tag| tag.trim().to_lowercase())
                        .filter(|tag| !tag.is_empty())
                        .collect(),
                ),
            });
        }
        if apply || done {
            self.rename = None;
        }
    }

    /// Copy a part of the grid into the arrangement, show the Arrangement view
    /// with the new clips selected, and tell what was made.
    pub(super) fn copy_grid_part(
        &mut self,
        controller: &mut Controller,
        part: &GridPart,
        place: ArrangePlace,
    ) {
        let had_song = controller.arrangement_content().is_some();
        match controller.copy_to_arrangement(part, place) {
            Ok(arranged) => {
                // A new result ends the message of the last Replace.
                self.toast = None;
                self.activate_tab(controller, View::Arrangement.tab());
                self.arrangement.clear_selection();
                self.arrangement.select_pasted(&arranged.clips);
                if arranged.lines > 0 {
                    self.arrangement
                        .show_range_soon(arranged.start, arranged.end);
                }
                let mut text = arranged.text;
                if arranged.copy.is_some() {
                    text += " The arrangement from before is in File → Versions….";
                }
                self.show_done(controller, text);
                // The message of a Replace stays longer than all others.
                let replaces = matches!(place, ArrangePlace::Replace | ArrangePlace::ReplaceNoCopy);
                if let Some(toast) = self.toast.as_mut().filter(|_| replaces && had_song) {
                    toast.hold = true;
                }
            }
            Err(ArrangeError::NoCopy(text)) => {
                self.make_song = Some(MakeSong {
                    place,
                    no_copy: Some(text),
                });
            }
            Err(ArrangeError::Other(text)) => self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            }),
        }
    }

    /// Show the question of "Make song" for a song with an arrangement: at the
    /// end, or in place of the arrangement. Enter or OK does it. A "Replace" without its
    /// copy needs a second click: Enter does not do it.
    pub(super) fn make_song_window(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let Some(question) = &mut self.make_song else {
            return;
        };
        let Some(content) = controller.arrangement_content() else {
            self.make_song = None;
            return;
        };
        let bar = controller.tick_bar(controller.song_end());
        let (mut ok, mut done) = (false, false);
        egui::Modal::new(egui::Id::unique("make song")).show(ctx, |ui| {
            ui.set_max_width(640.0);
            let (enter, escape) =
                ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            if let Some(error) = &question.no_copy {
                ui.heading("Replace without a copy?");
                ui.label(format!(
                    "Nothing changed. Sounder cannot keep a copy of the project. {error}."
                ));
                ui.label(format!(
                    "Replace removes {content}. Then only Undo brings it back, until you \
                     close the project."
                ));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Replace without a copy").clicked() {
                        question.place = ArrangePlace::ReplaceNoCopy;
                        ok = true;
                    }
                    done = ui.button("Cancel").clicked() || escape;
                });
                return;
            }
            let place = &mut question.place;
            ui.heading("Make the song from the lines");
            ui.label("The lines go into the arrangement one after the other, each with its repeats and a locator.");
            ui.add_space(6.0);
            ui.radio_value(place, ArrangePlace::End, format!("At the end, from bar {bar}"))
                .hint("The arrangement stays. The lines come after it.");
            ui.radio_value(place, ArrangePlace::Replace, "Replace the arrangement")
                .hint("The lines start at bar 1. The clips in the Session stay.");
            // The text always has its place: a choice moves no control.
            let text = format!(
                "Replace removes {content}. Undo or File → Versions… brings it back."
            );
            if *place == ArrangePlace::Replace {
                ui.label(text);
            } else {
                ui.weak(text);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ok = ui.button("Make song").clicked() || enter;
                done = ui.button("Cancel").clicked() || escape;
            });
        });
        if ok {
            actions.push(Action::ToArrangement(GridPart::AllLines, question.place));
        }
        if ok || done {
            self.make_song = None;
        }
    }

    /// Show the Help window. A click on a key runs its shortcut.
    pub(super) fn help_window(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
        file_request: &mut Option<FileRequest>,
    ) {
        if let Some(shortcut) = self.help.show(ctx) {
            self.shortcut(ctx, shortcut, controller, actions, file_request);
        }
    }

    /// Show the "What's new" window. Closing it keeps its title in the settings.
    pub(super) fn whats_new_window(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.help.whats_new) {
            self.show_whats_new = true;
            self.whats_new_all = true;
        }
        if self.settings.saved().whats_new_seen.is_empty() {
            let title = whats_new_title().to_owned();
            self.update_settings(move |s| s.whats_new_seen = title.clone());
        }
        if !self.show_whats_new {
            return;
        }
        let all = self.whats_new_all;
        let mut more = false;
        let mut open = true;
        let mut ok = ctx.input(|i| i.key_pressed(Key::Escape));
        // The window fits in the main window: the list scrolls, the OK button stays.
        let height = (ctx.content_rect().height() - 80.0).max(160.0);
        egui::Window::new("What's new")
            .open(&mut open)
            .collapsible(false)
            .default_width(520.0)
            .max_height(height)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.heading(whats_new_title());
                egui::ScrollArea::vertical()
                    .max_height(height - 90.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let lines = WHATS_NEW.lines().skip(1).filter(|l| !l.trim().is_empty());
                        let count = if all { usize::MAX } else { WHATS_NEW_SHORT };
                        for line in lines.take(count) {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("•");
                                ui.label(line);
                            });
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ok |= ui.button("OK").clicked();
                    if !all {
                        more = ui
                            .button("More…")
                            .hint("Show all changes. Help (F1) → \"What's new\" shows them later.")
                            .clicked();
                    }
                });
            });
        self.whats_new_all |= more;
        if !open || ok {
            self.show_whats_new = false;
            self.whats_new_all = false;
            let title = whats_new_title().to_owned();
            if self.settings.saved().whats_new_seen != title {
                self.update_settings(move |s| s.whats_new_seen = title.clone());
            }
        }
    }

    /// Show the command palette and run the command that the user chose.
    pub(super) fn palette(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        actions: &mut Vec<Action>,
        file_request: &mut Option<FileRequest>,
    ) {
        let list = if self.palette.is_open() {
            let selection = commands::Selection {
                clip: self.editor.clip(),
                timeline_clip: self.arrangement.selected_clip(),
                track: self.selected_track,
                device: self.devices.selected_device(),
            };
            let mut list = commands::all(controller, selection);
            self.again.show_in(&mut list);
            list
        } else {
            Vec::new()
        };
        match self.palette.show(ctx, &list) {
            Some(palette::Choice::Run(commands::Run::Shortcut(shortcut))) => {
                self.shortcut(ctx, shortcut, controller, actions, file_request);
            }
            Some(palette::Choice::Run(commands::Run::Action(action))) => actions.push(action),
            Some(palette::Choice::Run(commands::Run::Editor(command))) => {
                self.editor.run(command);
                self.show_detail(DetailTab::Clip);
            }
            Some(palette::Choice::Console(line)) => {
                let edit = controller.last_edit();
                let result = crate::console_app::run_window_line(controller, &line);
                if result.is_ok() && controller.last_edit() != edit {
                    let label = controller.undo_label().unwrap_or_default();
                    if let Some(repeat) = again::repeat_of_line(&line, label) {
                        self.again.keep(repeat);
                    }
                }
                match result {
                    Ok(answer) if !answer.trim().is_empty() => {
                        self.console_answer = Some((line, answer));
                    }
                    Ok(_) => self.add_notice(Notice {
                        kind: NoticeKind::Info,
                        text: format!("Console: {line}"),
                    }),
                    Err(text) => self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    }),
                }
            }
            Some(palette::Choice::Run(commands::Run::Console(_))) | None => {}
        }
    }

    /// Show the printed answer of the last console line of the palette.
    pub(super) fn console_window(&mut self, ctx: &egui::Context) {
        let Some((line, answer)) = &self.console_answer else {
            return;
        };
        let mut open = true;
        egui::Window::new(format!("> {line}"))
            .id(egui::Id::unique("console answer"))
            .open(&mut open)
            .default_size([560.0, 320.0])
            .show(ctx, |ui| {
                egui::ScrollArea::both().show(ui, |ui| {
                    ui.label(egui::RichText::new(answer).monospace());
                });
            });
        if !open {
            self.console_answer = None;
        }
    }

    /// Show the "Messages" window while it is open.
    pub(super) fn log_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_log;
        self.log.window(ctx, &mut open);
        self.show_log = open;
    }
}

/// The titles of the floating windows that Escape closes.
const FLOATING_WINDOWS: [&str; 8] = [
    "Help",
    "Messages",
    "Settings",
    "Undo history",
    notes::TITLE,
    monitor::TITLE,
    "Mappings",
    "MIDI",
];

/// Give the ID of the area of the floating window `title`, as `egui::Window` makes it.
pub(in crate::gui) fn window_id(title: &str) -> egui::Id {
    egui::Id::unique(Some(title))
}

/// Give the first line of the "What's new" text: its title and version.
pub(in crate::gui) fn whats_new_title() -> &'static str {
    WHATS_NEW.lines().next().unwrap_or_default().trim()
}
