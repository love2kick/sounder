//! The windows over the panels, in the order in which they show.

use super::SounderApp;
use super::frame::FrameState;
use super::panels::Areas;
use crate::controller::{Notice, NoticeKind};
use crate::gui::actions::{Action, AutomationAction, TrackAction};
use crate::gui::{
    eq_panel, history_picture, large_view, midi, notes, panel_window, patch_window, scope_choice,
    synth_window, tools, track_name,
};

impl SounderApp {
    /// Show the questions, the messages and the windows over the panels.
    pub(super) fn show_overlays(&mut self, frame: &mut FrameState, areas: &Areas) {
        self.show_questions(frame);
        let FrameState {
            ctx,
            controller,
            actions,
            file_request,
            ..
        } = frame;
        if actions.is_empty() {
            self.note_idle_keys(ctx, controller);
        }
        self.toasts.note_click(ctx);
        self.windows.messages |= self.toasts.show(ctx, areas.free, controller, actions);
        self.log_window(ctx);
        self.console_window(ctx);
        if let Some(id) = self.startup.large.take() {
            panel_window::open_device(ctx, id);
        }
        large_view::show(ctx, controller, actions);
        patch_window::show(ctx, controller, actions);
        let favorites = &self.settings.saved().favorites;
        synth_window::show(ctx, controller, favorites, actions);
        eq_panel::end_listening(ctx, controller, actions);
        history_picture::send_asked(ctx, controller, actions);
        scope_choice::send(ctx, controller, actions);
        self.help_window(ctx, controller, actions, file_request);
        self.sheet_window(ctx);
        self.palette(ctx, controller, actions, file_request);
        self.show_choosers(frame);
        self.whats_new_window(&frame.ctx);
        self.show_updates(&frame.ctx, areas.free);
        self.show_editor_message();
        self.show_work_windows(frame);
        self.follow_pointer(&frame.ctx, areas);
        self.show_setting_windows(frame);
    }

    /// Delete the selected track, and show the windows that ask for a name or a place.
    fn show_questions(&mut self, frame: &mut FrameState) {
        let FrameState {
            ctx,
            controller,
            actions,
            ..
        } = frame;
        // The view takes the selected points of a lane in this frame.
        let points = |action: &Action| {
            matches!(
                action,
                Action::Automation(AutomationAction::RemovePoints(..))
            )
        };
        if self.delete_key_removes_track(ctx)
            && !actions.iter().any(points)
            && let Some(track) = self.selection.take_track()
        {
            actions.push(TrackAction::Remove(track).into());
        }
        track_name::keep_lost(ctx, controller.project(), actions);
        self.rename.show(ctx, actions);
        self.make_song_window(ctx, controller, actions);
    }

    /// Show the windows "Add automation" and "Add instrument".
    fn show_choosers(&mut self, frame: &mut FrameState) {
        let FrameState {
            ctx,
            controller,
            actions,
            ..
        } = frame;
        if let Some(choice) = self.startup.automation.take() {
            self.start_automation(controller, &choice, actions);
        }
        self.automation.show(ctx, controller, actions);
        if let Some(choice) = self
            .startup
            .sound
            .take_if(|_| !self.arrangement.rows_are_empty())
        {
            self.start_sounds(ctx, controller, &choice);
        }
        if self.sounds.is_open() {
            // The browser can be hidden: the window needs its catalog too.
            let saved = self.settings.saved();
            self.browser.update_catalog(ctx, controller, saved);
            let (catalog, recent) = (self.browser.catalog(), &saved.recent);
            self.sounds.show(ctx, controller, catalog, recent, actions);
        }
        self.end_lost_try(controller, actions);
    }

    /// Show the message of the clip editor.
    fn show_editor_message(&mut self) {
        if let Some(text) = self.editor.take_message() {
            match self.editor.clip() {
                Some(clip) => self.show_toast(text, clip),
                None => self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text,
                }),
            }
        }
    }

    /// Show the mappings, the undo history, the notes and the monitor.
    fn show_work_windows(&mut self, frame: &mut FrameState) {
        let FrameState {
            ctx,
            controller,
            actions,
            ..
        } = frame;
        tools::mappings_window(ctx, &mut self.windows.mappings, controller, actions);
        tools::history_window(ctx, &mut self.windows.history, controller, actions);
        let here = self.work_place(controller);
        let keys = self.windows.has_focus(notes::TITLE);
        let last = self.settings.saved().show_last_work;
        self.notes
            .window(ctx, controller, here, (last, keys), actions);
        self.monitor.window(ctx, controller, actions);
    }

    /// Show the settings, the plugin parameters, the wavetable editor, the files and the MIDI
    /// window.
    fn show_setting_windows(&mut self, frame: &mut FrameState) {
        let FrameState {
            ctx,
            controller,
            actions,
            file_request,
            ..
        } = frame;
        self.settings
            .show(ctx, controller, &self.agents.state_text());
        self.plugin_params.show(ctx, controller, actions);
        self.wave_editor.show(ctx, controller, actions);
        if let Some(request) = file_request.take() {
            self.file_request(ctx, controller, request);
        }
        self.file_windows(ctx, controller);
        let saved_in_scale = self.settings.saved().keys_in_scale;
        let mut in_scale = saved_in_scale;
        midi::window(
            ctx,
            &mut self.windows.midi,
            controller,
            &mut self.midi_ports,
            (&mut self.keyboard, &mut in_scale),
            actions,
        );
        if in_scale != saved_in_scale {
            self.update_settings(|s| s.keys_in_scale = in_scale);
        }
    }
}
