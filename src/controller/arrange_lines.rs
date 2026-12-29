//! The way of the grid into the arrangement and back (phase 141).
//!
//! One function ([`Controller::copy_to_arrangement`]) copies a cell, a block of
//! cells, a line or all lines onto the timeline. The window, the console and
//! MCP call it. The timeline then sounds like the grid: the clips come from
//! [`sounder_model::SlotModel::timeline_clips`], a line brings its tempo, its time signature
//! and a locator with its name, and automation in the range gets the values of
//! the knobs, because the grid plays them. All else on the timeline stays.
//!
//! [`Controller::section_to_line`] is the way back: a section of the song
//! becomes a line of the grid.

use std::path::PathBuf;
use std::sync::Arc;

use sounder_core::time::{TempoTimeline, TimeSignature};
use sounder_engine::{ChannelTarget, Command, OrderStatus, TrackId};
use sounder_model::automation::lane_or_insert;
use sounder_model::{
    AudioTimelineClip, AutomationLane, AutomationOwner, AutomationPoint, AutomationTarget, ClipId,
    ClipModel, ClipParams, ClipRepeat, ClipSource, Locator, MAX_BARS, MAX_LINE_BARS,
    MAX_LINE_REPEATS, Project, Quantization, SceneModel, SlotClip, SlotModel, TimelineClip,
    TimelineContent, free_name,
};

use super::Controller;
use super::sections::holds;
use crate::audio_edit;

/// The part of the grid that goes into the arrangement.
#[derive(Debug, Clone, PartialEq)]
pub enum GridPart {
    /// Cells (track, scene index). One cell gives one pass of its clip. More
    /// cells fill the length of their line, one line after the other.
    Cells(Vec<(TrackId, usize)>),
    /// One cell with this number of passes.
    CellTimes((TrackId, usize), u32),
    /// One cell onto the timeline of another track of the same kind.
    CellOnTrack((TrackId, usize), TrackId),
    /// Full lines one after the other, each with its repeats.
    Lines(Vec<usize>),
    /// All lines from the top to the bottom.
    AllLines,
}

/// The place in the arrangement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArrangePlace {
    /// At the song position. A line starts on the nearest bar line.
    PlayHead,
    /// On the bar line at or after the end of the song.
    End,
    /// At this tick. A line starts on the nearest bar line.
    At(f64),
    /// At the start of this bar of the song (1 is the first bar).
    Bar(u64),
    /// From bar 1, in place of the full arrangement. A copy of the project goes
    /// into the autosave folder before the change.
    Replace,
    /// As `Replace`, without the copy: only after a person knows that the copy
    /// cannot be written ([`ArrangeError::NoCopy`]).
    ReplaceNoCopy,
}

impl ArrangePlace {
    /// Tell if the full arrangement goes away.
    fn replaces(self) -> bool {
        matches!(self, Self::Replace | Self::ReplaceNoCopy)
    }
}

/// The reason why nothing went into the arrangement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArrangeError {
    /// The copy of the project before a "Replace" cannot be written. Ask the
    /// person, then use [`ArrangePlace::ReplaceNoCopy`].
    NoCopy(String),
    /// All other reasons.
    Other(String),
}

impl From<String> for ArrangeError {
    fn from(text: String) -> Self {
        Self::Other(text)
    }
}

impl From<ArrangeError> for String {
    fn from(error: ArrangeError) -> Self {
        match error {
            ArrangeError::NoCopy(text) => format!(
                "The arrangement did not change: Sounder cannot keep a copy of the project. {text}."
            ),
            ArrangeError::Other(text) => text,
        }
    }
}

/// The result of a copy into the arrangement.
#[derive(Debug, Clone, PartialEq)]
pub struct Arranged {
    /// The new clips: the track, the clip, its start and its end in ticks.
    pub clips: Vec<(TrackId, ClipId, f64, f64)>,
    /// The start of the range in ticks.
    pub start: f64,
    /// The end of the range in ticks.
    pub end: f64,
    /// The number of lines.
    pub lines: usize,
    /// What was made, for people.
    pub text: String,
    /// The copy of the project from before a "Replace" of an arrangement.
    pub copy: Option<PathBuf>,
}

