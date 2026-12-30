//! The tracks as parts of the mix: a render of one track as the mix hears it, and the tracks
//! whose signal does not go to the master.

use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::rack::sidechains;
use sounder_model::{AutomationTarget, Project, TrackModel};

use super::Controller;
use super::render_project::{Stem, add_sink, stem_project};

impl Controller {
    /// Give a copy of the project in which only track `id` plays, as the mix
    /// hears it: like [`Controller::stem_project`], but a mute of the track or
    /// of a group around it stays. The sends before the fader still sound. A
    /// solo does not count. Gives `None` for an unknown track.
    pub fn part_project(&self, id: TrackId) -> Option<Project> {
        let track = self.project.track(id)?;
        let mut render = stem_project(&self.project, Stem::Track(id));
        if let Some(channel) = render.channel_mut(ChannelTarget::Track(id)) {
            channel.mute = track.channel.mute;
        }
        if closed_group(&self.project, track).is_some() {
            let sink = add_sink(&mut render, "Closed group");
            let _ = render.set_output(id, Some(sink));
        }
        Some(render)
    }

    /// Tell why the signal of track `id` does not go to the master, or give
    /// `None` if its fader and the groups around it are open. A track that only
    /// controls or feeds other tracks gives their names.
    pub fn closed_reason(&self, id: TrackId) -> Option<String> {
        let project = &self.project;
        let track = project.track(id)?;
        let closed = if track.channel.mute && !has_lane(track, AutomationTarget::Mute) {
            "it is muted".to_owned()
        } else if is_closed(track) {
            "its fader is down".to_owned()
        } else {
            let group = closed_group(project, track)?;
            format!("its group {} is muted or its fader is down", group.name)
        };
        let keyed = keyed_by(project, id);
        if !keyed.is_empty() {
            return Some(format!("only a side-chain source of {}", keyed.join(", ")));
        }
        let fed: Vec<&str> = project
            .tracks()
            .iter()
            .filter(|t| {
                t.midi_input.track == Some(id)
                    || t.routing.audio_input.is_some_and(|input| input.track == id)
            })
            .map(|t| t.name.as_str())
            .collect();
        if !fed.is_empty() {
            return Some(format!("only an input of {}", fed.join(", ")));
        }
        Some(closed)
    }
}

/// Give the names of the channels with a device whose side-chain is track `id`.
fn keyed_by(project: &Project, id: TrackId) -> Vec<String> {
    let master = project.devices(ChannelTarget::Master).unwrap_or_default();
    let tracks = project
        .tracks()
        .iter()
        .map(|t| (t.name.as_str(), t.devices.as_slice()));
    let returns = project
        .returns()
        .iter()
        .map(|r| (r.name.as_str(), r.devices.as_slice()));
    tracks
        .chain(returns)
        .chain([("the master", master)])
        .filter(|(_, devices)| sidechains(devices).iter().any(|s| s.track == id))
        .map(|(name, _)| name.to_owned())
        .collect()
}

/// Give the nearest group around `track` that is closed.
fn closed_group<'a>(project: &'a Project, track: &TrackModel) -> Option<&'a TrackModel> {
    let parent = |t: &TrackModel| t.routing.output.and_then(|id| project.track(id));
    std::iter::successors(parent(track), |group| parent(group)).find(|group| is_closed(group))
}

/// Tell if the channel of a track gives no signal: a mute or a fader that is
/// down, without automation that can open it.
fn is_closed(track: &TrackModel) -> bool {
    let channel = &track.channel;
    (channel.mute && !has_lane(track, AutomationTarget::Mute))
        || (channel.volume <= 0.0 && !has_lane(track, AutomationTarget::Volume))
}

/// Tell if the track or one of its clips has automation of `target`.
fn has_lane(track: &TrackModel, target: AutomationTarget) -> bool {
    let clips = track.clips.iter().flat_map(|clip| &clip.envelopes);
    track
        .automation
        .iter()
        .chain(clips)
        .any(|lane| lane.target == target)
}
