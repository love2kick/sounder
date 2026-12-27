//! What plays: the arrangement or the grid of the Session view, and the cells
//! that the grid played last.
//!
//! The engine has one [`Source`] for all tracks. `settings` of the controller
//! keeps the values of the song: the song position, the tempo and the time
//! signature. While the grid plays, the transport has its own position, and a line can
//! have its own tempo: [`Controller::play_position`],
//! [`Controller::play_tempo`] and [`Controller::play_signature`] give them.

use std::collections::{BTreeMap, VecDeque};

use sounder_core::time::{TICKS_PER_QUARTER, TempoState, TimeSignature};
use sounder_engine::{BlockStatus, Command, LaneStatus, Queued, Source, TrackId};

use super::{Controller, NoticeKind};

/// The longest time in nanoseconds that [`Controller::heard`] counts on after
/// the last block: with a stopped audio thread the position stands still.
const MAX_AHEAD: u64 = 250_000_000;

/// The place in the music that the user hears now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heard {
    /// The position in ticks. It is negative during a count-in.
    pub ticks: f64,
    /// The ticks in each second.
    pub speed: f64,
    /// The time signature and the start of its bars.
    pub state: TempoState,
    /// The loop of the arrangement in ticks, if it is on.
    pub loop_range: Option<(f64, f64)>,
}

/// Give the position in ticks that is audible at `now` (nanoseconds on the
/// engine clock) and the ticks in each second. The first frame of a block is
/// audible `latency` nanoseconds after the block time.
///
/// During a count-in the position goes up to 0 in beats of `beat` ticks.
/// Gives `None` if no block is audible yet, or a block without play or count-in.
fn audible(
    timings: &VecDeque<BlockStatus>,
    latency: u64,
    rate: u32,
    beat: f64,
    now: u64,
) -> Option<(f64, f64)> {
    let index = timings.iter().rposition(|b| b.time + latency <= now)?;
    let block = &timings[index];
    let speed = f64::from(rate) / block.samples_per_tick;
    let since = |time: u64| (now - latency).saturating_sub(time) as f64 / 1e9;
    if block.playing {
        let ahead = since(block.time).min(MAX_AHEAD as f64 / 1e9);
        return Some((block.start_position + ahead * speed, speed));
    }
    if block.count_in == 0 {
        return None;
    }
    // The beat started with the first block of the same count.
    let same = |b: &&BlockStatus| !b.playing && b.count_in == block.count_in;
    let first = timings.range(..=index).rev().take_while(same).last()?;
    let in_beat = (since(first.time) * speed).min(beat * 0.999);
    Some((in_beat - f64::from(block.count_in) * beat, speed))
}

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

    /// Give the place in the music that the user hears now, with the latency of
    /// the audio output, or `None` while nothing plays. A count-in counts too.
    pub fn heard(&self) -> Option<Heard> {
        let counts = self.record.count_in_beats > 0;
        if !self.settings.playing && !counts {
            return None;
        }
        let beat = f64::from(self.play_signature().ticks_per_beat());
        let (ticks, speed) = match (&self.audio, self.sample_rate()) {
            (Some(audio), Some(rate)) => audible(
                &self.timeline.timings,
                audio.output.latency_nanos(),
                rate,
                beat,
                self.midi.clock().now(),
            )?,
            _ if counts => return None,
            _ => {
                let speed = self.play_tempo() * f64::from(TICKS_PER_QUARTER) / 60.0;
                (self.play_position(), speed)
            }
        };
        let grid = self.is_grid_playing();
        let state = if grid || ticks < 0.0 {
            TempoState::start(self.play_tempo(), self.play_signature())
        } else {
            self.tempo_timeline_48k().state_at(ticks)
        };
        let range = self.settings.loop_range;
        let loops = self.settings.loop_enabled && !grid;
        Some(Heard {
            ticks,
            speed,
            state,
            loop_range: loops.then(|| (range.start(), range.end())),
        })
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
            let loops =
                (self.project.slot(track, scene)).is_none_or(sounder_model::SlotModel::plays_on);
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

    /// Act as the engine: the arrangement plays, and the play head is at `position`.
    pub(crate) fn report_position_for_tests(&mut self, position: f64) {
        self.settings.position = position;
        self.report_source_for_tests(Source::Arrangement, true, position);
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
mod tests;
