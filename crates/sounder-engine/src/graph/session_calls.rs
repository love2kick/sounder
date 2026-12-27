//! The Session of the graph: calls for the lanes of all tracks and for the scenes.

use sounder_core::time::TimeSignature;
use sounder_model::{LaunchMode, Project, TrackId};

use super::RenderGraph;
use super::channel_lanes::restore_channel;
use crate::clip::TransportFrame;
use crate::scenes::{LineTime, SceneNode};
use crate::session::{FinishedRecording, LaneStatus, RecordSpan, SessionLane, Source};

impl RenderGraph {
    /// Use the lengths and the repeats of the scenes of `project` for the order
    /// mode ([`crate::Command::PlayLines`]). `tempo` and `signature` are the values
    /// at the song start. Call this on the UI thread after [`compile`](super::compile()).
    pub fn set_line_times(&mut self, project: &Project, tempo: f64, signature: TimeSignature) {
        let places: Vec<_> = (0..self.scenes.len())
            .map(|scene| project.line_place(scene, 0.0, tempo, signature))
            .collect();
        for (scene, (node, place)) in self.scenes.iter_mut().zip(&places).enumerate() {
            node.time = LineTime {
                length: place.length,
                repeats: place.repeats,
                plays: project.line_plays(scene),
            };
        }
        for track in &mut self.tracks {
            let Some(model) = project.track(track.id) else {
                continue;
            };
            let lines = (model.slots.iter().zip(&places)).map(|(slot, place)| {
                let slot = slot.as_ref();
                let restarts = slot.is_some_and(|slot| !slot.goes_into(&place.grid, place.tempo));
                (restarts, place.grid)
            });
            track.session.set_lines(lines);
        }
    }

    /// What the tracks play.
    pub fn source(&self) -> Source {
        self.source
    }

    /// Tell if at least one track does not play the arrangement.
    pub(crate) fn is_off_arrangement(&self) -> bool {
        self.tracks.iter().any(|t| !t.session.is_arrangement())
    }

    /// Give all tracks to `source` before the next frame. Does not allocate.
    ///
    /// The clips and the notes of the arrangement end or start at this frame.
    /// The grid does not read the automation of the timeline: the parameters
    /// go back to the values of the model.
    pub(crate) fn set_source(&mut self, source: Source) {
        self.source = source;
        for track in &mut self.tracks {
            match source {
                Source::Arrangement => track.session.back_to_arrangement(),
                Source::Grid => track.session.set_source(source),
            }
        }
        if source == Source::Grid {
            for ret in &mut self.returns {
                restore_channel(&mut ret.strip, &mut ret.devices, &ret.automation);
            }
            restore_channel(
                &mut self.master,
                &mut self.master_devices,
                &self.master_automation,
            );
            self.crossfader = self.model_crossfader;
        }
        // The tracks read their lanes at the next frame.
        self.automation_countdown = 0;
    }

    /// Give the first tick where a waiting action gives all tracks to the
    /// grid, or `None`. `transport` is the next frame of the lanes.
    pub(crate) fn takeover_tick(
        &self,
        transport: &TransportFrame,
        grid: (Option<f64>, f64),
        signature: TimeSignature,
    ) -> Option<f64> {
        self.tracks
            .iter()
            .filter_map(|track| track.session.takeover_tick(transport, grid, signature))
            .reduce(f64::min)
    }

    /// Tell if a launch, a stop or a recording of a slot waits.
    pub(crate) fn session_waits(&self) -> bool {
        self.tracks.iter().any(|track| track.session.waits())
    }

    /// Tell if the grid still needs the transport (see [`SessionLane::works`]).
    pub(crate) fn grid_works(&self) -> bool {
        self.tracks.iter().any(|track| track.session.works())
    }

    /// Tell if the slot has a clip.
    pub(crate) fn has_clip(&self, track: TrackId, slot: usize) -> bool {
        (self.tracks.iter()).any(|t| t.id == track && t.session.has_clip(slot))
    }

    /// Tell if a launch of the scene does something from a stop: it has a clip
    /// or a follow action.
    pub(crate) fn scene_starts(&self, scene: usize) -> bool {
        self.tracks.iter().any(|t| t.session.has_clip(scene))
            || (self.scenes.get(scene)).is_some_and(|node| node.follow.is_some())
    }

