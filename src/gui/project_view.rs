//! The view of each project comes back: this module saves the view when the
//! window leaves a project and puts it back when the project opens (see
//! [`crate::project_views`]).

use std::path::Path;

use super::{MIN_PANEL_HEIGHT, SounderApp, ViewTab, patch_editor, tabs};
use crate::controller::Controller;
use crate::project_views::ProjectView;

/// Tell if the content of a clip, device or patch tab is in the project.
pub(super) fn tab_exists(controller: &Controller, tab: ViewTab) -> bool {
    match tab {
        ViewTab::Devices(target) => controller.project().has_channel(target),
        ViewTab::Patch(patch) => controller
            .patch_owner(patch_editor::tab_owner(patch))
            .is_some(),
        ViewTab::Agent => true,
        tab => {
            tab.is_main()
                || tabs::tab_clip(tab).is_some_and(|clip| controller.clip_name(clip).is_some())
        }
    }
}

impl SounderApp {
    /// Give the view of the open project now.
    fn project_view(&self) -> ProjectView {
        let (zoom, scroll, track_scroll) = self.arrangement.view_place();
        ProjectView {
            zoom,
            scroll,
            track_scroll,
            tab: Some(self.active_tab()),
            track: self.selected_track,
            detail: self.settings.saved().detail_tab,
            detail_height: self.settings.device_panel_height(),
        }
    }

    /// Save the view of the open project. A project without a file has no saved view.
    pub(super) fn save_project_view(&self) {
        if let Some(path) = &self.view_path {
            self.views.set(path, self.project_view());
        }
    }

    /// Follow the project of the controller: `loaded` tells that another
    /// project opened. Then its view comes back.
    pub(super) fn follow_project_view(&mut self, controller: &mut Controller, loaded: bool) {
        let path = controller.project_path().map(Path::to_path_buf);
        if loaded {
            self.view_path = path;
            self.arrangement.new_project();
            self.selected_track = None;
            self.known_tracks.clear();
            self.restore_project_view(controller);
        } else if self.view_path != path {
            // "Save as": the view stays and belongs to the new file too.
            self.view_path = path;
            self.save_project_view();
        }
    }

    /// Put the saved view of the open project back. A project with no saved
    /// view shows the full song.
    pub(super) fn restore_project_view(&mut self, controller: &mut Controller) {
        self.arrangement.fit_song_soon();
        let Some(view) = self.view_path.as_deref().and_then(|p| self.views.get(p)) else {
            return;
        };
        if view.zoom > 0.0 {
            self.arrangement
                .set_view_place((view.zoom, view.scroll, view.track_scroll));
        }
        if view.detail_height.is_finite() && view.detail_height >= MIN_PANEL_HEIGHT {
            self.forced_panel_height = Some(view.detail_height);
            if let Err(text) = self.settings.set_device_panel_height(view.detail_height) {
                tracing::warn!("{text}");
            }
        }
        self.show_detail(view.detail);
        // The tracks of the project are not new: they do not select themselves.
        let tracks = controller.project().tracks();
        self.known_tracks = tracks.iter().map(|t| t.id).collect();
        if let Some(track) = view.track.filter(|id| self.known_tracks.contains(id)) {
            self.select_with_keys(controller, track);
        }
        // The agent tab belongs to the window, and `SOUNDER_VIEW` asks for a view.
        if let Some(tab) = view.tab
            && tab != ViewTab::Agent
            && std::env::var_os("SOUNDER_VIEW").is_none()
            && tab_exists(controller, tab)
        {
            self.activate_tab(controller, tab);
        }
    }
}
