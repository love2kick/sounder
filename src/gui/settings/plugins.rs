//! The tab "Plugins" of the Settings window: the VST3 folders, the CLAP
//! folders, the plugin scan and the files that failed.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Label, RichText, Ui, WidgetInfo};
use sounder_model::PluginFormat;
use sounder_plugin::{PluginFolders, builtin};

use super::{FolderFor, SettingsUi};
use crate::controller::{Controller, FolderLine, Rescan, other_format};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;
use crate::settings::Settings;

/// The width of the check box or the remove button at the left of a folder, in points.
const LEAD: f32 = 26.0;

/// The longest state text of a folder: it sets the width of the last column.
const WIDEST_STATE: &str = "1000 plugins, 100 failed";

/// A change of a folder list that the user asked for.
enum Change {
    /// Turn a standard folder on or off.
    Standard(PathBuf, bool),
    /// Remove a folder of the user.
    Remove(PathBuf),
    /// Add the folder to the list of the other format too.
    AddToOther(PathBuf),
}

impl SettingsUi {
    /// Show the tab "Plugins".
    pub(super) fn plugins_tab(&mut self, ui: &mut Ui, controller: &mut Controller) {
        ui.weak(
            "Sounder loads VST3 and CLAP plugins from these folders and their sub-folders. \
             VST2 plugins do not load. The Sounder synths are built in.",
        );
        ui.checkbox(
            &mut self.draft.open_plugin_windows,
            "Open the window of a new plugin",
        )
        .hint(
            "When you add a plugin that has its own window, the window opens at once. \
             The button \"Open window\" of a plugin always opens it.",
        );
        ui.separator();
        scan_row(ui, controller);
        for format in [PluginFormat::Vst3, PluginFormat::Clap] {
            ui.separator();
            self.plugin_folder_list(ui, controller, format);
        }
        ui.separator();
        failed_files(ui, controller);
    }

    /// Show the folder list of `format` with the controls to add a folder.
    fn plugin_folder_list(
        &mut self,
        ui: &mut Ui,
        controller: &mut Controller,
        format: PluginFormat,
    ) {
        ui.strong(format!("{} folders", format.label()));
        let mut change = None;
        for line in controller.plugin_folder_lines(format) {
            change = folder_line(ui, &line, format).or(change);
        }
        if let Some(change) = change {
            let mut folders = self.saved.plugin_folders.clone();
            match change {
                Change::Standard(path, on) => {
                    let off = &mut folders.of_mut(format).off;
                    off.retain(|p| *p != path);
                    if !on {
                        off.push(path);
                    }
                }
                Change::Remove(path) => folders.of_mut(format).own.retain(|p| *p != path),
                Change::AddToOther(path) => folders.of_mut(other_format(format)).own.push(path),
            }
            self.save_plugin_folders(controller, folders);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.folder_dialog.is_none(),
                    egui::Button::new("Add folder…"),
                )
                .why("A folder dialog is open. Close it first")
                .hint(format!(
                    "Select a folder with {} plugins. Sounder searches it at once.",
                    format.label()
                ))
                .clicked()
            {
                self.open_folder_dialog(ui.ctx(), FolderFor::Plugins(format));
            }
            let text = match format {
                PluginFormat::Vst3 => &mut self.vst3_text,
                PluginFormat::Clap => &mut self.clap_text,
            };
            let field = ui.add(
                egui::TextEdit::singleline(text)
                    .hint_text(format!("or type the path of a {} folder", format.label()))
                    .desired_width(300.0),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Add").clicked() || enter) && !text.trim().is_empty() {
                let path = typed_path(text);
                text.clear();
                self.add_plugin_folder(controller, format, path);
            }
        });
    }

    /// Add `path` to the list of `format` and search it. A standard folder
    /// that is off turns on.
    pub(super) fn add_plugin_folder(
        &mut self,
        controller: &mut Controller,
        format: PluginFormat,
        path: PathBuf,
    ) {
        let shown = path.display().to_string();
        if !path.is_dir() {
            self.message = Some((true, format!("{shown} is not a folder.")));
            return;
        }
        let lines = controller.plugin_folder_lines(format);
        let known = lines.iter().find(|line| line.path == path);
        let mut folders = self.saved.plugin_folders.clone();
        match known {
            Some(line) if line.on => {
                let text = format!("{shown} is in the {} folders already.", format.label());
                self.message = Some((false, text));
                return;
            }
            Some(_) => folders.of_mut(format).off.retain(|p| *p != path),
            None => folders.of_mut(format).own.push(path),
        }
        self.message = Some((false, format!("Added {shown}.")));
        self.save_plugin_folders(controller, folders);
    }

    /// Write `folders` to the settings file and search the changed folders.
    fn save_plugin_folders(&mut self, controller: &mut Controller, folders: PluginFolders) {
        let result = self.update(|s| s.plugin_folders.clone_from(&folders));
        self.report(result);
        controller.set_plugin_folders(folders);
    }

    /// Put the default values of the tab from `new` into the draft.
    pub(super) fn reset_plugins(&mut self, new: Settings) {
        let draft = &mut self.draft;
        draft.plugin_folders = new.plugin_folders;
        draft.open_plugin_windows = new.open_plugin_windows;
    }
}

