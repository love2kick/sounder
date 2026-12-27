//! Scene edits, scene selection, scene settings and clip slot edits.
//!
//! The selected scene is the target of the scene keys (up, down, launch) and
//! of the MIDI learn connections for scenes. Each scene and slot edit is an
//! undo step.

use std::ops::Range;
use std::sync::Arc;

use sounder_core::time::TimeSignature;
use sounder_engine::{Command, FULL_VELOCITY, Queued, SceneStatus, TrackId};
use sounder_model::{
    AudioTimelineClip, AutomationLane, AutomationTarget, ClipId, ClipLaunch, ClipRepeat,
    FollowAction, Project, SceneModel, SlotClip, SlotModel, TimelineContent, TrackModel, free_name,
};

use super::{Controller, NoticeKind};

/// The scene state of the controller.
#[derive(Debug, Default)]
pub(super) struct SceneState {
    /// The selected scene index.
    pub selected: usize,
    /// The last scene state from the engine.
    pub status: SceneStatus,
    /// The copied block of slots: one column for each track, one entry for
    /// each row (`None` for an empty slot).
    pub clipboard: Option<SlotBlock>,
}

/// A block of slots: one column for each track, one entry for each row.
pub type SlotBlock = Vec<Vec<Option<SlotModel>>>;

/// The error of a clip for a group track.
pub(super) const GROUP_HAS_NO_CLIPS: &str =
    "A group has no clips. Put the clip on a track of the group.";

impl Controller {
    /// The scene state from the engine: the playing scene and the queued scene.
    pub fn scene_status(&self) -> SceneStatus {
        self.scenes.status
    }

    /// The selected scene index. It is 0 if the project has no scenes.
    pub fn selected_scene(&self) -> usize {
        self.scenes.selected
    }

    /// Select a scene. A too large index selects the last scene.
    pub fn select_scene(&mut self, scene: usize) {
        self.scenes.selected = scene.min(self.project.scenes().len().saturating_sub(1));
    }

    /// Select the scene `step` rows below the selected scene (above for a
    /// negative step). The selection stops at the first and the last scene.
    pub fn move_scene_selection(&mut self, step: isize) {
        let scene = self.scenes.selected.saturating_add_signed(step);
        self.select_scene(scene);
    }

    /// Launch the selected scene.
    ///
    /// # Errors
    ///
    /// Gives a message if the project has no scenes.
    pub fn launch_selected_scene(&mut self) -> Result<(), String> {
        self.launch_scene_with_velocity(self.scenes.selected, FULL_VELOCITY)
    }

    /// Launch all clips of a scene with a launch velocity from 1 to 127.
    /// Tracks with an empty slot stop. The scene becomes the selected scene.
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist.
    pub fn launch_scene_with_velocity(&mut self, scene: usize, velocity: u8) -> Result<(), String> {
        self.check_scene(scene)?;
        self.scenes.selected = scene;
        if !self.settings.playing && !self.line_starts(scene) {
            self.notice(
                NoticeKind::Info,
                format!("Line {} has no clips. Click + in a cell.", scene + 1),
            );
            return Ok(());
        }
        self.note_play_owner();
        self.expect_play();
        self.send(Command::LaunchScene(scene, velocity.clamp(1, 127)));
        Ok(())
    }

    /// Insert a scene with a default name at `index` (at most the scene count). Give its index.
    ///
    /// # Errors
    ///
    /// Gives a message if the index is too large.
    pub fn insert_scene(&mut self, index: usize) -> Result<usize, String> {
        if index > self.project.scenes().len() {
            return Err(format!(
                "Scene position {} is not in the song. Select another scene.",
                index + 1
            ));
        }
        let name = format!("Scene {}", self.project.scenes().len() + 1);
        let map = scene_map(self.project.scenes().len(), |order| {
            order.insert(index, None)
        });
        self.checkpoint("Insert scene", None);
        self.project.insert_scene(index, SceneModel::new(name));
        self.scenes.selected = index;
        self.rebuild_after_scene_change(map);
        Ok(index)
    }

    /// Insert a scene with the name `name` at `index`. A name that another scene
    /// has gets a number ("Verse 2"). Give its index.
    ///
    /// # Errors
    ///
    /// Gives a message if the index is too large.
    pub fn insert_named_scene(&mut self, index: usize, name: &str) -> Result<usize, String> {
        let index = self.insert_scene(index)?;
        let names = self.project.scenes().iter().map(|s| s.name.as_str());
        let name = free_name(name.trim(), names);
        // The insert is the undo step.
        if let Some(line) = self.project.scene_mut(index).filter(|_| !name.is_empty()) {
            line.name = name;
        }
        Ok(index)
    }

    /// Give a scene a name of the list [`sounder_model::LINE_NAMES`]. A name that another
    /// scene has gets a number ("Verse 2").
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist.
    pub fn name_scene(&mut self, scene: usize, name: &str) -> Result<(), String> {
        let scenes = self.project.scenes().iter().enumerate();
        let others = scenes
            .filter(|(i, _)| *i != scene)
            .map(|(_, s)| s.name.as_str());
        let name = free_name(name, others);
        self.rename_scene(scene, &name)
    }

    /// Put a copy of a scene with its clips directly below it. The name of the
    /// copy has the next number: "Verse 2" from "Verse". Give the index of the copy.
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist.
    pub fn duplicate_scene(&mut self, scene: usize) -> Result<usize, String> {
        self.check_scene(scene)?;
        let map = scene_map(self.project.scenes().len(), |order| {
            order.insert(scene + 1, None);
        });
        self.checkpoint("Duplicate scene", None);
        let copy = self
            .project
            .duplicate_scene(scene)
            .ok_or_else(|| format!("Scene {} is gone. Select another scene.", scene + 1))?;
        let name = self.project.scenes()[scene].name.clone();
        let names = self.project.scenes().iter().map(|s| s.name.as_str());
        let name = free_name(&name, names);
        if let Some(line) = self.project.scene_mut(copy) {
            line.name = name;
        }
        self.scenes.selected = copy;
        self.rebuild_after_scene_change(map);
        Ok(copy)
    }

