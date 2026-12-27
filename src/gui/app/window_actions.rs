//! The actions of a frame: the window runs its own ones, the controller all others.

mod browsing;
mod editing;
mod opening;

use sounder_ui::wheel;

use crate::controller::{Controller, Notice, NoticeKind};
use crate::gui::actions::Action;
use crate::gui::app::SounderApp;
use crate::gui::app::frame::FrameState;
use crate::gui::app::selection::track_ids;
use crate::gui::{actions, again, browser};

impl SounderApp {
    /// Run the actions of the frame in their order.
    pub(super) fn run_actions(&mut self, frame: &mut FrameState) {
        // The plugins before the first action that can add one, if the window of
        // a new plugin opens: not for an agent that works in the window.
        let opens = self.settings.saved().open_plugin_windows && !self.agent_input;
        let mut plugins = None;
        self.keep_note_command(&frame.controller);
        if wheel::take_split(&frame.ctx) {
            frame.controller.end_edit();
        }
        for action in std::mem::take(&mut frame.actions) {
            if opens && plugins.is_none() && action.adds_plugin() {
                plugins = Some(frame.controller.plugin_list());
            }
            self.run_action(frame, action);
        }
        if let Some(before) = plugins {
            frame.controller.open_new_plugin_window(&before);
        }
    }

    /// Keep the note command that ran in the clip editor for "Again".
    fn keep_note_command(&mut self, controller: &Controller) {
        if let Some(command) = self.editor.take_done()
            && !self.agent_input
        {
            self.again.keep(again::Repeat::notes(command));
            if let Some(clip) = self.editor.clip() {
                self.again.keep_place(controller, clip);
            }
        }
    }

    /// Run one action: first the parts of the window, then the controller.
    fn run_action(&mut self, frame: &mut FrameState, mut action: Action) {
        let controller = &mut frame.controller;
        if matches!(action, Action::PlayStart | Action::Continue) {
            let go_on = matches!(action, Action::Continue);
            action = self.play_action(controller, go_on);
        }
        if matches!(action, Action::Record) {
            let press = self.record_press(controller);
            let Some(target) = press.action else {
                self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text: press.hint,
                });
                return;
            };
            action = target;
        }
        if matches!(action, Action::ArrangementRecord(true)) {
            self.go_to_start_marker(controller);
        }
        if let Action::EqStartPoints(points) = action {
            self.update_settings(|s| s.eq_start_points = points);
        }
        if let Action::CueVolume(db) = action {
            self.update_settings(|s| s.cue_volume = db);
        }
        let left = self
            .open_dialog(frame, action)
            .and_then(|action| self.open_part(frame, action))
            .and_then(|action| self.open_rename(frame, action))
            .and_then(|action| self.select_object(frame, action))
            .and_then(|action| self.edit_clips(frame, action))
            .and_then(|action| self.edit_song(frame, action))
            .and_then(|action| self.use_browser(frame, action))
            .and_then(|action| self.change_choice(frame, action));
        if let Some(action) = left {
            self.apply_action(&mut frame.controller, action);
        }
    }

    /// Run an action of the controller, and show its result.
    fn apply_action(&mut self, controller: &mut Controller, action: Action) {
        let done = actions::undo_text(controller.project(), &action);
        let added = browser::added_item(&action);
        // The track beside a new track, and the words for its place.
        let new = match action {
            Action::AddTrack(_, after) | Action::AddDefaultMidiTrack(after) => {
                let place = controller.place_next_to(after).ok();
                place.map(|place| (after, controller.place_text(&place)))
            }
            _ => None,
        };
        let before = track_ids(controller);
        let repeat = (!self.agent_input)
            .then_some(&action)
            .and_then(|action| again::repeat_of(controller, action));
        if repeat.is_some()
            && let Some(clip) = self.work_clip(controller)
        {
            self.again.keep_place(controller, clip);
        }
        match actions::apply(controller, action) {
            Ok(()) => {
                if let Some(repeat) = repeat {
                    self.again.keep(repeat);
                }
                if let Some(item) = added {
                    self.item_added(&item);
                }
                if let Some(text) = done {
                    self.show_done(controller, text);
                }
                if let Some((after, place)) = new {
                    self.note_added(controller, &before, after);
                    let mut tracks = controller.project().tracks().iter();
                    if let Some(track) = tracks.find(|t| !before.contains(&t.id)) {
                        let text = format!("{} added {place}", track.name);
                        self.show_done(controller, text);
                    }
                }
            }
            Err(text) => self.add_error(text),
        }
    }
}
