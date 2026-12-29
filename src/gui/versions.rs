//! The window "Versions": all versions of this project or of all projects, with their time,
//! reason and size. A version opens as a copy.
//!
//! The window gives requests ([`VersionsClick`]). Worker threads read the files, so the window
//! never waits for the disk.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{self, Align2, ComboBox, Label, Rect, RichText, Ui, pos2, vec2};
use sounder_ui::cell::value_text;

use super::chooser::{ROW, list, row_base};
use super::info::Hint;
use super::mixer::cut_text;
use super::text::label_font;
use super::theme::Palette;
use super::ui_driver::person_only;
use crate::controller::Controller;
use crate::project_io::archive::{Listing, Source, Version, VersionCheck, check_version};
use crate::project_io::local_time_text;
use crate::settings::ARCHIVE_LIMITS;

/// The title of the window.
pub const TITLE: &str = "Versions";

/// The height of the list in points.
const LIST_HEIGHT: f32 = 300.0;

/// The height of the facts about the selected version in points: they never move the controls.
const FACTS_HEIGHT: f32 = 84.0;

/// The columns: the title, the width as a part of the row, and if the text is a value (at the
/// right edge, in the monospace font).
const COLUMNS: [(&str, f32, bool); 7] = [
    ("Time", 0.17, false),
    ("Reason", 0.22, false),
    ("Name", 0.19, false),
    ("Project", 0.18, false),
    ("Size", 0.09, true),
    ("Tracks", 0.07, true),
    ("BPM", 0.08, true),
];

/// What a person asks for in the window.
#[derive(Debug, Clone, PartialEq)]
pub enum VersionsClick {
    /// Open a version as a copy.
    Open(Version),
    /// Write a version of the project now, with this name.
    Keep(String),
    /// Give a version a name, or take its name away with an empty text.
    Rename(PathBuf, String),
    /// Delete a version.
    Delete(PathBuf),
    /// Delete all versions of all projects.
    Empty,
    /// Set the size limit of the archive in megabytes.
    Limit(u32),
    /// Open the folder of the archive.
    ShowFolder,
}

/// A delete that waits for its answer.
#[derive(Debug)]
enum Question {
    Delete(PathBuf, String),
    Empty,
}

/// The result of a worker thread, or the way to it.
#[derive(Debug)]
enum Work<T> {
    Runs(Receiver<T>),
    Done(T),
}

impl<T: Send + 'static> Work<T> {
    fn start(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // The window can be closed.
            let _ = sender.send(work());
            ctx.request_repaint();
        });
        Self::Runs(receiver)
    }

    /// Take the result when it is there. Tells if the work stopped without a result.
    fn poll(&mut self) -> bool {
        let Self::Runs(receiver) = self else {
            return false;
        };
        match receiver.try_recv() {
            Ok(result) => {
                *self = Self::Done(result);
                false
            }
            Err(error) => error == TryRecvError::Disconnected,
        }
    }

    fn result(&self) -> Option<&T> {
        match self {
            Self::Runs(_) => None,
            Self::Done(result) => Some(result),
        }
    }
}

/// The selected version with the facts of a full read.
#[derive(Debug)]
struct Selected {
    version: Version,
    check: Work<Result<VersionCheck, String>>,
    /// The name in the text field.
    name: String,
}

/// The state of the window.
#[derive(Debug, Default)]
pub struct VersionsUi {
    /// Tells if the window is open.
    pub open: bool,
    /// Tells if the list has the versions of all projects.
    all: bool,
    listing: Listing,
    /// The list that a worker reads now.
    reads: Option<Work<Listing>>,
    /// Tells that the list is old.
    stale: bool,
    /// Tells that the archive worked at the last frame: a new list is due at its end.
    was_busy: bool,
    selected: Option<Selected>,
    /// The name of a new version.
    new_name: String,
    question: Option<Question>,
}

impl VersionsUi {
    /// Open the window. With `all`, it shows the versions of all projects.
    pub fn show_now(&mut self, all: bool) {
        *self = Self {
            open: true,
            all,
            stale: true,
            ..Self::default()
        };
    }

