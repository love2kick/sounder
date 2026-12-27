//! The selected track, channel and clip of the window.

use eframe::egui::{self, Key};
use sounder_engine::{ChannelTarget, DeviceId, TrackId};

use super::SounderApp;
use super::tabs_view::View;
use crate::controller::{ClipRef, Controller, Notice, NoticeKind};
use crate::gui::{again, clip_editor};
use crate::settings::DetailTab;

impl SounderApp {
    /// Show the notes of a clip of `track` in the "Clip" tab (the button
    /// "✎ Notes" of the instrument box), or tell that the track has no clip.
    pub(super) fn edit_notes(&mut self, controller: &Controller, track: TrackId) {
        match clip_editor::track_clip(controller.project(), track, self.editor.clip()) {
            Some(clip) => {
                self.editor.open(clip);
                self.show_detail(DetailTab::Clip);
            }
            None => {
                let name = controller
                    .project()
                    .track(track)
                    .map_or_else(String::new, |t| t.name.clone());
                self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text: format!(
                        "{name} has no clip. Click \"+ 4 bars\" in an empty slot or \
                         double-click a timeline row of the track to make one."
                    ),
                });
            }
        }
    }

    /// Select a track and show its first timeline clip in the "Clip" tab.
    pub(super) fn open_track_clip(&mut self, controller: &Controller, track: TrackId) {
        self.select_track(track);
        if let Some(clip) = controller
            .project()
            .track(track)
            .and_then(|t| t.clips.first())
        {
            self.editor.open(ClipRef::Timeline(clip.id));
            self.show_detail(DetailTab::Clip);
        }
    }

    /// Show the track of `clip` in the Devices tab when no track is selected,
    /// so that the Clip tab and the Devices tab show the same track.
    pub(super) fn follow_clip_track(&mut self, controller: &Controller, clip: ClipRef) {
        if self.selected_track.is_some() {
            return;
        }
        let track = match clip {
            ClipRef::Slot(track, _) => Some(track),
            ClipRef::Timeline(id) => controller.project().clip(id).map(|(track, _)| track),
        };
        if let Some(track) = track {
            self.selected_bus = None;
            self.devices.show_channel(ChannelTarget::Track(track));
        }
    }

    /// Select a track that came since the last frame (from a menu, the
    /// browser, an agent or a duplicate), so that its device panel shows at
    /// once. A new project with many tracks selects nothing.
    pub(super) fn follow_new_tracks(&mut self, controller: &mut Controller) {
        let mut ids = track_ids(controller);
        let kept = self.known_tracks.iter().any(|id| ids.contains(id));
        // The track of a try is selected when the person keeps it.
        let tried = controller.trying().filter(|t| t.adds()).map(|t| t.track());
        ids.retain(|id| Some(*id) != tried);
        let new: Vec<TrackId> = ids
            .iter()
            .copied()
            .filter(|id| !self.known_tracks.contains(id))
            .collect();
        if let Some(&track) = new.last()
            && (kept || new.len() == 1)
        {
            self.select_with_keys(controller, track);
            if self.added.iter().any(|(id, _)| *id == track) {
                // The person goes on at the same time and in the same scene.
                self.arrangement.follow_track(track);
                self.session.follow_track(track);
            }
            // The device panel of the new track: its instrument, its pads. A
            // new track with an open clip (a slice) keeps the Clip tab.
            let clip_here = self.editor.clip().is_some_and(|clip| match clip {
                ClipRef::Slot(t, _) => t == track,
                ClipRef::Timeline(id) => controller
                    .project()
                    .clip(id)
                    .is_some_and(|(t, _)| t == track),
            });
            if !clip_here {
                self.show_detail(DetailTab::Devices);
            }
        }
        self.known_tracks = ids;
    }

    /// Remember the new track of an edit that came after the tracks `before`, and
    /// the track `start` from which the person added it.
    pub(super) fn note_added(
        &mut self,
        controller: &Controller,
        before: &[TrackId],
        start: Option<TrackId>,
    ) {
        let mut tracks = controller.project().tracks().iter().map(|t| t.id);
        if let Some(new) = tracks.find(|id| !before.contains(id)) {
            let start = start.or(self.selected_track);
            // The ID of a track that an undo took away can come again.
            self.added.retain(|(id, _)| *id != new);
            self.added.push((new, start));
        }
    }

    /// The clip that a clip command of "Again" changes: the selected clip of the shown
    /// view, or the clip of the editor if it has the keys or no other view shows clips.
    pub(super) fn work_clip(&self, controller: &Controller) -> Option<ClipRef> {
        let clip = match self.shown_view() {
            _ if self.editor.takes_keys() => self.editor.clip(),
            Some(View::Arrangement) => self.arrangement.selected_clip().map(ClipRef::Timeline),
            Some(View::Session) => {
                let slot = self.session.selected_slot();
                slot.map(|(track, scene)| ClipRef::Slot(track, scene))
            }
            _ => self.editor.clip(),
        };
        clip.filter(|&clip| match clip {
            ClipRef::Timeline(id) => controller.project().clip(id).is_some(),
            ClipRef::Slot(track, scene) => controller.project().slot(track, scene).is_some(),
        })
    }

    /// Select a clip and scroll its view to it.
    pub(super) fn show_clip(&mut self, controller: &Controller, clip: ClipRef) {
        match clip {
            ClipRef::Timeline(id) => {
                if let Some((track, model)) = controller.project().clip(id) {
                    self.arrangement.select_clip(id);
                    self.arrangement.reveal_tick(model.start());
                    self.arrangement.reveal_track(track);
                }
            }
            ClipRef::Slot(track, scene) => self.session.show_slot((track, scene)),
        }
        self.editor.open(clip);
        self.follow_clip_track(controller, clip);
    }

    /// Select the next clip of the track of the selected clip in the Arrangement view,
    /// or the clip before. Without a selected clip: the first clip of the selected
    /// track after the play position.
    pub(super) fn go_to_clip(&mut self, ctx: &egui::Context, controller: &Controller, next: bool) {
        let word = if next { "next" } else { "previous" };
        if self.shown_view() != Some(View::Arrangement) {
            let text = format!("Select the {word} clip: show the Arrangement view first.");
            self.tell(ctx, text, true);
            return;
        }
        let selected = self.arrangement.selected_clip();
        let place = selected.and_then(|id| controller.project().clip(id));
        let (track, found, none) = if let Some((track, clip)) = place {
            let found = again::clip_beside(controller, track, clip.start(), next);
            (track, found, format!("No {word} clip"))
        } else if let Some(track) = self.selected_track {
            let position = controller.settings().position;
            let model = controller.project().track(track);
            let clip = model.and_then(|t| t.clips.iter().find(|c| c.start() >= position));
            let none = "No clip after the play position".to_owned();
            (track, clip.map(|clip| clip.id), none)
        } else {
            self.tell(ctx, "Select a clip or a track first.".into(), true);
            return;
        };
        match found {
            Some(id) => self.show_clip(controller, ClipRef::Timeline(id)),
            None => {
                let text = format!("{none} on {}.", again::track_name(controller, track));
                self.tell(ctx, text, true);
            }
        }
    }

    /// Select a track after a step in the undo history. `before` has the tracks from
    /// before it.
    ///
    /// The next frame selects a track that came back (see [`Self::follow_new_tracks`]):
    /// here the view scrolls to it. When the selected track went away, the track
    /// from which the person added it is next, else the track above its place.
    pub(super) fn select_after_step(&mut self, controller: &mut Controller, before: &[TrackId]) {
        let exists = |id: &TrackId| controller.project().track(*id).is_some();
        let now = track_ids(controller);
        if let Some(&back) = now.iter().rfind(|id| !before.contains(id)) {
            self.arrangement.reveal_track(back);
        }
        let Some(selected) = self.selected_track.filter(|id| !exists(id)) else {
            return;
        };
        let start = self.added.iter().find(|(id, _)| *id == selected);
        if let Some(start) = start.and_then(|(_, start)| *start).filter(exists) {
            self.select_with_keys(controller, start);
            self.arrangement.follow_track(start);
            self.session.follow_track(start);
            return;
        }
        let place = before.iter().position(|id| *id == selected).unwrap_or(0);
        let (above, below) = before.split_at(place);
        let near = above.iter().rev().chain(below).find(|id| exists(id));
        if let Some(&near) = near {
            self.select_with_keys(controller, near);
            self.arrangement.reveal_track(near);
        }
    }

    /// Select a track like a click on its header. The computer keyboard and the
    /// MIDI inputs then play a MIDI track, unless the keys are pinned. The
    /// selection does not arm the track.
    pub(in crate::gui) fn select_with_keys(&mut self, controller: &mut Controller, track: TrackId) {
        self.select_track(track);
        // An audio track does not take the keys: they stay on their track.
        let _ = controller.set_keys_track(track);
    }

    /// Select a track: the Delete key and the device panel use it, and the Session view scrolls to it.
    pub(in crate::gui) fn select_track(&mut self, track: TrackId) {
        if self.selected_track != Some(track) {
            self.session.scroll_to(track);
        }
        self.selected_track = Some(track);
        self.selected_bus = None;
        self.arrangement.select_track(Some(track));
        self.devices.show_channel(ChannelTarget::Track(track));
    }

    /// Select a channel of the mixer. A track gets the keys like in
    /// [`Self::select_with_keys`]. With a return track or the master no track is
    /// selected, and the keys stay on their track.
    pub(super) fn select_channel(&mut self, controller: &mut Controller, target: ChannelTarget) {
        if let ChannelTarget::Track(track) = target {
            self.select_with_keys(controller, track);
            return;
        }
        self.selected_track = None;
        self.selected_bus = Some(target);
        self.arrangement.select_track(None);
        self.devices.show_channel(target);
    }

    /// Give the selected channel: a track, a return track or the master.
    pub(in crate::gui) fn selected_channel(&self) -> Option<ChannelTarget> {
        self.selected_bus
            .or_else(|| self.selected_track.map(ChannelTarget::Track))
    }

    /// Tell if the Delete key removes the selected track in this frame.
    ///
    /// The Delete key removes the selected track in the Session view and the
    /// mixer, and in the Arrangement view when nothing else is selected there
    /// (else it removes that). A text field with the focus gets the key first.
    pub(super) fn delete_key_removes_track(&self, ctx: &egui::Context) -> bool {
        let view_allows = match self.shown_view() {
            Some(View::Session) => !self.session.has_selected_slot(),
            Some(View::Mixer) => true,
            Some(View::Arrangement) => !self.arrangement.takes_delete(),
            None => false,
        };
        view_allows
            && self.rename.is_none()
            && !ctx.egui_wants_keyboard_input()
            && ctx.input(|input| input.key_pressed(Key::Delete))
    }

    /// Select a new device in the device panel and scroll to it, if it is in a channel chain.
    pub(super) fn select_new_device(&mut self, controller: &Controller, id: DeviceId) {
        if let Some((sounder_model::ChainRef::Channel(target), _)) =
            controller.project().device_place(id)
        {
            self.devices.select_device(target, id);
        }
    }
}

/// Give the tracks of the project in their order.
pub(super) fn track_ids(controller: &Controller) -> Vec<TrackId> {
    controller.project().tracks().iter().map(|t| t.id).collect()
}

/// Give the first clip of a track: the first full slot, else the first clip
/// of the timeline.
pub(in crate::gui) fn first_clip(controller: &Controller, track: TrackId) -> Option<ClipRef> {
    let model = controller.project().track(track)?;
    model
        .slots
        .iter()
        .position(Option::is_some)
        .map(|scene| ClipRef::Slot(track, scene))
        .or_else(|| model.clips.first().map(|c| ClipRef::Timeline(c.id)))
}