/// The result of [`Controller::section_to_line`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLine {
    /// The scene index of the new line.
    pub scene: usize,
    /// What was made, for people.
    pub text: String,
}

/// A line on its way into the arrangement.
struct Row {
    scene: usize,
    place: sounder_model::LinePlace,
    signature: TimeSignature,
    /// The slots and the tracks that get them.
    slots: Vec<(TrackId, SlotModel)>,
}

impl Controller {
    // --- The lines in order ---

    /// Play the lines one after the other from the line `scene` on, or go on in
    /// order from the line that plays (`None`; from the first line, if none
    /// plays). See [`Command::PlayLines`].
    ///
    /// # Errors
    ///
    /// Gives a message if no line from there on has a clip or a length.
    pub fn play_lines(&mut self, scene: Option<usize>) -> Result<(), String> {
        let line_plays = self.is_grid_playing() && self.scene_status().playing.is_some();
        let scene = scene.or((!line_plays).then_some(0));
        if let Some(from) = scene {
            let count = self.project.scenes().len();
            let first = (from..count)
                .find(|&s| self.project.line_plays(s))
                .ok_or("The lines have no clips. Click + in a cell.")?;
            self.select_scene(first);
        }
        self.note_play_owner();
        self.expect_play();
        self.send(Command::PlayLines(scene));
        Ok(())
    }

    /// End the order: the line that plays goes on in a loop.
    pub fn leave_line_order(&mut self) {
        self.send(Command::LeaveOrder);
    }

    /// The state of the order of the lines, or `None` if they do not play in order.
    pub fn line_order(&self) -> Option<OrderStatus> {
        self.scene_status().order
    }

    /// Set how many times a line plays in the song (see [`SceneModel::repeat_count`]).
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist or the number is out of range.
    pub fn set_scene_repeats(&mut self, scene: usize, repeats: u32) -> Result<(), String> {
        if !(1..=MAX_LINE_REPEATS).contains(&repeats) {
            return Err(format!("A line can play 1 to {MAX_LINE_REPEATS} times."));
        }
        self.change_scene(scene, "Line repeats", |s| s.repeats = repeats)
    }

    // --- Into the arrangement ---

    /// Tell what [`ArrangePlace::Replace`] removes, for example "12 clips and 3
    /// sections". Gives `None` for an empty arrangement.
    pub fn arrangement_content(&self) -> Option<String> {
        let project = &self.project;
        let song = project.song();
        let clips: usize = (project.tracks().iter())
            .map(|t| t.clips.len() + t.takes.iter().map(|l| l.clips.len()).sum::<usize>())
            .sum();
        let lanes = song_lanes(project).filter(|l| !l.envelope.is_empty());
        let parts: Vec<String> = [
            (clips, "clip"),
            (lanes.count(), "automation lane"),
            (song.locators.len(), "locator"),
            (song.tempo.len(), "tempo change"),
            (song.signatures.len(), "time signature change"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, name)| plural(count, name))
        .collect();
        (!parts.is_empty()).then(|| list(&parts))
    }

    /// The end of the song in ticks: the bar line at or after the last clip.
    pub fn song_end(&self) -> f64 {
        let map = self.tempo_timeline_48k();
        let clips = self.project.tracks().iter().flat_map(|t| &t.clips);
        let end = clips.map(|c| c.end_on(&map)).fold(0.0, f64::max) - 1.0;
        if end <= 0.0 {
            return 0.0;
        }
        let state = map.state_at(end);
        let bar = f64::from(state.signature.ticks_per_bar());
        state.bar_origin + ((end - state.bar_origin) / bar).ceil() * bar
    }

    /// The number of the bar of the song (from 1) that holds `tick`.
    pub fn tick_bar(&self, tick: f64) -> u64 {
        self.tempo_timeline_48k().position(tick).bar
    }

