//! The scenes and the clip slots.

use crate::session::{SceneModel, SlotModel};

use super::Project;
use super::ids::TrackId;

impl Project {
    /// The clip slots of each track and of each original of a frozen track. Each list has one
    /// slot for each scene, so a change of the scenes goes through all of them.
    fn slot_lists_mut(&mut self) -> impl Iterator<Item = &mut Vec<Option<SlotModel>>> {
        (self.tracks.iter_mut().chain(&mut self.frozen)).map(|track| &mut track.slots)
    }

    /// The scenes, from the top row.
    pub fn scenes(&self) -> &[SceneModel] {
        &self.scenes
    }

    /// The scene at `index`, for a change.
    pub fn scene_mut(&mut self, index: usize) -> Option<&mut SceneModel> {
        self.touch();
        self.scenes.get_mut(index)
    }

    /// Insert a scene at `index` (at most the scene count). Each track gets an
    /// empty slot there. Gives `false` if the index is too large.
    pub fn insert_scene(&mut self, index: usize, scene: SceneModel) -> bool {
        self.touch();
        if index > self.scenes.len() {
            return false;
        }
        self.scenes.insert(index, scene);
        for slots in self.slot_lists_mut() {
            slots.insert(index, None);
        }
        true
    }

    /// Put a copy of a scene and its clips directly below it. Give the index of the copy.
    pub fn duplicate_scene(&mut self, index: usize) -> Option<usize> {
        self.touch();
        let scene = self.scenes.get(index)?.clone();
        self.scenes.insert(index + 1, scene);
        for slots in self.slot_lists_mut() {
            let slot = slots[index].clone();
            slots.insert(index + 1, slot);
        }
        Some(index + 1)
    }

    /// Move a scene and its slots to the position `to`. Gives `false` if an index does not exist.
    pub fn move_scene(&mut self, from: usize, to: usize) -> bool {
        self.touch();
        let count = self.scenes.len();
        if from >= count || to >= count {
            return false;
        }
        let scene = self.scenes.remove(from);
        self.scenes.insert(to, scene);
        for slots in self.slot_lists_mut() {
            let slot = slots.remove(from);
            slots.insert(to, slot);
        }
        true
    }

    /// Add a scene at the bottom. Each track gets an empty slot. Give the scene index.
    pub fn add_scene(&mut self, name: impl Into<String>) -> usize {
        self.touch();
        self.scenes.push(SceneModel::new(name));
        for slots in self.slot_lists_mut() {
            slots.push(None);
        }
        self.scenes.len() - 1
    }

    /// Remove a scene and its slots. Give the removed scene.
    pub fn remove_scene(&mut self, scene: usize) -> Option<SceneModel> {
        self.touch();
        if scene >= self.scenes.len() {
            return None;
        }
        for slots in self.slot_lists_mut() {
            slots.remove(scene);
        }
        Some(self.scenes.remove(scene))
    }

    /// The clip slot of a track in a scene. `None` if the slot is empty or does not exist.
    pub fn slot(&self, track: TrackId, scene: usize) -> Option<&SlotModel> {
        self.track(track)?.slots.get(scene)?.as_ref()
    }

    /// The clip slot of a track in a scene, for a change.
    pub fn slot_mut(&mut self, track: TrackId, scene: usize) -> Option<&mut SlotModel> {
        self.touch();
        self.track_mut(track)?.slots.get_mut(scene)?.as_mut()
    }

    /// Put a clip into a slot, or empty the slot (`None`). Give the old content.
    ///
    /// Gives `None` if the track or the scene does not exist.
    pub fn set_slot(
        &mut self,
        track: TrackId,
        scene: usize,
        slot: Option<SlotModel>,
    ) -> Option<Option<SlotModel>> {
        let cell = self.track_mut(track)?.slots.get_mut(scene)?;
        Some(std::mem::replace(cell, slot))
    }

    /// Copy the clip of a track in the scene `from` into the scene `to`. A frozen track also
    /// copies the clip of its original, so an unfreeze gives the clip in both scenes.
    ///
    /// Does nothing if the track or a scene does not exist.
    pub fn copy_slot(&mut self, track: TrackId, from: usize, to: usize) {
        self.touch();
        let tracks = self.tracks.iter_mut().chain(&mut self.frozen);
        for track in tracks.filter(|t| t.id == track) {
            let Some(slot) = track.slots.get(from).cloned() else {
                continue;
            };
            if let Some(cell) = track.slots.get_mut(to) {
                *cell = slot;
            }
        }
    }
}