    /// The transport stops at `position` (ticks): end the slot recordings and
    /// the session clips.
    pub(crate) fn halt_session(&mut self, position: f64) {
        for track in &mut self.tracks {
            track.session.halt(position);
        }
    }

    /// Forget the launches, stops and recordings that wait: on one track, or on all (`None`).
    pub(crate) fn cancel_waiting(&mut self, track: Option<TrackId>) {
        for node in &mut self.tracks {
            if track.is_none_or(|id| id == node.id) {
                node.session.cancel_waiting();
            }
        }
    }

    /// Queue the launch of a slot for the next start of the transport.
    pub(crate) fn prepare_slot(&mut self, track: TrackId, slot: usize) {
        if let Some(lane) = self.session_mut(track) {
            lane.prepare(slot);
        }
    }

    /// The UI thread used the last slot recording of a track.
    pub(crate) fn recording_taken(&mut self, track: TrackId) {
        if let Some(lane) = self.session_mut(track) {
            lane.recording_taken();
        }
    }

    /// Tell the graph that the MIDI clip of a slot changed (an edit or an
    /// overdub): the clip continues to play after the swap.
    pub fn set_edited_slot(&mut self, track: TrackId, slot: usize) {
        self.edited_slots.push((track, slot));
    }

    /// Start to record into a slot of a track at the next grid step.
    pub(crate) fn record_slot(&mut self, track: TrackId, slot: usize, now: bool) {
        if let Some(lane) = self.session_mut(track) {
            lane.record(slot, now);
        }
    }

    /// Record into a slot of a track for a length (see [`SessionLane::record_span`]).
    pub(crate) fn record_span(
        &mut self,
        track: TrackId,
        slot: usize,
        span: RecordSpan,
        pass: Option<(f64, f64)>,
    ) {
        if let Some(lane) = self.session_mut(track) {
            lane.record_span(slot, span, pass);
        }
    }

    /// Tell if a slot recording waits for its start.
    pub(crate) fn waits_record(&self) -> bool {
        self.tracks.iter().any(|t| t.session.waits_record())
    }

    /// Give the start tick of the line `scene` if it plays, and only it, on the
    /// tracks other than `track`. All its clips must be in phase: their starts
    /// are whole passes of `length` ticks apart. A clip that plays one time can be over.
    pub(crate) fn line_start(&self, scene: usize, track: TrackId, length: f64) -> Option<f64> {
        let mut first = None;
        for lane in self
            .tracks
            .iter()
            .filter(|t| t.id != track)
            .map(|t| &t.session)
        {
            if lane.leaves_line(scene) {
                return None;
            }
            match lane.line_start(scene) {
                Some(start) => {
                    let first = *first.get_or_insert(start);
                    let passes = (start - first) / length;
                    if (passes - passes.round()).abs() * length > 1.0 {
                        return None;
                    }
                }
                None if lane.has_clip(scene) && lane.loops(scene) => return None,
                None => {}
            }
        }
        first
    }

    /// Cancel the slot recording of a track that waits or runs. No clip comes of it.
    pub(crate) fn cancel_record(&mut self, track: TrackId) {
        if let Some(lane) = self.session_mut(track) {
            lane.cancel_record();
        }
    }

    /// Play a slot clip at once, as if it started at `tick`.
    pub(crate) fn play_slot_from(&mut self, track: TrackId, slot: usize, tick: f64) {
        if let Some(lane) = self.session_mut(track) {
            lane.play_from(slot, tick);
        }
    }

    /// Give the recordings that ended. `report` gives `false` if it cannot take more now.
    pub(crate) fn take_recordings(
        &mut self,
        mut report: impl FnMut(TrackId, FinishedRecording) -> bool,
    ) {
        for track in &mut self.tracks {
            if let Some(finished) = track.session.take_finished()
                && !report(track.id, finished)
            {
                // Keep it for the next block: give it back to the lane.
                track.session.keep_finished(finished);
            }
        }
    }

    fn session_mut(&mut self, track: TrackId) -> Option<&mut SessionLane> {
        self.tracks
            .iter_mut()
            .find(|t| t.id == track)
            .map(|t| &mut t.session)
    }