    /// Copy a part of the grid into the arrangement in one undo step. The
    /// timeline then sounds like the grid (see the module text). The clips
    /// replace the timeline clips in their range.
    ///
    /// # Errors
    ///
    /// Gives a message if the part has no clip, a clip does not fit its track, a
    /// track is frozen, the song gets too long, or the copy before a "Replace"
    /// cannot be written. Then nothing changes.
    pub fn copy_to_arrangement(
        &mut self,
        part: &GridPart,
        place: ArrangePlace,
    ) -> Result<Arranged, ArrangeError> {
        let lines = matches!(part, GridPart::Lines(_) | GridPart::AllLines);
        let map = self.tempo_timeline_48k();
        let start = match place {
            ArrangePlace::Replace | ArrangePlace::ReplaceNoCopy => 0.0,
            ArrangePlace::End => self.song_end(),
            ArrangePlace::PlayHead => self.settings.position,
            ArrangePlace::At(tick) => tick,
            ArrangePlace::Bar(bar) => map.bar_tick(bar),
        }
        .max(0.0);
        let start = match place {
            _ if !lines => start,
            ArrangePlace::PlayHead | ArrangePlace::At(_) => Quantization::Bar.snap(&map, start),
            _ => start,
        };
        let rows = self.grid_rows(part, start, map.tempo_at(start))?;
        let end = rows.last().map_or(start, |row| row.place.end());
        if end > MAX_BARS as f64 * f64::from(self.settings.time_signature.ticks_per_bar()) {
            return Err(format!("The song would be longer than {MAX_BARS} bars.").into());
        }
        let replace = place.replaces();
        let tracks = rows.iter().flat_map(|row| &row.slots).map(|s| s.0);
        let tracks: Vec<TrackId> = if replace || lines {
            self.project.tracks().iter().map(|t| t.id).collect()
        } else {
            tracks.collect()
        };
        if let Some(&id) = tracks.iter().find(|&&id| self.is_frozen(id)) {
            return Err(format!("Track {id} is frozen. Unfreeze it first.").into());
        }

        let mut project = self.project.clone();
        if replace {
            clear_arrangement(&mut project);
        }
        let song = (self.settings.tempo, self.settings.time_signature);
        let mut flat = 0;
        let mut long_fades = 0;
        let mut clips = Vec::new();
        let goes_on = song_goes_on(&project, end, &map);
        let count = rows.len();
        for (index, row) in rows.iter().enumerate() {
            let range = (row.place.start, row.place.end());
            // The ranges are ticks: a map before the new tempo cuts at the same places.
            let map = project.song().timeline(48_000.0, song.0, song.1);
            let cleared: Vec<(TrackId, f64, f64)> = if lines {
                tracks.iter().map(|&t| (t, range.0, range.1)).collect()
            } else {
                Vec::new()
            };
            for (track, from, to) in cleared {
                project.clear_range(track, from, to, &map);
            }
            if lines {
                flat += self.flatten(&mut project, None, range);
                let after = goes_on || index + 1 < count;
                let time = (row.place.tempo, row.signature);
                project.song_mut().set_range(range, time, song, after);
                let name = self.project.scenes()[row.scene].name.clone();
                project.song_mut().locators.push(Locator {
                    tick: range.0,
                    name,
                });
                project.song_mut().sort();
            }
            for (track, slot) in &row.slots {
                long_fades += usize::from(loses_fade(slot));
                let Some(model) = project.track(*track).cloned() else {
                    continue;
                };
                let hold = |target| holds(Some(&model), &model.devices, target);
                for mut clip in slot.timeline_clips(&row.place, &hold) {
                    let span = (clip.start(), clip.end(row.place.tempo));
                    if !lines {
                        project.clear_range(*track, span.0, span.1, &map);
                        flat += self.flatten(&mut project, Some(*track), span);
                    }
                    clip.id = project.new_clip_id();
                    clips.push((*track, clip.id, span.0, span.1));
                    project.insert_clip(*track, clip);
                }
            }
        }

        let label = match (replace, lines) {
            (true, _) => "Make the song from the lines",
            (_, true) => "Copy lines to the arrangement",
            _ => "Copy to the arrangement",
        };
        // The last step before the change: a copy that nobody needs is not written.
        let copy = if place == ArrangePlace::Replace && self.arrangement_content().is_some() {
            self.archive_before_replace()
                .map_err(ArrangeError::NoCopy)?
        } else {
            None
        };
        self.checkpoint(label, None);
        self.project = project;
        self.tempo_map_changed();
        let mut text = self.arranged_text(&rows, lines, clips.len(), (start, end));
        if flat > 0 {
            text += &format!(
                " {} got the knob values there, as in the grid.",
                plural(flat, "automation lane")
            );
        }
        if long_fades > 0 {
            text += &format!(
                " The long fade out of {} does not go along: a loop never plays it.",
                plural(long_fades, "loop")
            );
        }
        if !lines && rows.iter().any(|row| self.has_own_time(row.scene)) {
            text += " The tempo and the time signature of a line go along only with the full line.";
        }
        Ok(Arranged {
            clips,
            start,
            end,
            lines: if lines { count } else { 0 },
            text,
            copy,
        })
    }

