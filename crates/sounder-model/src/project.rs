//! The project: tracks, return tracks, the master track and the sends.

use std::fmt;
use std::path::PathBuf;

use crate::clip::ClipModel;

/// The ID of a track. Track IDs start at 1 and are not used again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TrackId(pub u32);

impl fmt::Display for TrackId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The ID of a return track. Return IDs start at 1 and are not used again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReturnId(pub u32);

impl fmt::Display for ReturnId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "r{}", self.0)
    }
}

/// A mixer channel: a track, a return track or the master track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelTarget {
    /// An audio track.
    Track(TrackId),
    /// A return track.
    Return(ReturnId),
    /// The master track.
    Master,
}

impl fmt::Display for ChannelTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Track(id) => write!(f, "{id}"),
            Self::Return(id) => write!(f, "{id}"),
            Self::Master => write!(f, "master"),
        }
    }
}

/// The settings of a mixer channel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelModel {
    /// The volume as a linear gain.
    pub volume: f32,
    /// The pan position: -1 is left, 0 is center, 1 is right.
    pub pan: f32,
    /// Tells if the channel is muted.
    pub mute: bool,
    /// Tells if the channel is soloed.
    pub solo: bool,
}

impl Default for ChannelModel {
    fn default() -> Self {
        Self {
            volume: 1.0,
            pan: 0.0,
            mute: false,
            solo: false,
        }
    }
}

/// A send from a track to a return track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SendModel {
    /// The return track.
    pub target: ReturnId,
    /// The send level as a linear gain.
    pub level: f32,
    /// Tells if the send takes the signal before the volume, pan and mute.
    pub pre_fader: bool,
}

/// An audio track.
#[derive(Debug, Clone)]
pub struct TrackModel {
    /// The track ID.
    pub id: TrackId,
    /// The name for people.
    pub name: String,
    /// The source audio file, or `None`.
    pub file: Option<PathBuf>,
    /// The clip, or `None` for an empty track.
    pub clip: Option<ClipModel>,
    /// The mixer channel.
    pub channel: ChannelModel,
    /// The sends. A return track without a send entry gets no signal.
    pub sends: Vec<SendModel>,
    /// The latency of a test device on the track in frames. 0 means no device.
    ///
    /// The test device is a pure delay that reports its latency. It lets the
    /// latency compensation work before real devices exist.
    pub test_latency: u32,
}

/// A return track. Sends from the tracks feed it.
#[derive(Debug, Clone)]
pub struct ReturnModel {
    /// The return ID.
    pub id: ReturnId,
    /// The name for people.
    pub name: String,
    /// The mixer channel.
    pub channel: ChannelModel,
}

/// The project: the full editable state of the mix.
#[derive(Debug, Clone)]
pub struct Project {
    tracks: Vec<TrackModel>,
    returns: Vec<ReturnModel>,
    master: ChannelModel,
    next_track: u32,
    next_return: u32,
}

impl Default for Project {
    fn default() -> Self {
        Self::new()
    }
}

impl Project {
    /// Make an empty project.
    pub fn new() -> Self {
        Self {
            tracks: Vec::new(),
            returns: Vec::new(),
            master: ChannelModel::default(),
            next_track: 1,
            next_return: 1,
        }
    }

    /// The tracks in the order of creation.
    pub fn tracks(&self) -> &[TrackModel] {
        &self.tracks
    }

    /// The return tracks in the order of creation.
    pub fn returns(&self) -> &[ReturnModel] {
        &self.returns
    }

    /// The master channel.
    pub fn master(&self) -> &ChannelModel {
        &self.master
    }

    /// Add a track. Give its ID.
    pub fn add_track(
        &mut self,
        name: impl Into<String>,
        file: Option<PathBuf>,
        clip: Option<ClipModel>,
    ) -> TrackId {
        let id = TrackId(self.next_track);
        self.next_track += 1;
        self.tracks.push(TrackModel {
            id,
            name: name.into(),
            file,
            clip,
            channel: ChannelModel::default(),
            sends: Vec::new(),
            test_latency: 0,
        });
        id
    }

    /// Remove a track. Give the removed track.
    pub fn remove_track(&mut self, id: TrackId) -> Option<TrackModel> {
        let index = self.tracks.iter().position(|t| t.id == id)?;
        Some(self.tracks.remove(index))
    }

