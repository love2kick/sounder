//! The actions of a frame: the window runs its own ones, the controller all others.

mod browsing;
mod editing;
mod opening;
mod presses;

use sounder_ui::wheel;

use crate::controller::{Controller, Notice, NoticeKind};
use crate::gui::actions::{
    Action, AnalyzerAction, MixerAction, TrackAction, TransportAction, WindowAction,
};
use crate::gui::app::SounderApp;
use crate::gui::app::frame::FrameState;
use crate::gui::app::playing::silent_play_hint;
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
        self.run_presses(frame);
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

    /// Run one action: the window its own ones, the controller the others.
    fn run_action(&mut self, frame: &mut FrameState, mut action: Action) {
        if self.refuses_mapping(&action) {
            return;
        }
        let controller = &mut frame.controller;
        if let Action::Transport(play @ (TransportAction::PlayStart | TransportAction::Continue)) =
            action
        {
            action = self.play_action(controller, play == TransportAction::Continue);
        }
        if matches!(action, Action::Window(WindowAction::Record)) {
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
        match action {
            Action::Window(action) => self.run_window_action(frame, action),
            action => self.run_edit(frame, action),
        }
    }

    /// Run an action that only the window knows.
    fn run_window_action(&mut self, frame: &mut FrameState, action: WindowAction) {
        let FrameState {
            ctx, controller, ..
        } = frame;
        match action {
            WindowAction::Dialog(action) => self.open_dialog(frame, action),
            WindowAction::Show(action) => self.show_part(frame, action),
            WindowAction::AskName(action) => self.ask_name(frame, action),
            WindowAction::Select(action) => self.select_object(frame, action),
            WindowAction::Browser(action) => self.change_browser(frame, action),
            WindowAction::Note(action) => self.change_notes(ctx, controller, action),
            WindowAction::Again(next) => {
                self.run_again(ctx, controller, next);
                // The note command of this run is the kept one.
                self.editor.take_done();
            }
            // `run_action` gave the target in place of it.
            WindowAction::Record => {}
            WindowAction::EngineFix(fix) => self.fix_engine(controller, fix),
            WindowAction::OpenRecordedClip(open) => {
                self.update_settings(|s| s.open_recorded_clip = open);
            }
            WindowAction::DefaultMidiTrack(path) => self.set_default_midi_track(controller, path),
            WindowAction::Listen(step) => self.change_monitor(ctx, controller, step),
            WindowAction::Agent(step) => {
                if let Some(notice) = self.agents.act(step, controller) {
                    self.add_notice(notice);
                }
            }
        }
    }

    /// Run an action that the controller knows. For some of them the window does more:
    /// it selects the result, tells it or keeps a setting.
    fn run_edit(&mut self, frame: &mut FrameState, action: Action) {
        self.prepare_edit(&mut frame.controller, &action);
        let left = self
            .edit_clips(frame, action)
            .and_then(|action| self.edit_song(frame, action))
            .and_then(|action| self.use_sound(frame, action));
        if let Some(action) = left {
            self.apply_action(&mut frame.controller, action);
        }
    }

    /// Do what the window does before the controller runs `action`.
    fn prepare_edit(&mut self, controller: &mut Controller, action: &Action) {
        self.keys_for_recording(controller, action);
        match *action {
            Action::Transport(TransportAction::ArrangementRecord(true)) => {
                self.go_to_start_marker(controller);
            }
            Action::Transport(TransportAction::Play) => {
                if let Some(text) = silent_play_hint(controller) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Info,
                        text,
                    });
                }
            }
            Action::Analyzer(AnalyzerAction::EqStartPoints(points)) => {
                self.update_settings(|s| s.eq_start_points = points);
            }
            Action::Mixer(MixerAction::CueVolume(db)) => {
                self.update_settings(|s| s.cue_volume = db);
            }
            _ => {}
        }
    }

    /// Run an action of the controller, and show its result.
    fn apply_action(&mut self, controller: &mut Controller, action: Action) {
        let done = action.undo_text(controller.project());
        let added = browser::added_item(&action);
        // The track beside a new track, and the words for its place.
        let new = match action {
            Action::Track(TrackAction::Add(_, after))
            | Action::Track(TrackAction::AddDefaultMidi(after)) => {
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