    /// Tell if a line sets a tempo or a time signature that is not that of the song.
    fn has_own_time(&self, scene: usize) -> bool {
        let song = (self.settings.tempo, self.settings.time_signature);
        self.project.line_time(scene, song.0, song.1) != song
    }

    /// Give the lines of `part` with their places from `start` on. `tempo` is
    /// the tempo of the song there: a cell without its line plays with it.
    fn grid_rows(&self, part: &GridPart, start: f64, tempo: f64) -> Result<Vec<Row>, String> {
        let (song_tempo, signature) = (self.settings.tempo, self.settings.time_signature);
        let slot = |track: TrackId, scene: usize| self.project.slot(track, scene).cloned();
        let mut cells: Option<&[(TrackId, usize)]> = None;
        let scenes: Vec<usize> = match part {
            GridPart::AllLines => (0..self.project.scenes().len()).collect(),
            GridPart::Lines(lines) => lines.clone(),
            GridPart::Cells(list) => {
                cells = Some(list);
                let mut scenes: Vec<usize> = list.iter().map(|c| c.1).collect();
                scenes.sort_unstable();
                scenes.dedup();
                scenes
            }
            GridPart::CellTimes(cell, _) | GridPart::CellOnTrack(cell, _) => {
                cells = Some(std::slice::from_ref(cell));
                vec![cell.1]
            }
        };
        let mut rows = Vec::new();
        let mut at = start;
        for scene in scenes {
            if cells.is_none() && !self.project.line_plays(scene) {
                continue;
            }
            let mut slots: Vec<(TrackId, SlotModel)> = (self.project.tracks().iter())
                .map(|t| t.id)
                .filter(|&id| cells.is_none_or(|cells| cells.contains(&(id, scene))))
                .filter_map(|id| Some((id, slot(id, scene)?)))
                .collect();
            let mut place = self.project.line_place(scene, at, song_tempo, signature);
            if cells.is_some() {
                if slots.is_empty() {
                    continue;
                }
                place.tempo = tempo;
                place.repeats = match part {
                    GridPart::CellTimes(_, times) => (*times).max(1),
                    _ => 1,
                };
            }
            if let GridPart::CellOnTrack(_, track) = part {
                slots = vec![(*track, self.fitted_slot(slots.swap_remove(0).1, *track)?)];
            }
            if let (Some([_]), [(_, only)]) = (cells, &slots[..]) {
                place.length = match only.repeat_plan(tempo, &place.grid) {
                    Some(plan) => {
                        let fills = only.repeat() == ClipRepeat::Fill;
                        plan.step() * f64::from(if fills { 1 } else { plan.passes() })
                    }
                    None => only.clip.length_ticks(tempo),
                };
            }
            at = place.end();
            rows.push(Row {
                scene,
                place,
                signature: self.project.line_time(scene, song_tempo, signature).1,
                slots,
            });
        }
        if rows.is_empty() {
            return Err(match part {
                GridPart::Cells(_) | GridPart::CellTimes(..) | GridPart::CellOnTrack(..) => {
                    "The slot is empty. Select a slot with a clip.".into()
                }
                _ => "The lines have no clips. Click + in a cell.".into(),
            });
        }
        Ok(rows)
    }

