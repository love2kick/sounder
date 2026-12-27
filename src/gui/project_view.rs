//! The view of each project comes back: this module saves the view when the
//! window leaves a project and puts it back when the project opens (see
//! [`crate::project_views`]).

use std::path::{Path, PathBuf};

use super::{SounderApp, patch_editor, tabs};
use crate::controller::Controller;
use crate::project_views::{ProjectView, ProjectViews};
use crate::settings::ViewTab;

/// The project that the window shows, and the saved views of the projects.
pub(super) struct ShownProject {
    /// The project loads of the controller when the clip and device tabs
    /// opened: a new project closes them.
    loads: u64,
    /// The saved views of the projects.
    views: ProjectViews,
    /// The file of the open project whose view the window shows, or `None`.
    path: Option<PathBuf>,
}

impl ShownProject {
    /// Show the project of the controller.
    pub(super) fn new(controller: &Controller) -> Self {
        Self {
            loads: controller.project_loads(),
            views: ProjectViews::new(),
            path: controller.project_path().map(Path::to_path_buf),
        }
    }

    /// Tell if another project opened since the last [`Self::follow_load`].
    pub(super) fn is_other(&self, controller: &Controller) -> bool {
        controller.project_loads() != self.loads
    }

    /// Follow the last project that opened. Tell if it is another one.
    pub(super) fn follow_load(&mut self, controller: &Controller) -> bool {
        let other = self.is_other(controller);
        self.loads = controller.project_loads();
        other
    }

    /// The saved view of the open project.
    fn saved_view(&self) -> Option<ProjectView> {
        self.views.get(self.path.as_deref()?)
    }

    /// Use other saved views, for the window tests.
    #[cfg(test)]
    pub(super) fn set_views(&mut self, views: ProjectViews) {
        self.views = views;
    }
}

/// Tell if the content of a clip, device or patch tab is in the project.
pub(super) fn tab_exists(controller: &Controller, tab: ViewTab) -> bool {
    match tab {
        ViewTab::Devices(target) => controller.project().has_channel(target),
        ViewTab::Patch(patch) => controller
            .patch_owner(patch_editor::tab_owner(controller, patch))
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
    pub(super) fn project_view(&self) -> ProjectView {
        let (zoom, scroll, track_scroll) = self.arrangement.view_place();
        ProjectView {
            zoom,
            scroll,
            track_scroll,
            tab: Some(self.active_tab()),
            track: self.selection.track(),
            detail: self.settings.saved().detail_tab,
            detail_height: self.detail_state().height,
            detail_states: self.settings.saved().detail_states.clone(),
        }
    }

    /// Save the view of the open project. A project without a file has no saved view.
    pub(super) fn save_project_view(&self) {
        if let Some(path) = &self.shown_project.path {
            self.shown_project.views.set(path, self.project_view());
        }
    }

    /// Follow the project of the controller: `loaded` tells that another
    /// project opened. Then its view comes back.
    pub(super) fn follow_project_view(&mut self, controller: &mut Controller, loaded: bool) {
        let path = controller.project_path().map(Path::to_path_buf);
        if loaded {
            self.shown_project.path = path;
            self.arrangement.new_project();
            self.selection.new_project();
            self.restore_project_view(controller);
        } else if self.shown_project.path != path {
            // "Save as": the view stays and belongs to the new file too.
            self.shown_project.path = path;
            self.save_project_view();
        }
    }

    /// Put the saved view of the open project back. A project with no saved
    /// view shows the full song.
    pub(super) fn restore_project_view(&mut self, controller: &mut Controller) {
        self.arrangement.fit_song_soon();
        let Some(view) = self.shown_project.saved_view() else {
            return;
        };
        if view.zoom > 0.0 {
            self.arrangement
                .set_view_place((view.zoom, view.scroll, view.track_scroll));
        }
        self.restore_details(&view);
        // The tracks of the project are not new: they do not select themselves.
        let tracks = controller.project().tracks();
        let known: Vec<_> = tracks.iter().map(|t| t.id).collect();
        let track = view.track.filter(|id| known.contains(id));
        self.selection.set_known(known);
        if let Some(track) = track {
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
