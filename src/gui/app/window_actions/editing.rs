//! The edits that also change the selection or the tabs of the window.

use crate::controller::{ArrangePlace, ClipRef, Controller, GridPart};
use crate::gui::actions::{
    Action, ClipAction, DeviceAction, EditAction, MidiClipAction, SceneAction, SectionEdit,
    SlotAction, SongAction, TrackAction,
};
use crate::gui::app::SounderApp;
use crate::gui::app::frame::FrameState;
use crate::gui::app::playing::capture_text;
use crate::gui::app::song_window::MakeSong;
use crate::gui::app::tabs_view::View;
use crate::gui::{actions, again};
use crate::settings::DetailTab;

impl SounderApp {
    /// Edit clips and tracks, and select the result.
    /// Give an action of another kind back.
    pub(super) fn edit_clips(&mut self, frame: &mut FrameState, action: Action) -> Option<Action> {
        let FrameState { controller, .. } = frame;
        match action {
            Action::Clip(
                action @ (ClipAction::Copy(_) | ClipAction::Cut(_) | ClipAction::Range(..)),
            ) => self.run_clipboard(controller, action),
            Action::Device(DeviceAction::Cut(id)) => self.cut_device(controller, id),
            Action::Slot(SlotAction::MoveBlock(..)) => self.move_slots(controller, &action),
            Action::Song(SongAction::Section(edit)) => self.edit_section(controller, edit),
            Action::Track(TrackAction::Drop(track, place)) => {
                match controller.drop_track(track, place) {
                    Ok(Some(text)) => self.show_done(controller, text),
                    Ok(None) => {}
                    Err(text) => self.add_error(text),
                }
            }
            Action::Clip(action @ (ClipAction::CopyBy(..) | ClipAction::Paste(..))) => {
                self.copy_or_paste(controller, action)
            }
            Action::MidiClip(MidiClipAction::Capture) => match controller.capture_midi() {
                Ok(ids) => {
                    if let Some(&id) = ids.first() {
                        let text = capture_text(controller, ClipRef::Timeline(id), ids.len());
                        self.show_toast(text, ClipRef::Timeline(id));
                    }
                }
                Err(text) => self.add_error(text),
            },
            Action::Slot(SlotAction::CaptureMidi(track, scene)) => {
                let clip = ClipRef::Slot(track, scene);
                match controller.capture_midi_to_slot(track, scene) {
                    Ok(()) => {
                        let text = capture_text(controller, clip, 1);
                        self.show_toast(text, clip);
                    }
                    Err(text) => self.add_error(text),
                }
            }
            Action::MidiClip(MidiClipAction::InsertOnTimeline(track, at, length)) => {
                match controller.insert_timeline_midi_clip(track, at, length) {
                    Ok(id) => {
                        self.editor.open(ClipRef::Timeline(id));
                        self.show_detail(DetailTab::Clip);
                    }
                    Err(text) => self.add_error(text),
                }
            }
            // The new drum track of a slice opens in the "Clip" tab.
            Action::Edit(EditAction::Slice(id, mode)) => match controller.slice_clip(id, mode) {
                Ok(track) => self.open_track_clip(controller, track),
                Err(text) => self.add_error(text),
            },
            other => return Some(other),
        }
        None
    }

    /// Copy lines between the grid and the arrangement, or step through the edits.
    /// Give an action of another kind back.
    pub(super) fn edit_song(&mut self, frame: &mut FrameState, action: Action) -> Option<Action> {
        let FrameState {
            ctx, controller, ..
        } = frame;
        match action {
            Action::Scene(SceneAction::ToArrangement(ref part, place)) => {
                self.copy_grid_part(controller, part, place);
            }
            Action::Slot(SlotAction::ToTrack(from, track, at)) => {
                let cells = self.session.dragged_cells(controller, from);
                let part = if cells.len() > 1 {
                    GridPart::Cells(cells)
                } else {
                    GridPart::CellOnTrack(from, track)
                };
                self.copy_grid_part(controller, &part, ArrangePlace::At(at));
            }
            Action::Scene(SceneAction::FromSection(section)) => {
                match controller.section_to_line(section) {
                    Ok(line) => {
                        self.activate_tab(controller, View::Session.tab());
                        self.session.show_scene(controller, line.scene);
                        self.show_done(controller, line.text);
                    }
                    Err(text) => self.add_error(text),
                }
            }
            Action::History(step) => self.step_history(ctx, controller, &step),
            other => return Some(other),
        }
        None
    }

    /// Make the song from the lines of the grid: ask first if the arrangement has content.
    pub(super) fn ask_make_song(&mut self, controller: &mut Controller) {
        if controller.arrangement_content().is_some() {
            self.make_song = Some(MakeSong {
                place: ArrangePlace::End,
                no_copy: None,
            });
        } else {
            let part = GridPart::AllLines;
            self.copy_grid_part(controller, &part, ArrangePlace::Replace);
        }
    }

    /// Move or copy a block of slots, and select it at its new place.
    fn move_slots(&mut self, controller: &mut Controller, action: &Action) {
        let Action::Slot(SlotAction::MoveBlock(tracks, rows, by, copy)) = action else {
            return;
        };
        let added = actions::add_slot_row(controller, action);
        match controller.move_slots(tracks, rows.clone(), *by, *copy) {
            Ok((tracks, rows)) => self.session.select_block(&tracks, rows),
            Err(text) => {
                actions::remove_slot_row(controller, added);
                self.add_error(text);
            }
        }
    }

    /// Change the sections of the song, and select the result.
    fn edit_section(&mut self, controller: &mut Controller, edit: SectionEdit) {
        match edit.apply(controller) {
            Ok((text, section)) => {
                self.arrangement.clear_selection();
                if let Some(section) = section {
                    self.arrangement.select_section(&section);
                }
                self.show_done(controller, text);
            }
            Err(text) => self.add_error(text),
        }
    }

    /// Copy or paste clips on the timeline, and keep the edit for "Again".
    fn copy_or_paste(&mut self, controller: &mut Controller, action: ClipAction) {
        let repeat = again::repeat_of(controller, &Action::Clip(action.clone()));
        match self.put_copies(controller, &action) {
            Ok(()) if self.agent_input => {}
            Ok(()) => self.again.last_is(repeat),
            Err(text) => self.add_error(text),
        }
    }
}