    /// Give the automation in `range` the values of the knobs: on `track`, or on
    /// all channels (`None`). The curves outside the range do not change. Give
    /// the number of changed lanes.
    fn flatten(&self, project: &mut Project, track: Option<TrackId>, range: (f64, f64)) -> usize {
        let owners: Vec<AutomationOwner> = match track {
            Some(track) => vec![AutomationOwner::Track(track)],
            None => (project.tracks().iter())
                .map(|t| AutomationOwner::Track(t.id))
                .chain((project.returns().iter()).map(|r| AutomationOwner::Return(r.id)))
                .chain([AutomationOwner::Master])
                .collect(),
        };
        let mut changed = 0;
        for owner in owners {
            let channel = owner.channel();
            let targets: Vec<(AutomationTarget, f32, bool)> = project
                .lanes(owner)
                .unwrap_or_default()
                .iter()
                .filter(|lane| !lane.envelope.is_empty())
                .filter_map(|lane| {
                    let hold = self.target_info(channel, lane.target)?.scale.holds();
                    Some((lane.target, self.target_value(channel, lane.target)?, hold))
                })
                .collect();
            let Some(lanes) = project.lanes_mut(owner) else {
                continue;
            };
            for (target, value, hold) in targets {
                let Some(lane) = lanes.iter_mut().find(|lane| lane.target == target) else {
                    continue;
                };
                let same = |tick: f64| lane.envelope.value_at(tick, hold) == Some(value);
                let points = lane.envelope.points();
                let inside = |p: &&AutomationPoint| p.tick >= range.0 && p.tick < range.1;
                if same(range.0)
                    && same(range.1 - 1.0)
                    && points.iter().filter(inside).all(|p| p.value == value)
                {
                    continue;
                }
                let flat = [AutomationPoint::new(range.0, value)];
                lane.envelope.replace_range(range, &flat, value, hold);
                changed += 1;
            }
        }
        changed
    }

    /// Tell what a copy into the arrangement made.
    fn arranged_text(
        &self,
        rows: &[Row],
        lines: bool,
        clips: usize,
        (start, end): (f64, f64),
    ) -> String {
        let map = self.tempo_timeline_48k();
        let bar = |tick: f64| map.position(tick).bar;
        let (first, last) = (bar(start), bar((end - 1.0).max(start)));
        let place = if first == last {
            format!("bar {first}")
        } else {
            format!("bars {first} to {last}")
        };
        let clips = plural(clips, "clip");
        match rows {
            [row] if lines => {
                let name = &self.project.scenes()[row.scene].name;
                format!("Line \"{name}\" is in the arrangement: {clips} in {place}.")
            }
            _ if lines => format!(
                "{} are in the arrangement: {clips} in {place}.",
                plural(rows.len(), "line")
            ),
            _ => format!("{clips} copied to the arrangement, {place}."),
        }
    }

    // --- Back into the grid ---

