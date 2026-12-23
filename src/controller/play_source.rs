//! What plays: the arrangement or the grid of the Session view, and the cells
//! that the grid played last.
//!
//! The engine has one [`Source`] for all tracks. `settings` of the controller
//! keeps the values of the song: the song position, the tempo and the time
//! signature. While the grid plays, the transport has its own position, and a line can
//! have its own tempo: [`Controller::play_position`],
//! [`Controller::play_tempo`] and [`Controller::play_signature`] give them.

use std::collections::BTreeMap;

use sounder_core::time::TimeSignature;
use sounder_engine::{BlockStatus, Command, LaneStatus, Queued, Source, TrackId};

use super::{Controller, NoticeKind};

/// The state of the play source, from the reports of the engine.
#[derive(Debug, Default)]
pub(super) struct PlaySource {
    /// What plays, or what played before the stop.
    source: Source,
    /// The position of the transport in ticks.
    position: f64,
    /// The tempo and the time signature of the grid, if they are not those of the song.
    values: Option<(f64, TimeSignature)>,
    /// The cells that played last: the scene index of each track.
    cells: BTreeMap<TrackId, usize>,
    /// The tracks that stopped alone. They leave `cells` if the grid plays on.
    leaving: Vec<TrackId>,
    /// The line that played last, or `None`.
    line: Option<usize>,
}

impl PlaySource {
    /// The cells follow a change of the scene rows (see [`super::scenes::scene_map`]).
    pub(super) fn remap(&mut self, map: &[Option<usize>]) {
        let new = |scene: usize| map.get(scene).copied().flatten();
        self.cells.retain(|_, scene| match new(*scene) {
            Some(moved) => {
                *scene = moved;
                true
            }
            None => false,
        });
        self.line = self.line.and_then(new);
    }
}

impl Controller {
    /// Tell what the tracks play, or what they played before the stop.
    pub fn source(&self) -> Source {
        self.play_source.source
    }

    /// Tell if the grid of the Session view plays now: the arrangement is silent.
    pub fn is_grid_playing(&self) -> bool {
        self.settings.playing && self.source() == Source::Grid
    }

    /// The position of the transport in ticks. While the grid plays, it is
    /// not the song position (`settings().position`).
    pub fn play_position(&self) -> f64 {
        if self.is_grid_playing() {
            self.play_source.position
        } else {
            self.settings.position
        }
    }

    /// The tempo in BPM that plays now: of the grid, or the tempo of the song.
    pub fn play_tempo(&self) -> f64 {
        self.grid_values().map_or(self.settings.tempo, |v| v.0)
    }

    /// The time signature that plays now: of the grid, or that of the song.
    pub fn play_signature(&self) -> TimeSignature {
        self.grid_values()
            .map_or(self.settings.time_signature, |v| v.1)
    }

    fn grid_values(&self) -> Option<(f64, TimeSignature)> {
        (self.play_source.values).filter(|_| self.source() == Source::Grid)
    }

    /// The user set the tempo or the time signature: it is for the song and the grid.
    pub(super) fn set_play_values(&mut self, tempo: Option<f64>, signature: Option<TimeSignature>) {
        if let Some(values) = &mut self.play_source.values {
            values.0 = tempo.unwrap_or(values.0);
            values.1 = signature.unwrap_or(values.1);
        }
    }

    /// The engine tells the tempo and the time signature that play now.
    pub(super) fn follow_play_values(&mut self, tempo: f64, signature: TimeSignature) {
        self.play_source.values = Some((tempo, signature));
    }

    /// Follow the state of the engine after a block.
    pub(super) fn follow_source(&mut self, block: &BlockStatus) {
        let state = &mut self.play_source;
        state.source = block.source;
        state.position = block.position;
        if block.source == Source::Arrangement {
            state.values = None;
        }
        if block.playing {
            for track in std::mem::take(&mut state.leaving) {
                let grid_plays = self.session.values().any(|lane| lane.playing.is_some());
                if grid_plays && self.session.get(&track).is_none_or(|l| l.playing.is_none()) {
                    state.cells.remove(&track);
                }
            }
        } else {
            state.leaving.clear();
        }
    }