/// Give the path that the user typed. `~` is the home folder.
fn typed_path(text: &str) -> PathBuf {
    let path = Path::new(text.trim());
    match (path.strip_prefix("~"), crate::settings::home_dir()) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_owned(),
    }
}

/// Show one folder: its check box or remove button, its path, the number of
/// its plugins and a line for each problem. Give the change of the user.
fn folder_line(ui: &mut Ui, line: &FolderLine, format: PluginFormat) -> Option<Change> {
    let mut change = None;
    let path = line.path.display().to_string();
    ui.horizontal(|ui| {
        let lead = egui::vec2(LEAD, ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(lead, *ui.layout(), |ui| {
            ui.set_min_width(LEAD);
            if line.standard {
                let mut on = line.on;
                let response = ui
                    .checkbox(&mut on, "")
                    .hint("A standard folder. Off: Sounder does not search it.");
                response.widget_info(|| {
                    WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("Search {path}"))
                });
                if response.changed() {
                    change = Some(Change::Standard(line.path.clone(), on));
                }
            } else {
                let response = ui
                    .small_button("✕")
                    .hint("Remove the folder from the list. The files stay on the disk.");
                response.widget_info(|| {
                    WidgetInfo::labeled(egui::Role::Button, true, format!("Remove {path}"))
                });
                if response.clicked() {
                    change = Some(Change::Remove(line.path.clone()));
                }
            }
        });
        let font = egui::TextStyle::Body.resolve(ui.style());
        let state_width = ui
            .painter()
            .layout_no_wrap(WIDEST_STATE.into(), font, egui::Color32::PLACEHOLDER)
            .size()
            .x;
        let width = (ui.available_width() - state_width - 12.0).max(60.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, lead.y),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(width);
                let text = RichText::new(fit_path(ui, &path, width));
                let text = if line.on { text } else { text.weak() };
                ui.add(Label::new(text).truncate()).on_hover_text(&path);
            },
        );
        ui.label(line.state_text());
    });
    let palette = Palette::of_ui(ui);
    for text in line.warnings() {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(LEAD + ui.spacing().item_spacing.x);
            ui.colored_label(palette.warning, format!("⚠ {text}"));
        });
    }
    if line.other > 0 {
        let other = other_format(format).label();
        ui.horizontal(|ui| {
            ui.add_space(LEAD + ui.spacing().item_spacing.x);
            if ui
                .small_button(format!("Add to the {other} folders"))
                .hint(format!(
                    "Sounder then loads the {other} files of the folder too."
                ))
                .clicked()
            {
                change = Some(Change::AddToOther(line.path.clone()));
            }
        });
    }
    change
}

