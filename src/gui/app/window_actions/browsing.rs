//! The actions of the browser and the choices of the window.

use std::path::PathBuf;

use crate::browser::BrowserItem;
use crate::controller::{Controller, Notice, NoticeKind, Place, TryRequest, TrySound};
use crate::gui::actions;
use crate::gui::actions::Action;
use crate::gui::app::SounderApp;
use crate::gui::app::frame::FrameState;
use crate::gui::app::playing::silent_play_hint;
use crate::gui::app::selection::track_ids;

impl SounderApp {
    /// Run an action of the browser or of a try.
    /// Give an action of another kind back.
    pub(super) fn use_browser(&mut self, frame: &mut FrameState, action: Action) -> Option<Action> {
        let FrameState { controller, .. } = frame;
        match action {
            Action::ShowBrowser(show) => {
                self.update_settings(move |s| s.show_browser = show);
            }
            Action::BrowserWindow(window) => {
                self.update_settings(move |s| {
                    s.browser_window = window;
                    s.show_browser = true;
                });
            }
            Action::HotSwap(place, name) => {
                self.hot_swap(controller, place, name);
            }
            Action::ClearHeardMarks => {
                self.browser.clear_heard();
            }
            Action::SortBrowser(_) | Action::ResetBrowserUses | Action::RestoreBrowserUses(_) => {
                self.change_browser_order(action);
            }
            Action::AddCandidate(_)
            | Action::RemoveCandidate(_)
            | Action::ClearCandidates
            | Action::RestoreCandidates(_) => {
                self.change_candidates(controller, action);
            }
            Action::FavoriteItem(key) => {
                self.update_settings(move |s| s.toggle_favorite(key.clone()));
            }
            Action::TrySound(ref request) => self.try_sound(controller, request),
            Action::KeepTry => {
                self.keep_try(controller);
            }
            Action::UseItem(ref item, place) => self.use_item(controller, &action, item, place),
            Action::MoveDeviceToChain {
                device,
                chain,
                position,
                copy,
            } => {
                let plan = controller.plan_device_drop(device, chain, position, copy);
                match controller.move_device_to_chain(device, chain, position, copy) {
                    Ok(id) => {
                        if let Ok(plan) = plan {
                            self.show_done(controller, plan.done);
                        }
                        self.select_new_device(controller, id);
                    }
                    Err(text) => self.add_error(text),
                }
            }
            // A new user preset or SysEx voices show in the browser.
            Action::SavePreset(..) | Action::SaveTrackPreset(..) => {
                self.browser.rescan();
                return Some(action);
            }
            other => return Some(other),
        }
        None
    }

    /// Change a choice of the window, the engine, the notes or the monitor.
    /// Give an action of another kind back.
    pub(super) fn change_choice(
        &mut self,
        frame: &mut FrameState,
        action: Action,
    ) -> Option<Action> {
        let FrameState {
            ctx, controller, ..
        } = frame;
        match action {
            Action::EngineFix(fix) => {
                self.fix_engine(controller, fix);
            }
            Action::OpenRecordedClip(open) => {
                self.update_settings(|s| s.open_recorded_clip = open);
            }
            Action::DefaultMidiTrack(path) => self.set_default_midi_track(controller, path),
            Action::Agent(step) => {
                if let Some(notice) = self.agents.act(step, controller) {
                    self.add_notice(notice);
                }
            }
            Action::AddNote(..)
            | Action::NoteDone(..)
            | Action::NoteText(..)
            | Action::RemoveNote(_)
            | Action::RemoveDoneNotes
            | Action::RestoreNotes(_)
            | Action::GoToNote(_) => {
                self.change_notes(ctx, controller, action);
            }
            Action::Listen(step) => {
                self.change_monitor(ctx, controller, step);
            }
            Action::Play => {
                if let Some(text) = silent_play_hint(controller) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Info,
                        text,
                    });
                }
                return Some(action);
            }
            other => return Some(other),
        }
        None
    }

    /// Try a sound, or tell why it cannot play.
    fn try_sound(&mut self, controller: &mut Controller, request: &TryRequest) {
        if let TrySound::Item(BrowserItem::Preset { device, .. }) = &request.sound
            && !controller.is_instrument_preset(device)
        {
            controller.explain_preset(&request.name, device);
        } else if let Err(text) = controller.try_sound(request.clone()) {
            if matches!(request.sound, TrySound::Item(BrowserItem::Sample(_))) {
                self.browser.tell(text);
            } else if !self.sounds.refuse(&text) {
                self.add_error(text);
            }
        }
    }

    /// Put a browser item at `place`, and select what came. `action` is the action for it.
    fn use_item(
        &mut self,
        controller: &mut Controller,
        action: &Action,
        item: &BrowserItem,
        place: Place,
    ) {
        controller.end_try_before(item, place);
        let plan = controller.plan_item_drop(item, place);
        let before = track_ids(controller);
        let added = actions::add_slot_row(controller, action);
        match controller.use_item_owner(item, place) {
            Ok(owner) => {
                self.item_added(item);
                if let Ok(plan) = plan {
                    self.show_done(controller, plan.done);
                }
                let start = match place {
                    Place::After(track)
                    | Place::Track(track)
                    | Place::Timeline(track, _)
                    | Place::Slot(track, _) => Some(track),
                    _ => None,
                };
                self.note_added(controller, &before, start);
                if let Some(sounder_plugin::Owner::Device(id)) = owner {
                    self.select_new_device(controller, id);
                }
            }
            Err(text) => {
                actions::remove_slot_row(controller, added);
                if !self.sounds.refuse(&text) {
                    self.add_error(text);
                }
            }
        }
    }

    /// Use a preset, or none, for each new MIDI track.
    fn set_default_midi_track(&mut self, controller: &mut Controller, path: Option<PathBuf>) {
        let checked = path
            .as_deref()
            .map_or(Ok(()), Controller::check_midi_track_preset);
        match checked {
            Ok(()) => {
                let text = match &path {
                    Some(path) => format!(
                        "Each new MIDI track is now a copy of '{}' (Ctrl+Shift+T).",
                        path.file_stem().unwrap_or_default().to_string_lossy()
                    ),
                    None => "New MIDI tracks have the instrument Synth again.".into(),
                };
                self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text,
                });
                controller.set_default_midi_track(path.clone());
                self.update_settings(move |s| s.default_midi_track.clone_from(&path));
            }
            Err(text) => self.add_error(text),
        }
    }
}
