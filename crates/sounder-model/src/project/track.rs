//! The data of a track.

use std::path::PathBuf;

use crate::automation::AutomationLane;
use crate::device::{DeviceId, DeviceModel};
use crate::midi::InstrumentModel;
use crate::rack::find_device;
use crate::routing::TrackRouting;
use crate::session::SlotModel;
use crate::takes::TakeLane;
use crate::timeline::TimelineClip;

use super::channel::{ChannelModel, SendModel};
use super::ids::TrackId;
use super::midi_routes::{MidiInputRoute, MidiOutputRoute, Monitor};

/// A track: an audio track, or a MIDI track with or without an instrument.
#[derive(Debug, Clone)]
pub struct TrackModel {
    /// The track ID.
    pub id: TrackId,
    /// The name for people.
    pub name: String,
    /// The color: an index into the palette of the window. `None` uses the color of the position.
    pub color: Option<u8>,
    /// The clips on the timeline (the arrangement clips), sorted by start.
    pub clips: Vec<TimelineClip>,
    /// Tells if the track is a MIDI track: it plays MIDI clips and gets the MIDI input.
    pub midi: bool,
    /// The instrument of a MIDI track. A MIDI track without an instrument
    /// sends its notes only to the MIDI output. An audio track has none.
    pub instrument: Option<InstrumentModel>,
    /// Tells if the track records: a MIDI track gets the MIDI input and records
    /// into its slots, an audio track records the audio input on the timeline.
    pub armed: bool,
    /// The MIDI input of a MIDI track: the port and the channel.
    pub midi_input: MidiInputRoute,
    /// When a MIDI track plays its MIDI input.
    pub monitor: Monitor,
    /// The MIDI output of the track, or `None`: the MIDI events of the track
    /// also go to this port and channel.
    pub midi_output: Option<MidiOutputRoute>,
    /// The clip slots of the Session view: one for each scene.
    pub slots: Vec<Option<SlotModel>>,
    /// The mixer channel.
    pub channel: ChannelModel,
    /// The sends. A return track without a send entry gets no signal.
    pub sends: Vec<SendModel>,
    /// The effect devices after the clips and the instrument, in signal order.
    pub devices: Vec<DeviceModel>,
    /// The automation lanes of the arrangement. The point positions are ticks on the timeline.
    pub automation: Vec<AutomationLane>,
    /// The group, output, input, delay and crossfader settings.
    pub routing: TrackRouting,
    /// The take lanes: the clips of each recording pass. They do not play.
    pub takes: Vec<TakeLane>,
    /// The height of the clip row in the Arrangement view in points, from
    /// [`MIN_TRACK_HEIGHT`] to [`MAX_TRACK_HEIGHT`]. `None` is the default
    /// height of the view.
    pub height: Option<f32>,
    /// Tells if the Arrangement view shows the automation lanes as one thin
    /// strip. The lanes play as before.
    pub lanes_folded: bool,
}

/// The smallest height of the clip row of a track in points.
pub const MIN_TRACK_HEIGHT: f32 = 24.0;

/// The largest height of the clip row of a track in points.
pub const MAX_TRACK_HEIGHT: f32 = 200.0;

impl TrackModel {
    /// Tell if the track is a MIDI track.
    pub fn is_midi(&self) -> bool {
        self.midi
    }

    /// The source file of the first clip with a file, or `None`.
    pub fn file(&self) -> Option<&PathBuf> {
        self.clips.iter().find_map(|clip| clip.file.as_ref())
    }

    /// Give the device that a lane of the track can automate: a device of the
    /// chain, a device in a rack of the chain, or a device in a chain of the
    /// instrument rack. The engine plays these lanes. A pad chain device is
    /// not one of them.
    pub fn automation_device(&self, id: DeviceId) -> Option<&DeviceModel> {
        find_device(&self.devices, id).or_else(|| {
            let rack = self.instrument.as_ref()?.rack.as_ref()?;
            rack.chains.iter().find_map(|c| find_device(&c.devices, id))
        })
    }

    /// All device lists of the track: its chain, the chains of the instrument rack
    /// and the pad chains. The lists in rack devices are not in it.
    pub(super) fn device_lists(&self) -> impl Iterator<Item = &Vec<DeviceModel>> {
        let instrument = self.instrument.iter();
        std::iter::once(&self.devices).chain(instrument.flat_map(InstrumentModel::device_lists))
    }

    /// The lists of [`Self::device_lists`], for a change.
    pub(super) fn device_lists_mut(&mut self) -> impl Iterator<Item = &mut Vec<DeviceModel>> {
        let instrument = self.instrument.iter_mut();
        std::iter::once(&mut self.devices)
            .chain(instrument.flat_map(InstrumentModel::device_lists_mut))
    }

    pub(super) fn sort_clips(&mut self) {
        self.clips.sort_by(|a, b| a.start().total_cmp(&b.start()));
    }
}

/// Give `height` in the limits of a track height, or `None` if it is not a number.
pub fn clamp_track_height(height: f32) -> Option<f32> {
    height
        .is_finite()
        .then(|| height.clamp(MIN_TRACK_HEIGHT, MAX_TRACK_HEIGHT))
}
