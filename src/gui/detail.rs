//! The detail area at the bottom of the window: the devices, the clip editor, or
//! both side by side.
//!
//! The area can hide: then a bar of [`BAR_HEIGHT`] points tells what is hidden,
//! and a click on it shows the area again. Each kind of view tab has its own
//! state ([`DetailState`]). An action that needs the area opens it
//! ([`SounderApp::show_detail`]), the selection of a track does not.

use eframe::egui::{self, Align, Layout, Pos2, Rect, RichText, Sense, Ui};
use sounder_model::AutomationTarget;

use super::actions::{Action, ShowAction};
use super::info::Hint;
use super::{MAX_PANEL_PART, SounderApp, clip_editor, devices, first_clip, line_light, tabs};
use crate::controller::Controller;
use crate::project_views::ProjectView;
use crate::settings::{
    DetailState, DetailTab, MAX_SIDE_PART, MIN_SIDE_PART, PANEL_HEIGHTS, SIDE_BY_SIDE_WIDTH,
    TabKind, ViewTab,
};

/// The smallest height of the open detail area in points.
const MIN_PANEL_HEIGHT: f32 = 120.0;

/// The height above the detail area that stays free for the view tabs and the view, in
/// points: a message of one line fits between them and the detail area.
const VIEW_ROOM: f32 = 80.0;

/// The height of the bar of the hidden detail area in points.
pub(super) const BAR_HEIGHT: f32 = 22.0;

/// The seconds after a click on the bar in which the open area takes no click:
/// the second click of a double-click must not reset a knob.
const OPEN_GUARD: f64 = 0.4;

/// The mouse work on the detail area and its state in the last frame.
#[derive(Debug, Default)]
pub(super) struct DetailUi {
    /// The kind of view tab whose area showed in the last frame, or `None` while it was hidden.
    shown: Option<TabKind>,
    /// Tells if the area gets the height of its state in the next frame.
    force_height: bool,
    /// Tells if the user changes the height with the mouse now.
    resized: bool,
    /// Tells if the user changes the part of the devices in the side-by-side mode now.
    side_resized: bool,
    /// The time of the click on the bar that opened the area.
    opened: Option<f64>,
}

impl SounderApp {
    /// Show a tab of the detail area and keep it in the settings. A hidden area
    /// opens, but not for a part that the active view tab shows.
    pub(super) fn show_detail(&mut self, tab: DetailTab) {
        self.select_detail_tab(tab);
        if self.held_part() != Some(tab) {
            self.set_detail_hidden(false);
        }
    }

    /// Select a tab of the detail area. A hidden area stays hidden.
    fn select_detail_tab(&mut self, tab: DetailTab) {
        if self.settings.saved().detail_tab != tab {
            self.update_settings(move |s| s.detail_tab = tab);
        }
        // The editor gets the keys only after a click in it (or Ctrl+4). A
        // double-click on a clip in a view leaves the keys to the view.
        if tab == DetailTab::Devices {
            self.editor.set_focus(false);
        }
    }

    /// Switch the tab of the detail area. While a view tab shows one part, the
    /// area has only the other part, and a hidden area opens.
    pub(super) fn next_detail_tab(&mut self) {
        if self.held_part().is_some() {
            self.set_detail_hidden(false);
            return;
        }
        self.show_detail(match self.settings.saved().detail_tab {
            DetailTab::Devices => DetailTab::Clip,
            DetailTab::Clip => DetailTab::Devices,
        });
    }

    /// The part that the active view tab shows, or `None`.
    fn held_part(&self) -> Option<DetailTab> {
        match self.tabs.extra() {
            Some(ViewTab::Devices(_)) => Some(DetailTab::Devices),
            Some(ViewTab::Agent | ViewTab::Patch(_)) | None => None,
            Some(_) => Some(DetailTab::Clip),
        }
    }

    /// The part that the detail area shows.
    fn shown_part(&self) -> DetailTab {
        match self.held_part() {
            Some(DetailTab::Clip) => DetailTab::Devices,
            Some(DetailTab::Devices) => DetailTab::Clip,
            None => self.settings.saved().detail_tab,
        }
    }

