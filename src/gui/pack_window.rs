//! The window "Packed project": what goes into the one file, before the person chooses its
//! place, and the progress of a pack or an open.

use eframe::egui::{self, RichText, ScrollArea, Ui, vec2};

use super::info::Hint;
use super::theme::Palette;
use super::work::Work;
use crate::project_io::{PackFacts, PackSource, size_text};

/// The title of the window.
pub const TITLE: &str = "Packed project";

/// The size of the facts in points: they never move the buttons.
const FACTS: egui::Vec2 = vec2(480.0, 190.0);

/// What a person asks for in the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackClick {
    /// Choose the file. `skip_missing` tells that the person saw the list of the missing files.
    Choose {
        /// Pack the project without the missing files.
        skip_missing: bool,
    },
    /// Stop the running work.
    Cancel,
}

/// The state of the window.
#[derive(Debug, Default)]
pub struct PackUi {
    /// Tells if the window is open. It also shows while the work runs.
    pub open: bool,
    facts: Option<Work<PackFacts>>,
}

impl PackUi {
    /// Open the window and look for the files of `source`.
    pub fn show_now(&mut self, ctx: &egui::Context, source: PackSource) {
        self.open = true;
        self.facts = Some(Work::start(ctx, move || source.facts()));
    }

    /// Show the window. `progress` is the part of the running work that is done, or `None`.
    pub fn show(&mut self, ctx: &egui::Context, progress: Option<f32>) -> Option<PackClick> {
        if progress.is_some() {
            // The end of the work closes the window.
            self.open = false;
        } else if !self.open {
            self.facts = None;
            return None;
        }
        if let Some(facts) = &mut self.facts
            && facts.poll()
        {
            self.open = false;
        }
        let mut open = true;
        let mut click = None;
        let window = egui::Window::new(TITLE).collapsible(false).resizable(false);
        let window = match progress {
            Some(_) => window,
            None => window.open(&mut open),
        };
        window.show(ctx, |ui| match progress {
            Some(progress) => click = progress_row(ui, progress),
            None => click = self.content(ui),
        });
        let chosen = matches!(click, Some(PackClick::Choose { .. }));
        self.open &= open && !chosen;
        click
    }

    /// Show the facts and the button that asks for the file.
    fn content(&mut self, ui: &mut Ui) -> Option<PackClick> {
        ui.label("One ZIP file with the project and all its audio files.");
        ui.label("Send it to another person, or keep it.");
        ui.separator();
        let facts = self.facts.as_ref().and_then(Work::result);
        let layout = egui::Layout::top_down(egui::Align::Min);
        ui.allocate_ui_with_layout(FACTS, layout, |ui| {
            ui.set_min_size(FACTS);
            match facts {
                Some(facts) => {
                    ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| facts_text(ui, facts));
                }
                None => {
                    ui.label("Sounder looks for the audio files…");
                }
            }
        });
        ui.separator();
        let skip_missing = facts.is_some_and(|facts| !facts.missing.is_empty());
        let text = if skip_missing {
            "Pack without the missing files…"
        } else {
            "Choose the file…"
        };
        let mut click = None;
        ui.horizontal(|ui| {
            let button = ui
                .add_enabled(facts.is_some(), egui::Button::new(text))
                .hint("Choose the name and the folder of the packed project.")
                .why("Sounder looks for the audio files first.");
            if button.clicked() {
                click = Some(PackClick::Choose { skip_missing });
            }
            if ui.button("Close").clicked() {
                self.open = false;
            }
        });
        click
    }
}

/// Show what goes into the file, what is missing and what the other person needs.
fn facts_text(ui: &mut Ui, facts: &PackFacts) {
    let (files, size) = (facts.files, size_text(facts.bytes));
    ui.label(format!("Audio files: {files} ({size})"));
    let error = Palette::of_ui(ui).error;
    if !facts.missing.is_empty() {
        let count = facts.missing.len();
        ui.colored_label(
            error,
            format!("Missing audio files: {count}. Their clips are silent in the packed project."),
        );
        for file in &facts.missing {
            ui.label(RichText::new(file.display().to_string()).monospace());
        }
    }
    if !facts.plugins.is_empty() {
        ui.add_space(4.0);
        ui.label("The other computer needs these plugins. They are not in the file:");
        for plugin in &facts.plugins {
            ui.label(RichText::new(plugin).monospace());
        }
    }
    if !facts.plugins_with_paths.is_empty() {
        ui.add_space(4.0);
        let plugins = facts.plugins_with_paths.join(", ");
        ui.colored_label(
            error,
            format!(
                "The settings of these plugins have a path of this computer, which can show \
                 your user name. Sounder cannot change them: {plugins}"
            ),
        );
    }
}

/// Show the progress of the running work with its "Cancel" button.
fn progress_row(ui: &mut Ui, progress: f32) -> Option<PackClick> {
    let mut click = None;
    ui.horizontal(|ui| {
        ui.spinner();
        ui.add(
            egui::ProgressBar::new(progress)
                .show_percentage()
                .desired_width(280.0),
        );
        if ui
            .button("Cancel")
            .hint("Stop the work. The unfinished files are removed.")
            .clicked()
        {
            click = Some(PackClick::Cancel);
        }
    });
    click
}
