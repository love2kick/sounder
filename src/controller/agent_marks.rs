//! The marks of the agent edits and the owner of the transport.
//!
//! An agent works in the same project as the person. Two rules keep it out of
//! the way:
//! - The window marks each track, clip and device that an agent changed,
//!   until the next edit of the person.
//! - An agent does not take the transport while the person plays or records.
//!
//! See the section "Rules: the agent tools must not get in the way of a
//! person" in the plan.

use std::collections::{HashMap, HashSet};
use std::fmt::{self, Write as _};
use std::hash::{DefaultHasher, Hasher};

use sounder_model::{ChannelTarget, ClipId, DeviceId, Project, TrackId};

use super::Controller;

/// Who started the transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum PlayOwner {
    /// The person in the window (or nobody yet).
    #[default]
    Person,
    /// An agent through a tool call.
    Agent,
}

/// The tracks, clips and devices that an agent changed since the last edit
/// of the person.
#[derive(Debug, Default)]
pub(super) struct AgentMarks {
    tracks: HashSet<TrackId>,
    clips: HashSet<ClipId>,
    devices: HashSet<DeviceId>,
}

impl AgentMarks {
    fn clear(&mut self) {
        self.tracks.clear();
        self.clips.clear();
        self.devices.clear();
    }
}

/// What the controller knows of the agents.
#[derive(Debug, Default)]
pub(super) struct Agents {
    /// What an agent changed.
    marks: AgentMarks,
    /// Tells if a tool call of an agent runs now.
    editing: bool,
    play_owner: PlayOwner,
}

impl Agents {
    /// Tell if a tool call of an agent runs now.
    pub(super) fn is_editing(&self) -> bool {
        self.editing
    }

    /// Let the next edits be of an agent or of the person, for the tests.
    #[cfg(test)]
    pub(super) fn set_editing(&mut self, editing: bool) {
        self.editing = editing;
    }

    /// Take the marks out, to keep them during an edit that is no edit of the person.
    pub(super) fn take_marks(&mut self) -> AgentMarks {
        std::mem::take(&mut self.marks)
    }

    /// Put the marks of [`Self::take_marks`] back.
    pub(super) fn put_marks(&mut self, marks: AgentMarks) {
        self.marks = marks;
    }
}

/// A hash of the debug text of a value: a cheap fingerprint to find changes.
fn fingerprint(value: &impl fmt::Debug) -> u64 {
    struct HashWriter(DefaultHasher);
    impl fmt::Write for HashWriter {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            self.0.write(s.as_bytes());
            Ok(())
        }
    }
    let mut writer = HashWriter(DefaultHasher::new());
    // The writer never fails.
    let _ = write!(writer, "{value:?}");
    writer.0.finish()
}

/// The fingerprints of the tracks, clips and devices of a project.
#[derive(Debug, Default)]
pub struct Fingerprints {
    tracks: HashMap<TrackId, u64>,
    clips: HashMap<ClipId, u64>,
    devices: HashMap<DeviceId, u64>,
    /// One print of the return tracks and the master chain.
    buses: u64,
}

impl Fingerprints {
    /// Take the fingerprints of `project`.
    pub fn of(project: &Project) -> Self {
        let mut prints = Self::default();
        for track in project.tracks() {
            prints.tracks.insert(track.id, fingerprint(track));
            for clip in &track.clips {
                prints.clips.insert(clip.id, fingerprint(clip));
            }
        }
        let mut chains: Vec<ChannelTarget> = project
            .tracks()
            .iter()
            .map(|t| ChannelTarget::Track(t.id))
            .collect();
        chains.extend(
            project
                .returns()
                .iter()
                .map(|r| ChannelTarget::Return(r.id)),
        );
        chains.push(ChannelTarget::Master);
        for chain in chains {
            for device in project.devices(chain).unwrap_or_default() {
                prints.devices.insert(device.id, fingerprint(device));
            }
        }
        prints.buses = fingerprint(&(project.returns(), project.devices(ChannelTarget::Master)));
        prints
    }

    /// Give the tracks that `self` has and `before` has not: the new tracks.
    pub fn new_tracks(&self, before: &Self) -> Vec<TrackId> {
        self.tracks
            .keys()
            .filter(|id| !before.tracks.contains_key(id))
            .copied()
            .collect()
    }

    /// Give the first change from `before` to these prints that is outside
    /// a scope, or `None`.
    ///
    /// Args:
    ///     before: The prints before the edit.
    ///     tracks: The tracks of the scope. `None` allows every track. A new
    ///         track is always allowed: it changes no work of the person.
    ///     buses: Tells if the scope allows changes of the return tracks and
    ///         the master chain.
    pub fn change_outside(
        &self,
        before: &Self,
        tracks: Option<&[TrackId]>,
        buses: bool,
    ) -> Option<String> {
        if let Some(tracks) = tracks {
            for (id, print) in &before.tracks {
                if self.tracks.get(id) != Some(print) && !tracks.contains(id) {
                    return Some(format!("track {id}"));
                }
            }
        }
        (!buses && self.buses != before.buses).then(|| "the return tracks or the master".into())
    }
}

/// Add to `marks` the keys of `after` that are new or changed against `before`.
fn mark_changes<K: Copy + Eq + std::hash::Hash>(
    marks: &mut HashSet<K>,
    before: &HashMap<K, u64>,
    after: &HashMap<K, u64>,
) {
    for (key, print) in after {
        if before.get(key) != Some(print) {
            marks.insert(*key);
        }
    }
}

