//! "Bounce to audio": a render of a time range of tracks into audio clips.
//!
//! The render has the devices of the track and stops before its fader. The
//! audio goes on an audio track below the source with the same fader, pan,
//! sends and mixer automation, and no devices. Thus no device processes the
//! audio a second time, and the source keeps its devices for its other clips.
//!
//! The render plays only the clip parts in the range, and it starts
//! [`PREROLL_SECONDS`] before the range. An effect with latency gets the first
//! note early enough, as in the song. The song then sounds the same: the
//! source plays its clips outside the range with their tails, the bounce plays
//! the range with its tail.

use sounder_core::time::TempoTimeline;

use std::sync::Arc;

use sounder_engine::TrackId;
use sounder_model::{AutomationTarget, Project, TrackModel};

use super::files::TAIL_SECONDS;
use super::{QueuedRender, RenderMode, channel_lanes};
use crate::controller::render_project::{render_project, sources_of};
use crate::controller::{Controller, NoticeKind, RenderRegion};
use crate::project_io::{self, EXPORT_RATE, ExportRange};

/// The silence that a render of a range plays before the range, in seconds.
/// It must be longer than the latency of a device chain.
const PREROLL_SECONDS: f64 = 2.0;

/// A bounce of a time range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RangeBounce {
    /// The start of the range in ticks.
    pub start: f64,
    /// The end of the range in ticks.
    pub end: f64,
    /// Tells if the audio takes the place of the clips in the range. Without
    /// it, the source does not change and the audio track is muted.
    pub in_place: bool,
    /// Tells if the clip keeps the sound after the range end: the note ends,
    /// the reverb and the delay.
    pub tail: bool,
}

impl RangeBounce {
    fn label(&self) -> &'static str {
        if self.in_place {
            "Bounce in place"
        } else {
            "Bounce to a new track"
        }
    }

    /// Tell if a clip plays in the range.
    fn has(&self, clip: &sounder_model::TimelineClip, map: &TempoTimeline) -> bool {
        clip.start() < self.end - 1.0 && clip.end_on(map) > self.start + 1.0
    }
}

/// The range of a render with its silence before, and the place of the range in it.
pub(super) struct BounceRender {
    /// The project of the render: only the clip parts in the range.
    pub project: Project,
    /// The start and the end of the render in ticks.
    pub range: (f64, f64),
    /// The place of the audio.
    pub region: RenderRegion,
}

impl BounceRender {
    /// Make the render of `bounce` of track `id` at the sample rate of `map`.
    pub(super) fn new(
        project: &Project,
        id: TrackId,
        bounce: &RangeBounce,
        map: &TempoTimeline,
        rate: u32,
    ) -> Self {
        // The frame nearest to a tick: there the engine starts an audio clip
        // (half a frame goes down, as in its position in the clip).
        let frame = |tick: f64| (map.ticks_to_samples(tick) - 0.5).ceil().max(0.0);
        let (from, to) = (frame(bounce.start), frame(bounce.end));
        let begin = (from - (PREROLL_SECONDS * f64::from(rate)).ceil()).max(0.0);
        let after = if bounce.tail {
            TAIL_SECONDS * f64::from(rate)
        } else {
            0.0
        };
        // The transport plays on in the tail, as in the song: synced effects go on.
        let range = (
            map.samples_to_ticks(begin),
            map.samples_to_ticks(to + after),
        );
        // The casts are exact for a position in frames.
        let (from, to) = ((from - begin) as u64, (to - begin) as u64);
        Self {
            project: range_project(project, id, bounce, map),
            range,
            region: RenderRegion {
                start: bounce.start,
                name: project
                    .track(id)
                    .map_or_else(String::new, |t| t.name.clone()),
                color: None,
                from,
                to,
                end: to,
                file: None,
                // A hard cut of a sound clicks.
                fade_out: if bounce.tail { 0 } else { cut_fade(rate) },
            },
        }
    }
}

/// The length of the fade at the end of a bounce without a tail, in frames.
fn cut_fade(rate: u32) -> u32 {
    sounder_model::ClipParams::default_fade(rate as f32)
}

