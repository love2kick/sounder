//! The first steps of a frame: the window follows the engine, the agents and the project.

use eframe::egui;

use super::SounderApp;
use super::frame::FrameState;
use crate::controller::{ClipRef, Controller, Notice, NoticeKind};
use crate::gui::{track_name, ui_driver, wake_watch};
use crate::settings::{DetailTab, SpaceStart};

impl SounderApp {
    /// Follow what happened since the last frame: the engine, the agents and the project.
    pub(super) fn follow_work(&mut self, frame: &mut FrameState) {
        let seconds = self.frame_times.begin(frame.start);
        self.follow_engine(frame);
        self.poll_agents(frame);
        self.follow_project(frame);
        self.follow_new_tracks(&mut frame.controller);
        self.keep_agents_out_of_settings(&frame.ctx);
        self.open_recorded_clip(&mut frame.controller);
        self.meters.update(&mut frame.controller, seconds);
        frame.counts_in =
            (self.meters).move_lines(&frame.ctx, &frame.controller, self.settings.saved());
        self.escape_closes_window(&frame.ctx);
        self.keep_window_state(frame);
        self.watch_close_and_title(&frame.ctx, &mut frame.controller);
        self.selection.drop_lost(frame.controller.project());
    }

    /// Read the news of the engine and show its messages.
    fn follow_engine(&mut self, frame: &mut FrameState) {
        let FrameState {
            ctx, controller, ..
        } = frame;
        if !controller.has_surface_waker() {
            let waker = ctx.clone();
            controller.set_surface_waker(std::sync::Arc::new(move || waker.request_repaint()));
        }
        if self.wake_watch.is_none() {
            self.wake_watch = wake_watch::WakeWatch::start(ctx.clone(), controller.wake());
        }
        controller.note_selected_track(self.selection.track());
        controller.tick();
        for notice in controller.take_notices() {
            self.add_notice(notice);
        }
        self.tell_midi_news(ctx, controller);
    }

    /// Show the news about the MIDI ports in the status bar and keep them in the log. The lights
    /// of the ports need frames only while they show.
    fn tell_midi_news(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        controller.show_midi_lights(self.windows.midi || self.settings.shows_midi());
        let news = controller.take_midi_news();
        if news.is_empty() {
            return;
        }
        self.tell(ctx, news.join(" "), false);
        for text in news {
            self.add_notice(Notice {
                kind: NoticeKind::Log,
                text,
            });
        }
    }

    /// Run the calls of the agents.
    fn poll_agents(&mut self, frame: &mut FrameState) {
        let FrameState {
            ctx, controller, ..
        } = frame;
        self.agents.sync(ctx, self.settings.saved());
        let polled = self.agents.poll(ctx, controller);
        for notice in polled.notices {
            self.add_notice(notice);
        }
        // The input of the window tools comes in the input hook of this frame.
        self.agent_input = ui_driver::busy(ctx);
        if let Some(view) = polled.view {
            self.agent_input = true;
            self.activate_tab(controller, view.tab());
        }
    }

    /// Follow the project of the controller: its tabs, its view and the place of the song.
    fn follow_project(&mut self, frame: &mut FrameState) {
        let FrameState {
            ctx, controller, ..
        } = frame;
        let loaded = self.shown_project.is_other(controller);
        if loaded {
            self.save_project_view();
        }
        self.sync_tabs(controller);
        self.follow_project_view(controller, loaded);
        // A jump of the song moves the start marker: Space starts there.
        if let Some(position) = controller.take_located() {
            self.arrangement.set_start_marker(position);
        }
        let pauses = self.settings.saved().space_starts_at == SpaceStart::PlayPosition;
        self.arrangement.follow_song(controller, pauses);
        let (playing, marker) = (
            controller.settings().playing,
            self.arrangement.start_marker(),
        );
        self.notes.follow_marker(playing, marker);
        if loaded {
            self.selection.forget_added();
            track_name::close(ctx);
            self.notes.new_project();
            self.again.new_project();
            // An "Undo" must not put the notes of the old project into this one.
            self.toasts.drop_note_undo();
        }
    }

    /// Close the Settings window when an agent works in the window.
    fn keep_agents_out_of_settings(&mut self, ctx: &egui::Context) {
        // The window tools act like the mouse: an agent must not change the
        // settings, for example the folders that agents can use.
        if self.settings.open && ui_driver::busy(ctx) {
            self.settings.open = false;
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text: "Agents cannot use the Settings window. Change the settings yourself.".into(),
            });
        }
    }

    /// Open the clip of a recording that ended, if the user wants it.
    fn open_recorded_clip(&mut self, controller: &mut Controller) {
        if let Some(&(track, scene)) = controller.take_recorded_slots().last()
            && self.settings.saved().open_recorded_clip
        {
            self.editor.open(ClipRef::Slot(track, scene));
            self.show_detail(DetailTab::Clip);
        }
    }

    /// Keep the state of the window, the browser and the monitor in the settings.
    fn keep_window_state(&mut self, frame: &mut FrameState) {
        let FrameState {
            ctx, controller, ..
        } = frame;
        if let Some(state) = self.window_watch.update(ctx) {
            self.update_settings(move |s| s.window = Some(state));
        }
        if self.browser.save_due(ctx, self.settings.saved()) {
            self.save_browser();
        }
        self.keep_candidates(controller);
        self.keep_monitor_choices(controller);
        self.keep_program_mappings(controller);
        self.keep_midi_choices(controller);
    }
}