    /// Show the window. `limit` is the size limit in megabytes. Give the request of a click.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        limit: u32,
    ) -> Option<VersionsClick> {
        if !self.open {
            return None;
        }
        self.read(ctx, controller);
        let mut open = true;
        let mut click = None;
        egui::Window::new(TITLE)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(860.0)
            .show(ctx, |ui| {
                ui.set_width(ui.available_width().min(860.0));
                self.top_row(ui, &mut click);
                self.table(ui, controller);
                ui.separator();
                self.facts(ui, &mut click);
                ui.separator();
                self.bottom_row(ui, limit, &mut click);
            });
        self.question(ctx, &mut click);
        self.open &= open && !matches!(click, Some(VersionsClick::Open(_)));
        click
    }

    /// Read the list again when it is old, and take the results of the workers.
    fn read(&mut self, ctx: &egui::Context, controller: &Controller) {
        let busy = controller.is_archive_busy();
        self.stale |= self.was_busy && !busy;
        self.was_busy = busy;
        if self.stale && !busy && self.reads.is_none() {
            self.stale = false;
            self.reads = Some(Work::start(ctx, controller.version_lister(self.all, true)));
        }
        let stopped = self.reads.as_mut().is_some_and(Work::poll);
        if let Some(Work::Done(listing)) = self.reads.take_if(|w| stopped || w.result().is_some()) {
            self.listing = listing;
            // The selected version can have another name now, or be gone.
            let path = self.selected.as_ref().map(|s| s.version.path.clone());
            let version = self
                .listing
                .versions
                .iter()
                .find(|v| Some(&v.path) == path.as_ref());
            match (version, &mut self.selected) {
                (Some(version), Some(selected)) => selected.version = version.clone(),
                _ => self.selected = None,
            }
        }
        if let Some(selected) = &mut self.selected
            && selected.check.poll()
        {
            selected.check = Work::Done(Err("The version cannot be read.".to_owned()));
        }
    }

    /// Show the choice of the projects and the field for a new version.
    fn top_row(&mut self, ui: &mut Ui, click: &mut Option<VersionsClick>) {
        person_only(ui, |ui| {
            ui.horizontal(|ui| {
                let all = self.all;
                ui.selectable_value(&mut self.all, false, "This project")
                    .hint("Show the versions of the open project, also of its other files.");
                ui.selectable_value(&mut self.all, true, "All projects")
                    .hint("Show the versions of all projects in the archive.");
                self.stale |= all != self.all;
                ui.add_space(24.0);
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut self.new_name).desired_width(200.0))
                    .hint("The name of a new version, for example: before the mix.");
                let name = self.new_name.trim();
                let keep = ui
                    .add_enabled(!name.is_empty(), egui::Button::new("Keep a version now"))
                    .hint(
                        "Write a version of the project with this name. It stays until you \
                         delete it.",
                    )
                    .why("Type a name for the version first.");
                if keep.clicked() {
                    *click = Some(VersionsClick::Keep(name.to_owned()));
                    self.new_name.clear();
                    self.stale = true;
                }
            });
        });
    }

    /// Show the titles of the columns and the list.
    fn table(&mut self, ui: &mut Ui, controller: &Controller) {
        let (head, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::hover());
        let look = (label_font(ui.style()), ui.visuals().text_color());
        for (cell, (title, _, value)) in cells(head).zip(COLUMNS) {
            cut_text(ui, cell, title, look.clone(), align(value));
        }
        let (place, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), LIST_HEIGHT),
            egui::Sense::hover(),
        );
        if self.listing.versions.is_empty() {
            let text = if self.reads.is_some() {
                "Sounder reads the versions…"
            } else {
                "No versions yet. Sounder writes them at a save, at a close and while you work."
            };
            ui.put(place, Label::new(text));
            return;
        }
        let mut clicked = None;
        let versions = &self.listing.versions;
        let current = self.selected.as_ref().map(|s| s.version.path.as_path());
        list(ui, place, "versions", versions.len(), None, |ui, index| {
            let version = &versions[index];
            if version_row(ui, version, current == Some(version.path.as_path())) {
                clicked = Some(version.clone());
            }
        });
        if let Some(version) = clicked {
            let folder = controller.project_path().and_then(Path::parent);
            let (path, folder) = (version.path.clone(), folder.map(Path::to_owned));
            let work = move || check_version(&path, folder.as_deref());
            self.selected = Some(Selected {
                name: version.name().to_owned(),
                version,
                check: Work::start(ui.ctx(), work),
            });
        }
    }

    /// Show the facts about the selected version and its buttons.
    fn facts(&mut self, ui: &mut Ui, click: &mut Option<VersionsClick>) {
        let area = vec2(ui.available_width(), FACTS_HEIGHT);
        let layout = egui::Layout::top_down(egui::Align::Min);
        ui.allocate_ui_with_layout(area, layout, |ui| {
            ui.set_min_size(area);
            let Some(selected) = &self.selected else {
                ui.label("Click a version to see if all its audio files are there.");
                return;
            };
            let path = selected.version.path.display().to_string();
            ui.add(Label::new(RichText::new(&path).monospace()).truncate())
                .hint(path);
            let error = Palette::of_ui(ui).error;
            let (text, more) = check_text(selected.check.result());
            let mut shown = RichText::new(text);
            if !matches!(selected.check.result(), None | Some(Ok(_))) || more.is_some() {
                shown = shown.color(error);
            }
            let shown = ui.add(Label::new(shown).truncate());
            if let Some(more) = more {
                shown.hint(more);
            }
        });
        let all = self.all;
        ui.horizontal(|ui| {
            let good =
                (self.selected.as_ref()).is_some_and(|s| !matches!(s.check.result(), Some(Err(_))));
            let open = |ui: &mut Ui| {
                ui.add_enabled(good, egui::Button::new("Open as copy"))
                    .hint(
                        "Open the version as a project without a file. The project file and \
                         the versions do not change.",
                    )
                    .why("Click a version in the list that Sounder can read.")
                    .clicked()
            };
            // An agent opens only the versions of the open project.
            let opens = if all { person_only(ui, open) } else { open(ui) };
            if opens && let Some(selected) = &self.selected {
                *click = Some(VersionsClick::Open(selected.version.clone()));
            }
            ui.add_space(24.0);
            person_only(ui, |ui| self.change_buttons(ui, click));
        });
    }

    /// Show the name field and "Delete" of the selected version.
    fn change_buttons(&mut self, ui: &mut Ui, click: &mut Option<VersionsClick>) {
        let mut none = String::new();
        let source = self.selected.as_ref().map(|s| s.version.source);
        let in_archive = source == Some(Source::Archive);
        let (name, path) = match &mut self.selected {
            Some(selected) => (&mut selected.name, Some(selected.version.path.clone())),
            None => (&mut none, None),
        };
        let why = "Only a version in the archive can change. Select one in the list.";
        ui.label("Name");
        ui.add_enabled(
            in_archive,
            egui::TextEdit::singleline(name).desired_width(200.0),
        )
        .hint("A version with a name stays until you delete it.")
        .why(why);
        let set = ui
            .add_enabled(in_archive, egui::Button::new("Set the name"))
            .hint("Write the name into the version. An empty name takes it away.")
            .why(why);
        if let Some(path) = path.clone().filter(|_| set.clicked()) {
            *click = Some(VersionsClick::Rename(path, name.trim().to_owned()));
            self.stale = true;
        }
        let delete = ui
            .add_enabled(in_archive, egui::Button::new("Delete…"))
            .hint("Delete this version from the archive. Sounder asks first.")
            .why(why);
        if let Some(path) = path.filter(|_| delete.clicked())
            && let Some(selected) = &self.selected
        {
            let time = local_time_text(selected.version.time);
            self.question = Some(Question::Delete(path, time));
        }
    }

    /// Show the size of the archive, its limit and its folder.
    fn bottom_row(&mut self, ui: &mut Ui, limit: u32, click: &mut Option<VersionsClick>) {
        person_only(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Archive of all projects");
                value_text(ui, &size_text(self.listing.archive_size), 9);
                ui.label("of at most");
                let mut chosen = limit;
                ComboBox::from_id_salt("archive limit")
                    .width(90.0)
                    .selected_text(limit_text(limit))
                    .show_ui(ui, |ui| {
                        for value in ARCHIVE_LIMITS {
                            ui.selectable_value(&mut chosen, value, limit_text(value));
                        }
                    })
                    .response
                    .hint(
                        "The most space for all versions of all projects. Over it, the oldest \
                         versions without a name go away at the next write.",
                    );
                if chosen != limit {
                    *click = Some(VersionsClick::Limit(chosen));
                }
                ui.add_space(24.0);
                if ui
                    .button("Open the folder")
                    .hint("Show the folder of the archive in the file manager.")
                    .clicked()
                {
                    *click = Some(VersionsClick::ShowFolder);
                }
                if ui
                    .button("Empty…")
                    .hint("Delete all versions of all projects. Sounder asks first.")
                    .clicked()
                {
                    self.question = Some(Question::Empty);
                }
            });
        });
    }

    /// Ask before a delete.
    fn question(&mut self, ctx: &egui::Context, click: &mut Option<VersionsClick>) {
        let Some(question) = &self.question else {
            return;
        };
        let (title, text, button) = match question {
            Question::Delete(_, time) => (
                "Delete the version?",
                format!("The version of {time} goes away. You cannot get it back."),
                "Delete the version",
            ),
            Question::Empty => (
                "Empty the archive?",
                "All versions of all projects go away, also those with a name. Your project \
                 files stay. You cannot get the versions back."
                    .to_owned(),
                "Delete all versions",
            ),
        };
        let mut answer = None;
        let shown = egui::Modal::new(egui::Id::unique("versions question")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading(title);
            ui.label(text);
            ui.add_space(8.0);
            person_only(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(button).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
        });
        if answer.is_none() && shown.should_close() {
            answer = Some(false);
        }
        let Some(delete) = answer else {
            return;
        };
        let question = self.question.take();
        if delete {
            self.stale = true;
            *click = question.map(|question| match question {
                Question::Delete(path, _) => VersionsClick::Delete(path),
                Question::Empty => VersionsClick::Empty,
            });
        }
    }
}