    /// Make a line of the grid from the section `index` of the song (see
    /// [`Controller::sections`]) in one undo step. The line is the last one. It
    /// gets the name, the length, the tempo and the time signature of the
    /// section, and one clip for each track. The arrangement does not change.
    ///
    /// The MIDI clips of a track become one clip. An audio clip that starts with
    /// the section keeps its source; other audio becomes one new file. The
    /// automation of a track becomes the envelopes of its clip.
    ///
    /// # Errors
    ///
    /// Gives a message if the section does not exist, has no clip or is too
    /// long, or a file cannot be written. Then nothing changes.
    pub fn section_to_line(&mut self, index: usize) -> Result<NewLine, String> {
        let section = (self.sections().get(index).cloned())
            .ok_or_else(|| format!("Section {} is gone. Select another section.", index + 1))?;
        let map = self.tempo_timeline_48k();
        let state = map.state_at(section.start);
        let bar = f64::from(state.signature.ticks_per_bar());
        let bars = ((section.end - section.start - 1.0) / bar).ceil().max(1.0) as u32;
        if bars > MAX_LINE_BARS {
            return Err(format!(
                "The section has {bars} bars. Divide it: a line has at most {MAX_LINE_BARS}."
            ));
        }
        let end = section.start + f64::from(bars) * bar;
        let range = (section.start, end.min(section.end.max(section.start + bar)));
        let mut notes = Vec::new();
        let mut slots = Vec::new();
        let mut lost_lanes = 0;
        for track in self.project.tracks().iter().filter(|t| !t.routing.group) {
            let clips: Vec<TimelineClip> = (track.clips.iter())
                .filter(|c| c.start() < range.1 - 1.0 && c.end_on(&map) > range.0 + 1.0)
                .filter_map(|c| c.part(range.0, range.1, &map))
                .collect();
            let Some(first) = clips.first() else {
                lost_lanes += self.moving_lanes(track.id, range).len();
                continue;
            };
            let mut envelopes = self.section_envelopes(track.id, &clips, range);
            let span = (range.0, end);
            let one = whole_loop(&clips, span, &map, &mut envelopes);
            let (content, file) = match one {
                Some(content) => (content, first.file.clone()),
                None if track.is_midi() => (section_midi(&clips, span, state.tempo), None),
                None => {
                    notes.push(format!("The audio of track {} is a new file.", track.id));
                    self.section_audio(&clips, span, state.tempo)?
                }
            };
            let mut slot = SlotModel::new(first.name.clone(), file, content);
            slot.color = first.color;
            slot.envelopes = envelopes;
            if slot.repeat() == ClipRepeat::Once {
                // The line sounds like the section in each of its passes.
                slot.set_repeat(ClipRepeat::Times(1));
            }
            slots.push((track.id, slot));
        }
        if slots.is_empty() {
            return Err(format!(
                "The section {} has no clips. Select another section.",
                section.name
            ));
        }
        let others: usize = [ChannelTarget::Master]
            .into_iter()
            .chain((self.project.returns().iter()).map(|r| ChannelTarget::Return(r.id)))
            .map(|channel| self.moving_lanes(channel, range).len())
            .sum();
        if lost_lanes + others > 0 {
            notes.push(format!(
                "{} of the master, of returns or of tracks without a clip there stay in the \
                 arrangement: a line has none.",
                plural(lost_lanes + others, "automation lane")
            ));
        }
        let changes = map.changes().iter();
        if (changes.filter(|c| c.tick > range.0 && c.tick < range.1)).any(|c| c.state != state) {
            notes.push(
                "A line has one tempo and one time signature: those of the section start.".into(),
            );
        }

        let names = self.project.scenes().iter().map(|s| s.name.as_str());
        let song = (self.settings.tempo, self.settings.time_signature);
        let signature = (state.signature.numerator(), state.signature.denominator());
        let scene = SceneModel {
            tempo: (state.tempo != song.0).then_some(state.tempo),
            signature: (state.signature != song.1).then_some(signature),
            bars: Some(bars),
            ..SceneModel::new(free_name(&section.name, names))
        };
        let row = self.project.scenes().len();
        let mut text = format!(
            "Line {} \"{}\" made from the section: {} in {}.",
            row + 1,
            scene.name,
            plural(slots.len(), "clip"),
            plural(bars as usize, "bar"),
        );
        for note in notes {
            text += " ";
            text += &note;
        }
        self.checkpoint("Section to the Session", None);
        self.project.insert_scene(row, scene);
        for (track, slot) in slots {
            let _ = self.project.set_slot(track, row, Some(slot));
        }
        self.select_scene(row);
        self.rebuild_graph();
        self.refresh_warp();
        Ok(NewLine { scene: row, text })
    }

