//! The tabs of the view tab bar and the content of the active tab.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Layout, Ui};
use sounder_engine::Source;

use super::SounderApp;
use crate::controller::Controller;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::{clip_editor, devices, mixer, patch_editor, project_view, session, tabs};
use crate::settings::ViewTab;

/// Give the newest recent projects for the buttons of an empty Session view.
pub(super) fn recent_buttons() -> Vec<PathBuf> {
    let mut recent = crate::project_io::recent_projects();
    recent.truncate(session::RECENT_BUTTONS);
    recent
}

/// The view in the center of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::gui) enum View {
    /// The grid of clip slots.
    Session,
    /// The timeline with the clips of each track.
    Arrangement,
    /// The channel strips.
    Mixer,
}

impl View {
    /// Give the view of the start: `SOUNDER_VIEW` (`session`, `arrangement`
    /// or `mixer`) for screenshots of the live checks, else the Session view.
    /// `clip` opens the clip of `SOUNDER_CLIP` as a tab (see [`screenshot::Startup`]).
    pub(super) fn from_env() -> Self {
        match std::env::var("SOUNDER_VIEW").as_deref() {
            Ok("arrangement") => Self::Arrangement,
            Ok("mixer") => Self::Mixer,
            _ => Self::Session,
        }
    }

    /// The next view for the Tab key.
    pub(super) fn next(self) -> Self {
        match self {
            Self::Session => Self::Arrangement,
            Self::Arrangement => Self::Mixer,
            Self::Mixer => Self::Session,
        }
    }

    /// The tab of the view in the view tab bar.
    pub(super) fn tab(self) -> ViewTab {
        match self {
            Self::Session => ViewTab::Session,
            Self::Arrangement => ViewTab::Arrangement,
            Self::Mixer => ViewTab::Mixer,
        }
    }

    /// The view of a main tab, or `None` for a clip, device or agent tab.
    fn of(tab: ViewTab) -> Option<Self> {
        match tab {
            ViewTab::Session => Some(Self::Session),
            ViewTab::Arrangement => Some(Self::Arrangement),
            ViewTab::Mixer => Some(Self::Mixer),
            _ => None,
        }
    }
}

impl SounderApp {
    /// The active tab of the view tab bar.
    pub(in crate::gui) fn active_tab(&self) -> ViewTab {
        self.tabs.active(self.view.tab())
    }

    /// The main view in the central area, or `None` while a clip, device or
    /// agent tab is active.
    pub(in crate::gui) fn shown_view(&self) -> Option<View> {
        self.tabs.extra().is_none().then_some(self.view)
    }

    /// Make a tab active and show its content: the view, the clip in the
    /// editor, the channel in the device panel. A tab that is not open opens.
    pub(in crate::gui) fn activate_tab(&mut self, controller: &Controller, tab: ViewTab) {
        if let Some(view) = View::of(tab) {
            self.view = view;
        } else if let Some(clip) = tabs::tab_clip(tab) {
            self.editor.open(clip);
            self.follow_clip_track(controller, clip);
        } else if let ViewTab::Devices(target) = tab {
            self.devices.show_channel(target);
        }
        self.tabs.set_active(tab, self.agent_input);
    }

    /// Keep the tabs in step with the project: a new project closes the clip
    /// and device tabs, a deleted clip or track closes its tab, and the
    /// active tab follows its editor or device panel to another clip or
    /// channel. Save a changed tab list with the window layout.
    pub(super) fn sync_tabs(&mut self, controller: &Controller) {
        let loads = controller.project_loads();
        if loads != self.project_loads {
            self.project_loads = loads;
            self.tabs.retain(|_| false);
            self.session.recent_projects = recent_buttons();
        }
        self.tabs
            .retain(|tab| project_view::tab_exists(controller, tab));
        if self.agents.show_panel && self.tabs.contains(ViewTab::Agent) {
            self.agents.show_panel = false;
            self.activate_tab(controller, ViewTab::Agent);
        }
        let followed = match self.tabs.extra() {
            Some(ViewTab::Devices(_)) => self.devices.channel().map(ViewTab::Devices),
            Some(tab) if tabs::tab_clip(tab).is_some() => self.editor.clip().map(tabs::clip_tab),
            _ => None,
        };
        if let (Some(old), Some(new)) = (self.tabs.extra(), followed)
            && old != new
        {
            self.tabs.retarget(old, new);
        }
        let path = controller.project_path();
        let moved = self.settings.saved().view_tabs_project.as_deref() != path;
        if let Some(list) = self
            .tabs
            .take_changed()
            .or_else(|| moved.then(|| self.tabs.list().collect()))
        {
            let path = path.map(Path::to_path_buf);
            self.update_settings(move |s| {
                s.view_tabs.clone_from(&list);
                s.view_tabs_project.clone_from(&path);
            });
        }
    }

    /// Give the names of the open tabs in their order: "Session", "✎ Chords",
    /// "Bass devices", "Agent".
    fn tab_labels(&self, controller: &Controller) -> Vec<String> {
        self.tabs
            .list()
            .map(|tab| match tab {
                ViewTab::Devices(target) => {
                    format!("{} devices", controller.project().channel_label(target))
                }
                ViewTab::Patch(patch) => patch_editor::tab_label(controller, patch),
                tab => tabs::tab_clip(tab)
                    .and_then(|clip| clip_editor::clip_label(controller, clip))
                    .map_or_else(
                        || tabs::fallback_label(tab).to_owned(),
                        |name| format!("✎ {name}"),
                    ),
            })
            .collect()
    }

