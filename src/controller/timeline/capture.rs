//! The session clips that play during an arrangement recording become timeline clips.

use sounder_engine::{LaneStatus, TrackId};
use sounder_model::{LinePlace, MIN_CLIP_TICKS};

use crate::controller::{Controller, NoticeKind};

/// A session clip that plays during the arrangement recording.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::controller) struct Capture {
    /// The slot (scene index).
    pub(super) slot: usize,
    /// The launch position of the clip content in ticks. A legato launch
    /// keeps the launch position of the clip before it.
    pub(super) since: f64,
    /// The position where the clip started to play, or where the recording started.
    pub(super) start: f64,
}

impl Controller {
    /// Start the capture of the session clips: the clips that play now, from
    /// the position of the transport.
    pub(in crate::controller) fn start_capture(&mut self) {
        self.leave_reference("a recording");
        self.timeline.recording = true;
        self.timeline.capture.clear();
        // From now on the song position is the position of the transport.
        self.send(sounder_engine::Command::SetArrangementRecord(true));
        self.tell_other_tempo();
        let position = self.play_position();
        let playing: Vec<(TrackId, Capture)> = self
            .session
            .iter()
            .filter_map(|(track, lane)| {
                let slot = lane.playing?;
                let start = position.max(lane.since);
                Some((
                    *track,
                    Capture {
                        slot,
                        since: lane.since,
                        start,
                    },
                ))
            })
            .collect();
        self.timeline.capture.extend(playing);
        self.timeline.record_start = position;
    }

    /// Tell the user that the recording of the grid will play with another
    /// tempo: the line that plays has its own one, and the song keeps its tempo.
    fn tell_other_tempo(&mut self) {
        let (grid, song) = (self.play_tempo(), self.settings.tempo);
        if self.is_grid_playing() && grid != song {
            self.notice(
                NoticeKind::Info,
                format!(
                    "The line plays at {grid} BPM and the song at {song} BPM. The recording \
                     plays at the tempo of the song."
                ),
            );
        }
    }

    /// Follow the session state of a track during the arrangement recording:
    /// a session clip that ends becomes a timeline clip.
    pub(in crate::controller) fn capture_session(&mut self, track: TrackId, lane: &LaneStatus) {
        if !self.timeline.recording {
            return;
        }
        let open = self.timeline.capture.get(&track).copied();
        let same = open.is_some_and(|c| lane.playing == Some(c.slot) && lane.since == c.since);
        if same {
            return;
        }
        if let Some(capture) = open {
            self.timeline.capture.remove(&track);
            self.capture_clip(track, capture, lane.changed_at);
        }
        if let Some(slot) = lane.playing {
            let capture = Capture {
                slot,
                since: lane.since,
                start: lane.changed_at,
            };
            self.timeline.capture.insert(track, capture);
        }
    }

    /// Move the slot indices of the open session captures after a change of
    /// the scene rows (see [`crate::controller::scenes::scene_map`]). The capture of a
    /// removed scene goes away: its clip is not in the project any more.
    pub(in crate::controller) fn remap_capture(&mut self, map: &[Option<usize>]) {
        self.timeline.capture.retain(
            |_, capture| match map.get(capture.slot).copied().flatten() {
                Some(slot) => {
                    capture.slot = slot;
                    true
                }
                None => false,
            },
        );
    }

    /// Put the clip of a slot on the timeline from the start of `capture` to `end` ticks.
    ///
    /// The content keeps its launch position: a clip that started in the middle
    /// of its content (legato, or a recording that started during the clip)
    /// starts there on the timeline too.
    pub(super) fn capture_clip(&mut self, track: TrackId, capture: Capture, end: f64) {
        let tempo = self.settings.tempo;
        let Capture { slot, since, start } = capture;
        if end - start < MIN_CLIP_TICKS {
            return;
        }
        let Some(model) = self.project.slot(track, slot).cloned() else {
            return;
        };
        let place = LinePlace {
            start: since,
            length: end - since,
            repeats: 1,
            tempo,
            grid: self.line_grid(slot),
        };
        let Some(owner) = self.project.track(track) else {
            return;
        };
        let hold = |target| crate::controller::sections::holds(Some(owner), &owner.devices, target);
        let clips = model.timeline_clips(&place, &hold);
        self.checkpoint("Record session", None);
        let map = self.tempo_timeline_48k();
        self.project.clear_range(track, start, end, &map);
        for mut clip in clips {
            if clip.end(tempo) <= start {
                // A clip that plays one time and ended before the recording.
                continue;
            }
            if start > since {
                clip.trim_start(start, tempo);
            }
            clip.id = self.project.new_clip_id();
            self.project.insert_clip(track, clip);
        }
        self.rebuild_graph();
    }
}
