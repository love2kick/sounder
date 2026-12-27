//! Track presets: a track with its instrument, devices and mixer settings, but
//! no clips and no automation.
//!
//! A track preset is a small [`Project`], saved as a project file. Thus the
//! preset has all parts of a track, and older presets open like older
//! projects. The first track is the preset. The other tracks and the return
//! tracks are empty: they give the names of the tracks that the routing, the
//! side-chains and the sends use. Another project finds its tracks by these
//! names.

use crate::device::{DeviceId, DeviceModel};
use crate::project::{ChannelModel, Project, ReturnModel, TrackId, TrackModel};
use crate::rack::visit_devices_mut;
use crate::routing::{Sidechain, TrackRouting};

/// The file extension of a track preset file.
pub const TRACK_PRESET_EXTENSION: &str = "soundertrack";

/// Do `visit` for each device of a track, with the devices in the racks and pad chains.
fn each_device(track: &mut TrackModel, visit: &mut impl FnMut(&mut DeviceModel)) {
    visit_devices_mut(&mut track.devices, visit);
    if let Some(instrument) = &mut track.instrument {
        for list in instrument.device_lists_mut() {
            visit_devices_mut(list, visit);
        }
    }
}

/// Take the song parts out of a track: the clips, the automation and the
/// states that belong to one session.
fn without_song(track: &mut TrackModel) {
    track.clips.clear();
    track.takes.clear();
    track.slots.clear();
    track.automation.clear();
    track.armed = false;
    track.height = None;
    track.lanes_folded = false;
    track.routing.folded = false;
    track.channel.mute = false;
    track.channel.solo = false;
    if let Some(instrument) = &mut track.instrument {
        instrument.forget_compares();
    }
}

impl Project {
    /// Give the preset of track `id` (see the module documentation), or
    /// `None` if the track does not exist. A frozen track gives its original
    /// instrument and devices.
    pub fn track_preset(&self, id: TrackId) -> Option<Project> {
        let live = self.track(id)?;
        let mut track = live.clone();
        if let Some(original) = self.frozen_original(id) {
            track = TrackModel {
                name: live.name.clone(),
                color: live.color,
                channel: live.channel,
                sends: live.sends.clone(),
                ..original.clone()
            };
            track.routing.output = live.routing.output;
            track.routing.crossfade = live.routing.crossfade;
            track.routing.delay_ms = live.routing.delay_ms;
        }
        without_song(&mut track);
        track
            .sends
            .retain(|send| send.level > 0.0 && self.return_track(send.target).is_some());

        let mut linked: Vec<TrackId> = Vec::new();
        linked.extend(track.routing.output);
        linked.extend(track.routing.audio_input.map(|input| input.track));
        linked.extend(track.midi_input.track);
        each_device(&mut track, &mut |device| {
            linked.extend(device.sidechain.map(|s| s.track));
        });
        let mut names: Vec<TrackModel> = Vec::new();
        for other in linked.into_iter().filter_map(|id| self.track(id)) {
            if names.iter().any(|t| t.id == other.id) {
                continue;
            }
            let mut name = TrackModel {
                instrument: None,
                devices: Vec::new(),
                sends: Vec::new(),
                midi_input: crate::MidiInputRoute::default(),
                midi_output: None,
                channel: ChannelModel::default(),
                routing: TrackRouting {
                    group: other.routing.group,
                    ..TrackRouting::default()
                },
                ..other.clone()
            };
            without_song(&mut name);
            names.push(name);
        }
        let returns = track
            .sends
            .iter()
            .filter_map(|send| self.return_track(send.target))
            .map(|r| ReturnModel {
                devices: Vec::new(),
                automation: Vec::new(),
                lanes_folded: false,
                channel: ChannelModel::default(),
                ..r.clone()
            })
            .collect();
        let tracks = std::iter::once(track).chain(names).collect();
        Some(Project::from_parts_with_frozen(
            tracks,
            Vec::new(),
            returns,
            Vec::new(),
            ChannelModel::default(),
            Vec::new(),
        ))
    }

