//! The project: tracks, return tracks, the master track, the sends and the scenes.

use std::sync::atomic::{AtomicU64, Ordering};

use sounder_core::time::TimeSignature;

use crate::device::DeviceModel;
use crate::lines::free_name;
use crate::rack::all_device_ids;
use crate::session::SceneModel;
use crate::song::SongModel;

use modulators::mark_modulators;

mod chains;
mod channel;
mod clips;
mod copies;
mod devices;
mod files;
mod groups;
mod ids;
mod lanes;
mod midi_routes;
mod modulators;
mod racks;
mod routing;
mod scenes;
mod track;
mod tracks;

pub use channel::{ChannelModel, ReturnModel, SendModel};
pub use ids::{ChainRef, ChannelTarget, RackOwner, ReturnId, TrackId};
pub use midi_routes::{MidiInputRoute, MidiOutputRoute, Monitor};
pub use track::{MAX_TRACK_HEIGHT, MIN_TRACK_HEIGHT, TrackModel, clamp_track_height};

/// The project: the full editable state of the mix.
#[derive(Debug, Clone)]
pub struct Project {
    pub(crate) tracks: Vec<TrackModel>,
    pub(crate) returns: Vec<ReturnModel>,
    scenes: Vec<SceneModel>,
    master: ChannelModel,
    pub(crate) master_devices: Vec<DeviceModel>,
    /// The crossfader position: -1 is side A, 1 is side B.
    crossfader: f32,
    /// The locators, the tempo map, the groove pool and the master automation.
    pub(crate) song: SongModel,
    next_track: u32,
    next_return: u32,
    next_device: u32,
    pub(crate) next_clip: u32,
    /// The original tracks of the frozen tracks. A frozen track has the ID of
    /// its original. The project file does not keep this list: a save writes
    /// the originals. The undo history keeps it with the tracks.
    pub(crate) frozen: Vec<TrackModel>,
    /// The transport values that the user set, for the undo history. The
    /// project file keeps the transport in its own part.
    pub transport: TransportValues,
    /// The number of the last change (see [`Project::revision`]).
    revision: u64,
}

/// The parts of a project, for example from a project file (see [`Project::from_parts`]).
#[derive(Debug, Clone, Default)]
pub struct ProjectParts {
    /// The tracks in their order.
    pub tracks: Vec<TrackModel>,
    /// The original tracks of the frozen tracks.
    pub frozen: Vec<TrackModel>,
    /// The return tracks.
    pub returns: Vec<ReturnModel>,
    /// The scenes, from the top row.
    pub scenes: Vec<SceneModel>,
    /// The master channel.
    pub master: ChannelModel,
    /// The effect devices of the master channel.
    pub master_devices: Vec<DeviceModel>,
}

/// The source of the project revisions. Each change takes a new number from
/// it, so the numbers of all projects (also the undo copies) are different.
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

/// Give a revision number that no project has had.
fn next_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

/// The transport values that the undo history keeps: the tempo, the time
/// signature and the loop. A scene launch, the tempo nudge and the external
/// clock change the transport, but not these values.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TransportValues {
    /// The tempo in BPM.
    pub tempo: f64,
    /// The time signature.
    pub signature: TimeSignature,
    /// The loop start and end in ticks.
    pub loop_range: (f64, f64),
    /// Tells if the loop is on.
    pub loop_enabled: bool,
}

impl Default for Project {
    fn default() -> Self {
        Self::new()
    }
}

impl Project {
    /// The number of the last change of the project. Each method that can
    /// change the project gives it a new number, and a copy keeps the number.
    /// So two projects with the same revision have the same content, and a
    /// check for changes compares numbers instead of the full project. The
    /// field `transport` is not part of the revision.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Give the project a new revision before a change. The methods that
    /// change the project call this. The controller also calls it for each
    /// undo step, so an edit through a method that forgets it still counts.
    pub fn touch(&mut self) {
        self.revision = next_revision();
    }

    /// Make an empty project.
    pub fn new() -> Self {
        Self {
            tracks: Vec::new(),
            returns: Vec::new(),
            scenes: Vec::new(),
            master: ChannelModel::default(),
            master_devices: Vec::new(),
            crossfader: 0.0,
            song: SongModel::default(),
            next_track: 1,
            next_return: 1,
            next_device: 1,
            next_clip: 1,
            frozen: Vec::new(),
            transport: TransportValues::default(),
            revision: next_revision(),
        }
    }

