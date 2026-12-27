//! The project: tracks, return tracks, the master track, the sends and the scenes.

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use sounder_core::time::{TempoTimeline, TimeSignature};

use crate::automation::{AutomationLane, AutomationOwner, AutomationTarget};
use crate::chain_patch::follow_lane;
use crate::clip::ClipModel;
use crate::device::{DeviceId, DeviceKind, DeviceModel, ModulationTarget, ModulatorMark};
use crate::lines::free_name;
use crate::midi::{DRUM_PADS as PADS, InstrumentKind, InstrumentModel};
use crate::plugin::PluginRef;
use crate::rack::{
    ChainInstrument, MacroTarget, RackModel, all_device_ids, find_device, find_device_mut,
    find_list_mut, visit_devices_mut,
};
use crate::routing::{Sidechain, TrackRouting};
use crate::session::{SceneModel, SlotModel};
use crate::song::SongModel;
use crate::takes::TakeLane;
use crate::timeline::{AudioTimelineClip, ClipId, TimelineClip, TimelineContent};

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

/// The settings of a mixer channel.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChannelModel {
    /// The volume as a linear gain.
    pub volume: f32,
    /// The pan position: -1 is left, 0 is center, 1 is right.
    pub pan: f32,
    /// Tells if the channel is muted.
    pub mute: bool,
    /// Tells if the channel is soloed.
    pub solo: bool,
    /// Tells if the channel keeps playing when other channels of its group
    /// are soloed ("solo safe"). The window offers it for return tracks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub solo_safe: bool,
}

impl Default for ChannelModel {
    fn default() -> Self {
        Self {
            volume: 1.0,
            pan: 0.0,
            mute: false,
            solo: false,
            solo_safe: false,
        }
    }
}

/// A send from a track to a return track.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SendModel {
    /// The return track.
    pub target: ReturnId,
    /// The send level as a linear gain.
    pub level: f32,
    /// Tells if the send takes the signal before the volume, pan and mute.
    pub pre_fader: bool,
}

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

/// Give `height` in the limits of a track height, or `None` if it is not a number.
pub fn clamp_track_height(height: f32) -> Option<f32> {
    height
        .is_finite()
        .then(|| height.clamp(MIN_TRACK_HEIGHT, MAX_TRACK_HEIGHT))
}

/// The MIDI input of a track: the port and the channel that it plays.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MidiInputRoute {
    /// The port name, or `None` for all open input ports.
    pub port: Option<String>,
    /// The channel from 0 to 15, or `None` for all channels.
    pub channel: Option<u8>,
    /// Tells if the input is an MPE controller (lower zone): channel 1 is
    /// the master channel, each note comes on its own channel from 2 to 16.
    /// The pitch bend, the CC 74 and the pressure of a note channel belong
    /// to its note. The channel setting is ignored.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mpe: bool,
    /// The source track of the MIDI (version 14 and later), or `None` for the
    /// MIDI ports. The track plays the notes of the source track after its
    /// MIDI effects, and no port input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<TrackId>,
}

impl MidiInputRoute {
    /// Tell if a message from the port `port` on the channel `channel` goes to the track.
    pub fn accepts(&self, port: &str, channel: u8) -> bool {
        self.track.is_none()
            && self.port.as_deref().is_none_or(|p| p == port)
            && (self.mpe || self.channel.is_none_or(|c| c == channel))
    }
}

/// The MIDI output of a track: the port and the channel of its MIDI events.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MidiOutputRoute {
    /// The port name, or `None` for all open output ports.
    pub port: Option<String>,
    /// The channel from 0 to 15.
    pub channel: u8,
    /// Tells if the output is MPE (lower zone): channel 1 is the master
    /// channel, each note goes out on its own channel from 2 to 16 with its
    /// bend, slide (CC 74) and pressure. The channel setting is ignored.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mpe: bool,
}

/// When a MIDI track plays its MIDI input.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Monitor {
    /// Always: the track plays the input also when it is not armed.
    In,
    /// Only when the track is armed.
    #[default]
    Auto,
    /// Never. An armed track records the input but does not play it.
    Off,
}

impl Monitor {
    /// All values, in the order of the buttons.
    pub const ALL: [Self; 3] = [Self::In, Self::Auto, Self::Off];

    /// The lower-case name for commands.
    pub fn label(self) -> &'static str {
        match self {
            Self::In => "in",
            Self::Auto => "auto",
            Self::Off => "off",
        }
    }

    /// Read a lower-case name (see [`Monitor::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.label() == text)
    }

    /// Tell if a track with this setting plays its input. `armed` is the arm of the track.
    pub fn plays(self, armed: bool) -> bool {
        match self {
            Self::In => true,
            Self::Auto => armed,
            Self::Off => false,
        }
    }
}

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

    fn sort_clips(&mut self) {
        self.clips.sort_by(|a, b| a.start().total_cmp(&b.start()));
    }
}

/// A return track. Sends from the tracks feed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnModel {
    /// The return ID.
    pub id: ReturnId,
    /// The name for people.
    pub name: String,
    /// The mixer channel.
    pub channel: ChannelModel,
    /// The effect devices before the channel, in signal order.
    pub devices: Vec<DeviceModel>,
    /// The arrangement automation of the return track (version 9 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automation: Vec<AutomationLane>,
    /// Tells if the automation lanes show as one thin strip (version 30 and later).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lanes_folded: bool,
}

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