    /// Keep the cells that play. Call it before the lane state changes to `lane`.
    ///
    /// A start from silence begins a new set. A clip that ends by itself stays
    /// in the set, and a clip that the user stops leaves it, if other clips play on.
    pub(super) fn follow_cells(&mut self, track: TrackId, lane: &LaneStatus) {
        let old = self.session.get(&track).copied();
        if let Some(scene) = lane.playing {
            if self.session.values().all(|lane| lane.playing.is_none()) {
                self.play_source.cells.clear();
                self.play_source.leaving.clear();
                self.play_source.line = None;
            }
            self.play_source.cells.insert(track, scene);
        } else if let Some((old, scene)) = old.and_then(|old| Some((old, old.playing?))) {
            let loops = (self.project.slot(track, scene)).is_none_or(|slot| slot.clip.looped());
            if loops || old.queued == Some(Queued::Stop) {
                self.play_source.leaving.push(track);
            }
        }
    }

    /// Keep the line that plays. A new line begins a new set of cells: the
    /// clips that ended before are not in it.
    pub(super) fn follow_line(&mut self, line: Option<usize>) {
        if line.is_none() || line == self.play_source.line {
            return;
        }
        self.play_source.line = line;
        let session = &self.session;
        self.play_source.cells.retain(|track, _| {
            session
                .get(track)
                .is_some_and(|lane| lane.playing.is_some())
        });
    }

    /// Move the last cells after a change of the scene rows.
    pub(super) fn remap_cells(&mut self, map: &[Option<usize>]) {
        self.play_source.remap(map);
    }

    /// Forget the cells and the values of the grid: another project comes.
    pub(super) fn clear_play_source(&mut self) {
        if self.source() == Source::Grid {
            self.send(Command::BackToArrangement);
        }
        self.play_source = PlaySource::default();
    }

    /// The cells that played last and still have a clip.
    pub fn last_cells(&self) -> Vec<(TrackId, usize)> {
        let cells = self.play_source.cells.iter();
        cells
            .map(|(&track, &scene)| (track, scene))
            .filter(|&(track, scene)| self.project.slot(track, scene).is_some())
            .collect()
    }

    /// Give the filled cells of a line.
    fn line_cells(&self, scene: usize) -> Vec<(TrackId, usize)> {
        let mut cells: Vec<_> = self
            .project
            .tracks()
            .iter()
            .filter(|track| self.project.slot(track.id, scene).is_some())
            .map(|track| (track.id, scene))
            .collect();
        cells.sort();
        cells
    }

    /// Tell if a line starts from stop: it has a clip or a follow action.
    pub fn line_starts(&self, scene: usize) -> bool {
        let follows = (self.project.scenes().get(scene)).is_some_and(|s| s.follow.is_some());
        follows || !self.line_cells(scene).is_empty()
    }

    /// Play the grid from stop: the cells that played last, else the selected
    /// line. All cells start at the same sample.
    ///
    /// With no clip in the grid the arrangement plays, and a message tells
    /// it. With no clip in the selected line only a message comes.
    pub fn play_grid(&mut self) {
        let cells = self.last_cells();
        if !cells.is_empty() {
            self.launch_cells(&cells);
            return;
        }
        let line = self.selected_scene();
        if self.line_starts(line) {
            if let Err(text) = self.launch_scene(line) {
                self.notice(NoticeKind::Error, text);
            }
            return;
        }
        let tracks = self.project.tracks();
        let grid_is_empty = tracks.iter().all(|t| t.slots.iter().all(Option::is_none));
        if grid_is_empty && tracks.iter().any(|t| !t.clips.is_empty()) {
            self.notice(
                NoticeKind::Info,
                "The Session grid has no clips. The arrangement plays.".into(),
            );
            self.play();
            return;
        }
        let text = if self.project.scenes().is_empty() {
            "The Session grid has no lines. Click \"+ Scene\".".to_owned()
        } else {
            format!("Line {} has no clips. Click + in a cell.", line + 1)
        };
        self.notice(NoticeKind::Info, text);
    }

    /// Play the source that played last: the arrangement or the grid. The
    /// views without a grid or a timeline and the control surfaces use it.
    pub fn play_last_source(&mut self) {
        match self.source() {
            Source::Arrangement => self.play(),
            Source::Grid => self.play_grid(),
        }
    }