    /// The state of the detail area for the active view tab.
    pub(super) fn detail_state(&self) -> DetailState {
        let kind = self.active_tab().kind();
        self.settings.saved().detail_state(kind)
    }

    /// Keep a new state of the detail area for the active view tab.
    fn set_detail_state(&mut self, state: DetailState) {
        if self.detail_state() != state {
            let kind = self.active_tab().kind();
            self.update_settings(move |s| s.set_detail_state(kind, state));
        }
    }

    /// Hide the detail area of the active view tab, or show it.
    pub(super) fn set_detail_hidden(&mut self, hidden: bool) {
        let height = self.detail_state().height;
        self.set_detail_state(DetailState { hidden, height });
    }

    /// Show the detail area with a new height in the next frame.
    pub(super) fn set_panel_height(&mut self, ctx: &egui::Context, height: f32) {
        self.detail.force_height = true;
        let hidden = false;
        self.set_detail_state(DetailState { hidden, height });
        ctx.request_repaint();
    }

    /// Put the detail area of a saved project view back. A height that is not
    /// possible is ignored.
    pub(super) fn restore_details(&mut self, view: &ProjectView) {
        let possible = |height: f32| height.is_finite() && height >= MIN_PANEL_HEIGHT;
        let states: Vec<_> = (view.detail_states.iter().copied())
            .filter(|(_, state)| possible(state.height))
            .collect();
        let height = view.detail_height;
        if !states.is_empty() || possible(height) {
            self.detail.force_height = true;
            self.update_settings(|s| {
                s.detail_states.clone_from(&states);
                if states.is_empty() {
                    s.device_panel_height = height;
                }
            });
        }
        self.select_detail_tab(view.detail);
    }

    /// Show the detail area or its bar and give its rectangle. `press` is the
    /// place of a mouse press in this frame.
    pub(super) fn detail_panel(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        press: Option<Pos2>,
        actions: &mut Vec<Action>,
    ) -> Rect {
        let ctx = ui.ctx().clone();
        // A click on a target of a modulator goes to a knob of a device.
        let wants_knob = super::knob_link::wanted(&ctx).is_some_and(|(_, target)| {
            matches!(
                target,
                AutomationTarget::Device(..) | AutomationTarget::Instrument(_)
            )
        });
        if wants_knob && self.detail_state().hidden {
            self.show_detail(DetailTab::Devices);
        }
        let state = self.detail_state();
        let rect = if state.hidden {
            self.detail.shown = None;
            self.editor_rect = None;
            self.detail_bar(ui, controller)
        } else {
            self.open_panel(ui, controller, state, actions)
        };
        // A click outside the device panel ends the device selection: the
        // Delete key and the copy keys go to the views again.
        if press.is_some_and(|position| {
            !rect.contains(position) || self.editor_rect.is_some_and(|r| r.contains(position))
        }) {
            self.devices.deselect();
        }
        rect
    }

    /// Show the open detail area with the height of `state`.
    fn open_panel(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        state: DetailState,
        actions: &mut Vec<Action>,
    ) -> Rect {
        let ctx = ui.ctx().clone();
        // The view keeps the room for its tabs and a message, also in a small window.
        let max = (ctx.content_rect().height() * MAX_PANEL_PART)
            .min(ui.available_height() - VIEW_ROOM)
            .max(MIN_PANEL_HEIGHT);
        let mut panel = egui::Panel::bottom("devices")
            .resizable(true)
            .default_size(state.height)
            .size_range(MIN_PANEL_HEIGHT..=max);
        let kind = self.active_tab().kind();
        let changed = self.detail.shown.replace(kind) != Some(kind);
        if std::mem::take(&mut self.detail.force_height) || changed {
            panel = panel.exact_size(state.height.clamp(MIN_PANEL_HEIGHT, max));
        }
        let panel = line_light::show_panel(panel, ui, |ui| {
            // The content gets a child area of the panel size. A view that
            // fills all the room (the piano roll) could otherwise make the
            // panel a little higher in each frame.
            let rect = ui.available_rect_before_wrap();
            ui.allocate_rect(rect, Sense::hover());
            let mut content = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            content.shrink_clip_rect(rect);
            content.add_space(4.0);
            let editor = self.detail_area(&mut content, controller, actions);
            let now = ui.input(|i| i.time);
            if self.detail.opened.is_some_and(|at| now - at < OPEN_GUARD) {
                let guard = egui::Id::unique("detail area opens");
                ui.interact(rect, guard, Sense::click_and_drag());
            }
            editor
        });
        self.editor_rect = panel.inner;
        let rect = panel.response.rect;
        let grab = ctx.global_style().interaction.resize_grab_radius_side;
        let border_double_click = ctx.input(|i| {
            i.pointer
                .button_double_clicked(egui::PointerButton::Primary)
                && i.pointer.interact_pos().is_some_and(|p| {
                    (p.y - rect.top()).abs() <= grab && rect.x_range().contains(p.x)
                })
        });
        // Keep the height that the user dragged, after the drag ends.
        let changed = (rect.height() - state.height).abs() > 1.0;
        if border_double_click {
            self.detail.resized = false;
            self.set_detail_hidden(true);
        } else if ctx.input(|i| i.pointer.any_down()) {
            self.detail.resized |= changed;
        } else if std::mem::take(&mut self.detail.resized) && changed {
            self.set_detail_state(DetailState {
                hidden: self.detail_state().hidden,
                height: rect.height(),
            });
        }
        rect
    }

