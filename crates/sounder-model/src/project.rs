//! The project: tracks, return tracks, the master track, the sends and the scenes.

use std::sync::atomic::{AtomicU64, Ordering};

use sounder_core::time::TimeSignature;

use crate::device::DeviceModel;
use crate::midi::InstrumentModel;
use crate::rack::all_device_ids;
use crate::session::SceneModel;
use crate::song::SongModel;

use modulators::mark_modulators;

mod chains;
mod channel;
mod clips;
mod copies;
mod devices;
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

    /// Make a project from its parts, for example from a project file.
    ///
    /// Each track gets one slot for each scene: missing slots are empty, extra
    /// slots are removed. The next IDs come after the highest IDs in the parts.
    pub fn from_parts(
        tracks: Vec<TrackModel>,
        returns: Vec<ReturnModel>,
        scenes: Vec<SceneModel>,
        master: ChannelModel,
        master_devices: Vec<DeviceModel>,
    ) -> Self {
        Self::from_parts_with_frozen(tracks, Vec::new(), returns, scenes, master, master_devices)
    }

    /// Make a project from its parts and the originals of its frozen tracks.
    ///
    /// The same as [`Project::from_parts`], and the next IDs also come after
    /// the IDs in the originals, so an unfreeze never gives two devices or
    /// clips one ID.
    pub fn from_parts_with_frozen(
        mut tracks: Vec<TrackModel>,
        mut frozen: Vec<TrackModel>,
        mut returns: Vec<ReturnModel>,
        scenes: Vec<SceneModel>,
        master: ChannelModel,
        mut master_devices: Vec<DeviceModel>,
    ) -> Self {
        for track in tracks.iter_mut().chain(frozen.iter_mut()) {
            track.slots.resize(scenes.len(), None);
            track.sort_clips();
            mark_modulators(&mut track.devices, track.instrument.as_mut());
        }
        for ret in &mut returns {
            mark_modulators(&mut ret.devices, None);
        }
        mark_modulators(&mut master_devices, None);
        // An original without its frozen track has nothing to unfreeze.
        frozen.retain(|original| tracks.iter().any(|t| t.id == original.id));
        let mut ids = Vec::new();
        for list in tracks
            .iter()
            .chain(frozen.iter())
            .flat_map(|t| {
                std::iter::once(&t.devices)
                    .chain(t.instrument.iter().flat_map(InstrumentModel::device_lists))
            })
            .chain(returns.iter().map(|r| &r.devices))
            .chain(std::iter::once(&master_devices))
        {
            all_device_ids(list, &mut ids);
        }
        // A plugin instrument in an instrument rack chain has an ID from the same counter.
        ids.extend(
            tracks
                .iter()
                .chain(frozen.iter())
                .filter_map(|t| t.instrument.as_ref()?.rack.as_ref())
                .flat_map(|rack| &rack.chains)
                .filter_map(|chain| chain.instrument.as_ref()?.id),
        );
        let device_ids = ids.into_iter().map(|d| d.0);
        let next = |ids: &mut dyn Iterator<Item = u32>| ids.max().map_or(1, |id| id + 1);
        Self {
            crossfader: 0.0,
            song: SongModel::default(),
            next_track: next(&mut tracks.iter().map(|t| t.id.0)),
            next_return: next(&mut returns.iter().map(|r| r.id.0)),
            next_device: next(&mut device_ids.into_iter()),
            next_clip: next(
                &mut tracks
                    .iter()
                    .chain(frozen.iter())
                    .flat_map(|t| t.clips.iter().chain(t.takes.iter().flat_map(|l| &l.clips)))
                    .map(|c| c.id.0),
            ),
            tracks,
            returns,
            scenes,
            master,
            master_devices,
            frozen,
            transport: TransportValues::default(),
            revision: next_revision(),
        }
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

#[cfg(test)]
mod tests;