    /// Start cells together. The cells of a full line start as this line, with
    /// its tempo and its follow action.
    fn launch_cells(&mut self, cells: &[(TrackId, usize)]) {
        self.note_play_owner();
        if let Some(line) = self.play_source.line
            && self.line_cells(line) == cells
            && self.launch_scene(line).is_ok()
        {
            return;
        }
        self.expect_play();
        for &(track, scene) in cells {
            self.send(Command::PrepareSlot(track, scene));
        }
        self.send(Command::StartGrid);
    }

    /// Start the cells again after a new start of the audio output.
    pub(super) fn resume_grid(&mut self) {
        let cells = self.last_cells();
        if !cells.is_empty() {
            self.launch_cells(&cells);
        }
    }
}

#[cfg(test)]
impl Controller {
    /// Act as the engine: the tracks play `source` at `position` of the transport.
    pub(crate) fn report_source_for_tests(&mut self, source: Source, playing: bool, position: f64) {
        let block = BlockStatus {
            source,
            playing,
            position,
            song_position: self.settings.position,
            ..BlockStatus::default()
        };
        self.settings.playing = playing;
        self.follow_source(&block);
    }

    /// Act as the engine: a track reports its lane state.
    pub(crate) fn report_lane_for_tests(&mut self, track: TrackId, lane: LaneStatus) {
        self.follow_cells(track, &lane);
        self.session.insert(track, lane);
    }

    /// Act as the engine: the line `playing` plays, in order with `order`.
    pub(crate) fn report_line_for_tests(
        &mut self,
        playing: Option<usize>,
        order: Option<sounder_engine::OrderStatus>,
    ) {
        self.scenes.status = sounder_engine::SceneStatus {
            playing,
            order,
            ..sounder_engine::SceneStatus::default()
        };
        self.follow_line(playing);
    }

    /// Act as the engine: a track recorded `events` into a slot and ended the recording.
    pub(crate) fn report_recording_for_tests(
        &mut self,
        track: TrackId,
        events: Vec<sounder_engine::RecordedEvent>,
        finished: sounder_engine::FinishedRecording,
    ) {
        for event in events {
            self.add_recorded(track, event);
        }
        self.finish_recording(track, finished);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_engine::{ChannelParam, ChannelTarget, InstrumentKind};
    use sounder_model::{AutomationTarget, MidiClip, Note, SlotClip, SlotModel};

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack};

    const BAR: f64 = 3_840.0;

    fn slot(looped: bool) -> SlotModel {
        let clip = MidiClip::new(vec![Note::new(0.0, 960.0, 60, 100)], BAR, looped);
        SlotModel::new("clip", None, SlotClip::Midi(Arc::new(clip)))
    }

    /// Two MIDI tracks and three lines. Line 1 has a clip on each track, line 2
    /// one that does not loop on the first track, line 3 is empty.
    fn setup() -> (Controller, [TrackId; 2]) {
        let mut c = crate::controller::offline_controller();
        let synth = InstrumentChoice::Builtin(InstrumentKind::Synth);
        let tracks = [(); 2].map(|()| c.add_track(NewTrack::Midi(Some(synth.clone())), None));
        let [a, b] = tracks.map(Result::unwrap);
        for _ in 0..3 {
            c.add_scene("");
        }
        c.project.set_slot(a, 0, Some(slot(true))).unwrap();
        c.project.set_slot(b, 0, Some(slot(true))).unwrap();
        c.project.set_slot(a, 1, Some(slot(false))).unwrap();
        c.sent.clear();
        (c, [a, b])
    }

    fn plays(scene: Option<usize>, queued: Option<Queued>) -> LaneStatus {
        LaneStatus {
            playing: scene,
            queued,
            ..LaneStatus::default()
        }
    }

    fn sent(c: &mut Controller) -> Vec<String> {
        std::mem::take(&mut c.sent)
    }

    fn texts(c: &mut Controller) -> Vec<String> {
        c.take_notices().into_iter().map(|n| n.text).collect()
    }

