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

use super::undo::Step;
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
        self.edit(Step::quiet("Insert scene"), |project| {
            project.insert_scene(index, SceneModel::new(name));
        });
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
        self.edit(Step::quiet("Move scene"), |project| {
            project.move_scene(from, to);
        });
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
        let playing: Vec<(TrackId, usize)> = self
            .project
            .tracks()
            .iter()
            .filter_map(|track| {
                let scene = self.session.get(&track.id)?.playing?;
                self.project.slot(track.id, scene)?;
                Some((track.id, scene))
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
        self.edit(Step::quiet("Capture and insert scene"), |project| {
            project.insert_scene(index, SceneModel::new(name));
            for (track, scene) in playing {
                // The new scene moved the scenes below it.
                let from = if scene < index { scene } else { scene + 1 };
                project.copy_slot(track, from, index);
            }
        });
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
        let label = if full.len() == 1 {
            "Clear slot"
        } else {
            "Clear slots"
        };
        self.edit(Step::graph(label), |project| {
            for &(track, row) in &full {
                let _ = project.set_slot(track, row, None);
            }
        });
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
        let label = if fitted.len() == 1 {
            "Paste clip"
        } else {
            "Paste clips"
        };
        self.edit(Step::graph(label), |project| {
            for (target, row, slot) in fitted {
                let _ = project.set_slot(target, row, Some(slot));
            }
        });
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
        let label = if rows.len() * tracks.len() == 1 {
            "Duplicate clip"
        } else {
            "Duplicate clips"
        };
        self.edit(Step::graph(label), |project| {
            while project.scenes().len() <= first + last {
                let name = format!("Scene {}", project.scenes().len() + 1);
                project.add_scene(name);
            }
            for (&track, column) in tracks.iter().zip(block) {
                for (offset, slot) in column.into_iter().enumerate() {
                    if slot.is_some() {
                        let _ = project.set_slot(track, first + offset, slot);
                    }
                }
            }
        });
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
        let label = if copy { "Copy clip" } else { "Move clip" };
        self.edit(Step::graph(label), |project| {
            if !copy {
                let _ = project.set_slot(from.0, from.1, None);
            }
            let _ = project.set_slot(to.0, to.1, Some(slot));
        });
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
        let label = if copy { "Copy clips" } else { "Move clips" };
        self.edit(Step::graph(label), |project| {
            if !copy {
                for &track in tracks {
                    for row in rows.clone() {
                        let _ = project.set_slot(track, row, None);
                    }
                }
            }
            for (target, row, slot) in fitted {
                let _ = project.set_slot(target, row, Some(slot));
            }
        });
        Ok(place)
    }

    /// Add scenes at the bottom until the project has `count` scenes, as one
    /// undo step. The Session view shows free rows under the scenes: a free
    /// row becomes a scene when it gets a clip. Give `true` if scenes were added.
    pub fn add_scenes_until(&mut self, count: usize) -> bool {
        if self.project.scenes().len() >= count {
            return false;
        }
        self.edit(Step::graph("Add scene"), |project| {
            while project.scenes().len() < count {
                let name = format!("Scene {}", project.scenes().len() + 1);
                project.add_scene(name);
            }
        });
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
        self.edit(Step::graph("Copy from the arrangement"), |project| {
            let _ = project.set_slot(track, scene, Some(slot));
        });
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
        self.edit(
            Step::graph(label).merge(format!("{label} {scene}")),
            |project| {
                if let Some(model) = project.scene_mut(scene) {
                    change(model);
                }
            },
        );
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

    /// Add a scene at the bottom. An empty name gives a default name. Give the scene index.
    pub fn add_scene(&mut self, name: &str) -> usize {
        let name = if name.is_empty() {
            format!("Scene {}", self.project.scenes().len() + 1)
        } else {
            name.to_owned()
        };
        self.edit(Step::graph("Add scene"), |project| project.add_scene(name))
    }

    /// Remove a scene and its clips.
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist.
    pub fn remove_scene(&mut self, scene: usize) -> Result<(), String> {
        if scene >= self.project.scenes().len() {
            return Err(format!(
                "Scene {} is gone. Select another scene.",
                scene + 1
            ));
        }
        let map = scene_map(self.project.scenes().len(), |order| {
            order.remove(scene);
        });
        self.checkpoint("Remove scene", None);
        self.project
            .remove_scene(scene)
            .ok_or_else(|| format!("Scene {} is gone. Select another scene.", scene + 1))?;
        self.limit_scene_selection();
        self.rebuild_after_scene_change(map);
        Ok(())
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
mod tests;
