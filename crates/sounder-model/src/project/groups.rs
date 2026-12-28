//! Group tracks and their members.

use super::Project;
use super::ids::TrackId;
use super::track::TrackModel;

impl Project {
    /// The tracks that send their output into track `id`, in track order.
    pub fn members(&self, id: TrackId) -> impl Iterator<Item = &TrackModel> {
        self.tracks
            .iter()
            .filter(move |t| t.routing.output == Some(id))
    }

    /// Tell if track `id` is hidden: a group track that holds it (directly or
    /// through other groups) is folded.
    pub fn is_hidden(&self, id: TrackId) -> bool {
        let mut current = self.track(id).and_then(|t| t.routing.output);
        // The routing has no cycles, but a broken file can: stop after all tracks.
        for _ in 0..self.tracks.len() {
            let Some(parent) = current.and_then(|p| self.track(p)) else {
                return false;
            };
            if parent.routing.group && parent.routing.folded {
                return true;
            }
            current = parent.routing.output;
        }
        false
    }

    /// The nesting depth of a track: the number of group tracks that hold it.
    pub fn group_depth(&self, id: TrackId) -> usize {
        let mut depth = 0;
        let mut current = self.track(id).and_then(|t| t.routing.output);
        while let Some(parent) = current.and_then(|p| self.track(p)) {
            if parent.routing.group {
                depth += 1;
            }
            current = parent.routing.output;
            if depth > self.tracks.len() {
                break;
            }
        }
        depth
    }

    /// Tell if track `id` sends its output into `group`, directly or through other tracks.
    pub fn is_inside(&self, id: TrackId, group: TrackId) -> bool {
        let mut current = self.track(id).and_then(|t| t.routing.output);
        // The routing has no cycles, but a broken file can: stop after all tracks.
        for _ in 0..self.tracks.len() {
            match current {
                Some(parent) if parent == group => return true,
                Some(parent) => current = self.track(parent).and_then(|t| t.routing.output),
                None => return false,
            }
        }
        false
    }

    /// The innermost group that holds track `id`, directly or through other
    /// tracks. A group track is not in its own group.
    pub fn group_of(&self, id: TrackId) -> Option<TrackId> {
        let mut current = self.track(id)?.routing.output;
        for _ in 0..self.tracks.len() {
            let parent = self.track(current?)?;
            if parent.routing.group {
                return Some(parent.id);
            }
            current = parent.routing.output;
        }
        None
    }

    /// Give the index after track `id`. For a group track it is the index after
    /// the tracks of the group that follow it. Gives `None` if the track does
    /// not exist.
    pub fn block_end(&self, id: TrackId) -> Option<usize> {
        let index = self.track_index(id)?;
        let members = self.tracks[index + 1..].iter();
        let members = members.take_while(|t| self.is_inside(t.id, id)).count();
        let group = self.tracks[index].routing.group;
        Some(index + 1 + if group { members } else { 0 })
    }

    /// Add a group track at `index` in the track list. Give its ID.
    ///
    /// The tracks `members` send their output into the new group. Their old
    /// output becomes the output of the group, so the group can sit inside
    /// another group.
    pub fn add_group(
        &mut self,
        name: impl Into<String>,
        index: usize,
        members: &[TrackId],
    ) -> TrackId {
        let id = self.add_track(name);
        let output = members
            .first()
            .and_then(|m| self.track(*m))
            .and_then(|t| t.routing.output);
        if let Some(track) = self.track_mut(id) {
            track.routing.group = true;
            track.routing.output = output;
        }
        self.move_track(id, index);
        for member in members {
            if let Some(track) = self.track_mut(*member) {
                track.routing.output = Some(id);
            }
        }
        id
    }
}