    #[test]
    fn the_grid_starts_the_selected_line_then_the_cells_that_played_last() {
        let (mut c, [a, b]) = setup();
        c.play_grid();
        assert_eq!(sent(&mut c), ["LaunchScene(0, 127)"]);

        // The line plays. Track B stops alone, then the transport stops.
        c.report_lane_for_tests(a, plays(Some(0), None));
        c.report_lane_for_tests(b, plays(Some(0), None));
        c.follow_line(Some(0));
        c.report_source_for_tests(Source::Grid, true, 0.0);
        assert_eq!(c.last_cells(), [(a, 0), (b, 0)]);
        c.report_lane_for_tests(b, plays(None, None));
        c.report_source_for_tests(Source::Grid, true, 960.0);
        assert_eq!(c.last_cells(), [(a, 0)]);
        c.report_lane_for_tests(b, plays(Some(0), None));
        // A stop of the transport stops all lanes: the set stays.
        c.report_lane_for_tests(a, plays(None, None));
        c.report_lane_for_tests(b, plays(None, None));
        c.report_source_for_tests(Source::Grid, false, 0.0);
        c.select_scene(1);
        sent(&mut c);
        c.play_last_source();
        assert_eq!(sent(&mut c), ["LaunchScene(0, 127)"], "the full line");
        assert_eq!(c.selected_scene(), 0, "a launch selects its line");

        // Other cells: they start together.
        c.report_lane_for_tests(a, plays(Some(1), None));
        c.report_lane_for_tests(b, plays(Some(0), None));
        c.report_lane_for_tests(a, plays(None, None));
        c.report_source_for_tests(Source::Grid, true, BAR);
        assert_eq!(c.last_cells(), [(a, 1), (b, 0)], "the end of a one-shot");
        c.report_lane_for_tests(b, plays(None, None));
        c.report_source_for_tests(Source::Grid, false, BAR);
        c.play_grid();
        let cells = [
            format!("PrepareSlot({a:?}, 1)"),
            format!("PrepareSlot({b:?}, 0)"),
            "StartGrid".into(),
        ];
        assert_eq!(sent(&mut c), cells);
    }

    #[test]
    fn deleted_and_moved_cells_follow_the_project() {
        let (mut c, [a, b]) = setup();
        c.report_lane_for_tests(a, plays(Some(0), None));
        c.report_lane_for_tests(b, plays(Some(0), None));
        c.report_source_for_tests(Source::Grid, true, 0.0);
        c.report_lane_for_tests(a, plays(None, None));
        c.report_lane_for_tests(b, plays(None, None));
        c.report_source_for_tests(Source::Grid, false, 0.0);
        c.insert_scene(0).unwrap();
        assert_eq!(c.last_cells(), [(a, 1), (b, 1)], "the row moved");
        c.clear_slot(a, 1).unwrap();
        assert_eq!(c.last_cells(), [(b, 1)]);
        c.remove_scene(1).unwrap();
        assert_eq!(c.last_cells(), []);
        // No cell is left: the selected line plays.
        c.select_scene(1);
        sent(&mut c);
        c.play_grid();
        assert_eq!(sent(&mut c), ["LaunchScene(1, 127)"]);
    }

    /// F8: no silent play.
    #[test]
    fn an_empty_grid_plays_the_arrangement_and_an_empty_line_gives_a_message() {
        let (mut c, [a, _]) = setup();
        texts(&mut c);
        c.select_scene(2);
        c.play_grid();
        assert_eq!(
            texts(&mut c),
            ["Line 3 has no clips. Click + in a cell."],
            "an empty line in a grid with clips"
        );
        c.launch_scene(2).unwrap();
        assert_eq!(texts(&mut c).len(), 1);
        assert_eq!(sent(&mut c), Vec::<String>::new());

        let mut c = crate::controller::offline_controller();
        c.play_grid();
        assert!(texts(&mut c)[0].starts_with("The Session grid has no lines."));
        c.add_track(NewTrack::Midi(None), None).unwrap();
        c.add_scene("");
        c.sent.clear();
        c.play_grid();
        assert_eq!(texts(&mut c), ["Line 1 has no clips. Click + in a cell."]);
        c.insert_timeline_midi_clip(a, 0.0, BAR).unwrap();
        c.sent.clear();
        c.play_grid();
        assert_eq!(sent(&mut c), ["Play"]);
        let text = "The Session grid has no clips. The arrangement plays.";
        assert_eq!(texts(&mut c), [text]);
    }

