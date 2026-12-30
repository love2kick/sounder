//! Copies of the project for a render: one stem, the tracks that a change can reach, the rest,
//! and one track or one slot clip alone.

use std::path::PathBuf;
use std::sync::Arc;

use sounder_engine::{ChannelTarget, EngineSettings, LoopRange, TrackId};
use sounder_model::{
    AudioTimelineClip, ChannelModel, ClipId, ClipModel, ClipParams, ClipSource, Crossfade, Project,
    SlotModel, TimelineClip, TimelineContent, TrackModel,
};

use super::Controller;
use super::renders::{RenderMode, is_channel_lane};
use crate::project_io;

/// One stem: a part of the mix that an agent can render alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stem {
    /// A track: its signal after its devices, volume, pan and sends.
    Track(TrackId),
    /// A return track: its signal from the sends of all tracks.
    Return(sounder_model::ReturnId),
}

impl Controller {
    /// Give the stems of the project with their names and each return
    /// track. Without `leaf`, each track that plays into the master (not the
    /// members of a group). With `leaf`, each track that is not a group,
    /// also inside a group: its signal before the devices of the group.
    pub fn stems_of(&self, leaf: bool) -> Vec<(String, Stem)> {
        let tracks = self.project.tracks();
        let mut stems: Vec<(String, Stem)> = tracks
            .iter()
            .filter(|t| {
                if leaf {
                    !t.routing.group
                } else {
                    t.routing.output.is_none()
                }
            })
            .map(|t| (t.name.clone(), Stem::Track(t.id)))
            .collect();
        stems.extend(
            self.project
                .returns()
                .iter()
                .map(|r| (r.name.clone(), Stem::Return(r.id))),
        );
        stems
    }

    /// Give a copy of the project in which only `stem` plays, without the
    /// master effects, or `None` for an unknown track or return track.
    pub fn stem_project(&self, stem: Stem) -> Option<Project> {
        match stem {
            Stem::Track(id) => self.project.track(id)?,
            Stem::Return(id) => {
                self.project.returns().iter().find(|r| r.id == id)?;
                self.project.tracks().first()?
            }
        };
        Some(stem_project(&self.project, stem))
    }

    /// Give the project `steps` undo steps back, with the transport settings
    /// of that state and the label of the oldest edit after it, or `None`
    /// if the history is shorter.
    pub fn project_back(&self, steps: usize) -> Option<(Project, EngineSettings, String)> {
        let (project, label) = self.history.state_back(steps)?;
        let mut settings = self.settings;
        let transport = project.transport;
        settings.tempo = transport.tempo;
        settings.time_signature = transport.signature;
        settings.loop_enabled = transport.loop_enabled;
        if let Some(range) = LoopRange::new(transport.loop_range.0, transport.loop_range.1) {
            settings.loop_range = range;
        }
        Some((project.clone(), settings, label.to_owned()))
    }
}

/// Give the project in which only `stem` reaches the master.
///
/// The other tracks play into a muted group track (their side-chain taps
/// still work, see [`render_project`]). Only the sends of the stem reach the
/// return tracks. The master has no effects and no automation, so the stems
/// add up to the mix before the master effects.
///
/// Only the tracks that feed the stem stay (see [`feeding_tracks`]): the
/// copy of a stem does not change when another track changes, so the render
/// cache of the agent tools keeps it (see `mcp::ears`).
pub fn stem_project(project: &Project, stem: Stem) -> Project {
    let mut render = project.clone();
    keep_tracks(
        &mut render,
        &feeding_tracks(project, &stem_roots(project, stem)),
    );
    let others: Vec<TrackId> = render
        .tracks()
        .iter()
        .map(|t| t.id)
        .filter(|t| Stem::Track(*t) != stem)
        .collect();
    let sink = add_sink(&mut render, "Stem sink");
    for other in others {
        quiet_track(&mut render, other, stem, sink);
    }
    if let Stem::Track(id) = stem {
        let _ = render.set_output(id, None);
        if let Some(channel) = render.channel_mut(ChannelTarget::Track(id)) {
            channel.solo = false;
            channel.mute = false;
        }
    }
    let returns: Vec<_> = render.returns().iter().map(|r| r.id).collect();
    for ret in returns {
        if let Some(channel) = render.channel_mut(ChannelTarget::Return(ret)) {
            channel.solo = false;
            if let Stem::Return(id) = stem {
                channel.mute = id != ret;
            }
        }
    }
    strip_master(&mut render);
    render
}

/// Give the tracks that `stem` needs, without their feeders (see [`feeding_tracks`]).
fn stem_roots(project: &Project, stem: Stem) -> Vec<TrackId> {
    let mut roots = return_sources(project);
    match stem {
        Stem::Track(id) => roots.push(id),
        Stem::Return(id) => roots.extend(
            project
                .tracks()
                .iter()
                .filter(|t| t.sends.iter().any(|send| send.target == id))
                .map(|t| t.id),
        ),
    }
    roots
}

