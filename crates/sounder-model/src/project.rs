//! The project: tracks, return tracks, the master track, the sends and the scenes.

use std::fmt;
use std::path::PathBuf;

use crate::clip::ClipModel;
use crate::midi::{InstrumentModel, MidiArrangementClip};
use crate::session::{SceneModel, SlotModel};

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

/// A track: an audio track, or a MIDI track with an instrument.
#[derive(Debug, Clone)]
pub struct TrackModel {
    /// The track ID.
    pub id: TrackId,
    /// The name for people.
    pub name: String,
    /// The source audio file, or `None`.
    pub file: Option<PathBuf>,
    /// The audio clip on the timeline (the arrangement clip), or `None`.
    pub clip: Option<ClipModel>,
    /// The instrument. `Some` makes the track a MIDI track.
    pub instrument: Option<InstrumentModel>,
    /// The MIDI clip on the timeline, or `None`.
    pub midi_clip: Option<MidiArrangementClip>,
    /// Tells if the track gets the MIDI input and records into its slots.
    pub armed: bool,
    /// Tells if the notes of the track also go to the MIDI output device.
    pub midi_out: bool,
    /// The clip slots of the Session view: one for each scene.
    pub slots: Vec<Option<SlotModel>>,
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

impl TrackModel {
    /// Tell if the track is a MIDI track.
    pub fn is_midi(&self) -> bool {
        self.instrument.is_some()
    }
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
    scenes: Vec<SceneModel>,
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
            scenes: Vec::new(),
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

    /// The scenes, from the top row.
    pub fn scenes(&self) -> &[SceneModel] {
        &self.scenes
    }

    /// Add a scene at the bottom. Each track gets an empty slot. Give the scene index.
    pub fn add_scene(&mut self, name: impl Into<String>) -> usize {
        self.scenes.push(SceneModel { name: name.into() });
        for track in &mut self.tracks {
            track.slots.push(None);
        }
        self.scenes.len() - 1
    }

    /// Remove a scene and its slots. Give the removed scene.
    pub fn remove_scene(&mut self, scene: usize) -> Option<SceneModel> {
        if scene >= self.scenes.len() {
            return None;
        }
        for track in &mut self.tracks {
            track.slots.remove(scene);
        }
        Some(self.scenes.remove(scene))
    }

    /// The clip slot of a track in a scene. `None` if the slot is empty or does not exist.
    pub fn slot(&self, track: TrackId, scene: usize) -> Option<&SlotModel> {
        self.track(track)?.slots.get(scene)?.as_ref()
    }

    /// The clip slot of a track in a scene, for a change.
    pub fn slot_mut(&mut self, track: TrackId, scene: usize) -> Option<&mut SlotModel> {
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
            instrument: None,
            midi_clip: None,
            armed: false,
            midi_out: false,
            slots: vec![None; self.scenes.len()],
            channel: ChannelModel::default(),
            sends: Vec::new(),
            test_latency: 0,
        });
        id
    }

    /// Add a MIDI track with an instrument. Give its ID.
    pub fn add_midi_track(
        &mut self,
        name: impl Into<String>,
        instrument: InstrumentModel,
    ) -> TrackId {
        let id = self.add_track(name, None, None);
        if let Some(track) = self.track_mut(id) {
            track.instrument = Some(instrument);
        }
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

    fn slot(name: &str) -> SlotModel {
        use std::sync::Arc;

        use sounder_core::buffer::AudioBuffer;

        use crate::clip::{ClipParams, ClipSource};

        SlotModel {
            name: name.into(),
            file: None,
            clip: crate::SlotClip::Audio(ClipModel {
                source: ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![vec![0.0]]))),
                sample_rate: 48_000,
                params: ClipParams::full(1, 0.0, 48_000.0),
            }),
            mode: crate::LaunchMode::Trigger,
        }
    }

    #[test]
    fn scenes_give_each_track_a_slot() {
        let mut project = Project::new();
        let a = project.add_track("a", None, None);
        assert_eq!(project.add_scene("one"), 0);
        let b = project.add_track("b", None, None);
        assert_eq!(project.add_scene("two"), 1);
        assert_eq!(project.track(a).unwrap().slots.len(), 2);
        assert_eq!(project.track(b).unwrap().slots.len(), 2);
    }

    #[test]
    fn set_slot_and_remove_scene() {
        let mut project = Project::new();
        let track = project.add_track("a", None, None);
        project.add_scene("one");
        project.add_scene("two");
        assert!(
            project
                .set_slot(track, 1, Some(slot("loop")))
                .unwrap()
                .is_none()
        );
        assert_eq!(project.slot(track, 1).unwrap().name, "loop");
        assert!(project.set_slot(track, 5, Some(slot("x"))).is_none());

        project.remove_scene(0).unwrap();
        assert_eq!(project.scenes().len(), 1);
        assert_eq!(project.slot(track, 0).unwrap().name, "loop");
        assert!(project.remove_scene(3).is_none());
    }

    #[test]
    fn midi_track_has_instrument() {
        let mut project = Project::new();
        let audio = project.add_track("a", None, None);
        let midi = project.add_midi_track(
            "synth",
            crate::InstrumentModel {
                kind: crate::InstrumentKind::Synth,
                params: vec![0.0; 3],
                sample: None,
            },
        );
        assert!(!project.track(audio).unwrap().is_midi());
        assert!(project.track(midi).unwrap().is_midi());
        assert!(!project.track(midi).unwrap().armed);
    }

    #[test]
    fn slot_clip_loop_flag() {
        use std::sync::Arc;

        let mut clip =
            crate::SlotClip::Midi(Arc::new(crate::MidiClip::new(Vec::new(), 960.0, false)));
        assert!(!clip.looped());
        clip.set_looped(true);
        assert!(clip.looped());
        assert!(clip.audio().is_none());
        assert!(clip.midi().is_some());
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