    /// F4, F5: the song keeps its position, tempo and time signature.
    #[test]
    fn the_song_keeps_its_values_while_the_grid_plays() {
        let (mut c, _) = setup();
        c.locate(BAR);
        let three = TimeSignature::new(3, 4).unwrap();
        c.follow_play_values(90.0, three);
        c.report_source_for_tests(Source::Grid, true, 5.0 * BAR);
        assert!(c.is_grid_playing());
        assert_eq!((c.play_tempo(), c.play_signature()), (90.0, three));
        assert_eq!(c.play_position(), 5.0 * BAR);
        assert_eq!((c.settings().tempo, c.settings().position), (120.0, BAR));
        assert_eq!(c.tempo_at_position(), 90.0);
        c.nudge(1);
        assert!(sent(&mut c).last().unwrap().starts_with("NudgeTempo(9"));
        // The user sets the tempo of both.
        c.set_tempo(100.0);
        assert_eq!((c.play_tempo(), c.settings().tempo), (100.0, 100.0));
        c.report_source_for_tests(Source::Arrangement, true, BAR);
        assert_eq!(c.play_signature(), TimeSignature::default());
        assert_eq!(c.play_position(), BAR);
    }

    /// F10: a move of a knob writes nothing into the song while the grid
    /// plays, and it turns no lane off. A clip envelope still gets it.
    #[test]
    fn the_grid_writes_no_automation_into_the_song() {
        let (mut c, [a, b]) = setup();
        let volume = |id| (ChannelTarget::Track(id), ChannelParam::Volume(0.5));
        let owner = sounder_model::AutomationOwner::Track(b);
        c.add_automation_point(owner, AutomationTarget::Volume, 0.0, 0.8)
            .unwrap();
        c.report_lane_for_tests(a, plays(Some(0), None));
        c.report_source_for_tests(Source::Grid, true, 960.0);
        assert_eq!(c.automated_value(owner, AutomationTarget::Volume), None);
        for write in [false, true] {
            c.set_automation_write(write);
            for (target, param) in [volume(a), volume(b)] {
                c.set_channel(target, param).unwrap();
            }
            let master = ChannelTarget::Master;
            c.set_channel(master, ChannelParam::Volume(0.7)).unwrap();
        }
        let track = c.project().track(b).unwrap();
        assert_eq!(track.automation[0].envelope.points().len(), 1);
        assert!(!track.automation[0].overridden);
        assert!(c.project().track(a).unwrap().automation.is_empty());
        assert!(c.project().song().master_automation.is_empty());
        let envelopes = &c.project().slot(a, 0).unwrap().envelopes;
        assert_eq!(envelopes[0].envelope.points()[0].tick, 960.0);
    }

    /// F7: the recording tells the engine its start and its end, and it
    /// begins at the position of the transport.
    #[test]
    fn a_recording_of_the_grid_starts_at_the_play_position() {
        let (mut c, [a, _]) = setup();
        c.follow_play_values(90.0, TimeSignature::default());
        c.report_lane_for_tests(a, plays(Some(0), None));
        c.report_source_for_tests(Source::Grid, true, 2.0 * BAR);
        texts(&mut c);
        c.start_capture();
        assert!(sent(&mut c).contains(&"SetArrangementRecord(true)".into()));
        assert!(texts(&mut c).iter().any(|t| t.contains("90 BPM")));
        // The engine: the song position is the transport position now.
        c.settings.position = 3.0 * BAR;
        c.end_arrangement_recording();
        assert!(sent(&mut c).contains(&"SetArrangementRecord(false)".into()));
        let clip = &c.project().track(a).unwrap().clips[0];
        assert_eq!((clip.start(), clip.end(120.0)), (2.0 * BAR, 3.0 * BAR));
    }

    #[test]
    fn another_project_starts_in_the_arrangement() {
        let (mut c, [a, _]) = setup();
        c.report_lane_for_tests(a, plays(Some(0), None));
        c.report_source_for_tests(Source::Grid, true, 0.0);
        c.clear_play_source();
        assert_eq!(sent(&mut c).last().unwrap(), "BackToArrangement");
        assert_eq!(c.source(), Source::Arrangement);
        assert_eq!(c.last_cells(), []);
    }
}