/// Take the track `other` out of the mix of `stem`: it plays into the muted `sink`, unless it is
/// a member of the stem. Only its sends that belong to the stem stay.
fn quiet_track(render: &mut Project, other: TrackId, stem: Stem, sink: TrackId) {
    if let Some(channel) = render.channel_mut(ChannelTarget::Track(other)) {
        channel.solo = false;
    }
    let member = match stem {
        Stem::Track(id) => render
            .track(other)
            .is_some_and(|t| t.routing.output == Some(id)),
        Stem::Return(_) => false,
    };
    if !member {
        let _ = render.set_output(other, Some(sink));
    }
    if let Some(track) = render.track_mut(other) {
        match stem {
            Stem::Return(id) => track.sends.retain(|send| send.target == id),
            Stem::Track(_) if !member => track.sends.clear(),
            Stem::Track(_) => {}
        }
    }
}

/// Add a muted group track `name`: the tracks that play into it are not in the mix.
pub(super) fn add_sink(render: &mut Project, name: &str) -> TrackId {
    let sink = render.add_track(name);
    if let Some(track) = render.track_mut(sink) {
        track.routing.group = true;
        track.channel.mute = true;
    }
    sink
}

/// Remove the effects, the channel settings and the automation of the master.
fn strip_master(render: &mut Project) {
    let master: Vec<_> = render
        .devices(ChannelTarget::Master)
        .unwrap_or_default()
        .iter()
        .map(|d| d.id)
        .collect();
    for device in master {
        render.remove_device(device);
    }
    if let Some(channel) = render.channel_mut(ChannelTarget::Master) {
        *channel = ChannelModel::default();
    }
    render.song_mut().master_automation.clear();
}

/// Remove each track that is not in `keep`.
fn keep_tracks(render: &mut Project, keep: &[TrackId]) {
    let unneeded: Vec<TrackId> = render
        .tracks()
        .iter()
        .map(|t| t.id)
        .filter(|t| !keep.contains(t))
        .collect();
    for track in unneeded {
        render.remove_track(track);
    }
}

/// Give the side-chain sources of the devices of the return tracks: they
/// play in each render that has the return tracks.
fn return_sources(project: &Project) -> Vec<TrackId> {
    project
        .returns()
        .iter()
        .flat_map(|r| sounder_model::rack::sidechains(&r.devices))
        .map(|sidechain| sidechain.track)
        .collect()
}

/// Give the tracks that a change on track `id` can change: the outermost
/// group of the track, the tracks that feed it, and the tracks that its
/// signal or notes reach (side-chains, audio and MIDI inputs), each with its
/// outermost group and its feeders, without end. The other tracks sound the
/// same after the change. A feeder inside a group (a kick in a drum group)
/// brings its group: the mix hears the feeder through the group.
pub fn live_tracks(project: &Project, id: TrackId) -> Vec<TrackId> {
    let outermost = |mut track: TrackId| {
        while let Some(group) = project.track(track).and_then(|t| t.routing.output) {
            track = group;
        }
        track
    };
    let mut live = vec![outermost(id)];
    loop {
        live = feeding_tracks(project, &live);
        let more: Vec<TrackId> = project
            .tracks()
            .iter()
            .filter(|t| live.contains(&t.id) || sources_of(t).any(|s| live.contains(&s)))
            .map(|t| outermost(t.id))
            .filter(|t| !live.contains(t))
            .collect();
        if more.is_empty() {
            return live;
        }
        live.extend(more);
    }
}

/// Give the copy of the project in which only the tracks outside `live`
/// play, before the master: no master effects. The return tracks play the
/// sends of these tracks.
pub fn rest_project(project: &Project, live: &[TrackId]) -> Project {
    let mut render = project.clone();
    let rest: Vec<TrackId> = project
        .tracks()
        .iter()
        .map(|t| t.id)
        .filter(|t| !live.contains(t))
        .collect();
    keep_tracks(&mut render, &rest);
    strip_master(&mut render);
    render
}

/// Give the copy of the project with only the tracks of `live`, and a track
/// "Rest" that plays `rest` into the master from tick `start`: the render
/// of [`rest_project`]. The master keeps its effects.
pub fn live_project(
    project: &Project,
    live: &[TrackId],
    rest: Option<(Arc<sounder_core::buffer::AudioBuffer>, f64)>,
) -> Project {
    let mut render = project.clone();
    keep_tracks(&mut render, live);
    if let Some((buffer, start)) = rest {
        let track = render.add_track("Rest");
        let rate = buffer.sample_rate();
        let frames = buffer.frames() as u64;
        let id = render.new_clip_id();
        let clip = ClipModel {
            source: ClipSource::Memory(buffer),
            sample_rate: rate,
            params: ClipParams {
                fade_in: 0,
                fade_out: 0,
                ..ClipParams::full(frames, start, rate as f32)
            },
        };
        render.insert_clip(track, audio_clip(id, "Rest".into(), None, clip));
    }
    render
}

