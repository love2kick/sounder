//! What the view shows for a project without tracks or scenes.

use eframe::egui::{self, Rect, Ui};
use sounder_model::Project;

use crate::gui::actions::{Action, ShowAction};
use crate::gui::info::Hint;

/// The number of recent projects that an empty project shows as buttons.
pub const RECENT_BUTTONS: usize = 3;

/// Paint the hint of a project without tracks in the middle of `view`.
/// Gives the bottom of the hint text.
pub(super) fn centered_hint(ui: &Ui, view: Rect, hint: &str) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().weak_text_color();
    let mut job = egui::text::LayoutJob::simple(
        hint.to_owned(),
        font,
        color,
        (view.width() - 32.0).clamp(100.0, 520.0),
    );
    job.halign = egui::Align::Center;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let at = view.center() - galley.rect.center().to_vec2();
    let bottom = at.y + galley.rect.bottom();
    ui.painter().galley(at, galley, color);
    bottom
}

/// Show a button for each recent project under the hint of an empty project
/// (`top` is the bottom of the hint).
pub(super) fn recent_buttons(
    ui: &mut Ui,
    view: Rect,
    top: f32,
    recent: &[std::path::PathBuf],
    actions: &mut Vec<Action>,
) {
    if recent.is_empty() {
        return;
    }
    let area = Rect::from_min_max(egui::pos2(view.left(), top + 12.0), view.max);
    let layout = egui::Layout::top_down(egui::Align::Center);
    ui.scope_builder(egui::UiBuilder::new().max_rect(area).layout(layout), |ui| {
        ui.weak("Recent projects");
        for path in recent.iter().take(RECENT_BUTTONS) {
            let name = path.file_stem().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            if ui
                .button(name)
                .hint(format!("Open {}", path.display()))
                .clicked()
            {
                actions.push(ShowAction::RecentProject(path.clone()).into());
            }
        }
    });
}

/// Give the hint of a project without tracks, or `None`. It shows in the
/// middle of the grid area.
pub(super) fn empty_hint(project: &Project) -> Option<&'static str> {
    if !project.tracks().is_empty() {
        return None;
    }
    Some(if project.scenes().is_empty() {
        "No tracks or scenes. Ctrl+Shift+T adds a MIDI track, Ctrl+T an audio track, \
         Ctrl+I loads files, Ctrl+Shift+I adds a scene."
    } else {
        "No tracks. Ctrl+Shift+T adds a MIDI track, Ctrl+T an audio track, Ctrl+I loads files."
    })
}

/// Give the hint of a project with tracks and no scenes, or `None`. It shows
/// under the grid.
///
/// Files that open at the start make tracks with clips on the timeline, but no
/// scene: then the hint names the Arrangement view and the free rows.
pub(super) fn no_scenes_hint(project: &Project) -> Option<&'static str> {
    (!project.tracks().is_empty() && project.scenes().is_empty()).then_some(
        "No scenes yet: the clips are on the timeline of the Arrangement view (Tab). \
         A clip in a row makes the row a scene. Ctrl+Shift+I adds a scene.",
    )
}

#[cfg(test)]
mod tests;