    /// Show the view tab bar at the top of the central area: the tabs from
    /// the left, "☰ Browser" and "?" at the right end.
    pub(super) fn tab_bar(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let fill = tabs::bar_fill(ui.visuals());
        let frame = egui::Frame::new().fill(fill).inner_margin(egui::Margin {
            left: 6,
            right: 6,
            top: 4,
            bottom: 0,
        });
        let labels = self.tab_labels(controller);
        let active = self.active_tab();
        let plays = controller
            .settings()
            .playing
            .then(|| match controller.source() {
                Source::Arrangement => ViewTab::Arrangement,
                Source::Grid => ViewTab::Session,
            });
        let bar = egui::Panel::top("view tabs")
            .frame(frame)
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(tabs::TAB_HEIGHT);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let place = match active {
                            ViewTab::Devices(_) | ViewTab::Patch(_) => "Device panel",
                            ViewTab::Agent => "Global",
                            tab => View::of(tab).map_or("Clip editor", view_name),
                        };
                        if ui
                            .small_button("?")
                            .hint("The keys of the active tab (Help window)")
                            .clicked()
                        {
                            self.help.open_at(place);
                        }
                        let shown = self.settings.saved().show_browser;
                        if ui
                            .selectable_label(shown, "☰ Browser")
                            .hint("Show or hide the browser (Ctrl+Alt+B)")
                            .clicked()
                        {
                            actions.push(Action::ShowBrowser(!shown));
                        }
                        if active == ViewTab::Mixer {
                            let routing = self.settings.saved().mixer_routing;
                            if ui
                                .selectable_label(routing, "Routing")
                                .hint(
                                    "Show the routing in all mixer strips: the output, the \
                                     monitor, the inputs, the track delay, the crossfader side \
                                     and the CPU load. An arrow at the instrument marks a strip \
                                     with a changed routing.",
                                )
                                .clicked()
                            {
                                self.update_settings(move |s| s.mixer_routing = !routing);
                            }
                            mixer::width_controls(ui, &mut self.mixer);
                        }
                        let room = ui.available_size();
                        ui.allocate_ui_with_layout(room, Layout::left_to_right(Align::Max), |ui| {
                            self.tabs.show(ui, active, plays, &labels, |tab| match tab {
                                ViewTab::Session | ViewTab::Arrangement | ViewTab::Mixer => ", Tab",
                                ViewTab::Agent => ", Ctrl+Shift+G",
                                _ => "",
                            })
                        })
                        .inner
                    })
                    .inner
                })
                .inner
            });
        tabs::paint_bar_line(ui, bar.response.rect);
        if let Some(tab) = bar.inner {
            self.activate_tab(controller, tab);
        }
    }

    /// Show the content of the active clip, device or agent tab.
    pub(super) fn tab_content(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        tab: ViewTab,
        actions: &mut Vec<Action>,
    ) {
        match tab {
            ViewTab::Devices(_) => {
                self.devices.set_favorites(&self.settings.saved().favorites);
                ui.horizontal(|ui| devices::title(ui, controller, &mut self.devices, actions));
                devices::show(
                    ui,
                    controller,
                    &mut self.devices,
                    self.keyboard.enabled,
                    actions,
                );
            }
            ViewTab::Agent => self.agents.body(ui, controller, actions),
            ViewTab::Patch(patch) => patch_editor::tab_content(ui, controller, patch, actions),
            _ => {
                if let Some((track, name)) = clip_editor::title(controller, &self.editor) {
                    ui.horizontal(|ui| devices::clip_title(ui, controller, track, &name));
                }
                self.editor_rect = Some(self.show_editor(ui, controller, actions));
            }
        }
    }

    /// Show the clip editor in the room of `ui` and give its rectangle.
    pub(in crate::gui) fn show_editor(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) -> egui::Rect {
        let rect = ui.available_rect_before_wrap();
        let mut follow = self.arrangement.follow();
        let saved_lane_height = self.settings.saved().lane_height;
        let mut lane_height = saved_lane_height;
        (self.editor).set_piano(self.keyboard.enabled, self.keyboard.lowest_note());
        // A row that is too long must not make the editor wider: it would go
        // over the devices at its side.
        let mut content = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        content.shrink_clip_rect(rect);
        clip_editor::show(
            &mut content,
            controller,
            &mut self.editor,
            &mut follow,
            self.settings.saved().play_steps,
            &mut lane_height,
            actions,
        );
        ui.advance_cursor_after_rect(rect);
        self.arrangement.set_follow(follow);
        if lane_height != saved_lane_height {
            self.update_settings(move |s| s.lane_height = lane_height);
        }
        rect
    }
}

/// The name of a view, the same as its Help tab.
pub(super) fn view_name(view: View) -> &'static str {
    match view {
        View::Session => "Session",
        View::Arrangement => "Arrangement",
        View::Mixer => "Mixer",
    }
}
