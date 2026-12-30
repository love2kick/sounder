//! The panels of the window: the transport bar, the status bar, the browser, the detail area
//! and the view.

use eframe::egui::{self, Align, Key, Layout, Ui};
use sounder_engine::TrackId;

use super::frame::FrameState;
use super::main_menus::{HelpChoice, edit_menu, help_menu, view_menu};
use super::playing::play_state;
use super::tabs_view::{View, view_name};
use super::{MAX_PANEL_PART, SounderApp};
use crate::gui::{
    arrangement, browser, engine_load, file, info, line_light, mixer, session, transport,
};
use crate::settings::{LightMode, ViewTab};

/// The default width of the browser in points.
const BROWSER_WIDTH: f32 = 260.0;

/// The smallest width of the browser in points.
const MIN_BROWSER_WIDTH: f32 = 180.0;

/// The places of the panels in this frame.
pub(super) struct Areas {
    transport: egui::Rect,
    status: egui::Rect,
    /// The browser, or `None` if it does not show in the main window.
    browser: Option<egui::Rect>,
    detail: egui::Rect,
    /// The part that the bars leave free for the view.
    pub(super) free: egui::Rect,
}

impl Areas {
    /// Tell if `position` is on the browser of the main window.
    pub(super) fn on_browser(&self, position: egui::Pos2) -> bool {
        self.browser.is_some_and(|rect| rect.contains(position))
    }
}

/// What the info view shows. It comes from the last frame.
#[derive(Default)]
pub(in crate::gui) struct InfoView {
    /// The text of a control, or `None`.
    text: Option<String>,
    /// The part of the window under the pointer.
    area: Option<info::Area>,
}

impl InfoView {
    /// The text of the control under the pointer.
    pub(in crate::gui) fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }
}

impl SounderApp {
    /// Show the panels from the edges to the center, and give their places.
    pub(super) fn show_panels(&mut self, ui: &mut Ui, frame: &mut FrameState) -> Areas {
        let transport = self.transport_panel(ui, frame);
        self.notes
            .show_park(&frame.ctx, &frame.controller, &mut frame.actions);
        let status = line_light::show_panel(egui::Panel::bottom("status"), ui, |ui| {
            self.status_bar(ui, &mut frame.controller, &mut frame.actions);
        });
        self.info_panel(ui);
        self.run_start_choices(frame);
        let press = frame.ctx.input(|i| {
            i.pointer
                .primary_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
                .filter(|position| !self.notes.park_covers(*position))
        });
        self.focus_by_click(press);
        let browser = self.browser_panel(ui, frame);
        let FrameState {
            controller,
            actions,
            ..
        } = frame;
        let detail = self.detail_panel(ui, controller, press, actions);
        self.agents.proposal_bar(ui, actions);
        let agent_tab = self.tabs.contains(ViewTab::Agent);
        self.agents.panel(ui, controller, agent_tab, actions);
        self.tab_bar(ui, controller, actions);
        // The part of the window that the bars leave free. In a small window, the view paints
        // more than this and the bars cover the rest.
        let free = ui.available_rect_before_wrap();
        let _view = egui::CentralPanel::default().show(ui, |ui| self.view_panel(ui, frame));
        #[cfg(test)]
        {
            self.layout_rects = (_view.response.rect, detail);
        }
        Areas {
            transport,
            status: status.response.rect,
            browser,
            detail,
            free,
        }
    }

