//! The automation lanes of the tracks, the slots, the clips, the return tracks and the master.

use crate::automation::{AutomationLane, AutomationOwner, AutomationTarget};

use super::Project;

impl Project {
    /// The automation lanes of an owner, or `None` if the owner does not exist.
    pub fn lanes(&self, owner: AutomationOwner) -> Option<&[AutomationLane]> {
        match owner {
            AutomationOwner::Track(track) => self.track(track).map(|t| &t.automation[..]),
            AutomationOwner::Slot(track, scene) => {
                self.slot(track, scene).map(|s| &s.envelopes[..])
            }
            AutomationOwner::Clip(track, clip) => self
                .clip(clip)
                .filter(|(t, _)| *t == track)
                .map(|(_, c)| &c.envelopes[..]),
            AutomationOwner::Return(id) => self.return_track(id).map(|r| &r.automation[..]),
            AutomationOwner::Master => Some(&self.song.master_automation),
        }
    }

    /// The automation lanes of an owner, for a change.
    pub fn lanes_mut(&mut self, owner: AutomationOwner) -> Option<&mut Vec<AutomationLane>> {
        self.touch();
        match owner {
            AutomationOwner::Track(track) => self.track_mut(track).map(|t| &mut t.automation),
            AutomationOwner::Slot(track, scene) => {
                self.slot_mut(track, scene).map(|s| &mut s.envelopes)
            }
            AutomationOwner::Clip(track, clip) => self
                .track_mut(track)?
                .clips
                .iter_mut()
                .find(|c| c.id == clip)
                .map(|c| &mut c.envelopes),
            AutomationOwner::Return(id) => self
                .returns
                .iter_mut()
                .find(|r| r.id == id)
                .map(|r| &mut r.automation),
            AutomationOwner::Master => Some(&mut self.song.master_automation),
        }
    }

    /// Tell if the arrangement lanes of a channel show as one thin strip. The
    /// envelopes of a clip have no strip.
    pub fn lanes_folded(&self, owner: AutomationOwner) -> bool {
        match owner {
            AutomationOwner::Track(id) => self.track(id).is_some_and(|t| t.lanes_folded),
            AutomationOwner::Return(id) => self.return_track(id).is_some_and(|r| r.lanes_folded),
            AutomationOwner::Master => self.song.master_lanes_folded,
            AutomationOwner::Slot(..) | AutomationOwner::Clip(..) => false,
        }
    }

    /// Show the arrangement lanes of a channel as one thin strip, or all of them. Give
    /// `false` if the owner does not exist or is a clip.
    pub fn set_lanes_folded(&mut self, owner: AutomationOwner, folded: bool) -> bool {
        self.touch();
        let state = match owner {
            AutomationOwner::Track(id) => self.track_mut(id).map(|t| &mut t.lanes_folded),
            AutomationOwner::Return(id) => {
                let mut returns = self.returns.iter_mut();
                returns.find(|r| r.id == id).map(|r| &mut r.lanes_folded)
            }
            AutomationOwner::Master => Some(&mut self.song.master_lanes_folded),
            AutomationOwner::Slot(..) | AutomationOwner::Clip(..) => None,
        };
        state.map(|state| *state = folded).is_some()
    }

    /// All automation lanes: of the tracks, the slots, the return tracks and the master.
    pub fn all_lanes(&self) -> impl Iterator<Item = &AutomationLane> {
        self.tracks
            .iter()
            .flat_map(|t| {
                t.automation
                    .iter()
                    .chain(t.slots.iter().flatten().flat_map(|s| &s.envelopes))
                    .chain(t.clips.iter().flat_map(|c| &c.envelopes))
            })
            .chain(self.returns.iter().flat_map(|r| &r.automation))
            .chain(&self.song.master_automation)
    }

    /// All automation lanes, for a change. See [`Self::all_lanes`].
    pub fn all_lanes_mut(&mut self) -> impl Iterator<Item = &mut AutomationLane> {
        self.touch();
        self.tracks
            .iter_mut()
            .flat_map(|t| {
                t.automation
                    .iter_mut()
                    .chain(t.slots.iter_mut().flatten().flat_map(|s| &mut s.envelopes))
                    .chain(t.clips.iter_mut().flat_map(|c| &mut c.envelopes))
            })
            .chain(self.returns.iter_mut().flat_map(|r| &mut r.automation))
            .chain(&mut self.song.master_automation)
    }

    /// Keep only the lanes (of all channels and slots) with a target that `keep` accepts.
    pub(crate) fn retain_lanes(&mut self, keep: impl Fn(AutomationTarget) -> bool) {
        for track in &mut self.tracks {
            track.automation.retain(|lane| keep(lane.target));
            for slot in track.slots.iter_mut().flatten() {
                slot.envelopes.retain(|lane| keep(lane.target));
            }
            for clip in &mut track.clips {
                clip.envelopes.retain(|lane| keep(lane.target));
            }
        }
        for ret in &mut self.returns {
            ret.automation.retain(|lane| keep(lane.target));
        }
        self.song.master_automation.retain(|lane| keep(lane.target));
    }
}