/// Give a timeline clip of the audio `clip` from the file `file`.
pub(super) fn audio_clip(
    id: ClipId,
    name: String,
    file: Option<PathBuf>,
    clip: ClipModel,
) -> TimelineClip {
    TimelineClip {
        id,
        name,
        file,
        content: TimelineContent::Audio(AudioTimelineClip::new(clip)),
        color: None,
        envelopes: Vec::new(),
    }
}

/// Give the project for the render of track `id`: only the signal of the
/// track after its device chain reaches the master.
///
/// The other tracks play into a muted group track, so the side-chain taps
/// after their mixer still work (a solo would silence them). The group
/// members of the track still play into it. The return tracks are muted and
/// the master has no effects.
///
/// All tracks stay: the offline render plays no MIDI clip that starts after
/// bar 1 when no other track has a clip at bar 1 (D89, see the plan).
pub(super) fn render_project(project: &Project, id: TrackId, mode: RenderMode) -> Project {
    let mut render = project.clone();
    // Only the tracks that feed the track play: a render of the whole song for
    // each track made "Freeze all" take minutes.
    keep_tracks(&mut render, &feeding_tracks(project, &[id]));
    if mode != RenderMode::Bounce
        && let Some(track) = render.track_mut(id)
    {
        // The audio track keeps these lanes and plays them.
        track
            .automation
            .retain(|lane| !is_channel_lane(lane.target));
    }
    let others: Vec<TrackId> = render
        .tracks()
        .iter()
        .map(|t| t.id)
        .filter(|t| *t != id)
        .collect();
    let sink = add_sink(&mut render, "Render sink");
    for other in &others {
        // A solo of the user must not silence the render.
        if let Some(channel) = render.channel_mut(ChannelTarget::Track(*other)) {
            channel.solo = false;
        }
        // A track that plays into another track of the render (a member of
        // a group) keeps its output: the group sums it. The rest goes to the sink.
        let to_master = render
            .track(*other)
            .is_some_and(|t| t.routing.output.is_none());
        if to_master {
            let _ = render.set_output(*other, Some(sink));
        }
    }
    let _ = render.set_output(id, None);
    if let Some(track) = render.track_mut(id) {
        track.channel = ChannelModel::default();
        track.sends.clear();
        track.routing.delay_ms = 0.0;
        track.routing.crossfade = Crossfade::None;
    }
    let returns: Vec<_> = render.returns().iter().map(|r| r.id).collect();
    for ret in returns {
        if let Some(channel) = render.channel_mut(ChannelTarget::Return(ret)) {
            channel.mute = true;
        }
    }
    strip_master(&mut render);
    render
}

/// Give the project for the render of one MIDI slot clip of track `id`: the
/// clip plays one pass on the timeline from tick 0, and no other clip plays.
pub(super) fn slot_render_project(project: &Project, id: TrackId, slot: &SlotModel) -> Project {
    let mut render = render_project(project, id, RenderMode::Freeze);
    let ids: Vec<TrackId> = render.tracks().iter().map(|t| t.id).collect();
    for track in ids {
        if let Some(model) = render.track_mut(track) {
            model.clips.clear();
            if track == id {
                model.automation.clear();
            }
        }
    }
    let content = project_io::slot_content(&slot.clip);
    let _ = render.add_clip(id, slot.name.clone(), None, content);
    render
}

/// Give the tracks of `roots` and the tracks whose signal or notes reach
/// them: the member tracks of a group, the side-chain sources of its
/// devices, its audio input and its MIDI input, and the tracks that feed
/// those, without end.
fn feeding_tracks(project: &Project, roots: &[TrackId]) -> Vec<TrackId> {
    let mut needed: Vec<TrackId> = Vec::new();
    for root in roots {
        if !needed.contains(root) {
            needed.push(*root);
        }
    }
    let mut next = 0;
    while let Some(&current) = needed.get(next) {
        next += 1;
        let Some(track) = project.track(current) else {
            continue;
        };
        let members = project
            .tracks()
            .iter()
            .filter(|t| t.routing.output == Some(current))
            .map(|t| t.id);
        for source in members.chain(sources_of(track)).collect::<Vec<_>>() {
            if !needed.contains(&source) {
                needed.push(source);
            }
        }
    }
    needed
}

/// Give the tracks whose signal or notes a track takes: the side-chain
/// sources of its devices, its audio input and its MIDI input.
pub(super) fn sources_of(track: &TrackModel) -> impl Iterator<Item = TrackId> + use<> {
    sounder_model::rack::sidechains(&track.devices)
        .into_iter()
        .map(|sidechain| sidechain.track)
        .chain(track.routing.audio_input.map(|input| input.track))
        .chain(track.midi_input.track)
}