/// Give the project for the render of a range of track `id`: see
/// [`render_project`]. The tracks that play into the track have only their
/// clip parts in the range. The side-chain sources keep all clips.
fn range_project(
    project: &Project,
    id: TrackId,
    bounce: &RangeBounce,
    map: &TempoTimeline,
) -> Project {
    let mut render = render_project(project, id, RenderMode::Freeze);
    let song_end = project
        .tracks()
        .iter()
        .flat_map(|t| &t.clips)
        .map(|c| c.end_on(map))
        .fold(bounce.end, f64::max);
    for track in playing_tracks(project, id) {
        if bounce.start > 0.0 {
            render.clear_range(track, 0.0, bounce.start, map);
        }
        render.clear_range(track, bounce.end, song_end + 1.0, map);
    }
    render
}

/// Give track `id` and the tracks whose audio or notes go through its
/// devices: its member tracks and its inputs, and their members and inputs.
fn playing_tracks(project: &Project, id: TrackId) -> Vec<TrackId> {
    let mut found = vec![id];
    let mut next = 0;
    while let Some(&current) = found.get(next) {
        next += 1;
        let inputs = project.track(current).into_iter().flat_map(|t| {
            (t.routing.audio_input.map(|input| input.track))
                .into_iter()
                .chain(t.midi_input.track)
        });
        let more: Vec<TrackId> = project
            .members(current)
            .map(|t| t.id)
            .chain(inputs)
            .collect();
        for track in more {
            if !found.contains(&track) {
                found.push(track);
            }
        }
    }
    found
}

impl Controller {
    /// Render the time range `bounce` of `tracks` into audio in worker
    /// threads, as one undo step. Give the number of tracks.
    ///
    /// The audio of each track goes on an audio track below it. Tracks with
    /// no clip in the range are not in the bounce.
    ///
    /// # Errors
    ///
    /// Gives a message if a render runs, the range is empty, no track has a
    /// clip in the range, or a track cannot bounce in place: a group track, a
    /// frozen track, or a track that plays the audio or the notes of another
    /// track. Then nothing changes.
    pub fn bounce_range(
        &mut self,
        tracks: &[TrackId],
        bounce: RangeBounce,
    ) -> Result<usize, String> {
        if self.is_rendering() {
            return Err("A render runs already. Wait for it to end.".into());
        }
        if bounce.end - bounce.start < sounder_model::MIN_CLIP_TICKS || bounce.start < 0.0 {
            return Err("The range is too short: select a time range first.".into());
        }
        self.stop_try();
        let map = self.tempo_timeline(f64::from(self.sample_rate().unwrap_or(EXPORT_RATE)));
        let mut sources = Vec::new();
        for &id in tracks {
            if self.check_bounce(id, &bounce, &map)? && !sources.contains(&id) {
                sources.push(id);
            }
        }
        if sources.is_empty() {
            return Err(
                "The tracks have no clips in the range: there is nothing to render.".into(),
            );
        }
        for text in self.bounce_warnings(&sources, &bounce, &map) {
            self.notice(NoticeKind::Info, text);
        }
        self.store_plugin_states();
        let project = Arc::new(self.project.clone());
        for (index, &source) in sources.iter().enumerate() {
            self.mix.queue.push_back(QueuedRender {
                source,
                mode: RenderMode::Range(bounce),
                project: Arc::clone(&project),
                label: (index == 0).then_some(bounce.label()),
            });
        }
        self.begin_batch(sources.len(), RenderMode::Range(bounce));
        self.start_next_render();
        self.notice(NoticeKind::Info, format!("{} started.", bounce.label()));
        Ok(sources.len())
    }

    /// Bounce an export range, for example bars 5 to 8: see [`Controller::bounce_range`].
    pub fn bounce_export_range(
        &mut self,
        tracks: &[TrackId],
        range: ExportRange,
        in_place: bool,
        tail: bool,
    ) -> Result<usize, String> {
        let (start, end) = project_io::range_ticks(&self.project, &self.settings, range);
        let bounce = RangeBounce {
            start,
            end,
            in_place,
            tail,
        };
        self.bounce_range(tracks, bounce)
    }

    /// Tell if track `id` has something to render in the range.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist or cannot bounce in place.
    fn check_bounce(
        &self,
        id: TrackId,
        bounce: &RangeBounce,
        map: &TempoTimeline,
    ) -> Result<bool, String> {
        let track = self
            .project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        let plays = playing_tracks(&self.project, id)
            .into_iter()
            .filter_map(|t| self.project.track(t))
            .any(|t| t.clips.iter().any(|c| bounce.has(c, map)));
        if !plays || !bounce.in_place {
            return Ok(plays);
        }
        let reason = if track.routing.group {
            "is a group"
        } else if self.is_frozen(id) {
            "is frozen"
        } else if track.routing.audio_input.is_some() || track.midi_input.track.is_some() {
            "plays the audio or the notes of another track"
        } else {
            return Ok(true);
        };
        Err(format!(
            "The track {} {reason}: it cannot bounce in place. Bounce it to a new track.",
            track.name
        ))
    }

