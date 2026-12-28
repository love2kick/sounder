//! The edits that change the window too: undo and redo, "Again", copies and the clipboard.

use eframe::egui;
use sounder_engine::DeviceId;

use super::SounderApp;
use super::selection::track_ids;
use super::tabs_view::View;
use crate::controller::{ClipRef, Controller, bars_text, clips_word};
use crate::gui::actions::{Action, ClipAction, HistoryAction, RangeEdit};
use crate::gui::{actions, again};

impl SounderApp {
    /// Undo or redo with `action`, tell in the status bar what changed, and select
    /// the track of a step that added or removed one.
    pub(super) fn step_history(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        action: &HistoryAction,
    ) {
        let before = track_ids(controller);
        match actions::step_history(controller, action) {
            Ok(text) => {
                match text {
                    Some(text) => self.tell(ctx, text, false),
                    None => self.status_note = None,
                }
                self.select_after_step(controller, &before);
            }
            Err(text) => self.add_error(text),
        }
    }

    /// Select the next object for the command `repeat` and scroll to it.
    ///
    /// # Errors
    ///
    /// Gives a text if there is no next object.
    fn next_object(
        &mut self,
        controller: &mut Controller,
        repeat: &again::Repeat,
    ) -> Result<again::Object, String> {
        match repeat {
            again::Repeat::Console(_) => {
                Err("A console line has no next object. F4 runs the line again.".into())
            }
            again::Repeat::Device(_) => Err("Select the next device first.".into()),
            again::Repeat::PasteClips | again::Repeat::PasteSlots => {
                Err("Click the next place first, then press F4 to paste there.".into())
            }
            again::Repeat::Track(_) => {
                let track = self.selection.track().ok_or("Select a track first.")?;
                let next = again::track_below(controller, track).ok_or_else(|| {
                    format!(
                        "No next track after {}.",
                        again::track_name(controller, track)
                    )
                })?;
                self.select_with_keys(controller, next);
                self.arrangement.reveal_track(next);
                Ok(again::Object::Track(next))
            }
            again::Repeat::Clip(_) => {
                let (track, next) = match self.work_clip(controller) {
                    Some(ClipRef::Slot(track, scene)) => {
                        let next = again::slot_below(controller, (track, scene));
                        (
                            track,
                            next.map(|(track, scene)| ClipRef::Slot(track, scene)),
                        )
                    }
                    clip => {
                        let selected = clip.and_then(|clip| match clip {
                            ClipRef::Timeline(id) => controller.project().clip(id),
                            ClipRef::Slot(..) => None,
                        });
                        let place = selected.map(|(track, clip)| (track, clip.start()));
                        // The last command can put a new clip in the place of its clip.
                        let last = || {
                            let shown = self.shown_view() == Some(View::Arrangement);
                            let track = self.selection.track();
                            let place = self.again.place().filter(|_| shown);
                            place.filter(|(of, _)| track.is_none_or(|track| track == *of))
                        };
                        let (track, start) = place.or_else(last).ok_or("Select a clip first.")?;
                        let next = again::clip_beside(controller, track, start, true);
                        (track, next.map(ClipRef::Timeline))
                    }
                };
                let next = next.ok_or_else(|| {
                    format!("No next clip on {}.", again::track_name(controller, track))
                })?;
                self.show_clip(controller, next);
                Ok(again::Object::Clip(next))
            }
        }
    }