impl Controller {
    /// Start a tool call of an agent. Give the fingerprints of the project
    /// for [`Controller::end_agent_edit`].
    ///
    /// The edits until the end count as agent edits: they keep the marks and
    /// a play start belongs to the agent.
    pub fn begin_agent_edit(&mut self) -> Fingerprints {
        self.agents.editing = true;
        Fingerprints::of(&self.project)
    }

    /// End a tool call of an agent: mark the tracks, clips and devices that
    /// it changed.
    pub fn end_agent_edit(&mut self, before: &Fingerprints) {
        self.agents.editing = false;
        let after = Fingerprints::of(&self.project);
        mark_changes(&mut self.agents.marks.tracks, &before.tracks, &after.tracks);
        mark_changes(&mut self.agents.marks.clips, &before.clips, &after.clips);
        mark_changes(
            &mut self.agents.marks.devices,
            &before.devices,
            &after.devices,
        );
    }

    /// Forget the agent marks after an edit of the person. An agent edit keeps them.
    pub(super) fn person_edit(&mut self) {
        if !self.agents.editing {
            self.agents.marks.clear();
        }
    }

    /// Tell if an agent changed the track since the last edit of the person.
    pub fn agent_changed_track(&self, id: TrackId) -> bool {
        self.agents.marks.tracks.contains(&id)
    }

    /// Tell if an agent changed the clip since the last edit of the person.
    pub fn agent_changed_clip(&self, id: ClipId) -> bool {
        self.agents.marks.clips.contains(&id)
    }

    /// Tell if an agent changed the device since the last edit of the person.
    pub fn agent_changed_device(&self, id: DeviceId) -> bool {
        self.agents.marks.devices.contains(&id)
    }

    /// Note who starts the transport now: the agent during its tool call,
    /// else the person.
    pub(super) fn note_play_owner(&mut self) {
        self.agents.play_owner = if self.agents.editing {
            PlayOwner::Agent
        } else {
            PlayOwner::Person
        };
    }

    /// Tell if the person plays or records now: an agent must not take the
    /// transport then.
    pub fn person_has_transport(&self) -> bool {
        let busy = self.settings.playing || self.is_arrangement_recording();
        busy && self.agents.play_owner == PlayOwner::Person
    }
}

#[cfg(test)]
impl Controller {
    /// Set the play state that the engine reports, for the tests without an engine.
    pub(crate) fn set_playing_for_tests(&mut self, playing: bool) {
        self.settings.playing = playing;
    }

    /// Add a plugin effect at the end of a channel without its library, for the tests.
    #[cfg(test)]
    pub(crate) fn insert_plugin_for_tests(
        &mut self,
        channel: ChannelTarget,
        plugin: sounder_model::PluginRef,
    ) -> Option<DeviceId> {
        let kind = sounder_engine::DeviceKind::Plugin;
        let values = plugin.default_values();
        let project = &mut self.project;
        project.insert_device(channel, None, kind, values, Some(plugin))
    }

    /// Add a take lane with copies of the timeline clips of `track`.
    pub(crate) fn add_take_for_tests(&mut self, track: TrackId) {
        let clips = self.project.track(track).unwrap().clips.clone();
        self.project.add_take(track, &clips).unwrap();
    }

    /// Keep only the first `count` values of a device, like a device of an
    /// older project.
    pub(crate) fn truncate_device_params_for_tests(&mut self, id: DeviceId, count: usize) {
        if let Some(device) = self.project.device_mut(id) {
            device.params.truncate(count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{DeviceChoice, NewTrack, offline_controller};

    fn audio_track(c: &mut Controller, name: &str) -> TrackId {
        let id = c.add_track(NewTrack::Audio, None).unwrap();
        c.rename_track(id, name).unwrap();
        id
    }

    #[test]
    fn an_agent_edit_marks_the_changed_track_and_a_person_edit_clears_it() {
        let mut c = offline_controller();
        let kept = audio_track(&mut c, "Kept");
        let before = c.begin_agent_edit();
        let changed = audio_track(&mut c, "Agent");
        c.end_agent_edit(&before);
        assert!(c.agent_changed_track(changed));
        assert!(!c.agent_changed_track(kept));
        // The next agent call keeps the mark.
        let before = c.begin_agent_edit();
        c.end_agent_edit(&before);
        assert!(c.agent_changed_track(changed));
        // An edit of the person clears it.
        c.rename_track(kept, "Person").unwrap();
        assert!(!c.agent_changed_track(changed));
    }

    #[test]
    fn an_agent_device_change_marks_the_device() {
        let mut c = offline_controller();
        let track = audio_track(&mut c, "T");
        let target = ChannelTarget::Track(track);
        let builtin = |kind| DeviceChoice::Builtin(kind);
        let device = c
            .insert_device(target, None, &builtin(sounder_model::DeviceKind::Eq))
            .unwrap();
        let other = c
            .insert_device(target, None, &builtin(sounder_model::DeviceKind::Filter))
            .unwrap();
        let before = c.begin_agent_edit();
        c.set_device_params(device, &[(1, -6.0)]).unwrap();
        c.end_agent_edit(&before);
        assert!(c.agent_changed_device(device));
        assert!(!c.agent_changed_device(other));
    }

    #[test]
    fn the_person_owns_a_play_that_the_person_started() {
        let mut c = offline_controller();
        assert!(!c.person_has_transport());
        c.play();
        c.settings.playing = true;
        assert!(c.person_has_transport());
        let before = c.begin_agent_edit();
        c.play();
        c.end_agent_edit(&before);
        assert!(!c.person_has_transport(), "the agent started this play");
    }
}