    /// The track with the ID `id`.
    pub fn track(&self, id: TrackId) -> Option<&TrackModel> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// The track with the ID `id`, for a change.
    pub fn track_mut(&mut self, id: TrackId) -> Option<&mut TrackModel> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    /// Add a return track. Give its ID.
    pub fn add_return(&mut self, name: impl Into<String>) -> ReturnId {
        let id = ReturnId(self.next_return);
        self.next_return += 1;
        self.returns.push(ReturnModel {
            id,
            name: name.into(),
            channel: ChannelModel::default(),
        });
        id
    }

    /// Remove a return track and all sends to it. Give the removed return track.
    pub fn remove_return(&mut self, id: ReturnId) -> Option<ReturnModel> {
        let index = self.returns.iter().position(|r| r.id == id)?;
        for track in &mut self.tracks {
            track.sends.retain(|send| send.target != id);
        }
        Some(self.returns.remove(index))
    }

    /// The return track with the ID `id`.
    pub fn return_track(&self, id: ReturnId) -> Option<&ReturnModel> {
        self.returns.iter().find(|r| r.id == id)
    }

    /// Tell if the mixer channel exists.
    pub fn has_channel(&self, target: ChannelTarget) -> bool {
        match target {
            ChannelTarget::Track(id) => self.track(id).is_some(),
            ChannelTarget::Return(id) => self.return_track(id).is_some(),
            ChannelTarget::Master => true,
        }
    }

    /// The settings of a mixer channel, for a change. `None` if the channel does not exist.
    pub fn channel_mut(&mut self, target: ChannelTarget) -> Option<&mut ChannelModel> {
        match target {
            ChannelTarget::Track(id) => self.track_mut(id).map(|t| &mut t.channel),
            ChannelTarget::Return(id) => self
                .returns
                .iter_mut()
                .find(|r| r.id == id)
                .map(|r| &mut r.channel),
            ChannelTarget::Master => Some(&mut self.master),
        }
    }

    /// Set a send from a track to a return track. Give the new send.
    ///
    /// Gives `None` if the track or the return track does not exist.
    pub fn set_send(
        &mut self,
        track: TrackId,
        target: ReturnId,
        level: f32,
        pre_fader: bool,
    ) -> Option<SendModel> {
        self.return_track(target)?;
        let track = self.track_mut(track)?;
        let send = SendModel {
            target,
            level,
            pre_fader,
        };
        match track.sends.iter_mut().find(|s| s.target == target) {
            Some(existing) => *existing = send,
            None => track.sends.push(send),
        }
        Some(send)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_increase_and_are_not_used_again() {
        let mut project = Project::new();
        let a = project.add_track("a", None, None);
        let b = project.add_track("b", None, None);
        project.remove_track(b);
        let c = project.add_track("c", None, None);
        assert_eq!((a, b, c), (TrackId(1), TrackId(2), TrackId(3)));
        assert_eq!(project.add_return("A"), ReturnId(1));
    }

    #[test]
    fn set_send_adds_or_changes_send() {
        let mut project = Project::new();
        let track = project.add_track("a", None, None);
        let ret = project.add_return("A");
        project.set_send(track, ret, 0.5, false).unwrap();
        project.set_send(track, ret, 0.25, true).unwrap();
        let sends = &project.track(track).unwrap().sends;
        assert_eq!(sends.len(), 1);
        assert_eq!((sends[0].level, sends[0].pre_fader), (0.25, true));
    }

    #[test]
    fn send_to_missing_return_is_rejected() {
        let mut project = Project::new();
        let track = project.add_track("a", None, None);
        assert!(project.set_send(track, ReturnId(9), 1.0, false).is_none());
    }

    #[test]
    fn remove_return_removes_sends() {
        let mut project = Project::new();
        let track = project.add_track("a", None, None);
        let ret = project.add_return("A");
        project.set_send(track, ret, 0.5, false);
        project.remove_return(ret).unwrap();
        assert!(project.track(track).unwrap().sends.is_empty());
        assert!(!project.has_channel(ChannelTarget::Return(ret)));
    }

    #[test]
    fn channel_mut_finds_each_kind() {
        let mut project = Project::new();
        let track = project.add_track("a", None, None);
        let ret = project.add_return("A");
        project
            .channel_mut(ChannelTarget::Track(track))
            .unwrap()
            .mute = true;
        project.channel_mut(ChannelTarget::Return(ret)).unwrap().pan = -1.0;
        project.channel_mut(ChannelTarget::Master).unwrap().volume = 0.5;
        assert!(project.track(track).unwrap().channel.mute);
        assert_eq!(project.return_track(ret).unwrap().channel.pan, -1.0);
        assert_eq!(project.master().volume, 0.5);
        assert!(
            project
                .channel_mut(ChannelTarget::Track(TrackId(9)))
                .is_none()
        );
    }
}