    /// Show the transport bar with the menus, and give its place.
    fn transport_panel(&mut self, ui: &mut Ui, frame: &mut FrameState) -> egui::Rect {
        let FrameState {
            ctx,
            controller,
            actions,
            file_request,
            ..
        } = frame;
        line_light::show_panel(egui::Panel::top("transport"), ui, |ui| {
            let mut menu_keys = Vec::new();
            let mut view_choice = None;
            let mut help_choice = None;
            let zoom = self.settings.saved().zoom;
            let detail_shown = !self.detail_state().hidden;
            let light = self.settings.saved().line_light.mode != LightMode::Off;
            let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            if let Some(request) = file::menu(ui, &mut self.file, |ui| {
                menu_keys = edit_menu(ui, self.again.last(), actions);
                view_choice = view_menu(ui, zoom, (fullscreen, detail_shown, light));
                help_choice = help_menu(ui, self.updates.online());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.notes.button(ui, controller);
                    self.monitor
                        .buttons(ui, controller, self.settings.saved(), actions);
                    engine_load::show(ui, controller, &mut self.engine_load, actions);
                });
            }) {
                *file_request = Some(request);
            }
            self.keys.press(menu_keys);
            if let Some(shortcut) = view_choice {
                self.shortcut(ctx, shortcut, controller, actions, file_request);
            }
            match help_choice {
                Some(HelpChoice::Window(shortcut)) => {
                    self.shortcut(ctx, shortcut, controller, actions, file_request);
                }
                Some(HelpChoice::WhatsNew) => self.help.whats_new = true,
                Some(HelpChoice::CheckVersion) => {
                    let mut choices = self.settings.saved().updates.clone();
                    self.updates.check_now(ctx, &mut choices);
                    self.keep_update_choices(choices);
                    self.help.open_at("Global");
                }
                None => {}
            }
            let automation = transport::RecordButtons {
                arrangement: controller.is_arrangement_recording(),
                write: controller.automation_write(),
                latch: controller.automation_latch(),
                overrides: controller.has_automation_overrides(),
                overdub: controller.overdub(),
                count_in: controller.count_in(),
                count_in_beats: controller.count_in_beats(),
                punch: controller.punch(),
                can_capture: controller.can_capture(),
                quantization: controller.record_quantization(),
                all_passes: controller.loop_record_all_passes(),
                open_recorded_clip: self.settings.saved().open_recorded_clip,
            };
            transport::show(
                ui,
                controller,
                automation,
                &self.record_press(controller),
                play_state(controller),
                actions,
            );
            ui.add_space(4.0);
        })
        .response
        .rect
    }

    /// Show the info view, if the user wants it.
    fn info_panel(&mut self, ui: &mut Ui) {
        if self.settings.saved().show_info {
            let meter = (self.frame_times).text(self.settings.saved().show_frame_times);
            info::panel(ui, self.info.text(), self.info.area, meter.as_deref());
        }
    }

    /// Show the browser at the left or in its own window. Give its place in the main window.
    fn browser_panel(&mut self, ui: &mut Ui, frame: &mut FrameState) -> Option<egui::Rect> {
        let FrameState {
            ctx,
            controller,
            actions,
            ..
        } = frame;
        if let Some(text) = controller.take_try_problem() {
            self.browser.tell(text);
        }
        // The browser takes the full height at the left: the list
        // shows more rows, and the detail area starts at its right side.
        let mut browser_rect = None;
        if let Some(item) = controller.take_kept_item() {
            self.item_added(&item);
        }
        let saved = self.settings.saved();
        if !saved.show_browser {
            // The next open of the browser sorts with the use counts of then.
            self.browser.renew_order();
        }
        if !(saved.show_browser && saved.browser_window) {
            // The next open of the browser window uses the saved state.
            self.browser_watch = None;
        }
        let saved = self.settings.saved();
        if saved.show_browser && saved.browser_window {
            self.browser_window(ctx, controller, actions);
        } else if saved.show_browser {
            let panel = egui::Panel::left("browser")
                .resizable(true)
                .default_size(BROWSER_WIDTH)
                .size_range(MIN_BROWSER_WIDTH..=ctx.content_rect().width() * MAX_PANEL_PART);
            let browser = line_light::show_sized_panel(panel, ui, |ui| {
                let shown = browser::Shown {
                    controller,
                    settings: self.settings.saved(),
                    track: self.selection.track(),
                    channel: self.devices.channel(),
                    window: false,
                };
                browser::show(ui, &mut self.browser, &shown, actions);
            });
            browser_rect = Some(browser.response.rect);
        }
        browser_rect
    }

    /// Show the active view or the content of the active tab.
    fn view_panel(&mut self, ui: &mut Ui, frame: &mut FrameState) {
        let FrameState {
            controller,
            actions,
            ..
        } = frame;
        match self.shown_view() {
            Some(View::Session) => {
                self.session.piano = session::PianoKeys {
                    on: self.keyboard.enabled,
                    plays_r: self.keyboard.plays(Key::R),
                };
                session::show(
                    ui,
                    controller,
                    &mut self.session,
                    self.selection.track(),
                    actions,
                );
                let row = self.session.mixer_row;
                if row != self.settings.saved().session_mixer_row {
                    self.update_settings(move |s| s.session_mixer_row = row);
                }
            }
            Some(View::Arrangement) => {
                let dragged = egui::DragAndDrop::payload::<(TrackId, usize)>(ui.ctx());
                self.arrangement.dragged_cells = dragged.map_or(0, |cell| {
                    self.session.dragged_cells(controller, *cell).len()
                });
                arrangement::show(
                    ui,
                    controller,
                    &mut self.arrangement,
                    self.meters.levels(),
                    self.keyboard.enabled,
                    actions,
                );
            }
            Some(View::Mixer) => {
                self.mixer.routing = self.settings.saved().mixer_routing;
                let keys = self.edit_key_owner(ui.ctx()) == view_name(View::Mixer);
                // After a project opens, nothing is selected, but the device
                // panel shows a channel: its strip has the frame.
                let shown = || self.devices.shown_channel(controller);
                let selected = Some(self.selected_channel().unwrap_or_else(shown));
                let shown = mixer::Shown {
                    controller,
                    meters: self.meters.levels(),
                    limiter_gain: self.meters.limiter_gain(),
                    selected,
                    keys,
                };
                mixer::show(ui, &mut self.mixer, &shown, actions);
                // The mark of a changed routing opens the rows.
                let routing = self.mixer.routing;
                if routing != self.settings.saved().mixer_routing {
                    self.update_settings(move |s| s.mixer_routing = routing);
                }
                self.save_strip_size(ui.ctx());
            }
            None => {
                let tab = self.active_tab();
                self.tab_content(ui, controller, tab, actions);
            }
        }
    }

    /// Keep the info text of the next frame: the text of the control under the pointer, or the
    /// part of the window under the pointer.
    pub(super) fn follow_pointer(&mut self, ctx: &egui::Context, areas: &Areas) {
        self.info.text = info::take(ctx);
        self.info.area = ctx.pointer_hover_pos().and_then(|position| {
            Some(if areas.transport.contains(position) {
                info::Area::Transport
            } else if areas.status.contains(position) {
                info::Area::Status
            } else if self.editor_rect.is_some_and(|rect| rect.contains(position)) {
                info::Area::Clip
            } else if areas.detail.contains(position) {
                info::Area::Devices
            } else if areas.browser.is_some_and(|rect| rect.contains(position)) {
                info::Area::Browser
            } else {
                match self.active_tab() {
                    ViewTab::Session => info::Area::Session,
                    ViewTab::Arrangement => info::Area::Arrangement,
                    ViewTab::Mixer => info::Area::Mixer,
                    ViewTab::Devices(_) | ViewTab::Patch(_) => info::Area::Devices,
                    ViewTab::TimelineClip(_) | ViewTab::SlotClip(..) => info::Area::Clip,
                    // The agent panel explains itself.
                    ViewTab::Agent => return None,
                }
            })
        });
    }
}
