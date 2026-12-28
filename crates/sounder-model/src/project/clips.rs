//! The clips on the timeline.

use std::path::PathBuf;

use sounder_core::time::TempoTimeline;

use crate::timeline::{ClipId, TimelineClip, TimelineContent};

use super::Project;
use super::ids::TrackId;

impl Project {
    /// Give the end of the last timeline clip in ticks at the tempo `tempo`
    /// (BPM), or 0 for an empty timeline.
    pub fn arrangement_end(&self, tempo: f64) -> f64 {
        self.tracks
            .iter()
            .flat_map(|t| &t.clips)
            .map(|clip| clip.end(tempo))
            .fold(0.0, f64::max)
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
}