    /// Paste clips on the timeline or copy them as Ctrl+drag does, and select the new clips.
    ///
    /// # Errors
    ///
    /// Gives a message if the clips cannot go there.
    pub(super) fn put_copies(
        &mut self,
        controller: &mut Controller,
        action: &ClipAction,
    ) -> Result<(), String> {
        match *action {
            ClipAction::CopyBy(ref clips, ticks, rows) => {
                let ids = controller.copy_clips_by(clips, ticks, rows)?;
                self.arrangement.select_copies(controller, &ids);
                let count = clips_word(ids.len());
                self.show_done(controller, format!("{count} copied."));
            }
            ClipAction::Paste(track, at) => {
                let ids = controller.paste_clip(track, at)?;
                let settings = controller.settings();
                let places: Vec<_> = ids
                    .iter()
                    .filter_map(|id| controller.project().clip(*id))
                    .map(|(track, clip)| (track, clip.id, clip.start(), clip.end(settings.tempo)))
                    .collect();
                self.arrangement.select_pasted(&places);
                if let Some(&first) = ids.first() {
                    self.editor.open(ClipRef::Timeline(first));
                    let bar = sounder_core::time::MusicalPosition::from_ticks(
                        at,
                        settings.time_signature,
                    )
                    .bar;
                    let what = if ids.len() == 1 {
                        String::from("Pasted")
                    } else {
                        format!("Pasted {} clips", ids.len())
                    };
                    self.show_toast(format!("{what} at bar {bar}"), ClipRef::Timeline(first));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The object of `repeat` in the selection of the window.
    fn again_object(
        &self,
        controller: &Controller,
        repeat: &again::Repeat,
    ) -> Option<again::Object> {
        match repeat {
            again::Repeat::Clip(_) => self.work_clip(controller).map(again::Object::Clip),
            again::Repeat::Track(_) => self.selection.track().map(again::Object::Track),
            again::Repeat::Device(_) => again::device_object(self.devices.selected_device()),
            again::Repeat::PasteClips => {
                let shown = self.shown_view() == Some(View::Arrangement);
                let play = controller.settings().position;
                let place = self.arrangement.paste_place(play).filter(|_| shown);
                place.map(|(track, at)| again::Object::Insert(track, at))
            }
            again::Repeat::PasteSlots => {
                let shown = self.shown_view() == Some(View::Session);
                let (track, scene) = self.session.selected_slot().filter(|_| shown)?;
                Some(again::Object::Cell(track, scene))
            }
            again::Repeat::Console(_) => None,
        }
    }

    /// Run the last command again for the selected object, or select the next object
    /// (`next`) and run it there. The status bar tells what ran, or why nothing ran.
    pub(super) fn run_again(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        next: bool,
    ) {
        let Some(repeat) = self.again.last().cloned() else {
            self.tell(ctx, again::NOTHING_YET.into(), true);
            return;
        };
        let object = if next {
            match self.next_object(controller, &repeat) {
                Ok(object) => Some(object),
                Err(text) => {
                    self.tell(ctx, text, true);
                    return;
                }
            }
        } else {
            self.again_object(controller, &repeat)
        };
        let step = match repeat.step(controller, object) {
            Ok(step) => step,
            Err(need) => {
                let text = format!("Again: '{}' needs {need}.", repeat.name());
                self.tell(ctx, text, true);
                return;
            }
        };
        let place = object.map(|object| again::object_name(controller, object));
        let place = place.map_or_else(String::new, |name| format!(" on {name}"));
        if let Some(again::Object::Clip(clip)) = object {
            self.again.keep_place(controller, clip);
        }
        // Each run is one undo step, also directly after the command.
        controller.end_edit();
        let before = (controller.last_edit(), controller.project().revision());
        let action = match step {
            again::Step::Action(action) => Some(action),
            again::Step::Notes(clip, command) => {
                controller.midi_clip(clip).and_then(|(_, midi)| {
                    let seed = ctx.input(|input| input.time.to_bits());
                    self.editor.again(clip, &midi, command, seed)
                })
            }
            again::Step::Nothing => None,
        };
        // All selected clips, as the first run did. The clip of the editor can be another one.
        let all = self.arrangement.selection();
        let action = match action {
            Some(Action::Clip(ClipAction::Duplicate(id))) if all.contains(&id) => {
                Some(Action::Clip(ClipAction::DuplicateAll(all)))
            }
            Some(Action::Clip(ClipAction::CopyBy(ids, ticks, rows))) if all.contains(&ids[0]) => {
                Some(Action::Clip(ClipAction::CopyBy(all, ticks, rows)))
            }
            action => action,
        };
        let result = match (&repeat, action) {
            (again::Repeat::Console(line), _) => self
                .run_console_line(controller, line, self.agent_input)
                .map(|_| ()),
            (_, Some(Action::Clip(action @ (ClipAction::Paste(..) | ClipAction::CopyBy(..))))) => {
                self.put_copies(controller, &action)
            }
            (_, Some(action)) => actions::apply(controller, action),
            (_, None) => Ok(()),
        };
        controller.end_edit();
        let after = (controller.last_edit(), controller.project().revision());
        match result {
            Err(text) => self.add_error(text),
            Ok(()) if before == after && !repeat.may_wait() => {
                let text = format!("Again: '{}' changes nothing{place}.", repeat.name());
                self.tell(ctx, text, true);
            }
            Ok(()) => {
                let text = format!("Again: {}{place}", repeat.name());
                self.tell(ctx, text, false);
            }
        }
    }

    /// Run a copy, a cut or a time range edit and show its result.
    pub(super) fn run_clipboard(&mut self, controller: &mut Controller, action: ClipAction) {
        let signature = controller.settings().time_signature;
        let result = match action {
            ClipAction::Copy(ids) => controller.copy_clips(&ids).map(|n| {
                format!(
                    "Copied {}. Ctrl+V pastes at the insert marker.",
                    clips_word(n)
                )
            }),
            ClipAction::Cut(ids) => controller.cut_clips(&ids).map(|n| {
                self.arrangement.clear_selection();
                format!("Cut {}. Ctrl+V pastes at the insert marker.", clips_word(n))
            }),
            ClipAction::Range(edit, tracks, start, end) => {
                let bars = format!("({})", bars_text(end - start, signature));
                match edit {
                    RangeEdit::Copy => controller
                        .copy_range(&tracks, start, end)
                        .map(|n| format!("Copied {} {bars}. Ctrl+V pastes them.", clips_word(n))),
                    RangeEdit::Cut => controller.cut_range(&tracks, start, end).map(|n| {
                        self.arrangement.clear_selection();
                        format!("Cut {} {bars}. Ctrl+V pastes them.", clips_word(n))
                    }),
                    RangeEdit::Delete => {
                        controller.delete_range(&tracks, start, end);
                        self.arrangement.clear_selection();
                        Ok(format!("Deleted the time selection {bars}."))
                    }
                    RangeEdit::InsertTime => {
                        controller.insert_time(&tracks, start, end - start);
                        Ok(format!("Inserted silence {bars}."))
                    }
                    RangeEdit::DeleteTime => {
                        if controller.delete_time(start, end) {
                            self.arrangement.clear_selection();
                            Ok(format!(
                                "Deleted the time {bars} on all tracks. The later clips, \
                                 automation and locators moved earlier."
                            ))
                        } else {
                            Err(format!(
                                "Delete time: nothing comes after the time selection {bars}."
                            ))
                        }
                    }
                    RangeEdit::Duplicate => {
                        controller.duplicate_range(&tracks, start, end).map(|ids| {
                            self.arrangement.move_range(end - start);
                            format!("Duplicated {} {bars}.", clips_word(ids.len()))
                        })
                    }
                }
            }
            _ => return,
        };
        self.show_result(controller, result);
    }

    /// Cut a device and show the result.
    pub(super) fn cut_device(&mut self, controller: &mut Controller, id: DeviceId) {
        let result = controller
            .cut_device(id)
            .map(|name| format!("Cut {name}. Ctrl+V pastes it into a device chain."));
        self.show_result(controller, result);
    }

    /// Show the text of an edit, or its error.
    fn show_result(&mut self, controller: &Controller, result: Result<String, String>) {
        match result {
            Ok(text) => self.show_done(controller, text),
            Err(text) => self.add_error(text),
        }
    }
}