    /// Give a new file with the audio of `clips` from `start` to `end` ticks.
    fn section_audio(
        &self,
        clips: &[TimelineClip],
        (start, end): (f64, f64),
        tempo: f64,
    ) -> Result<(SlotClip, Option<PathBuf>), String> {
        let rate = self.import_rate();
        let buffer = audio_edit::render_range(clips, start, end, rate, tempo);
        let path = self.edit_file(&format!("{}-line", clips[0].name))?;
        audio_edit::write_wav(&path, &buffer)
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        let frames = buffer.frames() as u64;
        let clip = AudioTimelineClip::new(ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: rate,
            params: ClipParams {
                looped: true,
                ..ClipParams::full(frames, 0.0, rate as f32)
            },
        });
        Ok((SlotClip::Audio(clip), Some(path)))
    }

    /// Give the envelopes of the automation lanes of a channel in `range` (from
    /// tick 0) that are not always at the value of the knob.
    fn moving_lanes(
        &self,
        channel: impl Into<ChannelTarget>,
        range: (f64, f64),
    ) -> Vec<AutomationLane> {
        let channel = channel.into();
        let lanes = self.project.lanes(AutomationOwner::of_channel(channel));
        let mut moving = Vec::new();
        for lane in lanes.unwrap_or_default() {
            let Some(info) = self.target_info(channel, lane.target) else {
                continue;
            };
            let mut lane = lane.clone();
            lane.envelope.arrange(&[range], info.scale.holds());
            let value = self.target_value(channel, lane.target);
            let mut points = lane.envelope.points().iter();
            if points.any(|p| Some(p.value) != value) {
                moving.push(lane);
            }
        }
        moving
    }

    /// Give the envelopes of the clip of a line: the lanes of the track in
    /// `range`, and over them the envelopes of the timeline clips.
    fn section_envelopes(
        &self,
        track: TrackId,
        clips: &[TimelineClip],
        range: (f64, f64),
    ) -> Vec<AutomationLane> {
        let mut lanes = self.moving_lanes(track, range);
        for clip in clips {
            let at = clip.start() - range.0;
            let length = clip.end_on(&self.tempo_timeline_48k()) - clip.start();
            for own in clip.envelopes.iter().filter(|l| !l.envelope.is_empty()) {
                let hold = self
                    .target_info(track, own.target)
                    .is_some_and(|info| info.scale.holds());
                let mut cut = own.envelope.clone();
                cut.arrange(&[(0.0, length)], hold);
                let points: Vec<AutomationPoint> = (cut.points().iter())
                    .map(|p| AutomationPoint {
                        tick: p.tick + at,
                        ..*p
                    })
                    .collect();
                let base = self.target_value(track, own.target).unwrap_or_default();
                let lane = lane_or_insert(&mut lanes, own.target);
                (lane.envelope).replace_range((at, at + length), &points, base, hold);
            }
        }
        lanes
    }
}

/// Give the content of the only clip of a section, if the line can play it as
/// it is from `start` to `end`: it starts with the section, and its loop fits.
/// The envelopes then get the length of the loop.
fn whole_loop(
    clips: &[TimelineClip],
    (start, end): (f64, f64),
    map: &TempoTimeline,
    envelopes: &mut Vec<AutomationLane>,
) -> Option<SlotClip> {
    let [clip] = clips else {
        return None;
    };
    if (clip.start() - start).abs() >= 1.0 {
        return None;
    }
    let content = match &clip.content {
        TimelineContent::Midi(midi) if midi.offset == 0.0 => SlotClip::Midi(Arc::clone(&midi.clip)),
        TimelineContent::Midi(_) => return None,
        TimelineContent::Audio(audio) => {
            let mut audio = AudioTimelineClip {
                stretched: None,
                ..audio.clone()
            };
            audio.clip.params.start = 0.0;
            SlotClip::Audio(audio)
        }
    };
    let tempo = map.tempo_at(start);
    if !content.is_looped() {
        let whole = clip.end_on(map) - start > content.length_ticks(tempo) - 1.0;
        return whole.then_some(content);
    }
    let length = end - start;
    if clip.end_on(map) < end - 1.0 || !content.loops_into(length, tempo) {
        return None;
    }
    // The envelopes of a line repeat with its loop: they must be the same in each pass.
    let pass = content.length_ticks(tempo);
    let passes = (length / pass).round().max(1.0) as usize;
    if passes > 1 && !envelopes.is_empty() {
        let first: Vec<AutomationLane> = (envelopes.iter())
            .map(|lane| {
                let mut lane = lane.clone();
                lane.envelope.arrange(&[(0.0, pass)], false);
                lane
            })
            .collect();
        let repeats = |(one, all): (&AutomationLane, &AutomationLane)| {
            (all.envelope.points().iter()).all(|p| {
                let value = one.envelope.value_at(p.tick % pass, false);
                value.is_some_and(|value| (value - p.value).abs() < 1e-3)
            })
        };
        if !first.iter().zip(envelopes.iter()).all(repeats) {
            return None;
        }
        *envelopes = first;
    }
    Some(content)
}

