//! The place of a new track, and the move of a track into a group.
//!
//! All ways to add a track use one rule ([`Controller::place_next_to`]): the
//! new track goes directly after the current track, into the same group. On a
//! group track it goes after the last track of the group. Thus a new track never
//! splits the frame of a group.

use sounder_engine::TrackId;

use super::{Controller, TrackDrop};

/// The place of a new track in the track list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewPlace {
    /// The place in the track list.
    pub index: usize,
    /// The group that holds the track, or `None`.
    pub group: Option<TrackId>,
    /// The track that the new track goes next to, or `None` at the end.
    pub beside: Option<TrackId>,
}

impl Controller {
    /// Give the place of a new track next to `track`, or at the end:
    ///
    /// - After a track, in the group that holds it.
    /// - On a group track: after the last track of the group, in the group.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn place_next_to(&self, track: Option<TrackId>) -> Result<NewPlace, String> {
        let Some(id) = track else {
            return Ok(NewPlace {
                index: self.project.tracks().len(),
                group: None,
                beside: None,
            });
        };
        let index = self
            .project
            .block_end(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        Ok(NewPlace {
            index,
            group: self.group_around(id),
            beside: track,
        })
    }

    /// Give the place of a new track after `track` and outside all groups:
    /// after the outermost group that holds the track.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn place_outside_groups(&self, track: TrackId) -> Result<NewPlace, String> {
        let place = self.place_next_to(Some(track))?;
        let outer = std::iter::successors(place.group, |g| self.project.group_of(*g)).last();
        Ok(NewPlace {
            index: self.end_of_frame(track, outer).unwrap_or(place.index),
            group: None,
            ..place
        })
    }

    /// Tell a place in words: "after 6 Bass, in the group Drum bus", or
    /// "at the end".
    pub fn place_text(&self, place: &NewPlace) -> String {
        let group = place.group.and_then(|id| self.project.track(id));
        match (place.beside, group) {
            (None, _) => "at the end".to_owned(),
            (Some(beside), Some(group)) if beside == group.id => {
                format!("at the end of the group {}", group.name)
            }
            (Some(beside), Some(group)) => {
                format!(
                    "after {}, in the group {}",
                    self.track_name(beside),
                    group.name
                )
            }
            (Some(beside), None) => format!("after {}", self.track_name(beside)),
        }
    }

    /// Give the group of a new track next to `id`: the track itself if it is a
    /// group track, else the innermost group that holds it.
    fn group_around(&self, id: TrackId) -> Option<TrackId> {
        match self.project.track(id) {
            Some(track) if track.routing.group => Some(id),
            _ => self.project.group_of(id),
        }
    }

    /// Give the index after the frame of `group` around `track`: after the
    /// tracks of the group that stand together with the track.
    fn end_of_frame(&self, track: TrackId, group: Option<TrackId>) -> Option<usize> {
        let (group, start) = (group?, self.project.track_index(track)?);
        let inside = |id| id == group || self.project.is_inside(id, group);
        let tracks = &self.project.tracks()[start..];
        Some(start + tracks.iter().take_while(|t| inside(t.id)).count())
    }

    /// Finish the new track `id` at `place`: the group, the row height of the
    /// track beside it, and the groups around it unfold. The caller makes the
    /// undo step.
    pub(super) fn settle_track(&mut self, id: TrackId, place: &NewPlace) -> Result<(), String> {
        if let Some(group) = place.group {
            self.project.set_output(id, Some(group))?;
        }
        let height = place
            .beside
            .and_then(|b| self.project.track(b))
            .and_then(|t| t.height);
        if let Some(track) = self.project.track_mut(id) {
            track.height = height;
        }
        let mut group = place.group;
        while let Some(id) = group {
            if let Some(track) = self.project.track_mut(id) {
                track.routing.folded = false;
            }
            group = self.project.group_of(id);
        }
        Ok(())
    }

    /// Give the place for the move of track `id` to `group`: after its last
    /// track, or outside all groups (`None`) after the group that holds the track.
    pub fn group_drop(&self, id: TrackId, group: Option<TrackId>) -> TrackDrop {
        let index = match group {
            Some(group) => self.project.block_end(group),
            None => {
                let around =
                    std::iter::successors(self.project.group_of(id), |g| self.project.group_of(*g));
                self.end_of_frame(id, around.last())
                    .or_else(|| self.project.track_index(id))
            }
        };
        TrackDrop {
            index: index.unwrap_or(self.project.tracks().len()),
            group,
        }
    }
}

#[cfg(test)]
mod tests;