    /// Add the track of the preset `preset` at `index` with new IDs, in `group`
    /// or with the output that the preset names. Give the
    /// new track and the names of the sends and connections that this project
    /// cannot make: it has no track with the name, or the routing would make
    /// a cycle. Gives `None` if the preset has no track.
    pub fn add_track_preset(
        &mut self,
        index: usize,
        group: Option<TrackId>,
        preset: &Project,
    ) -> Option<(TrackId, Vec<String>)> {
        let mut track = preset.tracks().first()?.clone();
        without_song(&mut track);
        let mut left_out = Vec::new();

        let sends = std::mem::take(&mut track.sends);
        for mut send in sends {
            let name = preset.return_track(send.target).map(|r| r.name.as_str());
            match self.returns.iter().find(|r| Some(r.name.as_str()) == name) {
                Some(target) => {
                    send.target = target.id;
                    track.sends.push(send);
                }
                None => left_out.push(format!("send to {}", name.unwrap_or("a return track"))),
            }
        }
        // The connections go in after the track, with the checks of the routing.
        let output = track.routing.output.take();
        let audio_input = track.routing.audio_input.take();
        let midi_input = track.midi_input.track.take();
        let mut sidechains: Vec<(DeviceId, Sidechain)> = Vec::new();
        each_device(&mut track, &mut |device| {
            sidechains.extend(device.sidechain.take().map(|s| (device.id, s)));
        });
        track.slots = vec![None; self.scenes().len()];
        let (id, new_ids) = self.adopt_track(index, track);

        // The group first: a connection that does not go with it stays out.
        let output = match group {
            Some(group) if self.set_output(id, Some(group)).is_ok() => None,
            _ => output,
        };

        // Find the track with the same name, and make the connection to it.
        let mut connect =
            |what: &str,
             source: TrackId,
             make: &mut dyn FnMut(&mut Self, TrackId) -> Result<(), String>| {
                let name = preset
                    .track(source)
                    .map_or("a track", |t| t.name.as_str())
                    .to_owned();
                let found = self
                    .tracks()
                    .iter()
                    .find(|t| t.id != id && t.name == name)
                    .map(|t| t.id);
                if found.is_none_or(|found| make(self, found).is_err()) {
                    left_out.push(format!("{what} {name}"));
                }
            };
        if let Some(target) = output {
            connect("output to", target, &mut |p, t| p.set_output(id, Some(t)));
        }
        if let Some(input) = audio_input {
            connect("audio input from", input.track, &mut |p, track| {
                p.set_audio_input(id, Some(crate::AudioInput { track, ..input }))
            });
        }
        if let Some(source) = midi_input {
            connect("MIDI input from", source, &mut |p, t| {
                p.set_midi_input_track(id, Some(t))
            });
        }
        for (device, sidechain) in sidechains {
            let device = new_ids
                .iter()
                .find(|(old, _)| *old == device)
                .map_or(device, |(_, new)| *new);
            connect("side-chain from", sidechain.track, &mut |p, track| {
                p.set_sidechain(device, Some(Sidechain { track, ..sidechain }))
            });
        }
        Some((id, left_out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DeviceKind, InstrumentKind, InstrumentModel, MidiClip, SendModel, Tap, TimelineClip,
        TimelineContent,
    };

    /// A song with a bass that has a send, a group output and a side-chain in a rack.
    fn song() -> (Project, TrackId) {
        let mut project = Project::new();
        let kick = project.add_track("Kick");
        let bus = project.add_track("Bus");
        project.track_mut(bus).unwrap().routing.group = true;
        let synth = InstrumentModel {
            kind: InstrumentKind::Synth,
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
        };
        let bass = project.add_midi_track("Bass", Some(synth));
        let echo = project.add_return("Echo");
        let target = crate::ChannelTarget::Track(bass);
        let compressor = project
            .add_device(target, DeviceKind::Compressor, vec![0.5])
            .unwrap();
        let track = project.track_mut(bass).unwrap();
        track.color = Some(3);
        track.channel.volume = 0.4;
        track.channel.mute = true;
        track.sends.push(SendModel {
            target: echo,
            level: 0.3,
            pre_fader: true,
        });
        track.clips.push(TimelineClip {
            id: crate::ClipId(77),
            name: "Riff".into(),
            file: None,
            content: TimelineContent::Midi(crate::MidiArrangementClip {
                clip: std::sync::Arc::new(MidiClip::new(Vec::new(), 3_840.0, false)),
                start: 0.0,
                length: 3_840.0,
                offset: 0.0,
            }),
            color: None,
            envelopes: Vec::new(),
        });
        project.set_output(bass, Some(bus)).unwrap();
        let sidechain = Sidechain {
            track: kick,
            tap: Tap::PostFx,
        };
        project.set_sidechain(compressor, Some(sidechain)).unwrap();
        (project, bass)
    }

    /// B5: a preset has the devices, the color, the volume, the sends and the
    /// routing of the track, and no clips. The tracks connect by their names.
    #[test]
    fn a_preset_adds_the_track_with_its_connections() {
        let (mut project, bass) = song();
        let preset = project.track_preset(bass).unwrap();
        assert_eq!(preset.tracks().len(), 3, "the track and two names");
        assert!(preset.tracks()[0].clips.is_empty());

        let (id, left_out) = project.add_track_preset(1, None, &preset).unwrap();
        assert_eq!(left_out, Vec::<String>::new());
        assert_eq!(project.track_index(id), Some(1));
        let source = project.track(bass).unwrap();
        let track = project.track(id).unwrap();
        assert_ne!(id, bass);
        assert_ne!(track.devices[0].id, source.devices[0].id);
        assert_eq!(track.devices[0].params, source.devices[0].params);
        assert_eq!(track.devices[0].sidechain, source.devices[0].sidechain);
        assert_eq!(track.routing.output, source.routing.output);
        assert_eq!(track.sends, source.sends);
        assert_eq!((track.color, track.channel.volume), (Some(3), 0.4));
        assert!(!track.channel.mute && track.clips.is_empty());
        assert!(track.instrument.is_some());
    }

    /// B5: sends and connections to tracks that the project does not have are
    /// left out, and the call names them.
    #[test]
    fn a_preset_leaves_out_what_the_project_does_not_have() {
        let (project, bass) = song();
        let preset = project.track_preset(bass).unwrap();
        let mut empty = Project::new();
        let (id, left_out) = empty.add_track_preset(9, None, &preset).unwrap();
        assert_eq!(
            left_out,
            ["send to Echo", "output to Bus", "side-chain from Kick"]
        );
        let track = empty.track(id).unwrap();
        assert!(track.sends.is_empty());
        assert_eq!(track.routing.output, None);
        assert_eq!(track.devices[0].sidechain, None);
        assert!(empty.add_track_preset(0, None, &Project::new()).is_none());
    }

    /// A connection that would make a cycle is left out.
    #[test]
    fn a_preset_makes_no_cycle() {
        let (project, bass) = song();
        let mut preset = project.track_preset(bass).unwrap();
        // The output and the side-chain use the same track name: a cycle.
        let name = preset.tracks()[2].name.clone();
        let output = preset.tracks()[1].id;
        preset.track_mut(output).unwrap().name = name;
        let mut other = Project::new();
        other.add_track("Kick");
        let (_, left_out) = other.add_track_preset(1, None, &preset).unwrap();
        assert_eq!(left_out.len(), 2, "{left_out:?}");
        assert!(left_out[1].starts_with("side-chain from"));
    }
}
