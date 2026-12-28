//! The IDs of the tracks, and the names of the channels, the chains and the racks.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::device::DeviceId;

/// The ID of a track. Track IDs start at 1 and are not used again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TrackId(pub u32);

impl fmt::Display for TrackId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The ID of a return track. Return IDs start at 1 and are not used again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ReturnId(pub u32);

impl fmt::Display for ReturnId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "r{}", self.0)
    }
}

/// A mixer channel: a track, a return track or the master track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChannelTarget {
    /// An audio track.
    Track(TrackId),
    /// A return track.
    Return(ReturnId),
    /// The master track.
    Master,
}

impl From<TrackId> for ChannelTarget {
    fn from(id: TrackId) -> Self {
        Self::Track(id)
    }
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

/// A device list: the chain of a channel, a chain of a rack or the chain of a drum pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChainRef {
    /// The device chain of a mixer channel.
    Channel(ChannelTarget),
    /// Chain `index` of the audio or MIDI rack device.
    Rack(DeviceId, usize),
    /// Chain `index` of the instrument rack of a track.
    InstrumentRack(TrackId, usize),
    /// The chain of a pad of the drum machine of a track.
    Pad(TrackId, usize),
}

/// The owner of a rack: a rack device, or the instrument rack of a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RackOwner {
    /// An audio or MIDI rack device.
    Device(DeviceId),
    /// The instrument rack of a track.
    Instrument(TrackId),
}