    /// Move a scene with its clips to the position `to`.
    ///
    /// # Errors
    ///
    /// Gives a message if a scene does not exist.
    pub fn move_scene(&mut self, from: usize, to: usize) -> Result<(), String> {
        self.check_scene(from)?;
        self.check_scene(to)?;
        if from == to {
            return Ok(());
        }
        let map = scene_map(self.project.scenes().len(), |order| {
            let moved = order.remove(from);
            order.insert(to, moved);
        });
        self.checkpoint("Move scene", None);
        self.project.move_scene(from, to);
        self.scenes.selected = to;
        self.rebuild_after_scene_change(map);
        Ok(())
    }

    /// Make a new scene below the selected scene from the clips that play now.
    /// Give its index. The new scene becomes the selected scene.
    ///
    /// # Errors
    ///
    /// Gives a message if no session clip plays.
    pub fn capture_scene(&mut self) -> Result<usize, String> {
        let playing: Vec<(TrackId, SlotModel)> = self
            .project
            .tracks()
            .iter()
            .filter_map(|track| {
                let slot = self.session.get(&track.id)?.playing?;
                Some((track.id, self.project.slot(track.id, slot)?.clone()))
            })
            .collect();
        if playing.is_empty() {
            return Err("No session clip plays. Launch clips first.".into());
        }
        let index = if self.project.scenes().is_empty() {
            0
        } else {
            self.scenes.selected + 1
        };
        let name = format!("Scene {}", self.project.scenes().len() + 1);
        let map = scene_map(self.project.scenes().len(), |order| {
            order.insert(index, None)
        });
        self.checkpoint("Capture and insert scene", None);
        self.project.insert_scene(index, SceneModel::new(name));
        for (track, slot) in playing {
            let _ = self.project.set_slot(track, index, Some(slot));
        }
        self.scenes.selected = index;
        self.rebuild_after_scene_change(map);
        Ok(index)
    }

