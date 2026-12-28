//! The track list: add, remove, move and freeze tracks.

use std::path::PathBuf;

use crate::automation::{AutomationLane, AutomationTarget};
use crate::clip::ClipModel;
use crate::midi::InstrumentModel;
use crate::routing::TrackRouting;
use crate::timeline::{AudioTimelineClip, TimelineContent};

use super::Project;
use super::channel::ChannelModel;
use super::ids::TrackId;
use super::midi_routes::{MidiInputRoute, Monitor};
use super::modulators::mark_modulators;
use super::track::TrackModel;

impl Project {
    /// The tracks in the order of creation.
    pub fn tracks(&self) -> &[TrackModel] {
        &self.tracks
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
        mut instrument: Option<InstrumentModel>,
    ) -> TrackId {
        let id = self.add_track(name);
        if let Some(instrument) = &mut instrument {
            self.name_chain_instruments(instrument);
        }
        if let Some(track) = self.track_mut(id) {
            track.midi = true;
            track.instrument = instrument;
        }
        id
    }

    /// Remove a track. Give the removed track.
    ///
    /// The member tracks of the removed track send their output to the output
    /// of the removed track. Audio inputs and side-chains from it are removed, and a track that
    /// played its MIDI gets the default MIDI input. The originals of the frozen tracks change in
    /// the same way. The original of the removed track goes too.
    pub fn remove_track(&mut self, id: TrackId) -> Option<TrackModel> {
        self.touch();
        let index = self.track_index(id)?;
        let removed = self.tracks.remove(index);
        self.frozen.retain(|original| original.id != id);
        for track in self.tracks.iter_mut().chain(&mut self.frozen) {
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
            if track.midi_input.track == Some(id) {
                track.midi_input = MidiInputRoute::default();
            }
            for chain in track.device_lists_mut() {
                crate::rack::remove_sidechains(chain, id);
            }
        }
        for chain in (self.returns.iter_mut().map(|r| &mut r.devices))
            .chain(std::iter::once(&mut self.master_devices))
        {
            crate::rack::remove_sidechains(chain, id);
        }
        Some(removed)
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

    /// Put an instrument into a MIDI track, or remove its instrument (`None`).
    /// Give the old instrument.
    ///
    /// The automation lanes and the clip envelopes of the old instrument
    /// parameters are removed. Gives `None` if the track does not exist or is
    /// not a MIDI track.
    pub fn set_instrument(
        &mut self,
        id: TrackId,
        mut instrument: Option<InstrumentModel>,
    ) -> Option<Option<InstrumentModel>> {
        if let Some(instrument) = &mut instrument {
            self.name_chain_instruments(instrument);
        }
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
}