    /// Make a project from its parts.
    ///
    /// Each track gets one slot for each scene: missing slots are empty. If a track or the
    /// original of a frozen track has clips after the last scene, new scenes at the bottom keep
    /// them. Extra slots without a clip are removed. The next IDs come after the highest IDs in the parts,
    /// also in the originals of the frozen tracks: an unfreeze never gives two
    /// devices or clips one ID.
    pub fn from_parts(parts: ProjectParts) -> Self {
        let ProjectParts {
            mut tracks,
            mut frozen,
            mut returns,
            mut scenes,
            master,
            mut master_devices,
        } = parts;
        // An original without its frozen track has nothing to unfreeze.
        frozen.retain(|original| tracks.iter().any(|t| t.id == original.id));
        add_scenes_for_clips(&mut scenes, tracks.iter().chain(&frozen));
        for track in tracks.iter_mut().chain(frozen.iter_mut()) {
            track.slots.resize(scenes.len(), None);
            track.sort_clips();
            mark_modulators(&mut track.devices, track.instrument.as_mut());
        }
        for ret in &mut returns {
            mark_modulators(&mut ret.devices, None);
        }
        mark_modulators(&mut master_devices, None);
        let mut project = Self {
            tracks,
            returns,
            scenes,
            master,
            master_devices,
            frozen,
            ..Self::new()
        };
        project.count_ids();
        project.name_all_chain_instruments();
        project
    }

    /// Give an ID to each chain instrument without one: before MIDI learn for them, only plugins
    /// and patches had an ID.
    fn name_all_chain_instruments(&mut self) {
        let mut tracks = std::mem::take(&mut self.tracks);
        let mut frozen = std::mem::take(&mut self.frozen);
        let instruments = tracks.iter_mut().chain(&mut frozen);
        for instrument in instruments.filter_map(|track| track.instrument.as_mut()) {
            self.name_chain_instruments(instrument);
        }
        self.tracks = tracks;
        self.frozen = frozen;
    }

    /// Set the next IDs after the highest IDs of the tracks, the return tracks, the
    /// clips and the devices.
    fn count_ids(&mut self) {
        let next = |ids: &mut dyn Iterator<Item = u32>| ids.max().map_or(1, |id| id + 1);
        let tracks = || self.tracks.iter().chain(&self.frozen);
        let track_id = next(&mut self.tracks.iter().map(|t| t.id.0));
        let return_id = next(&mut self.returns.iter().map(|r| r.id.0));
        let takes = tracks().flat_map(|t| t.takes.iter().flat_map(|lane| &lane.clips));
        let clips = tracks().flat_map(|t| &t.clips).chain(takes);
        let clip_id = next(&mut clips.map(|c| c.id.0));

        let mut ids = Vec::new();
        let returns = self.returns.iter().map(|r| &r.devices);
        for list in (tracks().flat_map(TrackModel::device_lists))
            .chain(returns)
            .chain([&self.master_devices])
        {
            all_device_ids(list, &mut ids);
        }
        // An instrument in an instrument rack chain has an ID from the same counter.
        ids.extend(
            tracks()
                .filter_map(|t| t.instrument.as_ref()?.rack.as_ref())
                .flat_map(|rack| rack.chain_instruments())
                .filter_map(|instrument| instrument.id),
        );
        let device_id = next(&mut ids.into_iter().map(|id| id.0));
        self.next_track = track_id;
        self.next_return = return_id;
        self.next_clip = clip_id;
        self.next_device = device_id;
    }

    /// The crossfader position: -1 is side A, 1 is side B.
    pub fn crossfader(&self) -> f32 {
        self.crossfader
    }

    /// Set the crossfader position. The value is clamped to -1 to 1.
    pub fn set_crossfader(&mut self, position: f32) {
        self.touch();
        self.crossfader = position.clamp(-1.0, 1.0);
    }

    /// The song data: locators, tempo map, groove pool and master automation.
    pub fn song(&self) -> &SongModel {
        &self.song
    }

    /// The song data, for a change. The caller keeps the lists sorted (see [`SongModel::sort`]).
    pub fn song_mut(&mut self) -> &mut SongModel {
        self.touch();
        &mut self.song
    }
}

/// Add scenes until each clip in the slots of `tracks` has a scene.
fn add_scenes_for_clips<'a>(
    scenes: &mut Vec<SceneModel>,
    tracks: impl Iterator<Item = &'a TrackModel>,
) {
    let used = |track: &TrackModel| track.slots.iter().rposition(Option::is_some);
    let count = tracks.filter_map(used).max().map_or(0, |last| last + 1);
    while scenes.len() < count {
        let name = free_name("Recovered", scenes.iter().map(|s| s.name.as_str()));
        scenes.push(SceneModel::new(name));
    }
}

#[cfg(test)]
mod tests;
