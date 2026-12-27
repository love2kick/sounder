//! The window that asks for a name: of a track, a scene, a clip or a preset.

use eframe::egui::{self, Key};
use sounder_engine::TrackId;

use crate::controller::ClipRef;
use crate::gui::actions::{Action, ClipAction, PluginAction, SceneAction, TrackAction};
use crate::gui::info::Hint;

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

/// The window that asks for a name.
#[derive(Default)]
pub(super) struct RenameWindow {
    /// The object that gets the name, and the name in the field, if the window is open.
    open: Option<(RenameTarget, String)>,
    /// The tags of the preset that the window saves, separated by commas.
    tags: String,
}

impl RenameWindow {
    /// Ask for the name of `target`. The field starts with `name`.
    pub(super) fn open(&mut self, target: RenameTarget, name: String) {
        self.open = Some((target, name));
    }

    /// Ask for the name and the tags of a new preset.
    pub(super) fn open_preset(&mut self, owner: sounder_plugin::Owner, name: String, tags: String) {
        self.tags = tags;
        self.open(RenameTarget::Preset(owner), name);
    }

    /// Tell if the window is open.
    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Show the window. Enter or OK applies the name.
    pub(super) fn show(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some((target, name)) = &mut self.open else {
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
                        egui::TextEdit::singleline(&mut self.tags)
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
                            actions.push(SceneAction::NameFromList(scene, line.to_owned()).into());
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
                RenameTarget::Track(track) => {
                    Action::Track(TrackAction::Rename(track, name.clone()))
                }
                RenameTarget::Scene(scene) => {
                    Action::Scene(SceneAction::Rename(scene, name.clone()))
                }
                RenameTarget::Clip(clip) => Action::Clip(ClipAction::Rename(clip, name.clone())),
                RenameTarget::TrackPreset(track) => {
                    Action::Track(TrackAction::SavePreset(track, name.clone()))
                }
                RenameTarget::Preset(owner) => Action::Plugin(PluginAction::SavePreset(
                    owner,
                    name.clone(),
                    self.tags
                        .split(',')
                        .map(|tag| tag.trim().to_lowercase())
                        .filter(|tag| !tag.is_empty())
                        .collect(),
                )),
            });
        }
        if apply || done {
            self.open = None;
        }
    }
}