/// Give the cells of a row.
fn cells(row: Rect) -> impl Iterator<Item = Rect> {
    const GAP: f32 = 8.0;
    let mut left = row.left() + 4.0;
    let width = row.width() - 8.0;
    COLUMNS.into_iter().map(move |(_, part, _)| {
        let right = left + width * part;
        let cell = Rect::from_min_max(pos2(left, row.top()), pos2(right - GAP, row.bottom()));
        left = right;
        cell
    })
}

fn align(value: bool) -> Align2 {
    if value {
        Align2::RIGHT_CENTER
    } else {
        Align2::LEFT_CENTER
    }
}

/// Show the row of a version. Tells if a click selects it.
fn version_row(ui: &mut Ui, version: &Version, selected: bool) -> bool {
    let facts = version.facts.as_ref();
    let texts = [
        local_time_text(version.time),
        version.reason(),
        version.name().to_owned(),
        version.project(),
        size_text(version.size),
        facts.map_or_else(|| "?".to_owned(), |f| f.tracks.to_string()),
        facts.map_or_else(|| "?".to_owned(), |f| format!("{:.1}", f.tempo)),
    ];
    let (row, response) = row_base(ui, &format!("{}, {}", texts[0], texts[1]), selected);
    let color = if selected {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    for ((cell, text), (_, _, value)) in cells(row).zip(&texts).zip(COLUMNS) {
        let style = if value {
            egui::TextStyle::Monospace
        } else {
            egui::TextStyle::Body
        };
        let look = (style.resolve(ui.style()), color);
        cut_text(ui, cell, text, look, align(value));
    }
    let hint = || {
        let file = facts.and_then(|f| f.file.as_deref());
        file.map_or_else(|| texts.join(", "), |file| file.display().to_string())
    };
    response.hint_with(hint).clicked()
}

/// Give the text about the audio files of a version, and the list of the missing files.
fn check_text(check: Option<&Result<VersionCheck, String>>) -> (String, Option<String>) {
    match check {
        None => ("Sounder reads the version…".to_owned(), None),
        Some(Err(error)) => (error.clone(), None),
        Some(Ok(check)) if check.missing.is_empty() => (
            format!(
                "The version is good. All its audio files are there ({}).",
                check.files
            ),
            None,
        ),
        Some(Ok(check)) => {
            let names: Vec<String> = (check.missing.iter())
                .map(|path| path.display().to_string())
                .collect();
            let text = format!(
                "The version is good, but {} of {} audio files are missing: {}",
                names.len(),
                check.files,
                names.join(", ")
            );
            (text, Some(names.join("\n")))
        }
    }
}

/// Give a size for people, for example "1.4 MB".
fn size_text(bytes: u64) -> String {
    let kilobytes = bytes as f64 / 1_000.0;
    if kilobytes < 999.5 {
        format!("{:.0} KB", kilobytes.ceil())
    } else {
        format!("{:.1} MB", kilobytes / 1_000.0)
    }
}

/// Give the size limit `limit` (in megabytes) for people.
fn limit_text(limit: u32) -> String {
    if limit >= 1_000 {
        format!("{} GB", limit / 1_000)
    } else {
        format!("{limit} MB")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        assert_eq!(size_text(0), "0 KB");
        assert_eq!(size_text(1), "1 KB");
        assert_eq!(size_text(999_600), "1.0 MB");
        assert_eq!(size_text(123_456_789), "123.5 MB");
        let limits = ARCHIVE_LIMITS.map(limit_text);
        assert_eq!(limits[0], "100 MB");
        assert_eq!(limits[ARCHIVE_LIMITS.len() - 1], "5 GB");
    }

    #[test]
    fn a_check_names_the_missing_files() {
        let check = |missing: &[&str]| {
            check_text(Some(&Ok(VersionCheck {
                files: 3,
                missing: missing.iter().map(PathBuf::from).collect(),
            })))
        };
        assert!(check(&[]).0.contains("(3)") && check(&[]).1.is_none());
        let (text, list) = check(&["/a.wav", "/b.wav"]);
        assert!(text.contains("2 of 3") && text.contains("/a.wav, /b.wav"));
        assert_eq!(list.unwrap(), "/a.wav\n/b.wav");
        assert_eq!(check_text(Some(&Err("bad".into()))).0, "bad");
    }
}