/// Give the number of MIDI effects at the start of a device chain.
fn midi_effect_count(chain: &[DeviceModel]) -> usize {
    chain.iter().take_while(|d| d.kind.is_midi()).count()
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

/// Find the chain and the position of a device in the racks of a list.
fn find_place(list: &[DeviceModel], id: DeviceId, found: &mut Option<(ChainRef, usize)>) {
    for device in list {
        let Some(rack) = &device.rack else { continue };
        for (index, chain) in rack.chains.iter().enumerate() {
            if let Some(position) = chain.devices.iter().position(|d| d.id == id) {
                *found = Some((ChainRef::Rack(device.id, index), position));
                return;
            }
            find_place(&chain.devices, id, found);
            if found.is_some() {
                return;
            }
        }
    }
}

/// Add the IDs of the plugin devices of a list and of the racks in it to `out`.
fn plugin_device_ids(list: &[DeviceModel], out: &mut Vec<DeviceId>) {
    for device in list {
        if device.plugin.is_some() {
            out.push(device.id);
        } else if let Some(rack) = &device.rack {
            for chain in &rack.chains {
                plugin_device_ids(&chain.devices, out);
            }
        }
    }
}

/// Give each modulator of a channel its [`ModulatorMark`]: `devices` is the
/// chain and `instrument` the instrument of the channel.
///
/// A mark stays. A modulator without a mark, or a newer one (a higher ID) with
/// the number or the color of another one (a copy), gets the lowest free one.
/// The order without marks is: the chain, the chains of the instrument, the
/// chains in racks.
fn mark_modulators(devices: &mut [DeviceModel], mut instrument: Option<&mut InstrumentModel>) {
    let mut found: Vec<(DeviceId, DeviceKind, Option<ModulatorMark>)> = Vec::new();
    let mut add = |device: &mut DeviceModel| {
        if device.kind.is_modulator() {
            found.push((device.id, device.kind, device.modulator));
        }
    };
    devices.iter_mut().for_each(&mut add);
    for list in instrument.iter_mut().flat_map(|i| i.device_lists_mut()) {
        visit_devices_mut(list, &mut add);
    }
    for rack in devices.iter_mut().filter_map(|d| d.rack.as_mut()) {
        for chain in &mut rack.chains {
            visit_devices_mut(&mut chain.devices, &mut add);
        }
    }
    if found.is_empty() {
        return;
    }

    // The older marks first, then the modulators without a mark (a stable sort).
    found.sort_by_key(|&(id, _, mark)| (mark.is_none(), mark.map(|_| id)));
    let mut taken: Vec<(DeviceId, DeviceKind, ModulatorMark)> = Vec::new();
    for (id, kind, mark) in found {
        let number = |n: &u32| *n > 0 && !taken.iter().any(|t| t.1 == kind && t.2.number == *n);
        let color = |n: &u32| !taken.iter().any(|t| t.2.color == *n);
        let free = ModulatorMark {
            number: mark
                .map(|m| m.number)
                .into_iter()
                .chain(1..)
                .find(number)
                .unwrap_or(1),
            color: mark
                .map(|m| m.color)
                .into_iter()
                .chain(0..)
                .find(color)
                .unwrap_or(0),
        };
        taken.push((id, kind, free));
    }

    let mut set = |device: &mut DeviceModel| {
        device.modulator = taken
            .iter()
            .find(|(id, ..)| *id == device.id)
            .map(|(_, _, mark)| *mark);
    };
    visit_devices_mut(devices, &mut set);
    for list in instrument.iter_mut().flat_map(|i| i.device_lists_mut()) {
        visit_devices_mut(list, &mut set);
    }
}

/// Change the device IDs in the modulation targets of the devices in `list`
/// (and in their racks) from old to new.
fn follow_modulation(list: &mut [DeviceModel], new_ids: &[(DeviceId, DeviceId)]) {
    visit_devices_mut(list, &mut |device| {
        for route in &mut device.modulation {
            if let AutomationTarget::Device(old, param) = route.target
                && let Some(&(_, new)) = new_ids.iter().find(|(from, _)| *from == old)
            {
                route.target = AutomationTarget::Device(new, param);
            }
        }
    });
}

/// Change the device IDs in the macro mappings of a rack from old to new.
fn follow_maps(rack: &mut RackModel, new_ids: &[(DeviceId, DeviceId)]) {
    for map in &mut rack.maps {
        if let MacroTarget::Device(old, param) = map.target
            && let Some(&(_, new)) = new_ids.iter().find(|(from, _)| *from == old)
        {
            map.target = MacroTarget::Device(new, param);
        }
    }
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

    /// Give the end of the last timeline clip in ticks at the tempo `tempo`
    /// (BPM), or 0 for an empty timeline.
    pub fn arrangement_end(&self, tempo: f64) -> f64 {
        self.tracks
            .iter()
            .flat_map(|t| &t.clips)
            .map(|clip| clip.end(tempo))
            .fold(0.0, f64::max)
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

    /// The scene at `index`, for a change.
    pub fn scene_mut(&mut self, index: usize) -> Option<&mut SceneModel> {
        self.touch();
        self.scenes.get_mut(index)
    }

    /// Insert a scene at `index` (at most the scene count). Each track gets an
    /// empty slot there. Gives `false` if the index is too large.
    pub fn insert_scene(&mut self, index: usize, scene: SceneModel) -> bool {
        self.touch();
        if index > self.scenes.len() {
            return false;
        }
        self.scenes.insert(index, scene);
        for track in &mut self.tracks {
            track.slots.insert(index, None);
        }
        true
    }

    /// Put a copy of a scene and its clips directly below it. Give the index of the copy.
    pub fn duplicate_scene(&mut self, index: usize) -> Option<usize> {
        self.touch();
        let scene = self.scenes.get(index)?.clone();
        self.scenes.insert(index + 1, scene);
        for track in &mut self.tracks {
            let slot = track.slots[index].clone();
            track.slots.insert(index + 1, slot);
        }
        Some(index + 1)
    }

    /// Move a scene and its slots to the position `to`. Gives `false` if an index does not exist.
    pub fn move_scene(&mut self, from: usize, to: usize) -> bool {
        self.touch();
        let count = self.scenes.len();
        if from >= count || to >= count {
            return false;
        }
        let scene = self.scenes.remove(from);
        self.scenes.insert(to, scene);
        for track in &mut self.tracks {
            let slot = track.slots.remove(from);
            track.slots.insert(to, slot);
        }
        true
    }

    /// Add a scene at the bottom. Each track gets an empty slot. Give the scene index.
    pub fn add_scene(&mut self, name: impl Into<String>) -> usize {
        self.touch();
        self.scenes.push(SceneModel::new(name));
        for track in &mut self.tracks {
            track.slots.push(None);
        }
        self.scenes.len() - 1
    }

    /// Remove a scene and its slots. Give the removed scene.
    pub fn remove_scene(&mut self, scene: usize) -> Option<SceneModel> {
        self.touch();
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
        self.touch();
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

    /// Add an audio track without clips. Give its ID.
    pub fn add_track(&mut self, name: impl Into<String>) -> TrackId {
        self.touch();
        let id = TrackId(self.next_track);
        self.next_track += 1;
        self.tracks.push(TrackModel {
            id,
            name: name.into(),
            color: None,
            clips: Vec::new(),
            midi: false,
            instrument: None,
            armed: false,
            midi_input: MidiInputRoute::default(),
            monitor: Monitor::default(),
            midi_output: None,
            slots: vec![None; self.scenes.len()],
            channel: ChannelModel::default(),
            sends: Vec::new(),
            devices: Vec::new(),
            automation: Vec::new(),
            routing: TrackRouting::default(),
            takes: Vec::new(),
            height: None,
            lanes_folded: false,
        });
        id
    }

    /// Add an audio track with one clip on the timeline. Give the track ID.
    pub fn add_audio_track(
        &mut self,
        name: impl Into<String>,
        file: Option<PathBuf>,
        clip: ClipModel,
    ) -> TrackId {
        let name = name.into();
        let id = self.add_track(name.clone());
        let content = TimelineContent::Audio(AudioTimelineClip::new(clip));
        self.add_clip(id, name, file, content);
        id
    }

    /// Add a MIDI track with an instrument, or without one (`None`). Give its ID.
    pub fn add_midi_track(
        &mut self,
        name: impl Into<String>,
        instrument: Option<InstrumentModel>,
    ) -> TrackId {
        let id = self.add_track(name);
        if let Some(track) = self.track_mut(id) {
            track.midi = true;
            track.instrument = instrument;
        }
        id
    }

    /// Remove a track. Give the removed track.
    ///
    /// The member tracks of the removed track send their output to the output
    /// of the removed track. Audio inputs and side-chains from it are removed.
    pub fn remove_track(&mut self, id: TrackId) -> Option<TrackModel> {
        self.touch();
        let index = self.track_index(id)?;
        let removed = self.tracks.remove(index);
        for track in &mut self.tracks {
            if track.routing.output == Some(id) {
                track.routing.output = removed.routing.output;
            }
            if track
                .routing
                .audio_input
                .is_some_and(|input| input.track == id)
            {
                track.routing.audio_input = None;
            }
        }
        for (_, chain) in self.chains_mut() {
            crate::rack::remove_sidechains(chain, id);
        }
        Some(removed)
    }

    /// Put a track at `index` in the track list. An index after the end puts it at the end.
    ///
    /// The track keeps its ID: use it only for a track that came out of this project.
    pub fn insert_track(&mut self, index: usize, track: TrackModel) {
        self.touch();
        let index = index.min(self.tracks.len());
        self.tracks.insert(index, track);
    }

    /// Put `track` in the place of the track with the same ID. Give the old
    /// track, or `None` if no track has the ID.
    ///
    /// The routing, the side-chains and the audio inputs that point to the
    /// ID stay: a remove and an insert would clear them.
    pub fn replace_track(&mut self, track: TrackModel) -> Option<TrackModel> {
        self.touch();
        let index = self.track_index(track.id)?;
        Some(std::mem::replace(&mut self.tracks[index], track))
    }

    /// Give the original of a frozen track, or `None` if the track is not frozen.
    pub fn frozen_original(&self, id: TrackId) -> Option<&TrackModel> {
        self.frozen.iter().find(|t| t.id == id)
    }

    /// Keep `original` as the original of the frozen track with its ID.
    pub fn set_frozen_original(&mut self, original: TrackModel) {
        self.touch();
        self.frozen.retain(|t| t.id != original.id);
        self.frozen.push(original);
    }

    /// Remove and give the original of a frozen track.
    pub fn take_frozen_original(&mut self, id: TrackId) -> Option<TrackModel> {
        self.touch();
        let index = self.frozen.iter().position(|t| t.id == id)?;
        Some(self.frozen.remove(index))
    }

    /// The originals of the frozen tracks.
    pub fn frozen_originals(&self) -> &[TrackModel] {
        &self.frozen
    }

    /// The position of a track in the track list, or `None`.
    pub fn track_index(&self, id: TrackId) -> Option<usize> {
        self.tracks.iter().position(|t| t.id == id)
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

    /// The tracks that send their output into track `id`, in track order.
    pub fn members(&self, id: TrackId) -> impl Iterator<Item = &TrackModel> {
        self.tracks
            .iter()
            .filter(move |t| t.routing.output == Some(id))
    }

    /// Tell if track `id` is hidden: a group track that holds it (directly or
    /// through other groups) is folded.
    pub fn is_hidden(&self, id: TrackId) -> bool {
        let mut current = self.track(id).and_then(|t| t.routing.output);
        // The routing has no cycles, but a broken file can: stop after all tracks.
        for _ in 0..self.tracks.len() {
            let Some(parent) = current.and_then(|p| self.track(p)) else {
                return false;
            };
            if parent.routing.group && parent.routing.folded {
                return true;
            }
            current = parent.routing.output;
        }
        false
    }

    /// The nesting depth of a track: the number of group tracks that hold it.
    pub fn group_depth(&self, id: TrackId) -> usize {
        let mut depth = 0;
        let mut current = self.track(id).and_then(|t| t.routing.output);
        while let Some(parent) = current.and_then(|p| self.track(p)) {
            if parent.routing.group {
                depth += 1;
            }
            current = parent.routing.output;
            if depth > self.tracks.len() {
                break;
            }
        }
        depth
    }

    /// Tell if track `id` sends its output into `group`, directly or through other tracks.
    pub fn is_inside(&self, id: TrackId, group: TrackId) -> bool {
        let mut current = self.track(id).and_then(|t| t.routing.output);
        // The routing has no cycles, but a broken file can: stop after all tracks.
        for _ in 0..self.tracks.len() {
            match current {
                Some(parent) if parent == group => return true,
                Some(parent) => current = self.track(parent).and_then(|t| t.routing.output),
                None => return false,
            }
        }
        false
    }

    /// The innermost group that holds track `id`, directly or through other
    /// tracks. A group track is not in its own group.
    pub fn group_of(&self, id: TrackId) -> Option<TrackId> {
        let mut current = self.track(id)?.routing.output;
        for _ in 0..self.tracks.len() {
            let parent = self.track(current?)?;
            if parent.routing.group {
                return Some(parent.id);
            }
            current = parent.routing.output;
        }
        None
    }

    /// Give the index after track `id`. For a group track it is the index after
    /// the tracks of the group that follow it. Gives `None` if the track does
    /// not exist.
    pub fn block_end(&self, id: TrackId) -> Option<usize> {
        let index = self.track_index(id)?;
        let members = self.tracks[index + 1..].iter();
        let members = members.take_while(|t| self.is_inside(t.id, id)).count();
        let group = self.tracks[index].routing.group;
        Some(index + 1 + if group { members } else { 0 })
    }

    /// Tell if track `id` takes a signal from `output`, directly or through
    /// other tracks (outputs, audio inputs, side-chains): then `id` cannot send
    /// its output to `output`.
    pub fn takes_signal_of(&self, id: TrackId, output: TrackId) -> bool {
        let mut waiting: Vec<usize> = self.track_index(id).into_iter().collect();
        let mut seen = vec![false; self.tracks.len()];
        while let Some(index) = waiting.pop() {
            if std::mem::replace(&mut seen[index], true) {
                continue;
            }
            if self.tracks[index].id == output {
                return true;
            }
            waiting.extend(self.sources(index));
        }
        false
    }

    /// The tracks that track `index` needs before it can play: the tracks
    /// whose output it gets, the source of its audio input and the sources of
    /// the side-chains of its devices. Indices into the track list.
    fn sources(&self, index: usize) -> Vec<usize> {
        let track = &self.tracks[index];
        let mut sources: Vec<usize> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.routing.output == Some(track.id))
            .map(|(i, _)| i)
            .collect();
        let inputs = track
            .routing
            .audio_input
            .map(|input| input.track)
            .into_iter()
            .chain(track.midi_input.track)
            .chain(
                std::iter::once(&track.devices)
                    .chain(
                        track
                            .instrument
                            .iter()
                            .flat_map(InstrumentModel::device_lists),
                    )
                    .flat_map(|list| crate::rack::sidechains(list))
                    .map(|s| s.track),
            );
        sources.extend(inputs.filter_map(|id| self.track_index(id)));
        sources
    }

    /// Find the play level of each track (index order of the track list).
    ///
    /// A track of level 0 needs no other track. A track of level N needs only
    /// tracks of lower levels, so the tracks of one level can play at the same
    /// time. Gives the name of a track in a cycle if the routing has a cycle.
    ///
    /// # Errors
    ///
    /// The name of one track in a cycle.
    pub fn routing_levels(&self) -> Result<Vec<u32>, String> {
        const UNKNOWN: u32 = u32::MAX;
        const VISITING: u32 = u32::MAX - 1;
        let sources: Vec<Vec<usize>> = (0..self.tracks.len()).map(|i| self.sources(i)).collect();
        let mut levels = vec![UNKNOWN; self.tracks.len()];
        // Depth-first search without recursion: (track, next source to visit).
        for root in 0..self.tracks.len() {
            let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
            while let Some(&(index, next)) = stack.last() {
                if next == 0 {
                    if levels[index] != UNKNOWN && levels[index] != VISITING {
                        stack.pop();
                        continue;
                    }
                    levels[index] = VISITING;
                }
                if let Some(&source) = sources[index].get(next) {
                    if let Some(top) = stack.last_mut() {
                        top.1 += 1;
                    }
                    if levels[source] == VISITING {
                        return Err(self.tracks[source].name.clone());
                    }
                    if levels[source] == UNKNOWN {
                        stack.push((source, 0));
                    }
                } else {
                    levels[index] = sources[index]
                        .iter()
                        .map(|&s| levels[s] + 1)
                        .max()
                        .unwrap_or(0);
                    stack.pop();
                }
            }
        }
        Ok(levels)
    }

    /// Set the output of a track: the master (`None`) or another track.
    ///
    /// # Errors
    ///
    /// The track or the target does not exist, the target is the track itself,
    /// or the change makes a cycle. Then nothing changes.
    pub fn set_output(&mut self, id: TrackId, output: Option<TrackId>) -> Result<(), String> {
        self.touch();
        if let Some(target) = output {
            if target == id {
                return Err("A track cannot send its output to itself.".to_owned());
            }
            if self.track(target).is_none() {
                return Err(format!("Track {target} is gone. Select another track."));
            }
        }
        self.change_routing(id, |track| track.routing.output = output)
    }

    /// Set the audio input of an audio track from another track, or remove it (`None`).
    ///
    /// # Errors
    ///
    /// See [`Self::set_output`]. Also a MIDI track or a group track cannot have an audio input.
    pub fn set_audio_input(
        &mut self,
        id: TrackId,
        input: Option<crate::routing::AudioInput>,
    ) -> Result<(), String> {
        let track = self
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        // A MIDI track takes an audio input for its instrument (a plugin with an input port).
        if input.is_some() && track.routing.group {
            return Err("A group track cannot take an audio input.".to_owned());
        }
        if let Some(input) = input {
            if input.track == id {
                return Err("A track cannot take its own signal.".to_owned());
            }
            if self.track(input.track).is_none() {
                return Err(format!(
                    "Track {} is gone. Select another track.",
                    input.track
                ));
            }
        }
        self.change_routing(id, |track| {
            track.routing.audio_input = input;
            if input.is_some() {
                track.routing.resample = false;
            }
        })
    }

    /// Let a MIDI track play the MIDI of another track (after the MIDI effects
    /// of that track), or the MIDI ports again (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if a track does not exist, a track is not a MIDI
    /// track, the source is the track itself, or the change makes a cycle.
    /// Then nothing changes.
    pub fn set_midi_input_track(
        &mut self,
        id: TrackId,
        source: Option<TrackId>,
    ) -> Result<(), String> {
        self.touch();
        let index = self
            .track_index(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        if !self.tracks[index].is_midi() {
            return Err("Only a MIDI track can play the MIDI of another track.".to_owned());
        }
        if let Some(source) = source {
            if source == id {
                return Err("A track cannot play its own MIDI.".to_owned());
            }
            let track = self
                .track(source)
                .ok_or_else(|| format!("Track {source} is gone. Select another track."))?;
            if !track.is_midi() {
                return Err(format!(
                    "Track \"{}\" is an audio track. Select a MIDI track.",
                    track.name
                ));
            }
        }
        let before = self.tracks[index].midi_input.track;
        self.tracks[index].midi_input.track = source;
        if let Err(name) = self.routing_levels() {
            self.tracks[index].midi_input.track = before;
            return Err(format!(
                "The MIDI routing makes a cycle through track \"{name}\"."
            ));
        }
        Ok(())
    }

    /// Let an audio track take the master output as its input (resampling),
    /// or stop it. The resampling replaces an audio input from another track.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist or is not an audio track.
    pub fn set_resample(&mut self, id: TrackId, on: bool) -> Result<(), String> {
        self.touch();
        let track = self
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        if on && (track.is_midi() || track.routing.group) {
            return Err("Only an audio track can resample the master.".to_owned());
        }
        self.change_routing(id, |track| {
            track.routing.resample = on;
            if on {
                track.routing.audio_input = None;
            }
        })
    }

    /// Set the amount of a target of a modulator: add the target, change its
    /// amount, or remove it (`None`). The amount is clamped to
    /// [`ModulationTarget::RANGE`].
    ///
    /// The caller checks that the target is a parameter of the channel of
    /// the modulator: the render graph leaves out other targets.
    ///
    /// # Errors
    ///
    /// The device does not exist or is not a modulator.
    pub fn set_modulation(
        &mut self,
        device: DeviceId,
        target: AutomationTarget,
        amount: Option<f32>,
    ) -> Result<(), String> {
        let model = self
            .device_mut(device)
            .ok_or_else(|| format!("Device {device} is gone. Select another device."))?;
        if !model.kind.is_modulator() {
            return Err(format!(
                "{} is not a modulator. Select an LFO or another modulator.",
                model.name()
            ));
        }
        match amount {
            Some(amount) => {
                let route = ModulationTarget::new(target, amount);
                match model.modulation.iter_mut().find(|m| m.target == target) {
                    Some(old) => old.amount = route.amount,
                    None => model.modulation.push(route),
                }
            }
            None => model.modulation.retain(|m| m.target != target),
        }
        Ok(())
    }

    /// Set the polarity of a target of a modulator (see [`ModulationTarget::bipolar`]).
    /// Give `false` if the device does not have the target.
    pub fn set_modulation_polarity(
        &mut self,
        device: DeviceId,
        target: AutomationTarget,
        bipolar: Option<bool>,
    ) -> bool {
        let targets = self.device_mut(device).map(|d| &mut d.modulation);
        let route = targets.and_then(|list| list.iter_mut().find(|m| m.target == target));
        route.map(|route| route.bipolar = bipolar).is_some()
    }

    /// Set the side-chain input of a device, or remove it (`None`).
    ///
    /// # Errors
    ///
    /// The device or the source track does not exist, the source is the track
    /// of the device, or the change makes a cycle.
    pub fn set_sidechain(
        &mut self,
        device: DeviceId,
        sidechain: Option<Sidechain>,
    ) -> Result<(), String> {
        let channel = self
            .device_channel(device)
            .ok_or_else(|| format!("Device {device} is gone. Select another device."))?;
        if let Some(source) = sidechain {
            if self.track(source.track).is_none() {
                return Err(format!(
                    "Track {} is gone. Select another track.",
                    source.track
                ));
            }
            if channel == ChannelTarget::Track(source.track) {
                return Err("A device cannot take the signal of its own track.".to_owned());
            }
        }
        let before = self.clone();
        let model = self
            .device_mut(device)
            .ok_or_else(|| format!("Device {device} is gone. Select another device."))?;
        model.sidechain = sidechain;
        if let Err(name) = self.routing_levels() {
            *self = before;
            return Err(format!(
                "The side-chain makes a cycle through track \"{name}\"."
            ));
        }
        Ok(())
    }

    /// Change the routing of a track with `change`. Undo the change if it makes a cycle.
    fn change_routing(
        &mut self,
        id: TrackId,
        change: impl FnOnce(&mut TrackModel),
    ) -> Result<(), String> {
        self.touch();
        let index = self
            .track_index(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        let before = self.tracks[index].routing.clone();
        change(&mut self.tracks[index]);
        if let Err(name) = self.routing_levels() {
            self.tracks[index].routing = before;
            return Err(format!(
                "The routing makes a cycle through track \"{name}\"."
            ));
        }
        Ok(())
    }

    /// Add a group track at `index` in the track list. Give its ID.
    ///
    /// The tracks `members` send their output into the new group. Their old
    /// output becomes the output of the group, so the group can sit inside
    /// another group.
    pub fn add_group(
        &mut self,
        name: impl Into<String>,
        index: usize,
        members: &[TrackId],
    ) -> TrackId {
        let id = self.add_track(name);
        let output = members
            .first()
            .and_then(|m| self.track(*m))
            .and_then(|t| t.routing.output);
        if let Some(track) = self.track_mut(id) {
            track.routing.group = true;
            track.routing.output = output;
        }
        self.move_track(id, index);
        for member in members {
            if let Some(track) = self.track_mut(*member) {
                track.routing.output = Some(id);
            }
        }
        id
    }

    /// Move a track to `index` in the track list. An index after the end moves it to the end.
    ///
    /// Gives `false` if the track does not exist.
    pub fn move_track(&mut self, id: TrackId, index: usize) -> bool {
        self.touch();
        let Some(from) = self.track_index(id) else {
            return false;
        };
        let track = self.tracks.remove(from);
        let index = index.min(self.tracks.len());
        self.tracks.insert(index, track);
        true
    }

    /// Move `ids` before the track that is at `index` now, in their order in
    /// the track list. An index after the end moves them to the end.
    pub fn move_tracks(&mut self, ids: &[TrackId], index: usize) {
        self.touch();
        let index = index.min(self.tracks.len());
        let stay = |t: &TrackModel| !ids.contains(&t.id);
        let at = self.tracks[..index].iter().filter(|t| stay(t)).count();
        let (mut tracks, moved): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.tracks).into_iter().partition(stay);
        tracks.splice(at..at, moved);
        self.tracks = tracks;
    }

    /// Put a copy of a track directly after it, and a copy of a group track
    /// after the tracks of the group. Give the ID of the copy.
    ///
    /// The copy gets the name with the next free number ("Bass" gives "Bass 2"),
    /// and new IDs for itself, its timeline clips and its devices. The automation
    /// lanes and clip envelopes of the devices follow the new device IDs. The copy
    /// is not armed. Gives `None` if the track does not exist.
    pub fn duplicate_track(&mut self, id: TrackId) -> Option<TrackId> {
        self.touch();
        let index = self.track_index(id)?;
        let mut copy = self.tracks[index].clone();
        copy.armed = false;
        copy.name = free_name(&copy.name, self.tracks.iter().map(|t| t.name.as_str()));
        let place = self.block_end(id)?;
        Some(self.adopt_track(place, copy).0)
    }

    /// Put `copy` at `index` in the track list with new IDs for the track, its
    /// clips and its devices. The macro mappings, the modulators and the
    /// automation follow the new IDs. Give the track ID and the old and new
    /// device IDs.
    pub(crate) fn adopt_track(
        &mut self,
        index: usize,
        mut copy: TrackModel,
    ) -> (TrackId, Vec<(DeviceId, DeviceId)>) {
        self.touch();
        copy.id = TrackId(self.next_track);
        self.next_track += 1;
        for clip in &mut copy.clips {
            clip.id = self.new_clip_id();
        }
        let mut new_ids = Vec::new();
        self.renumber_list(&mut copy.devices, &mut new_ids);
        if let Some(instrument) = &mut copy.instrument {
            for list in instrument.device_lists_mut() {
                self.renumber_list(list, &mut new_ids);
            }
            if let Some(rack) = &mut instrument.rack {
                follow_maps(rack, &new_ids);
                self.renumber_chain_instruments(rack, &mut new_ids);
            }
        }
        // A modulator can move a device of its track in another list (an instrument chain).
        follow_modulation(&mut copy.devices, &new_ids);
        if let Some(instrument) = &mut copy.instrument {
            for list in instrument.device_lists_mut() {
                follow_modulation(list, &new_ids);
            }
        }
        let follow = |lane: &mut AutomationLane| follow_lane(lane, &new_ids);
        copy.automation.iter_mut().for_each(&follow);
        copy.slots
            .iter_mut()
            .flatten()
            .flat_map(|slot| &mut slot.envelopes)
            .chain(copy.clips.iter_mut().flat_map(|clip| &mut clip.envelopes))
            .for_each(&follow);
        let copy_id = copy.id;
        self.tracks.insert(index.min(self.tracks.len()), copy);
        (copy_id, new_ids)
    }

    /// Give a copy of the instrument of track `from` with new IDs for the
    /// devices in its racks and pad chains. The macro mappings follow the new
    /// IDs. Gives `None` if the track has no instrument.
    pub fn instrument_copy(&mut self, from: TrackId) -> Option<InstrumentModel> {
        self.touch();
        let mut copy = self.track(from)?.instrument.clone()?;
        let mut new_ids = Vec::new();
        for list in copy.device_lists_mut() {
            self.renumber_list(list, &mut new_ids);
        }
        if let Some(rack) = &mut copy.rack {
            follow_maps(rack, &new_ids);
            self.renumber_chain_instruments(rack, &mut new_ids);
        }
        for list in copy.device_lists_mut() {
            follow_modulation(list, &new_ids);
        }
        Some(copy)
    }

    /// Put an instrument into a MIDI track, or remove its instrument (`None`).
    /// Give the old instrument.
    ///
    /// The automation lanes and the clip envelopes of the old instrument
    /// parameters are removed. Gives `None` if the track does not exist or is
    /// not a MIDI track.
    pub fn set_instrument(
        &mut self,
        id: TrackId,
        instrument: Option<InstrumentModel>,
    ) -> Option<Option<InstrumentModel>> {
        let track = self.track_mut(id).filter(|t| t.midi)?;
        let old = std::mem::replace(&mut track.instrument, instrument);
        mark_modulators(&mut track.devices, track.instrument.as_mut());
        let keep = |lane: &AutomationLane| !matches!(lane.target, AutomationTarget::Instrument(_));
        track.automation.retain(keep);
        for slot in track.slots.iter_mut().flatten() {
            slot.envelopes.retain(keep);
        }
        for clip in &mut track.clips {
            clip.envelopes.retain(keep);
        }
        Some(old)
    }

    /// The track with the ID `id`.
    pub fn track(&self, id: TrackId) -> Option<&TrackModel> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// The track with the ID `id`, for a change.
    pub fn track_mut(&mut self, id: TrackId) -> Option<&mut TrackModel> {
        self.touch();
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    /// Add a clip to the timeline of a track. Give its ID.
    ///
    /// Gives `None` if the track does not exist.
    pub fn add_clip(
        &mut self,
        track: TrackId,
        name: impl Into<String>,
        file: Option<PathBuf>,
        content: TimelineContent,
    ) -> Option<ClipId> {
        self.track(track)?;
        let id = ClipId(self.next_clip);
        let clip = TimelineClip {
            id,
            name: name.into(),
            file,
            content,
            color: None,
            envelopes: Vec::new(),
        };
        self.insert_clip(track, clip).then_some(id)
    }

    /// Put a clip with its own ID on the timeline of a track. Give `false` if
    /// the track does not exist or a clip with the same ID exists.
    ///
    /// Later new clips get higher IDs than this clip.
    pub fn insert_clip(&mut self, track: TrackId, clip: TimelineClip) -> bool {
        self.touch();
        if self.clip(clip.id).is_some() {
            return false;
        }
        let next = clip.id.0 + 1;
        let Some(model) = self.track_mut(track) else {
            return false;
        };
        model.clips.push(clip);
        model.sort_clips();
        self.next_clip = self.next_clip.max(next);
        true
    }

    /// The timeline clip with the ID `id`, and its track.
    pub fn clip(&self, id: ClipId) -> Option<(TrackId, &TimelineClip)> {
        self.tracks
            .iter()
            .find_map(|t| t.clips.iter().find(|c| c.id == id).map(|c| (t.id, c)))
    }

    /// Change a timeline clip. The clips of the track stay sorted by start.
    ///
    /// Gives `None` if the clip does not exist.
    pub fn change_clip<R>(
        &mut self,
        id: ClipId,
        change: impl FnOnce(&mut TimelineClip) -> R,
    ) -> Option<R> {
        self.touch();
        let track = self
            .tracks
            .iter_mut()
            .find(|t| t.clips.iter().any(|c| c.id == id))?;
        let clip = track.clips.iter_mut().find(|c| c.id == id)?;
        let result = change(clip);
        track.sort_clips();
        Some(result)
    }

    /// Remove a timeline clip. Give its track and the clip.
    pub fn remove_clip(&mut self, id: ClipId) -> Option<(TrackId, TimelineClip)> {
        self.touch();
        self.tracks.iter_mut().find_map(|track| {
            let index = track.clips.iter().position(|c| c.id == id)?;
            Some((track.id, track.clips.remove(index)))
        })
    }

    /// All timeline clips of all tracks, also of the take lanes, for a change
    /// that keeps their starts.
    pub fn clips_mut(&mut self) -> impl Iterator<Item = &mut TimelineClip> {
        self.touch();
        self.tracks.iter_mut().flat_map(|t| {
            t.clips
                .iter_mut()
                .chain(t.takes.iter_mut().flat_map(|lane| lane.clips.iter_mut()))
        })
    }

    /// Give a new clip ID. The ID is not used again.
    pub fn new_clip_id(&mut self) -> ClipId {
        self.touch();
        let id = ClipId(self.next_clip);
        self.next_clip += 1;
        id
    }

    /// Remove the timeline content of a track from `start` to `end` ticks.
    ///
    /// Clips inside the range go away. Clips over a range edge lose the part
    /// in the range: a clip over the full range becomes two clips. `map` is
    /// the tempo map of the project.
    pub fn clear_range(&mut self, track: TrackId, start: f64, end: f64, map: &TempoTimeline) {
        self.touch();
        let Some(model) = self.track(track) else {
            return;
        };
        let overlapping: Vec<ClipId> = model
            .clips
            .iter()
            .filter(|c| c.start() < end && c.end_on(map) > start)
            .map(|c| c.id)
            .collect();
        for id in overlapping {
            let Some((_, clip)) = self.remove_clip(id) else {
                continue;
            };
            let clip_end = clip.end_on(map);
            // A part shorter than `MIN_CLIP_TICKS` goes: it cannot stay outside the range.
            if clip.start() < start - 1.0
                && let Some(left) = clip.part(clip.start(), start, map)
            {
                self.insert_clip(track, left);
            }
            if clip_end > end + 1.0
                && let Some(mut right) = clip.part(end, clip_end, map)
            {
                right.id = self.new_clip_id();
                self.insert_clip(track, right);
            }
        }
    }

    /// Add a return track. Give its ID.
    pub fn add_return(&mut self, name: impl Into<String>) -> ReturnId {
        self.touch();
        let id = ReturnId(self.next_return);
        self.next_return += 1;
        self.returns.push(ReturnModel {
            id,
            name: name.into(),
            channel: ChannelModel::default(),
            devices: Vec::new(),
            automation: Vec::new(),
            lanes_folded: false,
        });
        id
    }

    /// Remove a return track and all sends to it. Give the removed return track.
    pub fn remove_return(&mut self, id: ReturnId) -> Option<ReturnModel> {
        self.touch();
        let index = self.returns.iter().position(|r| r.id == id)?;
        for track in &mut self.tracks {
            track.sends.retain(|send| send.target != id);
        }
        self.retain_lanes(|target| target != AutomationTarget::Send(id));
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

    /// The settings of a mixer channel. `None` if the channel does not exist.
    pub fn channel(&self, target: ChannelTarget) -> Option<&ChannelModel> {
        match target {
            ChannelTarget::Track(id) => self.track(id).map(|t| &t.channel),
            ChannelTarget::Return(id) => self.return_track(id).map(|r| &r.channel),
            ChannelTarget::Master => Some(&self.master),
        }
    }

    /// The settings of a mixer channel, for a change. `None` if the channel does not exist.
    pub fn channel_mut(&mut self, target: ChannelTarget) -> Option<&mut ChannelModel> {
        self.touch();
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

    /// The device chain of a mixer channel. `None` if the channel does not exist.
    pub fn devices(&self, target: ChannelTarget) -> Option<&[DeviceModel]> {
        match target {
            ChannelTarget::Track(id) => self.track(id).map(|t| &t.devices[..]),
            ChannelTarget::Return(id) => self.return_track(id).map(|r| &r.devices[..]),
            ChannelTarget::Master => Some(&self.master_devices),
        }
    }

    fn devices_mut(&mut self, target: ChannelTarget) -> Option<&mut Vec<DeviceModel>> {
        match target {
            ChannelTarget::Track(id) => self.track_mut(id).map(|t| &mut t.devices),
            ChannelTarget::Return(id) => self
                .returns
                .iter_mut()
                .find(|r| r.id == id)
                .map(|r| &mut r.devices),
            ChannelTarget::Master => Some(&mut self.master_devices),
        }
    }

    /// Give the modulators of a channel their marks (see [`mark_modulators`]).
    fn mark_modulators(&mut self, target: ChannelTarget) {
        match target {
            ChannelTarget::Track(id) => {
                if let Some(track) = self.track_mut(id) {
                    mark_modulators(&mut track.devices, track.instrument.as_mut());
                }
            }
            _ => {
                if let Some(devices) = self.devices_mut(target) {
                    mark_modulators(devices, None);
                }
            }
        }
    }

    /// All device lists with their channels: the chains of the channels, and
    /// the rack chains and the pad chains of the track instruments. The lists
    /// in rack devices are not in it: see [`crate::rack::find_list_mut`].
    fn chains_mut(&mut self) -> impl Iterator<Item = (ChannelTarget, &mut Vec<DeviceModel>)> {
        let tracks = self.tracks.iter_mut().flat_map(|t| {
            let target = ChannelTarget::Track(t.id);
            std::iter::once(&mut t.devices)
                .chain(
                    t.instrument
                        .iter_mut()
                        .flat_map(InstrumentModel::device_lists_mut),
                )
                .map(move |list| (target, list))
        });
        let returns = self
            .returns
            .iter_mut()
            .map(|r| (ChannelTarget::Return(r.id), &mut r.devices));
        tracks.chain(returns).chain(std::iter::once((
            ChannelTarget::Master,
            &mut self.master_devices,
        )))
    }

    /// Add a device at the end of the chain of a channel. Give its ID.
    ///
    /// A MIDI effect goes after the last MIDI effect of the chain. Gives
    /// `None` if the channel does not exist, or for a MIDI effect on a
    /// channel that is not a MIDI track.
    pub fn add_device(
        &mut self,
        target: ChannelTarget,
        kind: DeviceKind,
        params: Vec<f32>,
    ) -> Option<DeviceId> {
        self.push_device(target, kind, params, None)
    }

    /// Give the IDs of all plugin devices, also in rack chains and pad chains.
    pub fn plugin_device_ids(&self) -> Vec<DeviceId> {
        let mut ids = Vec::new();
        for track in &self.tracks {
            plugin_device_ids(&track.devices, &mut ids);
            for list in track
                .instrument
                .iter()
                .flat_map(InstrumentModel::device_lists)
            {
                plugin_device_ids(list, &mut ids);
            }
        }
        for ret in &self.returns {
            plugin_device_ids(&ret.devices, &mut ids);
        }
        plugin_device_ids(&self.master_devices, &mut ids);
        ids
    }

    /// Add a plugin device at the end of the chain of a channel. Give its ID,
    /// or `None` if the channel does not exist.
    pub fn add_plugin_device(
        &mut self,
        target: ChannelTarget,
        plugin: PluginRef,
        params: Vec<f32>,
    ) -> Option<DeviceId> {
        self.push_device(target, DeviceKind::Plugin, params, Some(plugin))
    }

    fn push_device(
        &mut self,
        target: ChannelTarget,
        kind: DeviceKind,
        params: Vec<f32>,
        plugin: Option<PluginRef>,
    ) -> Option<DeviceId> {
        let id = DeviceId(self.next_device);
        if kind.is_midi() {
            let ChannelTarget::Track(track) = target else {
                return None;
            };
            self.track(track).filter(|t| t.midi)?;
        }
        let chain = self.devices_mut(target)?;
        let device = DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id,
            kind,
            params,
            bypass: false,
            plugin,
            rack: kind.is_rack().then(Box::default),
            impulse: None,
            patch: None,
        };
        let position = if kind.is_midi() {
            midi_effect_count(chain)
        } else {
            chain.len()
        };
        chain.insert(position, device);
        self.next_device += 1;
        self.mark_modulators(target);
        Some(id)
    }

    /// Insert a device at `position` in the chain of a channel. `None` or a
    /// position after the end adds it at the end. Give its ID, or `None` if
    /// the channel does not exist.
    pub fn insert_device(
        &mut self,
        target: ChannelTarget,
        position: Option<usize>,
        kind: DeviceKind,
        params: Vec<f32>,
        plugin: Option<PluginRef>,
    ) -> Option<DeviceId> {
        let id = self.push_device(target, kind, params, plugin)?;
        if let Some(position) = position {
            self.move_device(id, position);
        }
        Some(id)
    }

    /// Give the ID that the next new device gets.
    pub fn next_device_id(&self) -> DeviceId {
        DeviceId(self.next_device)
    }

    /// Give the channel and the chain position of a device, or `None`.
    pub fn device_location(&self, id: DeviceId) -> Option<(ChannelTarget, usize)> {
        let tracks = self
            .tracks
            .iter()
            .map(|t| (ChannelTarget::Track(t.id), &t.devices));
        let returns = self
            .returns
            .iter()
            .map(|r| (ChannelTarget::Return(r.id), &r.devices));
        tracks
            .chain(returns)
            .chain(std::iter::once((
                ChannelTarget::Master,
                &self.master_devices,
            )))
            .find_map(|(target, chain)| {
                chain
                    .iter()
                    .position(|d| d.id == id)
                    .map(|index| (target, index))
            })
    }

    /// The device with the ID `id`, also a device in a rack chain or a pad chain.
    pub fn device(&self, id: DeviceId) -> Option<&DeviceModel> {
        let tracks = self.tracks.iter().flat_map(|t| {
            std::iter::once(&t.devices)
                .chain(t.instrument.iter().flat_map(InstrumentModel::device_lists))
        });
        tracks
            .chain(self.returns.iter().map(|r| &r.devices))
            .chain(std::iter::once(&self.master_devices))
            .find_map(|list| find_device(list, id))
    }

    /// Give the impulse files of all convolution reverbs, also in rack chains and pad chains.
    pub fn impulse_files(&self) -> Vec<PathBuf> {
        let tracks = self.tracks.iter().flat_map(|t| {
            std::iter::once(&t.devices)
                .chain(t.instrument.iter().flat_map(InstrumentModel::device_lists))
        });
        tracks
            .chain(self.returns.iter().map(|r| &r.devices))
            .chain(std::iter::once(&self.master_devices))
            .flat_map(|list| crate::rack::impulse_files(list))
            .collect()
    }

    /// The device with the ID `id`, for a change.
    pub fn device_mut(&mut self, id: DeviceId) -> Option<&mut DeviceModel> {
        self.touch();
        self.chains_mut()
            .find_map(|(_, chain)| find_device_mut(chain, id))
    }

    /// Give the name of a channel for a title: "Bass", "Reverb", "Master". A
    /// channel that is gone has an empty name.
    pub fn channel_label(&self, target: ChannelTarget) -> String {
        match target {
            ChannelTarget::Track(id) => self.track(id).map(|t| t.name.clone()),
            ChannelTarget::Return(id) => self.return_track(id).map(|r| r.name.clone()),
            ChannelTarget::Master => Some("Master".to_owned()),
        }
        .unwrap_or_default()
    }

    /// Give the channel of a device, also of a device in a rack chain or a pad
    /// chain, and of a Sounder Patch that is the instrument of a rack chain.
    pub fn device_channel(&self, id: DeviceId) -> Option<ChannelTarget> {
        let tracks = self.tracks.iter().flat_map(|t| {
            std::iter::once(&t.devices)
                .chain(t.instrument.iter().flat_map(InstrumentModel::device_lists))
                .map(|list| (ChannelTarget::Track(t.id), list))
        });
        tracks
            .chain(
                self.returns
                    .iter()
                    .map(|r| (ChannelTarget::Return(r.id), &r.devices)),
            )
            .chain(std::iter::once((
                ChannelTarget::Master,
                &self.master_devices,
            )))
            .find_map(|(target, list)| find_device(list, id).map(|_| target))
            .or_else(|| self.chain_patch_track(id).map(ChannelTarget::Track))
    }

    /// Give the chain and the position of a device: also of a device in a rack
    /// chain or a pad chain.
    pub fn device_place(&self, id: DeviceId) -> Option<(ChainRef, usize)> {
        if let Some((target, index)) = self.device_location(id) {
            return Some((ChainRef::Channel(target), index));
        }
        for track in &self.tracks {
            let mut found = None;
            find_place(&track.devices, id, &mut found);
            if let Some(instrument) = &track.instrument {
                if let Some(rack) = &instrument.rack {
                    for (chain, c) in rack.chains.iter().enumerate() {
                        if let Some(index) = c.devices.iter().position(|d| d.id == id) {
                            return Some((ChainRef::InstrumentRack(track.id, chain), index));
                        }
                        find_place(&c.devices, id, &mut found);
                    }
                }
                for (pad, list) in instrument.pad_chains.iter().enumerate() {
                    if let Some(index) = list.iter().position(|d| d.id == id) {
                        return Some((ChainRef::Pad(track.id, pad), index));
                    }
                    find_place(list, id, &mut found);
                }
            }
            if found.is_some() {
                return found;
            }
        }
        let mut found = None;
        for list in self
            .returns
            .iter()
            .map(|r| &r.devices)
            .chain(std::iter::once(&self.master_devices))
        {
            find_place(list, id, &mut found);
        }
        found
    }

    /// The device list of a chain.
    pub fn chain(&self, chain: ChainRef) -> Option<&[DeviceModel]> {
        match chain {
            ChainRef::Channel(target) => self.devices(target),
            ChainRef::Rack(rack, index) => self
                .device(rack)
                .and_then(|d| d.rack.as_ref())
                .and_then(|r| r.chains.get(index))
                .map(|c| &c.devices[..]),
            ChainRef::InstrumentRack(track, index) => self
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .and_then(|i| i.rack.as_ref())
                .and_then(|r| r.chains.get(index))
                .map(|c| &c.devices[..]),
            ChainRef::Pad(track, pad) => self
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .filter(|i| i.kind == InstrumentKind::Drums && pad < PADS)
                .map(|i| i.pad_chain(pad)),
        }
    }

    /// The device list of a chain, for a change.
    pub fn chain_mut(&mut self, chain: ChainRef) -> Option<&mut Vec<DeviceModel>> {
        self.touch();
        match chain {
            ChainRef::Channel(target) => self.devices_mut(target),
            ChainRef::Rack(rack, index) => self
                .device_mut(rack)
                .and_then(|d| d.rack.as_mut())
                .and_then(|r| r.chains.get_mut(index))
                .map(|c| &mut c.devices),
            ChainRef::InstrumentRack(track, index) => self
                .track_mut(track)
                .and_then(|t| t.instrument.as_mut())
                .and_then(|i| i.rack.as_mut())
                .and_then(|r| r.chains.get_mut(index))
                .map(|c| &mut c.devices),
            ChainRef::Pad(track, pad) => self
                .track_mut(track)
                .and_then(|t| t.instrument.as_mut())
                .filter(|i| i.kind == InstrumentKind::Drums && pad < PADS)
                .map(|i| i.pad_chain_mut(pad)),
        }
    }

    /// Insert a copy of a device model at `position` in a chain. `None` or a
    /// position after the end adds it at the end. The device and the devices
    /// in its racks get new IDs. Give the new ID, or `None` if the chain does
    /// not exist or does not take the device: a MIDI effect goes only to a
    /// MIDI track or a MIDI rack, an audio effect not to a MIDI rack.
    pub fn insert_device_model(
        &mut self,
        chain: ChainRef,
        position: Option<usize>,
        mut model: DeviceModel,
    ) -> Option<DeviceId> {
        if !self.chain_takes(chain, model.kind) {
            return None;
        }
        let mut new_ids = Vec::new();
        self.renumber_list(std::slice::from_mut(&mut model), &mut new_ids);
        let id = model.id;
        let list = self.chain_mut(chain)?;
        let midi = midi_effect_count(list);
        let end = if model.kind.is_midi() {
            midi
        } else {
            list.len()
        };
        let position = position.map_or(end, |p| {
            if model.kind.is_midi() {
                p.min(midi)
            } else {
                p.clamp(midi, list.len())
            }
        });
        list.insert(position, model);
        if let Some(channel) = self.device_channel(id) {
            self.mark_modulators(channel);
        }
        Some(id)
    }

    /// Put a device into a new rack of the kind `kind` at its place. The
    /// device keeps its ID (so its automation stays), the rack gets a new ID
    /// and the values `params`. Give the ID of the rack, or `None` if the
    /// device does not exist.
    pub fn group_device(
        &mut self,
        id: DeviceId,
        kind: DeviceKind,
        params: Vec<f32>,
    ) -> Option<DeviceId> {
        self.touch();
        let rack_id = DeviceId(self.next_device);
        let list = self
            .chains_mut()
            .find_map(|(_, chain)| find_list_mut(chain, id))?;
        let index = list.iter().position(|d| d.id == id)?;
        let device = list.remove(index);
        let mut chain = crate::rack::RackChain::new(device.name());
        chain.devices.push(device);
        list.insert(
            index,
            DeviceModel {
                old_ranges: false,
                modulation: Vec::new(),
                modulator: None,
                sidechain: None,
                id: rack_id,
                kind,
                params,
                bypass: false,
                plugin: None,
                rack: Some(Box::new(RackModel {
                    chains: vec![chain],
                    ..RackModel::default()
                })),
                impulse: None,
                patch: None,
            },
        );
        self.next_device += 1;
        Some(rack_id)
    }

    /// Tell if a chain exists and takes a device of the kind `kind`.
    pub fn chain_takes(&self, chain: ChainRef, kind: DeviceKind) -> bool {
        if self.chain(chain).is_none() {
            return false;
        }
        match chain {
            ChainRef::Channel(ChannelTarget::Track(track)) => {
                !kind.is_midi() || self.track(track).is_some_and(TrackModel::is_midi)
            }
            ChainRef::Channel(_) | ChainRef::InstrumentRack(..) | ChainRef::Pad(..) => {
                !kind.is_midi()
            }
            ChainRef::Rack(rack, _) => {
                let midi_rack = self
                    .device(rack)
                    .is_some_and(|d| d.kind == DeviceKind::MidiRack);
                kind.is_midi() == midi_rack
            }
        }
    }

    /// The rack of a rack device or of an instrument rack.
    pub fn rack(&self, owner: RackOwner) -> Option<&RackModel> {
        match owner {
            RackOwner::Device(id) => self.device(id)?.rack.as_deref(),
            RackOwner::Instrument(track) => self.track(track)?.instrument.as_ref()?.rack.as_deref(),
        }
    }

    /// The rack of a rack device or of an instrument rack, for a change.
    pub fn rack_mut(&mut self, owner: RackOwner) -> Option<&mut RackModel> {
        self.touch();
        match owner {
            RackOwner::Device(id) => self.device_mut(id)?.rack.as_deref_mut(),
            RackOwner::Instrument(track) => self
                .track_mut(track)?
                .instrument
                .as_mut()?
                .rack
                .as_deref_mut(),
        }
    }

    /// Give the chain of a rack as a [`ChainRef`].
    pub fn rack_chain(owner: RackOwner, index: usize) -> ChainRef {
        match owner {
            RackOwner::Device(id) => ChainRef::Rack(id, index),
            RackOwner::Instrument(track) => ChainRef::InstrumentRack(track, index),
        }
    }

    /// Put `rack` in the place of the rack of `owner`: for example from a
    /// preset. The devices of `rack` get new IDs. The automation lanes of the
    /// devices of the old rack are removed. Give `false` if the rack does not exist.
    pub fn replace_rack(&mut self, owner: RackOwner, mut rack: RackModel) -> bool {
        self.touch();
        let Some(old) = self.rack(owner) else {
            return false;
        };
        let mut gone = Vec::new();
        for chain in &old.chains {
            all_device_ids(&chain.devices, &mut gone);
            gone.extend(chain.instrument.as_ref().and_then(|i| i.id));
        }
        let mut new_ids = Vec::new();
        for chain in &mut rack.chains {
            self.renumber_list(&mut chain.devices, &mut new_ids);
        }
        follow_maps(&mut rack, &new_ids);
        self.renumber_chain_instruments(&mut rack, &mut new_ids);
        for chain in &mut rack.chains {
            follow_modulation(&mut chain.devices, &new_ids);
        }
        if let Some(place) = self.rack_mut(owner) {
            *place = rack;
        }
        let channel = match owner {
            RackOwner::Device(id) => self.device_channel(id),
            RackOwner::Instrument(track) => Some(ChannelTarget::Track(track)),
        };
        if let Some(channel) = channel {
            self.mark_modulators(channel);
        }
        self.forget_lanes(&gone);
        true
    }

    /// Give a new ID for a device, or for a plugin or a Sounder Patch in a rack chain.
    pub fn new_device_id(&mut self) -> DeviceId {
        self.touch();
        let id = DeviceId(self.next_device);
        self.next_device += 1;
        id
    }

    /// Give new IDs to the plugins and the patches in the chains of `rack`: a
    /// copy must not share an instance with the original. `new_ids` gets the
    /// pairs (old, new).
    fn renumber_chain_instruments(
        &mut self,
        rack: &mut RackModel,
        new_ids: &mut Vec<(DeviceId, DeviceId)>,
    ) {
        for chain in &mut rack.chains {
            if let Some(id) = chain.instrument.as_mut().and_then(|i| i.id.as_mut()) {
                let new = self.new_device_id();
                new_ids.push((*id, new));
                *id = new;
            }
        }
    }

    /// The chain instrument with the plugin ID `id`, in the instrument rack of a track.
    pub fn chain_instrument(&self, id: DeviceId) -> Option<&ChainInstrument> {
        self.tracks
            .iter()
            .filter_map(|t| t.instrument.as_ref()?.rack.as_deref())
            .flat_map(|rack| &rack.chains)
            .filter_map(|chain| chain.instrument.as_ref())
            .find(|instrument| instrument.id == Some(id))
    }

    /// Give the plugin IDs of all plugin chain instruments.
    pub fn chain_plugin_ids(&self) -> Vec<DeviceId> {
        self.tracks
            .iter()
            .filter_map(|t| t.instrument.as_ref()?.rack.as_deref())
            .flat_map(|rack| &rack.chains)
            .filter_map(|chain| chain.instrument.as_ref())
            .filter(|instrument| instrument.plugin.is_some())
            .filter_map(|instrument| instrument.id)
            .collect()
    }

    /// Give the track and the chain index of the chain instrument with the plugin ID `id`.
    pub fn chain_instrument_place(&self, id: DeviceId) -> Option<(TrackId, usize)> {
        self.tracks.iter().find_map(|t| {
            let rack = t.instrument.as_ref()?.rack.as_deref()?;
            let chain = rack
                .chains
                .iter()
                .position(|c| c.instrument.as_ref().is_some_and(|i| i.id == Some(id)))?;
            Some((t.id, chain))
        })
    }

    /// The chain instrument with the plugin ID `id`, for a change.
    pub fn chain_instrument_mut(&mut self, id: DeviceId) -> Option<&mut ChainInstrument> {
        self.touch();
        self.tracks
            .iter_mut()
            .filter_map(|t| t.instrument.as_mut()?.rack.as_deref_mut())
            .flat_map(|rack| &mut rack.chains)
            .filter_map(|chain| chain.instrument.as_mut())
            .find(|instrument| instrument.id == Some(id))
    }

    /// Give new IDs to the devices in `list` and in their racks. The macro
    /// mappings of the racks follow the new IDs. `new_ids` gets the pairs (old, new).
    fn renumber_list(&mut self, list: &mut [DeviceModel], new_ids: &mut Vec<(DeviceId, DeviceId)>) {
        let start = new_ids.len();
        visit_devices_mut(list, &mut |device| {
            let new = DeviceId(self.next_device);
            self.next_device += 1;
            new_ids.push((device.id, new));
            device.id = new;
        });
        let changed = &new_ids[start..];
        visit_devices_mut(list, &mut |device| {
            if let Some(rack) = &mut device.rack {
                follow_maps(rack, changed);
            }
        });
        follow_modulation(list, changed);
    }

    /// Remove a device and its automation lanes. Give the removed device.
    ///
    /// The macro mappings to the device (and to the devices in its racks) are removed.
    pub fn remove_device(&mut self, id: DeviceId) -> Option<DeviceModel> {
        self.touch();
        let removed = self.chains_mut().find_map(|(_, chain)| {
            let list = find_list_mut(chain, id)?;
            let index = list.iter().position(|d| d.id == id)?;
            Some(list.remove(index))
        })?;
        let mut gone = Vec::new();
        all_device_ids(std::slice::from_ref(&removed), &mut gone);
        for (_, chain) in self.chains_mut() {
            visit_devices_mut(chain, &mut |device| {
                if let Some(rack) = &mut device.rack {
                    for id in &gone {
                        rack.forget_device(*id);
                    }
                }
            });
        }
        for track in &mut self.tracks {
            if let Some(rack) = track.instrument.as_mut().and_then(|i| i.rack.as_mut()) {
                for id in &gone {
                    rack.forget_device(*id);
                }
            }
        }
        self.retain_lanes(
            |target| !matches!(target, AutomationTarget::Device(d, _) if gone.contains(&d)),
        );
        Some(removed)
    }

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

    /// The song data: locators, tempo map, groove pool and master automation.
    pub fn song(&self) -> &SongModel {
        &self.song
    }

    /// The song data, for a change. The caller keeps the lists sorted (see [`SongModel::sort`]).
    pub fn song_mut(&mut self) -> &mut SongModel {
        self.touch();
        &mut self.song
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

    /// Move a device to `position` in its chain. A position after the end moves it to the end.
    ///
    /// Gives `false` if the device does not exist.
    pub fn move_device(&mut self, id: DeviceId, position: usize) -> bool {
        self.touch();
        self.chains_mut().any(|(_, chain)| {
            let Some(chain) = find_list_mut(chain, id) else {
                return false;
            };
            let Some(index) = chain.iter().position(|d| d.id == id) else {
                return false;
            };
            let device = chain.remove(index);
            // The MIDI effects stay before the audio effects.
            let midi = midi_effect_count(chain);
            let position = if device.kind.is_midi() {
                position.min(midi)
            } else {
                position.clamp(midi, chain.len())
            };
            chain.insert(position, device);
            true
        })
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
    fn a_channel_label_is_the_name_without_a_number() {
        let mut project = Project::new();
        let bass = project.add_track("Bass");
        let reverb = project.add_return("Reverb");
        assert_eq!(project.channel_label(ChannelTarget::Track(bass)), "Bass");
        assert_eq!(
            project.channel_label(ChannelTarget::Return(reverb)),
            "Reverb"
        );
        assert_eq!(project.channel_label(ChannelTarget::Master), "Master");
        project.remove_track(bass);
        assert_eq!(project.channel_label(ChannelTarget::Track(bass)), "");
    }

    #[test]
    fn ids_increase_and_are_not_used_again() {
        let mut project = Project::new();
        let a = project.add_track("a");
        let b = project.add_track("b");
        project.remove_track(b);
        let c = project.add_track("c");
        assert_eq!((a, b, c), (TrackId(1), TrackId(2), TrackId(3)));
        assert_eq!(project.add_return("A"), ReturnId(1));
    }

    #[test]
    fn midi_effects_stay_before_audio_effects() {
        let mut project = Project::new();
        let audio = project.add_track("audio");
        let midi = project.add_midi_track("keys", None);
        let target = ChannelTarget::Track(midi);
        let eq = project
            .add_device(target, DeviceKind::Eq, Vec::new())
            .unwrap();
        let arp = project
            .add_device(target, DeviceKind::Arpeggiator, Vec::new())
            .unwrap();
        let chord = project
            .add_device(target, DeviceKind::Chord, Vec::new())
            .unwrap();
        let order = |project: &Project| -> Vec<DeviceId> {
            project
                .devices(target)
                .unwrap()
                .iter()
                .map(|d| d.id)
                .collect()
        };
        assert_eq!(order(&project), [arp, chord, eq]);
        project.move_device(eq, 0);
        project.move_device(arp, 5);
        assert_eq!(order(&project), [chord, arp, eq]);
        assert!(
            project
                .add_device(ChannelTarget::Track(audio), DeviceKind::Chord, Vec::new())
                .is_none()
        );
        assert!(
            project
                .add_device(ChannelTarget::Master, DeviceKind::Scale, Vec::new())
                .is_none()
        );
    }

    fn slot(name: &str) -> SlotModel {
        use std::sync::Arc;

        use sounder_core::buffer::AudioBuffer;

        use crate::clip::{ClipParams, ClipSource};

        SlotModel {
            color: None,
            name: name.into(),
            file: None,
            clip: crate::SlotClip::Audio(
                crate::ClipModel {
                    source: ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![vec![0.0]]))),
                    sample_rate: 48_000,
                    params: ClipParams::full(1, 0.0, 48_000.0),
                }
                .into(),
            ),
            mode: crate::LaunchMode::Trigger,
            envelopes: Vec::new(),
            launch: crate::ClipLaunch::default(),
            line: None,
        }
    }

    /// A MIDI clip without notes at `start` of `length` ticks.
    fn midi_content(start: f64, length: f64) -> TimelineContent {
        TimelineContent::Midi(crate::MidiArrangementClip {
            clip: std::sync::Arc::new(crate::MidiClip::new(Vec::new(), length, false)),
            start,
            length,
            offset: 0.0,
        })
    }

    /// A project with an audio track with a clip and an EQ, a MIDI track, a
    /// return and one scene.
    fn edit_project() -> (Project, TrackId, TrackId, ClipId, DeviceId) {
        let mut project = Project::new();
        let audio = project.add_track("audio");
        let midi = project.add_midi_track("keys", None);
        project.add_return("A");
        project.add_scene("one");
        let clip = project
            .add_clip(audio, "clip", None, midi_content(0.0, 3_840.0))
            .unwrap();
        let eq = project
            .add_device(ChannelTarget::Track(audio), DeviceKind::Eq, vec![0.0])
            .unwrap();
        (project, audio, midi, clip, eq)
    }

    #[test]
    fn each_change_gives_a_new_revision() {
        type Change = fn(&mut Project, TrackId, TrackId, ClipId, DeviceId);
        let changes: Vec<(&str, Change)> = vec![
            ("set_slot", |p, a, _, _, _| {
                p.set_slot(a, 0, Some(slot("s")));
            }),
            ("add_clip", |p, a, _, _, _| {
                p.add_clip(a, "new", None, midi_content(0.0, 960.0));
            }),
            ("change_clip", |p, _, _, clip, _| {
                p.change_clip(clip, |c| c.name = "renamed".into());
            }),
            ("set_audio_input", |p, a, m, _, _| {
                let input = crate::routing::AudioInput {
                    track: m,
                    tap: crate::routing::Tap::PostFx,
                };
                p.set_audio_input(a, Some(input)).unwrap();
            }),
            ("set_output", |p, a, m, _, _| {
                p.set_output(a, Some(m)).ok();
            }),
            ("set_sidechain", |p, _, m, _, eq| {
                let source = crate::routing::Sidechain {
                    track: m,
                    tap: crate::routing::Tap::PostFx,
                };
                p.set_sidechain(eq, Some(source)).ok();
            }),
            ("set_instrument", |p, _, m, _, _| {
                p.set_instrument(m, None);
            }),
            ("add_device", |p, a, _, _, _| {
                p.add_device(ChannelTarget::Track(a), DeviceKind::Utility, vec![0.0]);
            }),
            ("insert_device", |p, a, _, _, _| {
                let target = ChannelTarget::Track(a);
                p.insert_device(target, Some(0), DeviceKind::Utility, vec![0.0], None);
            }),
            ("insert_device_model", |p, a, _, _, eq| {
                let mut model = p.device(eq).unwrap().clone();
                model.id = DeviceId(0);
                p.insert_device_model(ChainRef::Channel(ChannelTarget::Track(a)), None, model);
            }),
            ("group_device", |p, _, _, _, eq| {
                p.group_device(eq, DeviceKind::AudioRack, Vec::new());
            }),
            ("set_send", |p, a, _, _, _| {
                let ret = p.returns()[0].id;
                p.set_send(a, ret, 0.5, false);
            }),
            ("add_group", |p, a, _, _, _| {
                p.add_group("group", 0, &[a]);
            }),
        ];
        for (name, change) in changes {
            let (mut project, audio, midi, clip, eq) = edit_project();
            let before = project.revision();
            change(&mut project, audio, midi, clip, eq);
            assert_ne!(project.revision(), before, "{name} keeps the revision");
        }
    }

    #[test]
    fn devices_add_move_and_remove() {
        let mut project = Project::new();
        let track = project.add_track("a");
        let ret = project.add_return("A");
        let target = ChannelTarget::Track(track);
        let eq = project
            .add_device(target, DeviceKind::Eq, vec![0.0])
            .unwrap();
        let comp = project
            .add_device(target, DeviceKind::Compressor, vec![])
            .unwrap();
        let verb = project
            .add_device(ChannelTarget::Return(ret), DeviceKind::Reverb, vec![])
            .unwrap();
        let limit = project
            .add_device(ChannelTarget::Master, DeviceKind::Utility, vec![])
            .unwrap();
        assert_eq!(
            (eq, comp, verb, limit),
            (DeviceId(1), DeviceId(2), DeviceId(3), DeviceId(4))
        );
        assert!(
            project
                .add_device(ChannelTarget::Track(TrackId(9)), DeviceKind::Eq, vec![])
                .is_none()
        );

        assert_eq!(
            project.device_location(verb),
            Some((ChannelTarget::Return(ret), 0))
        );
        assert_eq!(
            project.device_location(limit),
            Some((ChannelTarget::Master, 0))
        );
        assert!(project.move_device(comp, 0));
        let order: Vec<DeviceId> = project
            .devices(target)
            .unwrap()
            .iter()
            .map(|d| d.id)
            .collect();
        assert_eq!(order, [comp, eq]);

        project.device_mut(eq).unwrap().bypass = true;
        assert!(project.device(eq).unwrap().bypass);
        assert_eq!(
            project.remove_device(eq).map(|d| d.kind),
            Some(DeviceKind::Eq)
        );
        assert!(project.device(eq).is_none());
        assert!(!project.move_device(eq, 0));
    }

    #[test]
    fn scenes_give_each_track_a_slot() {
        let mut project = Project::new();
        let a = project.add_track("a");
        assert_eq!(project.add_scene("one"), 0);
        let b = project.add_track("b");
        assert_eq!(project.add_scene("two"), 1);
        assert_eq!(project.track(a).unwrap().slots.len(), 2);
        assert_eq!(project.track(b).unwrap().slots.len(), 2);
    }

    #[test]
    fn set_slot_and_remove_scene() {
        let mut project = Project::new();
        let track = project.add_track("a");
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
    fn insert_duplicate_and_move_scenes_keep_slots_in_rows() {
        let mut project = Project::new();
        let track = project.add_track("a");
        project.add_scene("one");
        project.add_scene("two");
        project.set_slot(track, 0, Some(slot("x"))).unwrap();

        assert!(project.insert_scene(0, SceneModel::new("top")));
        assert!(!project.insert_scene(9, SceneModel::new("bad")));
        assert_eq!(project.slot(track, 1).unwrap().name, "x");
        assert!(project.slot(track, 0).is_none());

        assert_eq!(project.duplicate_scene(1), Some(2));
        assert_eq!(project.scenes()[2].name, "one");
        assert_eq!(project.slot(track, 2).unwrap().name, "x");
        assert_eq!(project.scenes().len(), 4);

        assert!(project.move_scene(0, 3));
        let names: Vec<_> = project.scenes().iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["one", "one", "two", "top"]);
        assert_eq!(project.slot(track, 0).unwrap().name, "x");
        assert!(project.slot(track, 3).is_none());
        assert!(!project.move_scene(0, 4));
        assert_eq!(project.track(track).unwrap().slots.len(), 4);
    }

    #[test]
    fn midi_track_has_instrument() {
        let mut project = Project::new();
        let audio = project.add_track("a");
        let midi = project.add_midi_track("synth", Some(synth()));
        assert!(!project.track(audio).unwrap().is_midi());
        assert!(project.track(midi).unwrap().is_midi());
        assert!(!project.track(midi).unwrap().armed);
    }

    fn synth() -> crate::InstrumentModel {
        crate::InstrumentModel {
            kind: crate::InstrumentKind::Synth,
            params: vec![0.0; 3],
            samples: Vec::new(),
            plugin: None,
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        }
    }

    #[test]
    fn set_instrument_replaces_and_removes_instrument_and_its_lanes() {
        let mut project = Project::new();
        let audio = project.add_track("a");
        let midi = project.add_midi_track("m", Some(synth()));
        let track = project.track_mut(midi).unwrap();
        track.automation = vec![
            AutomationLane::new(AutomationTarget::Instrument(0)),
            AutomationLane::new(AutomationTarget::Volume),
        ];
        assert!(project.set_instrument(audio, None).is_none());
        let old = project.set_instrument(midi, None).unwrap();
        assert!(old.is_some());
        let track = project.track(midi).unwrap();
        assert!(track.is_midi() && track.instrument.is_none());
        assert_eq!(track.automation.len(), 1);
        assert_eq!(track.automation[0].target, AutomationTarget::Volume);
        assert!(matches!(
            project.set_instrument(midi, Some(synth())),
            Some(None)
        ));
    }

    #[test]
    fn groups_tell_what_they_hold_and_what_feeds_a_track() {
        let mut project = Project::new();
        let ids: Vec<TrackId> = (0..5).map(|n| project.add_track(n.to_string())).collect();
        let [outer, inner, bus, member, free] = ids[..] else {
            unreachable!()
        };
        for group in [outer, inner] {
            project.track_mut(group).unwrap().routing.group = true;
        }
        for (id, output) in [(inner, outer), (bus, inner), (member, bus)] {
            project.set_output(id, Some(output)).unwrap();
        }
        // The block of a group ends after its tracks, the block of another track after it.
        assert_eq!(project.block_end(outer), Some(4));
        assert_eq!(project.block_end(member), Some(4));
        assert_eq!(project.block_end(bus), Some(3));
        assert_eq!(project.block_end(TrackId(99)), None);
        // The bus is no group: the group around it holds its tracks.
        assert_eq!(project.group_of(member), Some(inner));
        assert_eq!(project.group_of(inner), Some(outer));
        assert_eq!(project.group_of(outer), None);
        assert!(project.is_inside(member, outer) && !project.is_inside(free, outer));
        assert!(project.takes_signal_of(outer, member));
        assert!(!project.takes_signal_of(member, outer) && !project.takes_signal_of(free, outer));
        let input = crate::routing::AudioInput {
            track: outer,
            tap: Default::default(),
        };
        project.set_audio_input(free, Some(input)).unwrap();
        assert!(project.takes_signal_of(free, outer));
        assert!(project.set_output(free, Some(outer)).is_err());
    }

    #[test]
    fn move_tracks_keeps_the_order_of_the_block() {
        let mut project = Project::new();
        let ids: Vec<TrackId> = (0..5).map(|n| project.add_track(n.to_string())).collect();
        let order = |project: &Project| -> Vec<usize> {
            let place = |t: &TrackModel| ids.iter().position(|id| *id == t.id).unwrap();
            project.tracks().iter().map(place).collect()
        };
        project.move_tracks(&[ids[3], ids[1]], 0);
        assert_eq!(order(&project), [1, 3, 0, 2, 4]);
        project.move_tracks(&[ids[1], ids[3]], 4);
        assert_eq!(order(&project), [0, 2, 1, 3, 4]);
        project.move_tracks(&[ids[0]], 99);
        assert_eq!(order(&project), [2, 1, 3, 4, 0]);
        // A place inside the block changes nothing.
        project.move_tracks(&[ids[1], ids[3]], 2);
        assert_eq!(order(&project), [2, 1, 3, 4, 0]);
    }

    #[test]
    fn move_track_changes_order() {
        let mut project = Project::new();
        let a = project.add_track("a");
        let b = project.add_track("b");
        let c = project.add_track("c");
        assert!(project.move_track(c, 0));
        assert!(project.move_track(a, 99));
        let order: Vec<_> = project.tracks().iter().map(|t| t.id).collect();
        assert_eq!(order, [c, b, a]);
        assert!(!project.move_track(TrackId(9), 0));
        assert_eq!(project.track_index(b), Some(1));
    }

    #[test]
    fn duplicate_track_gets_new_ids_and_follows_devices() {
        let mut project = Project::new();
        let a = project.add_track("a");
        project.add_track("b");
        let target = ChannelTarget::Track(a);
        let eq = project.add_device(target, DeviceKind::Eq, vec![]).unwrap();
        project.track_mut(a).unwrap().automation =
            vec![AutomationLane::new(AutomationTarget::Device(eq, 2))];
        project.track_mut(a).unwrap().armed = true;
        project.add_scene("s");
        let mut with_lane = slot("x");
        with_lane.envelopes = vec![AutomationLane::new(AutomationTarget::Device(eq, 1))];
        project.set_slot(a, 0, Some(with_lane));

        let copy = project.duplicate_track(a).unwrap();
        assert_eq!(project.track_index(copy), Some(1));
        let track = project.track(copy).unwrap();
        assert!(!track.armed);
        assert_eq!(track.name, "a 2");
        let new_eq = track.devices[0].id;
        assert_ne!(new_eq, eq);
        assert_eq!(
            track.automation[0].target,
            AutomationTarget::Device(new_eq, 2)
        );
        let envelope = &project.slot(copy, 0).unwrap().envelopes[0];
        assert_eq!(envelope.target, AutomationTarget::Device(new_eq, 1));
        // The original keeps its device.
        assert_eq!(project.device_location(eq), Some((target, 0)));
        assert!(project.duplicate_track(TrackId(9)).is_none());
    }

    #[test]
    fn a_copy_of_a_track_gets_the_next_free_number() {
        let mut project = Project::new();
        let bass = project.add_track("Bass");
        let name = |project: &Project, id| project.track(id).unwrap().name.clone();
        let second = project.duplicate_track(bass).unwrap();
        assert_eq!(name(&project, second), "Bass 2");
        let third = project.duplicate_track(second).unwrap();
        assert_eq!(name(&project, third), "Bass 3");
        let fourth = project.duplicate_track(bass).unwrap();
        assert_eq!(name(&project, fourth), "Bass 4");
        assert_eq!(name(&project, bass), "Bass");
        // A number without a space is a part of the name.
        let drums = project.add_track("909");
        let copy = project.duplicate_track(drums).unwrap();
        assert_eq!(name(&project, copy), "909 2");
    }

    #[test]
    fn a_duplicated_track_keeps_its_modulation_on_its_own_devices() {
        let mut project = Project::new();
        let a = project.add_track("a");
        let target = ChannelTarget::Track(a);
        let filter = project
            .add_device(target, DeviceKind::Filter, vec![])
            .unwrap();
        let lfo = project.add_device(target, DeviceKind::Lfo, vec![]).unwrap();
        project
            .set_modulation(lfo, AutomationTarget::Device(filter, 0), Some(0.5))
            .unwrap();
        project
            .set_modulation(lfo, AutomationTarget::Volume, Some(0.2))
            .unwrap();

        let copy = project.duplicate_track(a).unwrap();
        let track = project.track(copy).unwrap();
        let (new_filter, new_lfo) = (&track.devices[0], &track.devices[1]);
        let targets: Vec<_> = new_lfo.modulation.iter().map(|m| m.target).collect();
        assert_eq!(
            targets,
            [
                AutomationTarget::Device(new_filter.id, 0),
                AutomationTarget::Volume
            ]
        );
        // The original still moves its own filter.
        let original = &project.track(a).unwrap().devices[1].modulation[0];
        assert_eq!(original.target, AutomationTarget::Device(filter, 0));
    }

    #[test]
    fn a_duplicated_track_keeps_its_modulation_on_a_device_in_a_rack() {
        let mut project = Project::new();
        let a = project.add_track("a");
        let target = ChannelTarget::Track(a);
        let filter = project
            .add_device(target, DeviceKind::Filter, vec![])
            .unwrap();
        project
            .group_device(filter, DeviceKind::AudioRack, vec![])
            .unwrap();
        let lfo = project.add_device(target, DeviceKind::Lfo, vec![]).unwrap();
        project
            .set_modulation(lfo, AutomationTarget::Device(filter, 0), Some(0.5))
            .unwrap();

        let copy = project.duplicate_track(a).unwrap();
        let track = project.track(copy).unwrap();
        let rack = track.devices[0].rack.as_ref().unwrap();
        let new_filter = rack.chains[0].devices[0].id;
        assert_ne!(new_filter, filter);
        assert_eq!(
            track.devices[1].modulation[0].target,
            AutomationTarget::Device(new_filter, 0)
        );
    }

    #[test]
    fn insert_device_at_position() {
        let mut project = Project::new();
        let target = ChannelTarget::Track(project.add_track("a"));
        let a = project.add_device(target, DeviceKind::Eq, vec![]).unwrap();
        let b = project
            .insert_device(target, Some(0), DeviceKind::Delay, vec![], None)
            .unwrap();
        let c = project
            .insert_device(target, None, DeviceKind::Reverb, vec![], None)
            .unwrap();
        let order: Vec<_> = project
            .devices(target)
            .unwrap()
            .iter()
            .map(|d| d.id)
            .collect();
        assert_eq!(order, [b, a, c]);
        assert!(
            project
                .insert_device(
                    ChannelTarget::Track(TrackId(9)),
                    None,
                    DeviceKind::Eq,
                    vec![],
                    None
                )
                .is_none()
        );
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
        let track = project.add_track("a");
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
        let track = project.add_track("a");
        assert!(project.set_send(track, ReturnId(9), 1.0, false).is_none());
    }

    #[test]
    fn remove_return_removes_sends() {
        let mut project = Project::new();
        let track = project.add_track("a");
        let ret = project.add_return("A");
        project.set_send(track, ret, 0.5, false);
        project.remove_return(ret).unwrap();
        assert!(project.track(track).unwrap().sends.is_empty());
        assert!(!project.has_channel(ChannelTarget::Return(ret)));
    }

    fn audio_content(frames: usize, start: f64) -> TimelineContent {
        use std::sync::Arc;

        use sounder_core::buffer::AudioBuffer;

        use crate::clip::{ClipParams, ClipSource};

        TimelineContent::Audio(crate::AudioTimelineClip::new(crate::ClipModel {
            source: ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; frames]]))),
            sample_rate: 48_000,
            params: ClipParams {
                fade_in: 0,
                fade_out: 0,
                ..ClipParams::full(frames as u64, start, 48_000.0)
            },
        }))
    }

    #[test]
    fn clips_get_ids_and_stay_sorted() {
        let mut project = Project::new();
        let track = project.add_track("a");
        let late = project
            .add_clip(track, "late", None, audio_content(100, 960.0))
            .unwrap();
        let early = project
            .add_clip(track, "early", None, audio_content(100, 0.0))
            .unwrap();
        assert_eq!((late, early), (ClipId(1), ClipId(2)));
        let order: Vec<ClipId> = project
            .track(track)
            .unwrap()
            .clips
            .iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(order, [early, late]);
        project
            .change_clip(early, |clip| clip.set_start(2_000.0))
            .unwrap();
        let order: Vec<ClipId> = project
            .track(track)
            .unwrap()
            .clips
            .iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(order, [late, early]);
        assert_eq!(project.clip(late).unwrap().0, track);
        assert!(
            project
                .add_clip(TrackId(9), "x", None, audio_content(1, 0.0))
                .is_none()
        );
    }

    #[test]
    fn inserted_clip_raises_next_id() {
        let mut project = Project::new();
        let track = project.add_track("a");
        let mut clip = TimelineClip {
            color: None,
            id: ClipId(10),
            name: "x".into(),
            file: None,
            content: audio_content(10, 0.0),
            envelopes: Vec::new(),
        };
        assert!(project.insert_clip(track, clip.clone()));
        assert!(!project.insert_clip(track, clip.clone()));
        clip.id = project.new_clip_id();
        assert_eq!(clip.id, ClipId(11));
    }

    #[test]
    fn clear_range_cuts_clips() {
        let map = TempoTimeline::constant(48_000.0, 120.0, TimeSignature::default());
        // At 120 BPM, 48000 frames are 1920 ticks.
        let mut project = Project::new();
        let track = project.add_track("a");
        let long = project
            .add_clip(track, "long", None, audio_content(48_000, 0.0))
            .unwrap();
        let inside = project
            .add_clip(track, "in", None, audio_content(2_500, 800.0))
            .unwrap();
        project.clear_range(track, 500.0, 1_000.0, &map);
        assert!(project.clip(inside).is_none());
        let clips = &project.track(track).unwrap().clips;
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].id, long);
        assert_eq!(clips[0].end(120.0), 500.0);
        assert_eq!(clips[1].start(), 1_000.0);
        assert_eq!(clips[1].end(120.0), 1_920.0);
    }

    #[test]
    fn clear_range_leaves_no_stub() {
        let map = TempoTimeline::constant(48_000.0, 120.0, TimeSignature::default());
        // D40: a part shorter than MIN_CLIP_TICKS grew to 60 ticks inside the range.
        let mut project = Project::new();
        let track = project.add_track("a");
        // 96000 frames at 120 BPM are 3840 ticks.
        project
            .add_clip(track, "a", None, audio_content(96_000, 0.0))
            .unwrap();
        project.clear_range(track, 30.0, 3_000.0, &map);
        let clips = &project.track(track).unwrap().clips;
        let parts: Vec<(f64, f64)> = clips.iter().map(|c| (c.start(), c.end(120.0))).collect();
        assert_eq!(parts, [(3_000.0, 3_840.0)]);
        project.clear_range(track, 3_000.0, 3_800.0, &map);
        assert!(project.track(track).unwrap().clips.is_empty());
    }

    #[test]
    fn remove_clip_gives_track() {
        let mut project = Project::new();
        let track = project.add_track("a");
        let id = project
            .add_clip(track, "a", None, audio_content(10, 0.0))
            .unwrap();
        assert_eq!(
            project.remove_clip(id).map(|(t, c)| (t, c.id)),
            Some((track, id))
        );
        assert!(project.remove_clip(id).is_none());
    }

    #[test]
    fn channel_mut_finds_each_kind() {
        let mut project = Project::new();
        let track = project.add_track("a");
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

    #[test]
    fn removed_device_and_return_take_their_lanes() {
        use crate::automation::{AutomationLane, AutomationTarget};

        let mut project = Project::new();
        let track = project.add_track("a");
        let ret = project.add_return("FX");
        let device = project
            .add_device(ChannelTarget::Track(track), DeviceKind::Eq, vec![0.0])
            .unwrap();
        project.track_mut(track).unwrap().automation = vec![
            AutomationLane::new(AutomationTarget::Volume),
            AutomationLane::new(AutomationTarget::Device(device, 0)),
            AutomationLane::new(AutomationTarget::Send(ret)),
        ];
        project.remove_device(device);
        project.remove_return(ret);
        let lanes = project.lanes(AutomationOwner::Track(track)).unwrap();
        assert_eq!(lanes.len(), 1);
        assert_eq!(lanes[0].target, AutomationTarget::Volume);
    }
}