    /// Give a scene a new name.
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist or the name is empty.
    pub fn rename_scene(&mut self, scene: usize, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A scene name cannot be empty.".into());
        }
        self.change_scene(scene, "Rename scene", |s| s.name = name.to_owned())
    }

    /// Set the color of a scene (palette index), or remove it (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist.
    pub fn set_scene_color(&mut self, scene: usize, color: Option<u8>) -> Result<(), String> {
        self.change_scene(scene, "Scene color", |s| s.color = color)
    }

    /// Set the tempo in BPM that a launch of the scene sets, or none (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist or the tempo is out of range.
    pub fn set_scene_tempo(&mut self, scene: usize, tempo: Option<f64>) -> Result<(), String> {
        let range = sounder_core::time::MIN_TEMPO..=sounder_core::time::MAX_TEMPO;
        if let Some(bpm) = tempo
            && !range.contains(&bpm)
        {
            return Err(format!(
                "The tempo must be {} to {} BPM.",
                range.start(),
                range.end()
            ));
        }
        self.change_scene(scene, "Scene tempo", |s| s.tempo = tempo)?;
        // The warped clips of the line render for its tempo before its launch.
        self.refresh_warp();
        Ok(())
    }

    /// Set the time signature that a launch of the scene sets, or none (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist.
    pub fn set_scene_signature(
        &mut self,
        scene: usize,
        signature: Option<TimeSignature>,
    ) -> Result<(), String> {
        let value = signature.map(|s| (s.numerator(), s.denominator()));
        self.change_scene(scene, "Scene time signature", |s| s.signature = value)
    }

    /// Set the follow action of a scene, or remove it (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist or the action is not correct.
    pub fn set_scene_follow(
        &mut self,
        scene: usize,
        follow: Option<FollowAction>,
    ) -> Result<(), String> {
        let follow = follow.map(checked_follow).transpose()?;
        self.change_scene(scene, "Scene follow action", |s| s.follow = follow)
    }

    /// Set the launch settings of a clip slot: launch grid, legato, velocity
    /// and follow action.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot is empty or does not exist, or a value is not correct.
    pub fn set_slot_launch(
        &mut self,
        track: TrackId,
        scene: usize,
        launch: ClipLaunch,
    ) -> Result<(), String> {
        let follow = launch.follow.map(checked_follow).transpose()?;
        let launch = ClipLaunch {
            velocity: launch.velocity.clamp(0.0, 1.0),
            follow,
            ..launch
        };
        self.slot_mut(track, scene)?;
        self.checkpoint(
            "Clip launch settings",
            Some(&format!("clip launch {track} {scene}")),
        );
        self.slot_mut(track, scene)?.launch = launch;
        self.rebuild_graph();
        Ok(())
    }

    /// Copy the clip of a slot.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot is empty or does not exist.
    pub fn copy_slot(&mut self, track: TrackId, scene: usize) -> Result<(), String> {
        self.slot_mut(track, scene)?;
        self.copy_slots(&[track], scene..scene + 1)
    }

    /// Copy the slots of `tracks` in the rows `rows`, with their empty slots.
    ///
    /// # Errors
    ///
    /// Gives a message if all these slots are empty.
    pub fn copy_slots(&mut self, tracks: &[TrackId], rows: Range<usize>) -> Result<(), String> {
        let block = self.slot_block(tracks, rows);
        if block.iter().flatten().all(Option::is_none) {
            return Err("The selected slots are empty. Select a clip first.".to_owned());
        }
        self.scenes.clipboard = Some(block);
        Ok(())
    }

    /// Copy the slots of `tracks` in the rows `rows`, then empty them. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if all these slots are empty.
    pub fn cut_slots(&mut self, tracks: &[TrackId], rows: Range<usize>) -> Result<(), String> {
        self.copy_slots(tracks, rows.clone())?;
        self.clear_slots(tracks, rows);
        Ok(())
    }

    /// Empty the slots of `tracks` in the rows `rows` as one undo step. Free
    /// rows and empty slots are skipped. Give the number of removed clips.
    pub fn clear_slots(&mut self, tracks: &[TrackId], rows: Range<usize>) -> usize {
        let full: Vec<(TrackId, usize)> = tracks
            .iter()
            .flat_map(|&track| rows.clone().map(move |row| (track, row)))
            .filter(|&(track, row)| self.project.slot(track, row).is_some())
            .collect();
        if full.is_empty() {
            return 0;
        }
        self.checkpoint(
            if full.len() == 1 {
                "Clear slot"
            } else {
                "Clear slots"
            },
            None,
        );
        for &(track, row) in &full {
            let _ = self.project.set_slot(track, row, None);
        }
        self.rebuild_graph();
        full.len()
    }

    /// Tell if a slot clip is copied.
    pub fn has_slot_clipboard(&self) -> bool {
        self.scenes.clipboard.is_some()
    }

    /// The number of rows of the copied block of slots, 0 without a copy.
    pub fn slot_clipboard_rows(&self) -> usize {
        self.scenes
            .clipboard
            .as_ref()
            .and_then(|block| block.first())
            .map_or(0, Vec::len)
    }

    /// Put the copied block of slots with its top left slot at a slot, as one
    /// undo step. The columns go to the next visible tracks, the copy replaces
    /// full slots. Empty slots of the copy, rows under the last scene and
    /// clips that do not fit a track are skipped.
    ///
    /// # Errors
    ///
    /// Gives a message if nothing is copied, the slot does not exist or no
    /// clip of the copy fits.
    pub fn paste_slot(&mut self, track: TrackId, scene: usize) -> Result<(), String> {
        let block = self
            .scenes
            .clipboard
            .clone()
            .ok_or("No clip is copied. Copy a clip first.")?;
        self.check_slot(track, scene)?;
        let columns: Vec<TrackId> = self
            .project
            .tracks()
            .iter()
            .map(|t| t.id)
            .skip_while(|&id| id != track)
            .filter(|&id| !self.project.is_hidden(id))
            .collect();
        let scenes = self.project.scenes().len();
        let mut fitted = Vec::new();
        let mut error = None;
        for (&target, column) in columns.iter().zip(block) {
            for (offset, slot) in column.into_iter().enumerate() {
                let row = scene + offset;
                let Some(slot) = slot.filter(|_| row < scenes) else {
                    continue;
                };
                match self.fitted_slot(slot, target) {
                    Ok(slot) => fitted.push((target, row, slot)),
                    Err(text) => error = error.or(Some(text)),
                }
            }
        }
        if fitted.is_empty() {
            return Err(error.unwrap_or_else(|| "No clip of the copy fits here.".to_owned()));
        }
        self.checkpoint(
            if fitted.len() == 1 {
                "Paste clip"
            } else {
                "Paste clips"
            },
            None,
        );
        for (target, row, slot) in fitted {
            let _ = self.project.set_slot(target, row, Some(slot));
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Put a copy of a slot clip into the next free slot under it (see
    /// [`Controller::duplicate_slots`]). Give the scene index of the copy.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot is empty or does not exist.
    pub fn duplicate_slot(&mut self, track: TrackId, scene: usize) -> Result<usize, String> {
        self.slot_mut(track, scene)?;
        self.duplicate_slots(&[track], scene..scene + 1)
    }

    /// Give the first row where a copy of the slots of `tracks` in the rows `rows` goes:
    /// the next rows under them where no clip is in the way. Rows under the
    /// last scene are always free.
    pub fn duplicate_row(&self, tracks: &[TrackId], rows: Range<usize>) -> usize {
        let block = self.slot_block(tracks, rows.clone());
        let free = |first: usize| {
            tracks.iter().zip(&block).all(|(&track, column)| {
                (column.iter().enumerate()).all(|(offset, slot)| {
                    slot.is_none() || self.project.slot(track, first + offset).is_none()
                })
            })
        };
        let last = self.project.scenes().len().max(rows.end);
        (rows.end..last).find(|&row| free(row)).unwrap_or(last)
    }

    /// Put a copy of the slots of `tracks` in the rows `rows` under them, as
    /// one undo step. The copy goes to the next rows with free slots (see
    /// [`Controller::duplicate_row`]): it replaces no clip and moves no scene. New
    /// scenes come only at the end. Give the first row of the copy.
    ///
    /// # Errors
    ///
    /// Gives a message if all these slots are empty.
    pub fn duplicate_slots(
        &mut self,
        tracks: &[TrackId],
        rows: Range<usize>,
    ) -> Result<usize, String> {
        let block = self.slot_block(tracks, rows.clone());
        let last = block
            .iter()
            .filter_map(|c| c.iter().rposition(Option::is_some));
        let Some(last) = last.max() else {
            return Err("The selected slots are empty. Select a clip first.".to_owned());
        };
        let first = self.duplicate_row(tracks, rows.clone());
        self.checkpoint(
            if rows.len() * tracks.len() == 1 {
                "Duplicate clip"
            } else {
                "Duplicate clips"
            },
            None,
        );
        while self.project.scenes().len() <= first + last {
            let name = format!("Scene {}", self.project.scenes().len() + 1);
            self.project.add_scene(name);
        }
        for (&track, column) in tracks.iter().zip(block) {
            for (offset, slot) in column.into_iter().enumerate() {
                if slot.is_some() {
                    let _ = self.project.set_slot(track, first + offset, slot);
                }
            }
        }
        self.rebuild_graph();
        Ok(first)
    }

    /// Give the slots of `tracks` in the rows `rows`: one column for each track.
    fn slot_block(&self, tracks: &[TrackId], rows: Range<usize>) -> SlotBlock {
        tracks
            .iter()
            .map(|&track| {
                rows.clone()
                    .map(|row| self.project.slot(track, row).cloned())
                    .collect()
            })
            .collect()
    }

    /// Move the clip of a slot to another slot, also on another track. With
    /// `copy`, the source slot keeps its clip. The clip of the target slot goes away.
    ///
    /// # Errors
    ///
    /// Gives a message if the source slot is empty, a slot does not exist, or
    /// the clip type does not fit the target track.
    pub fn move_slot(
        &mut self,
        from: (TrackId, usize),
        to: (TrackId, usize),
        copy: bool,
    ) -> Result<(), String> {
        let slot = self.slot_mut(from.0, from.1)?.clone();
        self.check_slot(to.0, to.1)?;
        if from == to {
            return Ok(());
        }
        let slot = self.fitted_slot(slot, to.0)?;
        self.checkpoint(if copy { "Copy clip" } else { "Move clip" }, None);
        if !copy {
            let _ = self.project.set_slot(from.0, from.1, None);
        }
        let _ = self.project.set_slot(to.0, to.1, Some(slot));
        self.rebuild_graph();
        Ok(())
    }

    /// Move the slots of `tracks` in the rows `rows` by `columns` visible
    /// tracks and `down` rows as one undo step. With `copy`, the slots keep
    /// their clips. The clips replace full slots, empty slots of the block
    /// change nothing. Give the tracks and the rows of the new place.
    ///
    /// # Errors
    ///
    /// Gives a message if the block has no clip, or if a clip has no place
    /// there or does not fit its new track. Then no clip changes.
    pub fn move_slots(
        &mut self,
        tracks: &[TrackId],
        rows: Range<usize>,
        (columns, down): (isize, isize),
        copy: bool,
    ) -> Result<(Vec<TrackId>, Range<usize>), String> {
        const OUTSIDE: &str = "The selected slots do not fit there. Drop them further inside.";
        let block = self.slot_block(tracks, rows.clone());
        let shown: Vec<TrackId> = (self.project.tracks().iter().map(|t| t.id))
            .filter(|&id| !self.project.is_hidden(id))
            .collect();
        let targets = tracks
            .iter()
            .map(|track| {
                let column = shown.iter().position(|id| id == track)?;
                shown.get(column.checked_add_signed(columns)?).copied()
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(OUTSIDE)?;
        let first = rows.start.checked_add_signed(down).ok_or(OUTSIDE)?;
        let mut fitted = Vec::new();
        for (&target, column) in targets.iter().zip(block) {
            for (offset, slot) in column.into_iter().enumerate() {
                if let Some(slot) = slot {
                    self.check_slot(target, first + offset)?;
                    fitted.push((target, first + offset, self.fitted_slot(slot, target)?));
                }
            }
        }
        if fitted.is_empty() {
            return Err("The selected slots are empty. Select a clip first.".to_owned());
        }
        let place = (targets, first..first + rows.len());
        if (columns, down) == (0, 0) {
            return Ok(place);
        }
        self.checkpoint(if copy { "Copy clips" } else { "Move clips" }, None);
        if !copy {
            for &track in tracks {
                for row in rows.clone() {
                    let _ = self.project.set_slot(track, row, None);
                }
            }
        }
        for (target, row, slot) in fitted {
            let _ = self.project.set_slot(target, row, Some(slot));
        }
        self.rebuild_graph();
        Ok(place)
    }

    /// Add scenes at the bottom until the project has `count` scenes, as one
    /// undo step. The Session view shows free rows under the scenes: a free
    /// row becomes a scene when it gets a clip. Give `true` if scenes were added.
    pub fn add_scenes_until(&mut self, count: usize) -> bool {
        if self.project.scenes().len() >= count {
            return false;
        }
        self.checkpoint("Add scene", None);
        while self.project.scenes().len() < count {
            let name = format!("Scene {}", self.project.scenes().len() + 1);
            self.project.add_scene(name);
        }
        self.rebuild_graph();
        true
    }

    /// Put a copy of the timeline clip of `track` at the tick `at` into a
    /// slot. A full slot gets the copy in place of its clip. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot does not exist or no timeline clip of the track is at `at`.
    pub fn copy_arrangement_to_slot(
        &mut self,
        track: TrackId,
        scene: usize,
        at: f64,
    ) -> Result<(), String> {
        let tempo = self.settings.tempo;
        let clip = self
            .project
            .track(track)
            .and_then(|t| {
                t.clips
                    .iter()
                    .find(|c| c.start() <= at && at < c.end(tempo))
            })
            .map(|c| c.id)
            .ok_or_else(|| format!("Track {track} has no clip at the play head."))?;
        self.copy_clip_to_slot(clip, track, scene)
    }

    /// Put a copy of the timeline clip `clip` into the slot of `track` in
    /// `scene`. The track can be another track of the same kind. A full slot
    /// gets the copy in place of its clip. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip or the slot does not exist, or if the
    /// clip does not fit the track (audio on a MIDI track).
    pub fn copy_clip_to_slot(
        &mut self,
        clip: ClipId,
        track: TrackId,
        scene: usize,
    ) -> Result<(), String> {
        self.check_slot(track, scene)?;
        let (_, clip) = self
            .project
            .clip(clip)
            .ok_or_else(|| format!("Clip {clip} is gone. Select another clip."))?;
        let content = match &clip.content {
            TimelineContent::Audio(audio) => SlotClip::Audio(AudioTimelineClip {
                stretched: None,
                ..audio.clone()
            }),
            TimelineContent::Midi(midi) => SlotClip::Midi(Arc::clone(&midi.clip)),
        };
        let mut slot = SlotModel::new(clip.name.clone(), clip.file.clone(), content);
        slot.color = clip.color;
        slot.envelopes = clip.envelopes.clone();
        // The line plays in a loop: a sample that was a part of the song repeats with it.
        if slot.clip.audio().is_some() && slot.repeat() == ClipRepeat::Once {
            slot.set_repeat(ClipRepeat::Fill);
        }
        let slot = self.fitted_slot(slot, track)?;
        self.checkpoint("Copy from the arrangement", None);
        let _ = self.project.set_slot(track, scene, Some(slot));
        self.rebuild_graph();
        Ok(())
    }

    /// Check that a scene exists.
    fn check_scene(&self, scene: usize) -> Result<(), String> {
        if scene < self.project.scenes().len() {
            Ok(())
        } else {
            Err(format!(
                "Scene {} is gone. Select another scene.",
                scene + 1
            ))
        }
    }

    /// Change a scene as one undo step and compile the graph again.
    pub(super) fn change_scene(
        &mut self,
        scene: usize,
        label: &str,
        change: impl FnOnce(&mut SceneModel),
    ) -> Result<(), String> {
        self.check_scene(scene)?;
        // Fast changes of one setting of one scene (a drag) give one undo step.
        self.checkpoint(label, Some(&format!("{label} {scene}")));
        if let Some(model) = self.project.scene_mut(scene) {
            change(model);
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Give the slot for a track: an audio clip needs an audio track, a MIDI
    /// clip a MIDI track. Clip envelopes for devices or an instrument that the
    /// track does not have go away.
    pub(super) fn fitted_slot(
        &self,
        mut slot: SlotModel,
        track: TrackId,
    ) -> Result<SlotModel, String> {
        let model = self
            .project
            .track(track)
            .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
        if model.routing.group {
            return Err(GROUP_HAS_NO_CLIPS.into());
        }
        if slot.clip.midi().is_some() != model.is_midi() {
            return Err(if model.is_midi() {
                format!("Track {track} is a MIDI track. Put audio clips on audio tracks.")
            } else {
                format!("Track {track} is an audio track. Put MIDI clips on MIDI tracks.")
            });
        }
        slot.envelopes.retain(|lane| envelope_fits(lane, model));
        Ok(slot)
    }

    /// Compile the graph after a change of the scene rows. The engine keeps
    /// the clips that play in their rows with `map` (see [`scene_map`]).
    pub(super) fn rebuild_after_scene_change(&mut self, map: Vec<Option<usize>>) {
        self.remap_capture(&map);
        self.remap_cells(&map);
        self.remap_overdub_content(&map);
        self.remap_clip_overdub(&map);
        // The engine reports the new rows later: show them now.
        let new = |scene: usize| map.get(scene).copied().flatten();
        for lane in self.session.values_mut() {
            lane.playing = lane.playing.and_then(new);
            lane.recording = lane.recording.and_then(new);
            lane.queued = match lane.queued {
                Some(Queued::Launch(scene)) => new(scene).map(Queued::Launch),
                Some(Queued::Record(scene)) => new(scene).map(Queued::Record),
                other => other,
            };
        }
        let status = &mut self.scenes.status;
        status.playing = status.playing.and_then(new);
        status.queued = status.queued.and_then(new);
        if let Some(order) = &mut status.order {
            order.next = order.next.and_then(new);
        }
        if let Some(rate) = self.sample_rate() {
            let mut graph = self.compile_graph(rate);
            graph.set_scene_map(map);
            self.send(Command::SwapGraph(graph));
        }
        self.sync_keys();
    }

    /// Keep the selected scene in the scene list after a change of the scenes.
    pub(super) fn limit_scene_selection(&mut self) {
        self.select_scene(self.scenes.selected);
    }
}

/// Give the new index of each of `count` scenes after `change` on the scene order.
///
/// `change` gets the old indices in their order and changes the order the
/// same way as the edit: `None` is a new scene. The result has the new index
/// of each old scene, or `None` for a removed scene.
pub(super) fn scene_map(
    count: usize,
    change: impl FnOnce(&mut Vec<Option<usize>>),
) -> Vec<Option<usize>> {
    let mut order: Vec<Option<usize>> = (0..count).map(Some).collect();
    change(&mut order);
    let mut map = vec![None; count];
    for (new, old) in order.into_iter().enumerate() {
        if let Some(old) = old {
            map[old] = Some(new);
        }
    }
    map
}

/// Give a key for each scene row: the scene name and the name and the file of
/// each slot. Undo and redo use the keys to find the new row of a scene.
pub(super) fn scene_keys(project: &Project) -> Vec<String> {
    (0..project.scenes().len())
        .map(|scene| {
            let mut key = project.scenes()[scene].name.clone();
            for track in project.tracks() {
                key.push('\u{1f}');
                if let Some(slot) = project.slot(track.id, scene) {
                    key.push_str(&slot.name);
                    if let Some(file) = &slot.file {
                        key.push_str(&file.to_string_lossy());
                    }
                }
            }
            key
        })
        .collect()
}

/// Give the new index of each old scene row from the row keys before and
/// after an undo or a redo (see [`scene_keys`]), as [`scene_map`] does.
///
/// Each old row takes the first free new row with the same key, from the
/// left. A row without a match gets `None`.
pub(super) fn keys_scene_map(before: &[String], after: &[String]) -> Vec<Option<usize>> {
    let mut used = vec![false; after.len()];
    before
        .iter()
        .map(|key| {
            let new = (0..after.len()).find(|&n| !used[n] && after[n] == *key)?;
            used[new] = true;
            Some(new)
        })
        .collect()
}

/// Tell if a clip envelope can control a part of `track`.
fn envelope_fits(lane: &AutomationLane, track: &TrackModel) -> bool {
    match lane.target {
        AutomationTarget::Device(device, _) => track.devices.iter().any(|d| d.id == device),
        AutomationTarget::Instrument(_) => track.instrument.is_some(),
        AutomationTarget::Volume
        | AutomationTarget::Pan
        | AutomationTarget::Mute
        | AutomationTarget::Send(_) => true,
        AutomationTarget::Crossfader => false,
    }
}

/// Check a follow action: the chance is 0 to 1, the time is not negative.
fn checked_follow(follow: FollowAction) -> Result<FollowAction, String> {
    if !(0.0..=1.0).contains(&follow.chance_a) {
        return Err("The chance of action A must be 0 to 100 %.".into());
    }
    if !follow.linked && (follow.time.is_nan() || follow.time <= 0.0) {
        return Err("The follow time must be more than 0.".into());
    }
    Ok(follow)
}

#[cfg(test)]
mod tests {
    use sounder_engine::InstrumentKind;
    use sounder_model::{FollowKind, MidiClip, Quantization};

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    fn midi_slot(name: &str) -> SlotModel {
        SlotModel::new(
            name,
            None,
            SlotClip::Midi(Arc::new(MidiClip::new(Vec::new(), 3_840.0, true))),
        )
    }

    /// A controller with an audio track (1), a MIDI track (2) and two scenes.
    /// The MIDI track has a clip "a" in scene 1.
    fn setup() -> Controller {
        let mut controller = offline_controller();
        controller.add_track(NewTrack::Audio, None).unwrap();
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth))),
                None,
            )
            .unwrap();
        controller.add_scene("");
        controller.add_scene("");
        controller
            .project
            .set_slot(TrackId(2), 0, Some(midi_slot("a")))
            .unwrap();
        controller
    }

    fn names(controller: &Controller) -> Vec<String> {
        controller
            .project()
            .scenes()
            .iter()
            .map(|s| s.name.clone())
            .collect()
    }

    #[test]
    fn scene_edits_are_undo_steps() {
        let mut controller = setup();
        controller.rename_scene(0, " Verse ").unwrap();
        assert!(controller.rename_scene(0, "  ").is_err());
        controller.set_scene_color(0, Some(3)).unwrap();
        assert_eq!(controller.duplicate_scene(0), Ok(1));
        assert_eq!(names(&controller), ["Verse", "Verse 2", "Scene 2"]);
        assert_eq!(controller.project().slot(TrackId(2), 1).unwrap().name, "a");
        controller.move_scene(0, 2).unwrap();
        assert_eq!(controller.selected_scene(), 2);
        assert_eq!(controller.project().slot(TrackId(2), 2).unwrap().name, "a");
        assert_eq!(controller.insert_scene(0), Ok(0));
        assert_eq!(controller.project().scenes().len(), 4);
        for _ in 0..4 {
            controller.undo().unwrap();
        }
        assert_eq!(names(&controller), ["Verse", "Scene 2"]);
        controller.undo().unwrap();
        assert_eq!(controller.project().scenes()[0].color, None);
        assert!(controller.move_scene(0, 5).is_err());
    }

    #[test]
    fn playing_scene_mark_keeps_its_row_after_undo_and_redo() {
        let mut controller = setup();
        controller.scenes.status.playing = Some(1);
        assert_eq!(controller.insert_scene(0), Ok(0));
        assert_eq!(controller.scenes.status.playing, Some(2));
        controller.undo().unwrap();
        assert_eq!(controller.scenes.status.playing, Some(1));
        controller.redo().unwrap();
        assert_eq!(controller.scenes.status.playing, Some(2));
        // A rename changes no row.
        controller.rename_scene(2, "Chorus").unwrap();
        controller.undo().unwrap();
        assert_eq!(controller.scenes.status.playing, Some(2));
    }

    #[test]
    fn keys_scene_map_finds_moved_inserted_and_removed_rows() {
        let keys = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        // Undo of an insert at row 1.
        assert_eq!(
            keys_scene_map(&keys(&["a", "new", "b"]), &keys(&["a", "b"])),
            vec![Some(0), None, Some(1)]
        );
        // Redo of a move of row 2 to the top, with two equal rows.
        assert_eq!(
            keys_scene_map(&keys(&["a", "a", "c"]), &keys(&["c", "a", "a"])),
            vec![Some(1), Some(2), Some(0)]
        );
    }

    #[test]
    fn scene_map_follows_inserts_moves_and_removes() {
        assert_eq!(
            scene_map(3, |order| order.insert(1, None)),
            [Some(0), Some(2), Some(3)]
        );
        assert_eq!(
            scene_map(3, |order| {
                let moved = order.remove(2);
                order.insert(0, moved);
            }),
            [Some(1), Some(2), Some(0)]
        );
        assert_eq!(
            scene_map(3, |order| {
                order.remove(1);
            }),
            [Some(0), None, Some(1)]
        );
    }

    #[test]
    fn free_rows_become_scenes_in_one_undo_step() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        let steps = controller.history.len();
        assert!(controller.add_scenes_until(3));
        assert!(!controller.add_scenes_until(2));
        assert_eq!(names(&controller), ["Scene 1", "Scene 2", "Scene 3"]);
        assert_eq!(controller.history.len(), steps + 1);
        controller.insert_midi_clip(track, 2, Some(1)).unwrap();
        controller.undo().unwrap();
        controller.undo().unwrap();
        assert!(controller.project().scenes().is_empty());
    }

    #[test]
    fn a_timeline_clip_at_the_play_head_goes_into_a_slot() {
        let mut controller = setup();
        let clip = controller
            .insert_timeline_midi_clip(TrackId(2), 3_840.0, 3_840.0)
            .unwrap();
        assert!(
            controller
                .copy_arrangement_to_slot(TrackId(2), 1, 0.0)
                .is_err()
        );
        controller
            .copy_arrangement_to_slot(TrackId(2), 1, 5_000.0)
            .unwrap();
        let name = controller.project().clip(clip).unwrap().1.name.clone();
        let slot = controller.project().slot(TrackId(2), 1).unwrap();
        assert_eq!(slot.name, name);
        assert!(slot.clip.midi().is_some());
        controller.undo().unwrap();
        assert!(controller.project().slot(TrackId(2), 1).is_none());
        // A drop of the clip on a slot of the audio track gives an error.
        assert!(controller.copy_clip_to_slot(clip, TrackId(1), 1).is_err());
    }

    #[test]
    fn scene_settings_are_checked() {
        let mut controller = setup();
        controller.set_scene_tempo(1, Some(90.0)).unwrap();
        assert!(controller.set_scene_tempo(1, Some(5.0)).is_err());
        controller
            .set_scene_signature(1, TimeSignature::new(6, 8))
            .unwrap();
        let bad = FollowAction {
            chance_a: 2.0,
            ..FollowAction::default()
        };
        assert!(controller.set_scene_follow(1, Some(bad)).is_err());
        let zero = FollowAction {
            time: 0.0,
            ..FollowAction::default()
        };
        assert!(controller.set_scene_follow(1, Some(zero)).is_err());
        controller
            .set_scene_follow(1, Some(FollowAction::default()))
            .unwrap();
        let scene = &controller.project().scenes()[1];
        assert_eq!(scene.tempo, Some(90.0));
        assert_eq!(scene.signature, Some((6, 8)));
        assert_eq!(scene.follow.unwrap().a, FollowKind::Next);
        assert!(controller.set_scene_tempo(7, None).is_err());
    }

    #[test]
    fn scene_selection_stays_in_range() {
        let mut controller = setup();
        controller.move_scene_selection(1);
        assert_eq!(controller.selected_scene(), 1);
        controller.move_scene_selection(5);
        assert_eq!(controller.selected_scene(), 1);
        controller.move_scene_selection(-3);
        assert_eq!(controller.selected_scene(), 0);
        controller.select_scene(1);
        controller.remove_scene(1).unwrap();
        assert_eq!(controller.selected_scene(), 0);
        assert!(controller.launch_scene_with_velocity(4, 100).is_err());
    }

    #[test]
    fn slot_launch_settings_are_saved_in_slot() {
        let mut controller = setup();
        let launch = ClipLaunch {
            quantization: Some(Quantization::Eighth),
            legato: true,
            velocity: 3.0,
            follow: Some(FollowAction::default()),
        };
        controller.set_slot_launch(TrackId(2), 0, launch).unwrap();
        let saved = controller.project().slot(TrackId(2), 0).unwrap().launch;
        assert_eq!(saved.velocity, 1.0);
        assert!(saved.legato);
        assert!(controller.set_slot_launch(TrackId(2), 1, launch).is_err());
    }

    #[test]
    fn copy_paste_duplicate_and_move_slots() {
        let mut controller = setup();
        assert!(controller.paste_slot(TrackId(2), 1).is_err());
        controller.copy_slot(TrackId(2), 0).unwrap();
        assert!(controller.has_slot_clipboard());
        controller.paste_slot(TrackId(2), 1).unwrap();
        assert_eq!(controller.project().slot(TrackId(2), 1).unwrap().name, "a");
        // A MIDI clip does not go to an audio track.
        assert!(controller.paste_slot(TrackId(1), 0).is_err());
        assert!(
            controller
                .move_slot((TrackId(2), 0), (TrackId(1), 0), false)
                .is_err()
        );

        // Slot 2 is full: the duplicate makes a new scene 3.
        assert_eq!(controller.duplicate_slot(TrackId(2), 1), Ok(2));
        assert_eq!(controller.project().scenes().len(), 3);
        controller
            .move_slot((TrackId(2), 2), (TrackId(2), 0), false)
            .unwrap();
        assert!(controller.project().slot(TrackId(2), 2).is_none());
        controller
            .move_slot((TrackId(2), 0), (TrackId(2), 2), true)
            .unwrap();
        assert!(controller.project().slot(TrackId(2), 0).is_some());
        assert!(controller.project().slot(TrackId(2), 2).is_some());
    }

    /// U-4: a block of slots copies, pastes, duplicates and clears as one undo step each.
    #[test]
    fn blocks_of_slots_copy_paste_duplicate_and_clear() {
        let mut controller = setup();
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth))),
                None,
            )
            .unwrap();
        let midi = [TrackId(2), TrackId(3)];
        for (track, row, name) in [(midi[0], 1, "b"), (midi[1], 0, "c")] {
            controller
                .project
                .set_slot(track, row, Some(midi_slot(name)))
                .unwrap();
        }
        let full =
            |c: &Controller, track: TrackId, row: usize| c.project().slot(track, row).is_some();
        // An empty block copies nothing.
        assert!(controller.copy_slots(&midi, 2..4).is_err());
        controller.copy_slots(&midi, 0..2).unwrap();
        assert_eq!(controller.slot_clipboard_rows(), 2);

        // The two rows under the block do not exist: two new scenes get the copy.
        assert_eq!(controller.duplicate_slots(&midi, 0..2), Ok(2));
        assert_eq!(controller.project().scenes().len(), 4);
        assert!(full(&controller, midi[0], 2) && full(&controller, midi[0], 3));
        assert!(full(&controller, midi[1], 2) && !full(&controller, midi[1], 3));
        controller.undo().unwrap();
        assert_eq!(controller.project().scenes().len(), 2);

        // The clear of the block is one undo step.
        assert_eq!(controller.clear_slots(&midi, 0..2), 3);
        assert!((0..2).all(|row| midi.iter().all(|&t| !full(&controller, t, row))));
        assert_eq!(controller.clear_slots(&midi, 0..2), 0);
        controller.undo().unwrap();
        assert_eq!(controller.project().slot(midi[0], 1).unwrap().name, "b");
        assert!(full(&controller, midi[1], 0));

        // The paste starts at the audio track: the MIDI column does not fit
        // and is skipped, the second column goes to track 2.
        controller.paste_slot(TrackId(1), 0).unwrap();
        assert!(!full(&controller, TrackId(1), 0));
        assert_eq!(controller.project().slot(midi[0], 0).unwrap().name, "c");
        controller.cut_slots(&midi, 0..1).unwrap();
        assert!(!full(&controller, midi[0], 0) && !full(&controller, midi[1], 0));
        controller.undo().unwrap();
        assert!(full(&controller, midi[0], 0) && full(&controller, midi[1], 0));
    }

    #[test]
    fn capture_needs_playing_clips() {
        let mut controller = setup();
        assert!(controller.capture_scene().is_err());
        let lane = sounder_engine::LaneStatus {
            playing: Some(0),
            queued: None,
            arrangement: false,
            recording: None,
            since: 0.0,
            changed_at: 0.0,
            ..Default::default()
        };
        controller.session.insert(TrackId(2), lane);
        assert_eq!(controller.capture_scene(), Ok(1));
        assert_eq!(controller.project().scenes().len(), 3);
        assert_eq!(controller.project().slot(TrackId(2), 1).unwrap().name, "a");
        assert!(controller.project().slot(TrackId(1), 1).is_none());
        assert_eq!(controller.selected_scene(), 1);
    }

    #[test]
    fn moved_clip_loses_envelopes_of_missing_devices() {
        let controller = setup();
        let mut slot = midi_slot("b");
        slot.envelopes = vec![
            AutomationLane::new(AutomationTarget::Volume),
            AutomationLane::new(AutomationTarget::Device(sounder_engine::DeviceId(99), 0)),
        ];
        let fitted = controller.fitted_slot(slot, TrackId(2)).unwrap();
        assert_eq!(fitted.envelopes.len(), 1);
    }

    #[test]
    fn a_block_of_slots_moves_or_copies_in_one_undo_step() {
        let mut controller = offline_controller();
        let tracks: Vec<TrackId> = (0..3)
            .map(|_| controller.add_track(NewTrack::Midi(None), None).unwrap())
            .collect();
        let audio = controller.add_track(NewTrack::Audio, None).unwrap();
        controller.add_scenes_until(4);
        for (track, row, name) in [(0, 0, "a"), (1, 1, "b"), (2, 2, "old"), (2, 1, "stays")] {
            let slot = Some(midi_slot(name));
            controller
                .project
                .set_slot(tracks[track], row, slot)
                .unwrap();
        }
        let names = |c: &Controller| -> Vec<String> {
            let mut names = Vec::new();
            for (column, &track) in tracks.iter().enumerate() {
                for row in 0..4 {
                    if let Some(slot) = c.project.slot(track, row) {
                        names.push(format!("{column}{row}{}", slot.name));
                    }
                }
            }
            names
        };
        let before = ["00a", "11b", "21stays", "22old"];
        let steps = controller.history_depth();
        let block = &tracks[..2];
        // The places overlap: "a" goes over the old place of "b".
        let (to, rows) = controller.move_slots(block, 0..2, (1, 1), false).unwrap();
        assert_eq!((to, rows), (tracks[1..].to_vec(), 1..3));
        assert_eq!(names(&controller), ["11a", "21stays", "22b"]);
        assert_eq!(controller.history_depth(), steps + 1, "one undo step");
        assert_eq!(controller.undo().unwrap(), "Move clips");
        assert_eq!(names(&controller), before);
        controller.move_slots(block, 0..2, (0, 2), true).unwrap();
        assert_eq!(
            names(&controller),
            ["00a", "02a", "11b", "13b", "21stays", "22old"]
        );
        assert_eq!(controller.undo().unwrap(), "Copy clips");

        // Outside the grid, on an audio track, or an empty block: no change.
        for step in [(-1, 0), (0, -1), (0, 3), (9, 0)] {
            assert!(controller.move_slots(block, 0..2, step, false).is_err());
        }
        let error = controller.move_slots(&tracks[1..], 0..2, (1, 0), false);
        assert!(error.is_err(), "{audio} is an audio track");
        assert!(controller.move_slots(block, 2..4, (0, -1), false).is_err());
        assert_eq!(names(&controller), before);
        assert_eq!(controller.history_depth(), steps);
    }
}