    /// Give the messages for parts of the sound that a bounce cannot keep.
    fn bounce_warnings(
        &self,
        sources: &[TrackId],
        bounce: &RangeBounce,
        map: &TempoTimeline,
    ) -> Vec<String> {
        let mut texts = Vec::new();
        let held: usize = sources
            .iter()
            .flat_map(|id| playing_tracks(&self.project, *id))
            .filter_map(|id| self.project.track(id))
            .flat_map(|t| &t.clips)
            .filter(|clip| bounce.has(clip, map))
            .map(|clip| held_notes(clip, bounce.start))
            .sum();
        if held > 0 {
            texts.push(format!(
                "{held} notes start before the range and end in it. The bounce does not have \
                 them. Start the range at their start to keep them."
            ));
        }
        if bounce.in_place {
            let listeners: Vec<&str> = self
                .project
                .tracks()
                .iter()
                .filter(|t| !sources.contains(&t.id))
                .filter(|t| sources_of(t).any(|s| sources.contains(&s)))
                .map(|t| t.name.as_str())
                .collect();
            if !listeners.is_empty() {
                texts.push(format!(
                    "These tracks take a side-chain or an input from a source track and do not hear \
                     the bounce: {}.",
                    listeners.join(", ")
                ));
            }
        }
        texts
    }

    /// Give the audio track for a bounce of `source` and, in place, clear the
    /// range of the source. The caller makes the undo step.
    pub(super) fn put_bounce_track(
        &mut self,
        source: &TrackModel,
        index: usize,
        bounce: &RangeBounce,
        end: f64,
    ) -> TrackId {
        let map = self.tempo_timeline(f64::from(self.sample_rate().unwrap_or(EXPORT_RATE)));
        if bounce.in_place {
            self.project
                .clear_range(source.id, bounce.start, bounce.end, &map);
        }
        let name = format!("{} (bounce)", source.name);
        let mut channel = source.channel;
        channel.mute |= !bounce.in_place;
        let mut automation = channel_lanes(&source.automation);
        // A mute lane would play the muted track.
        automation.retain(|lane| bounce.in_place || lane.target != AutomationTarget::Mute);
        // A second bounce of the same track uses the audio track of the first
        // one, if it still has the mixer settings of the source and room.
        let below = self.project.tracks().get(index + 1);
        if let Some(track) = below.filter(|t| {
            bounce.in_place
                && !t.is_midi()
                && t.name == name
                && t.devices.is_empty()
                && t.channel == channel
                && t.sends == source.sends
                && t.automation == automation
                && t.routing.output == source.routing.output
                && t.routing.crossfade == source.routing.crossfade
                && t.routing.delay_ms == source.routing.delay_ms
                && !t
                    .clips
                    .iter()
                    .any(|c| c.start() < end && c.end_on(&map) > bounce.start)
        }) {
            return track.id;
        }
        let id = self.project.add_track(name);
        if let Some(track) = self.project.track_mut(id) {
            track.color = source.color;
            track.channel = channel;
            track.sends.clone_from(&source.sends);
            track.automation = automation;
            track.routing.output = source.routing.output;
            track.routing.crossfade = source.routing.crossfade;
            track.routing.delay_ms = source.routing.delay_ms;
        }
        self.project.move_track(id, index + 1);
        id
    }
}

/// Count the notes of a MIDI clip that sound over the tick `at`.
fn held_notes(clip: &sounder_model::TimelineClip, at: f64) -> usize {
    let sounder_model::TimelineContent::Midi(midi) = &clip.content else {
        return 0;
    };
    let offset = at - midi.start;
    if offset <= 0.0 || offset >= midi.length {
        return 0;
    }
    let (_, position) = midi.clip.loop_position(offset + midi.offset);
    midi.clip
        .notes()
        .iter()
        .filter(|n| !n.muted && n.start < position - 1.0 && n.end() > position + 1.0)
        .count()
}

#[cfg(test)]
mod tests;
