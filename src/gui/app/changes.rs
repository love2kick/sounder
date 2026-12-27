//! The changes of the candidates, the monitor, the notes and the engine.

use eframe::egui;
use sounder_engine::Source;

use super::SounderApp;
use super::dialogs::DialogTarget;
use super::tabs_view::View;
use super::toasts::{NOTE_TOAST_SECONDS, Toast, ToastUndo};
use crate::controller::{Controller, NotePlace, Notice, NoticeKind};
use crate::gui::actions::Action;
use crate::gui::engine_load::EngineFix;
use crate::gui::monitor::MonitorAction;

impl SounderApp {
    /// Make the engine lighter as the user chose in the popup of the load
    /// warning. A new number of threads or block size goes into the settings.
    pub(super) fn fix_engine(&mut self, controller: &mut Controller, fix: EngineFix) {
        let result = match fix {
            EngineFix::Threads(threads) => {
                self.update_settings(move |s| s.threads = threads);
                controller.set_threads(threads)
            }
            EngineFix::BlockSize(size) => {
                self.update_settings(move |s| s.block_size = Some(size));
                controller.set_block_size(size);
                Ok(())
            }
            EngineFix::StopAllSound => {
                controller.stop_all_sound();
                Ok(())
            }
        };
        self.engine_load.open = false;
        if let Err(text) = result {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
    }

    /// Run an action for the candidates. A full list tells its reason in the browser.
    pub(super) fn change_candidates(&mut self, controller: &mut Controller, action: Action) {
        let list = controller.candidates_mut();
        let result = match action {
            Action::AddCandidate(key) => list.add(vec![key]),
            Action::RemoveCandidate(key) => list.remove(&key).map(|_| ()),
            Action::RestoreCandidates(keys) => list.restore(keys),
            Action::ClearCandidates => list.clear().map(|old| {
                let noun = if old.len() == 1 {
                    "candidate"
                } else {
                    "candidates"
                };
                self.put_toast(Toast {
                    text: format!("{} {noun} removed", old.len()),
                    kind: NoticeKind::Info,
                    clip: None,
                    undo: Some(ToastUndo::Candidates(old)),
                    hold: false,
                    until: None,
                    near: None,
                });
            }),
            _ => Ok(()),
        };
        if let Err(text) = result {
            self.browser.tell(text);
        }
        self.keep_candidates(controller);
    }

    /// The place of the work now, for a new note: the position that plays, else the start
    /// marker or the stop position, and the selected track. The grid of the Session view
    /// has no place in the song.
    pub(super) fn work_place(&self, controller: &Controller) -> NotePlace {
        let grid =
            controller.source() == Source::Grid && self.shown_view() != Some(View::Arrangement);
        let marker = self.arrangement.start_marker();
        let position = controller.settings().position;
        let stopped = self.notes.stopped_place(marker, position);
        controller.note_place((!grid).then_some(stopped), self.selected_track)
    }

    /// Run an action for the monitor. Nothing here is an edit of the project.
    pub(super) fn change_monitor(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        action: MonitorAction,
    ) {
        match action {
            MonitorAction::Dim(on) => controller.set_dim(on),
            MonitorAction::DimLevel(db) => controller.set_dim_db(db),
            MonitorAction::Mono(on) => controller.set_mono(on),
            MonitorAction::Reference(true) if controller.reference_file().is_none() => {
                self.open_file_dialog(ctx, DialogTarget::Reference(true));
            }
            MonitorAction::Reference(on) => {
                if let Err(text) = controller.hear_reference(on) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Info,
                        text,
                    });
                }
            }
            MonitorAction::ChooseFile => {
                self.open_file_dialog(ctx, DialogTarget::Reference(false));
            }
            MonitorAction::File(path) => controller.choose_reference(path),
            MonitorAction::Load => controller.load_reference(),
            MonitorAction::Seek(seconds) => controller.seek_reference(seconds),
            MonitorAction::Match(on) => controller.set_reference_match(on),
        }
    }

    /// Run an action for the notes of the project.
    pub(super) fn change_notes(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        action: Action,
    ) {
        let result = match action {
            Action::AddNote(text, mut place) => {
                // The track can go away while the person types.
                place.track = place
                    .track
                    .filter(|id| controller.project().track(*id).is_some());
                controller.add_note(&text, place).map(|_| {
                    if self.notes.saved(ctx, &text) {
                        self.put_toast(Toast {
                            text: "Note saved".into(),
                            kind: NoticeKind::Info,
                            clip: None,
                            undo: None,
                            hold: false,
                            until: Some(ctx.input(|i| i.time) + NOTE_TOAST_SECONDS),
                            near: None,
                        });
                    }
                })
            }
            Action::NoteDone(id, done) => controller.set_note_done(id, done),
            Action::NoteText(id, text) => controller.set_note_text(id, &text),
            Action::RemoveNote(id) => controller
                .remove_note(id)
                .map(|note| self.show_removed_notes(vec![note])),
            Action::RemoveDoneNotes => {
                let removed = controller.remove_done_notes();
                self.show_removed_notes(removed);
                Ok(())
            }
            Action::RestoreNotes(notes) => controller.restore_notes(notes),
            Action::GoToNote(id) => controller.go_to_note(id).map(|place| {
                if let Some(track) = place.track {
                    self.select_with_keys(controller, track);
                }
                if self.shown_view() == Some(View::Arrangement) {
                    if let Some(tick) = place.position {
                        self.arrangement.reveal_tick(tick);
                    }
                    if let Some(track) = place.track {
                        self.arrangement.reveal_track(track);
                    }
                }
            }),
            _ => Ok(()),
        };
        if let Err(text) = result {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
    }

    /// Tell that notes are gone, with an "Undo": the undo history has no notes.
    fn show_removed_notes(&mut self, notes: Vec<sounder_model::ProjectNote>) {
        let text = match notes.len() {
            1 => "Note removed".to_owned(),
            count => format!("{count} notes removed"),
        };
        self.put_toast(Toast {
            text,
            kind: NoticeKind::Info,
            clip: None,
            undo: Some(ToastUndo::Notes(notes)),
            hold: false,
            until: None,
            near: None,
        });
    }
}
