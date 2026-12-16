//! Take lanes and comping.
//!
//! Each recording pass over the arrangement of a track keeps its clips in a
//! take lane. The main lane (the clips of the track) plays. A comp copies the
//! part of a take lane in a time range to the main lane and replaces what the
//! main lane had there.

use crate::project::{Project, TrackId};
use crate::timeline::TimelineClip;

/// The clips of one recording pass of a track.
#[derive(Debug, Clone)]
pub struct TakeLane {
    /// The name for people, for example "Take 3".
    pub name: String,
    /// The clips, sorted by start. They do not play.
    pub clips: Vec<TimelineClip>,
}

impl Project {
    /// Add a take lane with copies of `clips` to a track. Give the lane index.
    ///
    /// The copies get new clip IDs. Gives `None` if the track does not exist.
    pub fn add_take(&mut self, track: TrackId, clips: &[TimelineClip]) -> Option<usize> {
        self.track(track)?;
        let copies: Vec<TimelineClip> = clips
            .iter()
            .map(|clip| TimelineClip {
                id: self.new_clip_id(),
                ..clip.clone()
            })
            .collect();
        let model = self.track_mut(track)?;
        let number = model.takes.len() + 1;
        model.takes.push(TakeLane {
            name: format!("Take {number}"),
            clips: copies,
        });
        Some(model.takes.len() - 1)
    }

    /// Remove a take lane of a track. Gives `false` if it does not exist.
    pub fn remove_take(&mut self, track: TrackId, lane: usize) -> bool {
        match self.track_mut(track) {
            Some(model) if lane < model.takes.len() => {
                model.takes.remove(lane);
                true
            }
            _ => false,
        }
    }

    /// Copy the part of a take lane from `start` to `end` ticks to the main
    /// lane of the track. The main lane loses its clips in that range first.
    ///
    /// Gives the number of clips that the comp added, or `None` if the track
    /// or the lane does not exist. `tempo` is the project tempo in BPM.
    pub fn comp(
        &mut self,
        track: TrackId,
        lane: usize,
        start: f64,
        end: f64,
        tempo: f64,
    ) -> Option<usize> {
        let parts: Vec<TimelineClip> = self
            .track(track)?
            .takes
            .get(lane)?
            .clips
            .iter()
            .filter(|c| c.start() < end && c.end(tempo) > start)
            .map(|clip| {
                let mut part = clip.clone();
                if part.end(tempo) > end {
                    part.trim_end(end, tempo);
                }
                if part.start() < start {
                    part.trim_start(start, tempo);
                }
                part
            })
            .collect();
        self.clear_range(track, start, end, tempo);
        let count = parts.len();
        for part in parts {
            let part = TimelineClip {
                id: self.new_clip_id(),
                ..part
            };
            self.insert_clip(track, part);
        }
        Some(count)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::midi::{FULL_CHANCE, MidiArrangementClip, MidiClip, Note};
    use crate::timeline::{ClipId, TimelineContent};

    fn clip(pitch: u8, start: f64, length: f64) -> TimelineClip {
        let note = Note {
            start: 0.0,
            length: 10.0,
            pitch,
            velocity: 100,
            chance: FULL_CHANCE,
            ..Default::default()
        };
        TimelineClip {
            color: None,
            id: ClipId(0),
            name: format!("{pitch}"),
            file: None,
            content: TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::new(MidiClip::new(vec![note], length, true)),
                start,
                length,
                offset: 0.0,
            }),
        }
    }

    #[test]
    fn comp_replaces_the_range_with_the_take() {
        let mut project = Project::new();
        let track = project.add_track("t");
        project.add_take(track, &[clip(60, 0.0, 3_840.0)]).unwrap();
        let lane = project.add_take(track, &[clip(62, 0.0, 3_840.0)]).unwrap();
        assert_eq!(lane, 1);
        let first = clip(60, 0.0, 3_840.0);
        let id = project.new_clip_id();
        project.insert_clip(track, TimelineClip { id, ..first });

        assert_eq!(project.comp(track, 1, 960.0, 1_920.0, 120.0), Some(1));
        let names: Vec<(String, f64, f64)> = project
            .track(track)
            .unwrap()
            .clips
            .iter()
            .map(|c| (c.name.clone(), c.start(), c.end(120.0)))
            .collect();
        assert_eq!(
            names,
            vec![
                ("60".into(), 0.0, 960.0),
                ("62".into(), 960.0, 1_920.0),
                ("60".into(), 1_920.0, 3_840.0),
            ]
        );
        // The IDs are new and unique.
        let model = project.track(track).unwrap();
        let mut ids: Vec<ClipId> = model
            .clips
            .iter()
            .chain(model.takes.iter().flat_map(|t| &t.clips))
            .map(|c| c.id)
            .collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 5);
        assert!(project.remove_take(track, 0));
        assert!(!project.remove_take(track, 5));
        assert_eq!(project.comp(track, 3, 0.0, 1.0, 120.0), None);
    }
}
