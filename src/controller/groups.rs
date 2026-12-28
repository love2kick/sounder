//! Group tracks and the order of the track list: group, fold, move and drop.

use sounder_engine::TrackId;
use sounder_model::Project;

use super::{Controller, DropPlan};

/// The place where the user drops a dragged track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackDrop {
    /// The track goes before the track that is at this place of the track list now.
    pub index: usize,
    /// The group that holds the track then, or `None` for no group.
    pub group: Option<TrackId>,
}

impl Controller {
    /// Put tracks into a new group track before the first of them. Give the group ID.
    ///
    /// # Errors
    ///
    /// Gives a message if `members` is empty or a track does not exist.
    pub fn group_tracks(&mut self, members: &[TrackId]) -> Result<TrackId, String> {
        let first = members.first().ok_or("Select a track to group.")?;
        let index = self
            .project
            .track_index(*first)
            .ok_or_else(|| format!("Track {first} is gone. Select another track."))?;
        if let Some(missing) = members.iter().find(|m| self.project.track(**m).is_none()) {
            return Err(format!("Track {missing} is gone. Select another track."));
        }
        self.checkpoint("Group tracks", None);
        let name = format!(
            "Group {}",
            self.project
                .tracks()
                .iter()
                .filter(|t| t.routing.group)
                .count()
                + 1
        );
        let id = self.project.add_group(name, index, members);
        self.rebuild_graph();
        Ok(id)
    }

    /// Remove a group track. Its member tracks send their output to the output of the group.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a group track.
    pub fn ungroup(&mut self, group: TrackId) -> Result<(), String> {
        if !self.project.track(group).is_some_and(|t| t.routing.group) {
            return Err(format!("Track {group} is not a group track."));
        }
        self.remove_track(group)
    }

    /// Fold or unfold a group track: the views hide or show its members.
    /// The fold is not an undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a group track.
    pub fn set_folded(&mut self, group: TrackId, folded: bool) -> Result<(), String> {
        match self.project.track_mut(group) {
            Some(track) if track.routing.group => {
                track.routing.folded = folded;
                Ok(())
            }
            _ => Err(format!("Track {group} is not a group track.")),
        }
    }

    /// Set the heights of the clip rows of tracks in the Arrangement view
    /// (`None`: the default height). A height goes into the limits of
    /// [`sounder_model::MIN_TRACK_HEIGHT`] and
    /// [`sounder_model::MAX_TRACK_HEIGHT`]. The project keeps the heights,
    /// but a height is not an undo step, as a fold. A gone track is skipped.
    pub fn set_track_heights(&mut self, heights: &[(TrackId, Option<f32>)]) {
        for &(id, height) in heights {
            if let Some(track) = self.project.track_mut(id) {
                track.height = height.and_then(sounder_model::clamp_track_height);
            }
        }
    }

    /// Arm or disarm all MIDI tracks inside a group track.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a group track.
    pub fn arm_group(&mut self, group: TrackId, armed: bool) -> Result<(), String> {
        if !self.project.track(group).is_some_and(|t| t.routing.group) {
            return Err(format!("Track {group} is not a group track."));
        }
        let inside: Vec<TrackId> = self
            .project
            .tracks()
            .iter()
            .filter(|t| t.is_midi() && self.is_inside(t.id, group))
            .map(|t| t.id)
            .collect();
        for track in inside {
            self.set_armed(track, armed)?;
        }
        Ok(())
    }

    /// Tell if track `id` sends its output into `group`, directly or through other tracks.
    pub fn is_inside(&self, id: TrackId, group: TrackId) -> bool {
        self.project.is_inside(id, group)
    }

    /// Move a track to `index` in the track list.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn move_track(&mut self, id: TrackId, index: usize) -> Result<(), String> {
        let from = self
            .project
            .track_index(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        if from == index || from + 1 == index {
            return Ok(());
        }
        self.checkpoint("Move track", None);
        // An index after the track counts without the track.
        let to = if index > from { index - 1 } else { index };
        self.project.move_track(id, to);
        self.rebuild_graph();
        Ok(())
    }

    /// Tell what a drop of the dragged track `id` at `drop` does, without a change.
    ///
    /// # Errors
    ///
    /// Gives the reason if the track cannot go there: a group into itself, or a
    /// track that takes a signal from the group.
    pub fn plan_track_drop(&self, id: TrackId, drop: TrackDrop) -> Result<DropPlan, String> {
        let project = &self.project;
        let track = project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        let name = self.track_name(id);
        let group_name = |id: TrackId| project.track(id).map_or("", |t| t.name.as_str());
        let from = project.group_of(id);
        if from == drop.group {
            return Ok(DropPlan {
                doing: format!("Move {name}"),
                done: format!("{name} moved"),
            });
        }
        let way = match (from, drop.group) {
            (_, Some(group)) => {
                let into = group_name(group);
                if group == id || project.is_inside(group, id) {
                    return Err(format!("The group {} cannot go into itself.", track.name));
                }
                if project.takes_signal_of(id, group) {
                    return Err(format!(
                        "{name} cannot go into {into}: it takes a signal of the group."
                    ));
                }
                format!("into the group {into}")
            }
            (Some(group), None) => format!("out of the group {}", group_name(group)),
            (None, None) => String::new(),
        };
        // A track with a chosen output that is no group loses it: name it.
        let chosen = track
            .routing
            .output
            .filter(|output| Some(*output) != from)
            .map(|output| format!(". Its output was {}", self.track_name(output)))
            .unwrap_or_default();
        Ok(DropPlan {
            doing: format!("Move {name} {way}{chosen}"),
            done: format!("{name} moved {way}{chosen}"),
        })
    }

    /// Move a dragged track to `drop`: the place in the track list and the group.
    /// A group track takes all its tracks along. The output changes only if the
    /// group changes. This is one undo step. Give the text for the status bar, or
    /// `None` if nothing changes.
    ///
    /// # Errors
    ///
    /// See [`Self::plan_track_drop`]: nothing changes then.
    pub fn drop_track(&mut self, id: TrackId, drop: TrackDrop) -> Result<Option<String>, String> {
        let plan = self.plan_track_drop(id, drop)?;
        let project = &self.project;
        let from = project.group_of(id);
        let whole = project.track(id).is_some_and(|t| t.routing.group);
        let moved: Vec<TrackId> = project
            .tracks()
            .iter()
            .map(|t| t.id)
            .filter(|t| *t == id || whole && project.is_inside(*t, id))
            .collect();
        let regroup = from != drop.group;
        let order =
            |project: &Project| -> Vec<TrackId> { project.tracks().iter().map(|t| t.id).collect() };
        let mut next = project.clone();
        next.move_tracks(&moved, drop.index);
        if !regroup && order(&next) == order(project) {
            return Ok(None);
        }
        if regroup {
            next.set_output(id, drop.group)?;
        }
        let label = match (regroup, drop.group) {
            (false, _) => "Move track",
            (true, Some(_)) => "Move track into group",
            (true, None) => "Move track out of group",
        };
        self.checkpoint(label, None);
        self.project = next;
        self.rebuild_graph();
        Ok(Some(plan.done))
    }
}
