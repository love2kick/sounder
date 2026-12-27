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
            Some(self.write_replace_copy().map_err(ArrangeError::NoCopy)?)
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
mod tests {
    use sounder_core::buffer::AudioBuffer;
    use sounder_core::warp::WarpMode;
    use sounder_engine::{ChannelParam, InstrumentKind, LaunchMode};
    use sounder_model::{ClipLaunch, MidiClip, Note, TempoPoint};

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    const BAR: f64 = 3_840.0;
    const VOLUME: AutomationTarget = AutomationTarget::Volume;

    fn midi_slot(name: &str, pitches: &[u8], bars: f64) -> SlotModel {
        let step = bars * BAR / pitches.len() as f64;
        let notes = pitches
            .iter()
            .enumerate()
            .map(|(i, &pitch)| Note::new(i as f64 * step, step / 2.0, pitch, 100))
            .collect();
        let clip = MidiClip::new(notes, bars * BAR, true);
        SlotModel::new(name, None, SlotClip::Midi(Arc::new(clip)))
    }

    fn audio_slot(bars: f64) -> SlotModel {
        let frames = (bars * 96_000.0) as usize;
        let buffer = AudioBuffer::new(48_000, vec![vec![0.25; frames]; 2]);
        let clip = AudioTimelineClip::new(ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: 48_000,
            params: ClipParams {
                looped: true,
                ..ClipParams::full(frames as u64, 0.0, 48_000.0)
            },
        });
        SlotModel::new(
            "Loop",
            Some("/loops/loop.wav".into()),
            SlotClip::Audio(clip),
        )
    }

    /// Two synth tracks, an audio track and the lines Intro (4 bars), Verse (2
    /// bars, two times, 90 BPM) and an empty line.
    fn setup() -> (Controller, [TrackId; 3]) {
        let mut c = offline_controller();
        let synth = || NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth)));
        let ids = [synth(), synth(), NewTrack::Audio].map(|t| c.add_track(t, None).unwrap());
        for (row, name) in ["Intro", "Verse", "Break"].into_iter().enumerate() {
            assert_eq!(c.insert_named_scene(row, name), Ok(row));
        }
        let mut put = |track, row, slot| c.project.set_slot(track, row, Some(slot)).unwrap();
        put(ids[0], 0, midi_slot("Bass", &[36, 38], 2.0));
        put(ids[2], 0, audio_slot(4.0));
        put(ids[0], 1, midi_slot("Bass 2", &[40, 41, 43], 2.0));
        put(ids[1], 1, midi_slot("Lead", &[60], 1.0));
        c.set_scene_repeats(1, 2).unwrap();
        c.set_scene_tempo(1, Some(90.0)).unwrap();
        (c, ids)
    }

    /// The starts and the ends of the clips of a track in bars, with the names.
    fn clips(c: &Controller, track: TrackId) -> Vec<(String, f64, f64)> {
        let map = c.tempo_timeline_48k();
        let clips = c.project().track(track).unwrap().clips.iter();
        clips
            .map(|clip| {
                let bars = |tick: f64| (tick / BAR * 1_000.0).round() / 1_000.0;
                (
                    clip.name.clone(),
                    bars(clip.start()),
                    bars(clip.end_on(&map)),
                )
            })
            .collect()
    }

    fn locators(c: &Controller) -> Vec<(String, f64)> {
        let locators = c.project().song().locators.iter();
        locators.map(|l| (l.name.clone(), l.tick / BAR)).collect()
    }

    #[test]
    fn all_lines_make_the_song_in_one_undo_step() {
        let (mut c, [bass, lead, audio]) = setup();
        let steps = c.history.len();
        let song = c
            .copy_to_arrangement(&GridPart::AllLines, ArrangePlace::End)
            .unwrap();
        assert_eq!(c.history.len(), steps + 1);
        assert_eq!((song.start, song.end, song.lines), (0.0, 8.0 * BAR, 2));
        assert_eq!(
            song.text,
            "2 lines are in the arrangement: 4 clips in bars 1 to 8."
        );
        let name = str::to_owned;
        assert_eq!(
            clips(&c, bass),
            [(name("Bass"), 0.0, 4.0), (name("Bass 2"), 4.0, 8.0)]
        );
        assert_eq!(clips(&c, lead), [(name("Lead"), 4.0, 8.0)]);
        assert_eq!(clips(&c, audio), [(name("Loop"), 0.0, 4.0)]);
        // The empty line gives nothing. Each other line has a locator and its tempo.
        assert_eq!(locators(&c), [(name("Intro"), 0.0), (name("Verse"), 4.0)]);
        let map = c.tempo_timeline_48k();
        assert_eq!((map.tempo_at(BAR), map.tempo_at(5.0 * BAR)), (120.0, 90.0));
        assert_eq!(song.clips.len(), 4);
        c.undo().unwrap();
        assert!(clips(&c, bass).is_empty() && locators(&c).is_empty());
        assert_eq!(c.arrangement_content(), None);
    }

    #[test]
    fn a_song_goes_to_the_end_or_replaces_the_arrangement() {
        let (mut c, [bass, ..]) = setup();
        c.insert_timeline_midi_clip(bass, BAR, 1.5 * BAR).unwrap();
        c.add_locator(BAR, "Old");
        assert_eq!(c.song_end(), 3.0 * BAR);
        assert_eq!(c.arrangement_content().unwrap(), "1 clip and 1 locator");
        c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::End)
            .unwrap();
        assert_eq!(clips(&c, bass).len(), 3);
        let names: Vec<String> = locators(&c).into_iter().map(|l| l.0).collect();
        assert_eq!(names, ["Old", "Intro", "Verse"]);
        assert_eq!(locators(&c)[1].1, 3.0);
        c.undo().unwrap();
        let folds = [ChannelTarget::Track(bass), ChannelTarget::Master];
        for channel in folds {
            c.set_lanes_folded(channel, true).unwrap();
        }
        c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::Replace)
            .unwrap();
        for channel in folds {
            let owner = AutomationOwner::of_channel(channel);
            assert!(c.project().lanes_folded(owner), "{owner}: the fold stays");
        }
        assert_eq!(clips(&c, bass).len(), 2);
        assert_eq!(locators(&c).len(), 2);
        c.undo().unwrap();
        assert_eq!(clips(&c, bass).len(), 1);
        assert_eq!(locators(&c), [("Old".to_owned(), 1.0)]);
    }

    #[test]
    fn a_line_in_the_middle_keeps_the_song_around_it() {
        let (mut c, [bass, lead, _]) = setup();
        for track in [bass, lead] {
            c.insert_timeline_midi_clip(track, 0.0, 12.0 * BAR).unwrap();
        }
        c.project.song_mut().tempo.push(TempoPoint {
            tick: 8.0 * BAR,
            tempo: 140.0,
            ramp: false,
        });
        c.tempo_map_changed();
        // The drop snaps to the bar line.
        let made = c
            .copy_to_arrangement(&GridPart::Lines(vec![1]), ArrangePlace::At(2.1 * BAR))
            .unwrap();
        assert_eq!((made.start, made.end), (2.0 * BAR, 6.0 * BAR));
        assert_eq!(
            made.text,
            "Line \"Verse\" is in the arrangement: 2 clips in bars 3 to 6."
        );
        let map = c.tempo_timeline_48k();
        let tempos = [1.0, 3.0, 7.0, 9.0].map(|bar| map.tempo_at(bar * BAR));
        assert_eq!(tempos, [120.0, 90.0, 120.0, 140.0]);
        let parts = clips(&c, bass);
        assert_eq!(parts.len(), 3);
        assert_eq!((parts[0].2, parts[1].1, parts[1].2), (2.0, 2.0, 6.0));
        assert_eq!((parts[2].1, parts[2].2), (6.0, 12.0));
    }

    /// L-8: each field of a slot and of its clip goes into the timeline clip.
    #[test]
    fn a_cell_keeps_all_its_fields_in_the_arrangement() {
        let (mut c, [bass, _, audio]) = setup();
        let mut slot = audio_slot(1.0);
        slot.color = Some(3);
        slot.mode = LaunchMode::Repeat;
        slot.launch = ClipLaunch {
            velocity: 0.5,
            ..ClipLaunch::default()
        };
        let pan = AutomationTarget::Pan;
        lane_or_insert(&mut slot.envelopes, pan)
            .envelope
            .insert(AutomationPoint::new(0.0, 0.5));
        let SlotClip::Audio(clip) = &mut slot.clip else {
            panic!("an audio slot");
        };
        clip.clip.params.gain = 0.7;
        clip.transpose = 3.0;
        clip.clip.params.reverse = true;
        clip.warp = Some(100.0);
        clip.warp_mode = WarpMode::Complex;
        let source = clip.clone();
        c.project.set_slot(audio, 0, Some(slot)).unwrap();
        let cell = GridPart::Cells(vec![(audio, 0)]);
        let made = c.copy_to_arrangement(&cell, ArrangePlace::At(BAR)).unwrap();
        let [(track, id, ..)] = made.clips[..] else {
            panic!("one clip");
        };
        assert_eq!(track, audio);
        let made = c.project().clip(id).unwrap().1.clone();
        assert_eq!((made.name.as_str(), made.color), ("Loop", Some(3)));
        assert_eq!(made.file, Some("/loops/loop.wav".into()));
        assert_eq!(made.envelopes.len(), 1);
        assert_eq!(made.envelopes[0].target, pan);
        assert_eq!(made.envelopes[0].envelope.value_at(10.0, false), Some(0.5));
        let TimelineContent::Audio(new) = &made.content else {
            panic!("an audio clip");
        };
        let (a, b) = (&source.clip.params, &new.clip.params);
        assert_eq!(
            (a.gain, source.transpose, a.reverse),
            (b.gain, new.transpose, b.reverse)
        );
        assert_eq!((source.warp, source.warp_mode), (new.warp, new.warp_mode));
        assert_eq!(source.markers, new.markers);
        let same = |a: &ClipSource, b: &ClipSource| match (a, b) {
            (ClipSource::Memory(a), ClipSource::Memory(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        assert!(same(&source.clip.source, &new.clip.source));

        // The MIDI clip is the same one, with its steps, controls and groove.
        let part = GridPart::CellTimes((bass, 0), 3);
        let made = c
            .copy_to_arrangement(&part, ArrangePlace::PlayHead)
            .unwrap();
        let clip = c.project().clip(made.clips[0].1).unwrap().1;
        let TimelineContent::Midi(midi) = &clip.content else {
            panic!("a MIDI clip");
        };
        let slot = c.project().slot(bass, 0).unwrap().clip.midi().unwrap();
        assert!(Arc::ptr_eq(&midi.clip, slot));
        assert_eq!(midi.length, 6.0 * BAR);
    }

    #[test]
    fn a_block_of_cells_fills_its_lines_and_other_tracks_stay() {
        let (mut c, [bass, lead, audio]) = setup();
        c.insert_timeline_midi_clip(lead, 0.0, BAR).unwrap();
        let steps = c.history.len();
        let cells = GridPart::Cells(vec![(bass, 1), (audio, 0), (bass, 0)]);
        let made = c
            .copy_to_arrangement(&cells, ArrangePlace::PlayHead)
            .unwrap();
        assert_eq!(c.history.len(), steps + 1);
        // Line 1 has 4 bars, line 2 follows with one pass. No locator, no tempo.
        assert_eq!((made.start, made.end), (0.0, 6.0 * BAR));
        assert_eq!(clips(&c, bass).len(), 2);
        assert_eq!(clips(&c, lead).len(), 1);
        assert!(locators(&c).is_empty());
        assert!(c.project().song().tempo.is_empty());
        assert!(
            made.text.contains("go along only with the full line"),
            "{}",
            made.text
        );
        // A cell goes to another track of its kind only.
        let to = |track| GridPart::CellOnTrack((bass, 0), track);
        c.copy_to_arrangement(&to(lead), ArrangePlace::At(BAR))
            .unwrap();
        assert!(
            c.copy_to_arrangement(&to(audio), ArrangePlace::End)
                .is_err()
        );
        assert!(
            c.copy_to_arrangement(&GridPart::Cells(vec![(lead, 0)]), ArrangePlace::End)
                .is_err()
        );
    }

    #[test]
    fn automation_in_the_range_gets_the_knob_values() {
        let (mut c, [bass, lead, _]) = setup();
        c.set_channel(ChannelTarget::Track(bass), ChannelParam::Volume(0.6))
            .unwrap();
        let knob = c.target_value(ChannelTarget::Track(bass), VOLUME).unwrap();
        for track in [bass, lead] {
            let lane = lane_or_insert(
                c.project.lanes_mut(AutomationOwner::Track(track)).unwrap(),
                VOLUME,
            );
            for (bar, value) in [(0.0, 0.1), (6.0, 0.3), (12.0, 0.9)] {
                (lane.envelope).insert(AutomationPoint::new(bar * BAR, value));
            }
        }
        let value = |c: &Controller, track, bar: f64| {
            let lanes = c.project().lanes(AutomationOwner::Track(track)).unwrap();
            lanes[0].envelope.value_at(bar * BAR, false).unwrap()
        };
        let before = [1.0, 10.0, 12.0].map(|bar| value(&c, bass, bar));
        let made = c
            .copy_to_arrangement(&GridPart::Lines(vec![0]), ArrangePlace::At(4.0 * BAR))
            .unwrap();
        // A jump at the edge of the range takes one tick.
        for bar in [4.001, 5.5, 7.9] {
            let got = value(&c, bass, bar);
            assert!((got - knob).abs() < 1e-6, "bar {bar}: {got}, knob {knob}");
        }
        assert!(
            made.text.contains("2 automation lanes got the knob values"),
            "{}",
            made.text
        );
        let after = [1.0, 10.0, 12.0].map(|bar| value(&c, bass, bar));
        for (a, b) in before.into_iter().zip(after) {
            assert!((a - b).abs() < 1e-5, "{before:?} {after:?}");
        }
        c.undo().unwrap();
        // A cell changes only the automation of its track.
        let cell = GridPart::Cells(vec![(bass, 0)]);
        c.copy_to_arrangement(&cell, ArrangePlace::At(4.0 * BAR))
            .unwrap();
        assert!((value(&c, bass, 5.0) - knob).abs() < 1e-6);
        assert!((value(&c, lead, 6.0) - 0.3).abs() < 1e-6);
    }

    /// L-7: a line that goes into the arrangement and back has the same notes.
    #[test]
    fn a_section_gives_a_line_with_the_same_notes() {
        let (mut c, [bass, lead, audio]) = setup();
        c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::End)
            .unwrap();
        let steps = c.history.len();
        let intro = c.section_to_line(0).unwrap();
        assert_eq!(c.history.len(), steps + 1);
        assert_eq!(intro.scene, 3);
        assert_eq!(
            intro.text,
            "Line 4 \"Intro 2\" made from the section: 2 clips in 4 bars."
        );
        let line = &c.project().scenes()[3];
        assert_eq!(
            (line.name.as_str(), line.bars, line.tempo),
            ("Intro 2", Some(4), None)
        );
        let slot = |c: &Controller, track, row| c.project().slot(track, row).cloned();
        // A loop that fits stays the same loop, and the audio keeps its source.
        let (old, new) = (slot(&c, bass, 0).unwrap(), slot(&c, bass, 3).unwrap());
        assert!(Arc::ptr_eq(
            old.clip.midi().unwrap(),
            new.clip.midi().unwrap()
        ));
        assert_eq!(
            slot(&c, audio, 3).unwrap().file,
            Some("/loops/loop.wav".into())
        );
        let verse = c.section_to_line(1).unwrap();
        let line = &c.project().scenes()[verse.scene];
        assert_eq!((line.name.as_str(), line.bars), ("Verse 2", Some(4)));
        assert_eq!(line.tempo, Some(90.0));
        // Back into the arrangement: the same notes at the same places.
        let played = |c: &Controller, track| -> Vec<(u8, f64)> {
            let clips = &c.project().track(track).unwrap().clips;
            let clip = audio_edit::merge_midi(clips, 0.0, 16.0 * BAR, 120.0);
            clip.notes().iter().map(|n| (n.pitch, n.start)).collect()
        };
        let before = [bass, lead].map(|track| played(&c, track));
        let lines = GridPart::Lines(vec![3, 4]);
        c.copy_to_arrangement(&lines, ArrangePlace::Replace)
            .unwrap();
        assert_eq!([bass, lead].map(|track| played(&c, track)), before);
        assert!(c.section_to_line(9).is_err());
    }

    #[test]
    fn a_section_with_several_clips_and_automation_becomes_one_clip() {
        let (mut c, [bass, ..]) = setup();
        c.add_locator(0.0, "Verse");
        let part = |row| GridPart::Cells(vec![(bass, row)]);
        c.copy_to_arrangement(&part(0), ArrangePlace::At(0.0))
            .unwrap();
        c.copy_to_arrangement(&part(1), ArrangePlace::At(2.0 * BAR))
            .unwrap();
        let lanes = c.project.lanes_mut(AutomationOwner::Track(bass)).unwrap();
        let lane = lane_or_insert(lanes, VOLUME);
        lane.envelope.insert(AutomationPoint::new(0.0, 0.0));
        lane.envelope.insert(AutomationPoint::new(4.0 * BAR, 1.0));
        let line = c.section_to_line(0).unwrap();
        let slot = c.project().slot(bass, line.scene).unwrap();
        let clip = slot.clip.midi().unwrap();
        let pitches: Vec<u8> = clip.notes().iter().map(|n| n.pitch).collect();
        assert_eq!(pitches, [36, 38, 40, 41, 43]);
        assert!(clip.looped && clip.length() == 4.0 * BAR);
        let value = slot.envelopes[0].envelope.value_at(2.0 * BAR, false);
        assert!((value.unwrap() - 0.5).abs() < 1e-5);
        assert_eq!(c.project().scenes()[line.scene].name, "Verse 2");
    }

    #[test]
    fn several_audio_clips_of_a_section_become_one_file() {
        let (mut c, [_, _, audio]) = setup();
        c.add_locator(0.0, "Verse");
        c.project.set_slot(audio, 1, Some(audio_slot(2.0))).unwrap();
        let cells = GridPart::Cells(vec![(audio, 0), (audio, 1)]);
        c.copy_to_arrangement(&cells, ArrangePlace::PlayHead)
            .unwrap();
        let line = c.section_to_line(0).unwrap();
        assert!(line.text.contains("is a new file."), "{}", line.text);
        let slot = c.project().slot(audio, line.scene).unwrap();
        assert!(slot.clip.looped());
        assert!((slot.clip.length_ticks(120.0) - 6.0 * BAR).abs() < 1.0);
        let file = slot.file.clone().unwrap();
        assert!(file.is_file());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn names_of_new_lines_get_numbers_and_old_names_stay() {
        let (mut c, _) = setup();
        assert_eq!(c.duplicate_scene(1), Ok(2));
        assert_eq!(c.insert_named_scene(0, "Verse"), Ok(0));
        c.name_scene(4, "Intro").unwrap();
        // The same name again changes nothing.
        c.name_scene(1, "Intro").unwrap();
        let names: Vec<&str> = c
            .project()
            .scenes()
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(names, ["Verse 3", "Intro", "Verse", "Verse 2", "Intro 2"]);
        assert_eq!(c.project().scenes()[3].repeats, 2);
        assert!(c.set_scene_repeats(0, 0).is_err());
        assert!(c.set_scene_repeats(0, MAX_LINE_REPEATS + 1).is_err());
    }

    #[test]
    fn a_group_takes_no_clip() {
        let (mut c, [bass, lead, audio]) = setup();
        let group = c.group_tracks(&[bass, lead]).unwrap();
        assert!(
            c.load_into_slot("/loops/loop.wav".into(), group, 0, true)
                .is_err()
        );
        let slot = c.project().slot(audio, 0).unwrap().clone();
        assert!(c.fitted_slot(slot, group).is_err());
    }
}