    /// Show the bar of the hidden detail area: what is hidden and how to show
    /// it. A click opens the area.
    fn detail_bar(&mut self, ui: &mut Ui, controller: &Controller) -> Rect {
        let part = self.shown_part();
        let title = match part {
            DetailTab::Devices => Some(devices::bar_title(controller, &mut self.devices)),
            DetailTab::Clip => clip_editor::title(controller, &self.editor)
                .map(|(track, clip)| devices::clip_bar_title(controller, track, &clip)),
        };
        let name = match part {
            DetailTab::Devices => "Devices hidden",
            DetailTab::Clip => "Clip editor hidden",
        };
        let panel = egui::Panel::bottom("hidden detail area")
            .resizable(false)
            .exact_size(BAR_HEIGHT);
        let panel = line_light::show_panel(panel, ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            let id = egui::Id::unique("hidden detail bar");
            let response = ui
                .interact(rect, id, Sense::click())
                .hint("Click to show the detail area (Ctrl+Shift+D)");
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Show the detail area")
            });
            if response.hovered() {
                let fill = ui.visuals().widgets.hovered.weak_bg_fill;
                ui.painter().rect_filled(rect, 2.0, fill);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = |text: RichText| egui::Label::new(text).selectable(false);
                ui.add(text(
                    RichText::new("⏶ Click or Ctrl+Shift+D to show").small(),
                ));
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if let Some((color, _)) = &title {
                        devices::color_bar(ui, *color, BAR_HEIGHT - 10.0);
                    }
                    ui.add(text(RichText::new(name)));
                    if let Some((_, title)) = &title {
                        let title = RichText::new(title.as_str()).strong();
                        ui.add(text(title).truncate());
                    }
                });
            });
            response.clicked()
        });
        if panel.inner {
            self.detail.opened = Some(ui.input(|i| i.time));
            self.set_detail_hidden(false);
        }
        panel.response.rect
    }

    /// Show the detail area: the tabs, then the devices or the clip editor,
    /// or both side by side in a wide window. Give the rectangle of the clip
    /// editor if it shows. While the active view tab holds the clip editor or
    /// the devices, the detail area shows the other part.
    fn detail_area(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) -> Option<egui::Rect> {
        let held = self.held_part();
        let tab = self.shown_part();
        let side_by_side = held.is_none()
            && self.settings.saved().side_by_side
            && ui.ctx().content_rect().width() > SIDE_BY_SIDE_WIDTH;
        // With no open clip, the Clip tab shows a clip of the selected track:
        // "No clip" for a track with clips sent people to look for them.
        if self.editor.clip().is_none()
            && let Some(clip) = self
                .selection
                .track()
                .and_then(|t| first_clip(controller, t))
        {
            self.editor.open(clip);
        }
        self.title_row(ui, controller, tab, side_by_side, held.is_some(), actions);
        if side_by_side {
            let available = ui.available_width();
            let part = self
                .settings
                .saved()
                .side_part
                .clamp(MIN_SIDE_PART, MAX_SIDE_PART);
            let panel = egui::Panel::right("detail devices")
                .resizable(true)
                .default_size(available * part)
                .size_range(available * MIN_SIDE_PART..=available * MAX_SIDE_PART);
            let panel = line_light::show_sized_panel(panel, ui, |ui| {
                self.devices.set_favorites(&self.settings.saved().favorites);
                devices::show(
                    ui,
                    controller,
                    &mut self.devices,
                    self.keyboard.enabled,
                    actions,
                );
            });
            self.keep_side_part(ui, panel.response.rect.width() / available, part);
            return Some(self.show_editor(ui, controller, actions));
        }
        match tab {
            DetailTab::Devices => {
                self.devices.set_favorites(&self.settings.saved().favorites);
                devices::show(
                    ui,
                    controller,
                    &mut self.devices,
                    self.keyboard.enabled,
                    actions,
                );
                None
            }
            DetailTab::Clip => Some(self.show_editor(ui, controller, actions)),
        }
    }

    /// Show the title row of the detail area: the channel of the devices or
    /// the clip of the editor on the left, the height buttons and the tabs on
    /// the right. The side-by-side mode has no tabs: it shows both parts.
    fn title_row(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        tab: DetailTab,
        side_by_side: bool,
        held: bool,
        actions: &mut Vec<Action>,
    ) {
        ui.horizontal(|ui| {
            if side_by_side || tab == DetailTab::Devices {
                devices::title(ui, controller, &mut self.devices, actions);
            } else if let Some((track, name)) = clip_editor::title(controller, &self.editor) {
                devices::clip_title(ui, controller, track, &name);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if held {
                    ui.weak(match tab {
                        DetailTab::Devices => "The clip editor is in its tab",
                        DetailTab::Clip => "The devices are in their tab",
                    });
                    line_light::separator(ui);
                } else if !side_by_side {
                    for (value, text, hint) in [
                        (
                            DetailTab::Clip,
                            "Clip",
                            "The notes or the envelopes of the selected clip (Alt+4)",
                        ),
                        (
                            DetailTab::Devices,
                            "Devices",
                            "The instrument and the effects of the selected track (Alt+5)",
                        ),
                    ] {
                        if ui
                            .selectable_label(tab == value, text)
                            .hint_with(|| format!("{hint}. Shift+Tab switches."))
                            .clicked()
                        {
                            actions.push(ShowAction::Detail(value).into());
                        }
                    }
                    let open = match tab {
                        DetailTab::Clip => self.editor.clip().map(tabs::clip_tab),
                        DetailTab::Devices => self.devices.channel().map(ViewTab::Devices),
                    };
                    if let Some(open) = open
                        && ui
                            .small_button("Open as a tab")
                            .hint("Show this part as its own tab next to Session, Arrangement and Mixer")
                            .clicked()
                    {
                        actions.push(ShowAction::Tab(open).into());
                    }
                    line_light::separator(ui);
                }
                if ui
                    .button("Hide")
                    .hint(
                        "Show only the bar of the detail area (Ctrl+Shift+D, or a double-click on \
                         the top border). Each kind of view tab keeps its state.",
                    )
                    .clicked()
                {
                    self.set_detail_hidden(true);
                }
                let height = self.detail_state().height;
                for (text, value) in PANEL_HEIGHTS.iter().rev() {
                    if ui
                        .selectable_label((height - value).abs() < 2.0, *text)
                        .hint_with(|| format!("Make the detail area {value:.0} points high"))
                        .clicked()
                    {
                        self.set_panel_height(ui.ctx(), *value);
                    }
                }
            });
        });
    }

    /// Keep the part of the devices in the side-by-side mode after the user
    /// drags the border. `part` is the part now, `saved` the part of the settings.
    fn keep_side_part(&mut self, ui: &Ui, part: f32, saved: f32) {
        let changed = (part - saved).abs() > 0.005;
        if ui.input(|i| i.pointer.any_down()) {
            self.detail.side_resized |= changed;
        } else if std::mem::take(&mut self.detail.side_resized) && changed {
            let part = part.clamp(MIN_SIDE_PART, MAX_SIDE_PART);
            self.update_settings(move |s| s.side_part = part);
        }
    }
}
