//! The connections between the tracks. They never make a cycle.

use crate::device::DeviceId;
use crate::midi::InstrumentModel;
use crate::routing::Sidechain;

use super::Project;
use super::ids::{ChannelTarget, TrackId};
use super::track::TrackModel;

impl Project {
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
}