/// Give `path` without its first folders if it is wider than `width` points:
/// the end of a path tells the folders apart.
fn fit_path(ui: &Ui, path: &str, width: f32) -> String {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let fits = |text: &str| {
        let color = egui::Color32::PLACEHOLDER;
        let galley = ui
            .painter()
            .layout_no_wrap(text.into(), font.clone(), color);
        galley.size().x <= width
    };
    if fits(path) {
        return path.to_owned();
    }
    path.match_indices(std::path::MAIN_SEPARATOR)
        .map(|(start, _)| format!("…{}", &path[start..]))
        .skip(1)
        .find(|text| fits(text))
        // One long name: the label cuts its end.
        .unwrap_or_else(|| path.to_owned())
}

/// Show the number of plugins, or the progress of the running scan, and
/// "Scan all again". The row keeps its height.
fn scan_row(ui: &mut Ui, controller: &mut Controller) {
    let running = controller.plugin_scan_running();
    let height = ui.spacing().interact_size.y;
    ui.horizontal(|ui| {
        ui.set_min_height(height);
        if ui
            .add_enabled(!running, egui::Button::new("Scan all again"))
            .why("A plugin scan runs. Wait for it to end")
            .on_hover_text("Read all plugin files again, also the files that did not change")
            .clicked()
        {
            controller.start_scan(Rescan::All);
        }
        if running {
            crate::gui::browser::scan_line(ui, controller.plugin_scan_progress());
            return;
        }
        let plugins = controller.plugin_catalog().plugins();
        let count = |format| {
            plugins
                .iter()
                .filter(|p| p.format == format && !builtin::is_builtin(&p.path))
                .count()
        };
        ui.label(format!(
            "{} VST3 and {} CLAP plugins found.",
            count(PluginFormat::Vst3),
            count(PluginFormat::Clap)
        ));
    });
}

/// Show the files that Sounder does not use (copies of the built-in synths)
/// and the files that failed with the reason and "Scan again".
fn failed_files(ui: &mut Ui, controller: &mut Controller) {
    let running = controller.plugin_scan_running();
    let catalog = controller.plugin_catalog();
    let failed = catalog.errors().to_vec();
    for path in catalog.duplicates() {
        ui.weak(format!(
            "Not used: {} (Sounder has this synth built in)",
            path.display()
        ));
    }
    if failed.is_empty() {
        ui.weak("No plugin file failed.");
        return;
    }
    ui.label(format!("Plugins that failed ({}):", failed.len()));
    for error in failed {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!running, egui::Button::new("Scan again").small())
                .why("A plugin scan runs. Wait for it to end")
                .on_hover_text("Read this file again, for example after an update")
                .clicked()
            {
                controller.start_scan(Rescan::File(error.path.clone()));
            }
            let name = error.path.file_name().map_or_else(
                || error.path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            ui.label(RichText::new(name).color(ui.visuals().error_fg_color))
                .on_hover_text(error.path.display().to_string());
            ui.add(Label::new(RichText::new(&error.message).weak()).truncate())
                .on_hover_text(&error.message);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_path_keeps_its_end() {
        egui::__run_test_ui(|ui| {
            let sep = std::path::MAIN_SEPARATOR_STR;
            let path = "/a/very/long/way/to/the/folder/of/the/vst3 plugins".replace('/', sep);
            let path = path.as_str();
            assert_eq!(fit_path(ui, path, 2_000.0), path);
            let short = fit_path(ui, path, 150.0);
            assert!(
                short.starts_with(&format!("…{sep}"))
                    && short.ends_with(&format!("{sep}vst3 plugins"))
            );
            assert!(short.len() < path.len());
            assert_eq!(fit_path(ui, path, 5.0), path, "no part fits");
        });
    }

    #[test]
    fn a_typed_path_knows_the_home_folder() {
        let home = crate::settings::home_dir().expect("the test has a home folder");
        assert_eq!(typed_path(" ~/.vst3 "), home.join(".vst3"));
        assert_eq!(typed_path("/opt/my plugins"), Path::new("/opt/my plugins"));
    }
}