    /// Handle a press on a clip slot. `now` fires the action at the next frame.
    pub(crate) fn press_slot(&mut self, track: TrackId, slot: usize, now: bool) {
        if let Some(lane) = self.session_mut(track) {
            lane.press(slot, now);
        }
    }

    /// Handle the release of a clip slot.
    pub(crate) fn release_slot(&mut self, track: TrackId, slot: usize, now: bool) {
        if let Some(lane) = self.session_mut(track) {
            lane.release(slot, now);
        }
    }

    /// Change the launch mode of a clip slot.
    pub(crate) fn set_slot_mode(&mut self, track: TrackId, slot: usize, mode: LaunchMode) {
        if let Some(lane) = self.session_mut(track) {
            lane.set_mode(slot, mode);
        }
    }

    /// The scene settings, in the order of the scenes.
    pub(crate) fn scenes(&self) -> &[SceneNode] {
        &self.scenes
    }

    /// Tell the graph how the scenes moved since the graph before it: entry
    /// `i` is the new index of old scene `i`, or `None` for a removed scene.
    /// A swap then keeps the clips that play in their scene rows. Without a
    /// map, the slots match by their clip data.
    pub fn set_scene_map(&mut self, map: Vec<Option<usize>>) {
        self.scene_map = Some(map.into_boxed_slice());
    }

    /// The scene map of [`RenderGraph::set_scene_map`], or `None`.
    pub(crate) fn scene_map(&self) -> Option<&[Option<usize>]> {
        self.scene_map.as_deref()
    }

    /// Launch all slots of a scene at `tick` of the transport generation
    /// `generation`, or when the transport starts (`None`). Tracks with an empty slot stop.
    pub(crate) fn launch_scene(
        &mut self,
        scene: usize,
        tick: Option<f64>,
        generation: u64,
        velocity: u8,
    ) {
        for track in &mut self.tracks {
            track.session.launch_at(scene, tick, generation, velocity);
        }
    }

    /// Tell the tracks if the lines play in order: see [`SessionLane::set_in_order`].
    pub(crate) fn set_in_order(&mut self, on: bool) {
        for track in &mut self.tracks {
            track.session.set_in_order(on);
        }
    }

    /// Start the next pass of a scene at `tick`: see [`SessionLane::repeat_at`].
    pub(crate) fn repeat_scene(&mut self, scene: usize, tick: f64, generation: u64) {
        for track in &mut self.tracks {
            track.session.repeat_at(scene, tick, generation);
        }
    }

    /// The queued launch of a scene fires at `tick`: see [`SessionLane::confirm_launch`].
    pub(crate) fn confirm_scene(&mut self, scene: usize, tick: f64, generation: u64, velocity: u8) {
        for track in &mut self.tracks {
            (track.session).confirm_launch(scene, tick, generation, velocity);
        }
    }

    /// Stop the session clips of all tracks at `tick` of the transport generation `generation`.
    pub(crate) fn stop_clips_at(&mut self, tick: f64, generation: u64) {
        for track in &mut self.tracks {
            track.session.stop_at(tick, generation);
        }
    }

    /// Give the length in ticks of the longest clip of a scene at `samples_per_tick`.
    pub(crate) fn scene_length(&self, scene: usize, samples_per_tick: f64) -> f64 {
        self.tracks
            .iter()
            .filter_map(|track| track.session.slot_length(scene, samples_per_tick))
            .fold(0.0, f64::max)
    }

    /// Stop the session clip of a track, or of all tracks for `None`, at the next grid step.
    pub(crate) fn stop_clips(&mut self, track: Option<TrackId>) {
        for node in &mut self.tracks {
            if track.is_none_or(|id| id == node.id) {
                node.session.stop(track.is_none());
            }
        }
    }

    /// Give the session state of each track that changed. `report` gives `false`
    /// if it cannot take more now.
    pub(crate) fn report_session(&mut self, mut report: impl FnMut(TrackId, LaneStatus) -> bool) {
        for track in &mut self.tracks {
            let id = track.id;
            track.session.report_change(|status| report(id, status));
        }
    }
}