/// Give one MIDI clip with all notes of the clips of a section.
fn section_midi(clips: &[TimelineClip], (start, end): (f64, f64), tempo: f64) -> SlotClip {
    let mut played = clips.to_vec();
    for clip in &mut played {
        // The groove goes into the notes.
        if let TimelineContent::Midi(midi) = &mut clip.content {
            midi.clip = midi.clip.played();
        }
    }
    let merged = audio_edit::merge_midi(&played, start, end, tempo);
    let mut clip = merged.with_loop(0.0, end - start);
    clip.looped = true;
    SlotClip::Midi(Arc::new(clip))
}

/// Tell if a loop has a longer fade out than the arrangement clip gets.
fn loses_fade(slot: &SlotModel) -> bool {
    slot.clip.audio().is_some_and(|audio| {
        let params = &audio.clip.params;
        params.looped && params.fade_out > ClipParams::default_fade(audio.clip.sample_rate as f32)
    })
}

/// The automation lanes of the timeline: of the tracks, the returns and the master. The
/// envelopes of the clips are not in them.
fn song_lanes(project: &Project) -> impl Iterator<Item = &AutomationLane> {
    let tracks = project.tracks().iter().flat_map(|t| &t.automation);
    let returns = project.returns().iter().flat_map(|r| &r.automation);
    tracks
        .chain(returns)
        .chain(&project.song().master_automation)
}

/// Tell if the song has a clip, a point or a locator after `end` ticks.
fn song_goes_on(project: &Project, end: f64, map: &TempoTimeline) -> bool {
    let song = project.song();
    let clips = project.tracks().iter().flat_map(|t| &t.clips);
    let mut ticks = (song_lanes(project).flat_map(|l| l.envelope.points()))
        .map(|p| p.tick)
        .chain(song.locators.iter().map(|l| l.tick))
        .chain(song.tempo.iter().map(|p| p.tick))
        .chain(song.signatures.iter().map(|c| c.tick))
        .chain(clips.map(|c| c.end_on(map) - 1.0));
    ticks.any(|tick| tick >= end)
}

/// Remove the full arrangement: the clips, the take lanes, the automation, the
/// locators and the tempo map. The Session, the mixer and the devices stay.
pub(super) fn clear_arrangement(project: &mut Project) {
    let tracks: Vec<TrackId> = project.tracks().iter().map(|t| t.id).collect();
    for id in tracks {
        if let Some(track) = project.track_mut(id) {
            track.clips.clear();
            track.takes.clear();
            track.automation.clear();
        }
    }
    let returns: Vec<_> = project.returns().iter().map(|r| r.id).collect();
    for id in returns {
        if let Some(lanes) = project.lanes_mut(AutomationOwner::Return(id)) {
            lanes.clear();
        }
    }
    let song = project.song_mut();
    song.master_automation.clear();
    song.locators.clear();
    song.tempo.clear();
    song.signatures.clear();
}

/// Give a number with its noun: "1 clip", "3 clips".
fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// Give a list for people: "a, b and c".
fn list(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

#[cfg(test)]
mod tests;
