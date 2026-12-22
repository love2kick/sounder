//! Edits of the time of the full song: the sections, and inserted and deleted time.
//!
//! A section goes from its locator to the next locator, the last one to the
//! end of the song. All edits that remove or move time put time ranges of the
//! song in a new order ([`Project::arrange_time`]): the clips, the take lanes,
//! the automation, the tempo map and the locators of a range move together.

use sounder_core::time::{TempoTimeline, TimeSignature};

use crate::automation::{AutomationLane, AutomationTarget};
use crate::device::DeviceModel;
use crate::project::{Project, TrackId, TrackModel};
use crate::timeline::{ClipId, MIN_CLIP_TICKS, TimelineClip};

/// A part of the song with the name of its locator.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// The name of the locator at the start.
    pub name: String,
    /// The start in ticks.
    pub start: f64,
    /// The end in ticks.
    pub end: f64,
}

/// Tells if the values of an automation target hold between the points: a
/// stepped parameter. It gets the track (or `None` for a return track and the
/// master), the devices of the channel and the target.
pub type HoldCheck = dyn Fn(Option<&TrackModel>, &[DeviceModel], AutomationTarget) -> bool;

/// The values that the time edits need from outside the project.
pub struct SongTime<'a> {
    /// The tempo at the song start in BPM.
    pub tempo: f64,
    /// The time signature at the song start.
    pub signature: TimeSignature,
    /// Tells which automation targets hold their values between the points.
    pub holds: &'a HoldCheck,
}

impl Project {
    /// Give the sections of the song in time order. `map` is the tempo map.
    ///
    /// The last section ends on the bar line at or after the last clip and
    /// the last point of the song, one bar after its locator at least. Of
    /// locators at the same place, the last one gives the name.
    pub fn sections(&self, map: &TempoTimeline) -> Vec<Section> {
        let locators = &self.song.locators;
        let Some(last) = locators.last() else {
            return Vec::new();
        };
        // The end of a clip can be a part of a tick after the bar line.
        let end = self.clips_end(map).max(self.points_end()) - 1.0;
        let state = map.state_at(end.max(last.tick));
        let bar = f64::from(state.signature.ticks_per_bar());
        let line = state.bar_origin + ((end - state.bar_origin) / bar).ceil() * bar;
        let end = if line > last.tick {
            line
        } else {
            last.tick + bar
        };
        locators
            .iter()
            .zip(locators.iter().skip(1).map(|l| l.tick).chain([end]))
            .filter(|(locator, end)| end - locator.tick >= 1.0)
            .map(|(locator, end)| Section {
                name: locator.name.clone(),
                start: locator.tick,
                end,
            })
            .collect()
    }

    /// The end of the last clip in ticks, also of the take lanes, or 0.
    fn clips_end(&self, map: &TempoTimeline) -> f64 {
        self.tracks
            .iter()
            .flat_map(|t| t.clips.iter().chain(t.takes.iter().flat_map(|l| &l.clips)))
            .map(|clip| clip.end_on(map))
            .fold(0.0, f64::max)
    }

    /// The last automation point, tempo point or time signature change in ticks, or 0.
    fn points_end(&self) -> f64 {
        let song = &self.song;
        self.tracks
            .iter()
            .flat_map(|t| &t.automation)
            .chain(self.returns.iter().flat_map(|r| &r.automation))
            .chain(&song.master_automation)
            .filter_map(|lane| lane.envelope.points().last().map(|p| p.tick))
            .chain(song.tempo.last().map(|p| p.tick))
            .chain(song.signatures.last().map(|c| c.tick))
            .fold(0.0, f64::max)
    }

    /// Put the sections in the order of `order`: indexes of
    /// [`Self::sections`]. An index that comes two times makes a copy, a
    /// missing index deletes its section. The part before the first locator
    /// stays. Indexes that do not exist are ignored.
    pub fn arrange_sections(&mut self, order: &[usize], time: &SongTime<'_>) {
        let map = self.song.timeline(48_000.0, time.tempo, time.signature);
        let sections = self.sections(&map);
        let (Some(first), Some(last)) = (sections.first(), sections.last()) else {
            return;
        };
        let mut parts = vec![(0.0, first.start)];
        for section in order.iter().filter_map(|&i| sections.get(i)) {
            match parts.last_mut() {
                // Sections that stay together have no cut between them.
                Some(part) if part.1 == section.start => part.1 = section.end,
                _ => parts.push((section.start, section.end)),
            }
        }
        if let Some(part) = parts.last_mut().filter(|part| part.1 == last.end) {
            part.1 = f64::INFINITY;
        }
        self.arrange_time(&parts, time);
    }

    /// Delete the time from `start` to `end` ticks on the full song and close
    /// the gap. Give `false` if nothing comes at or after `start`.
    pub fn delete_time(&mut self, start: f64, end: f64, time: &SongTime<'_>) -> bool {
        let map = self.song.timeline(48_000.0, time.tempo, time.signature);
        let locator = self.song.locators.last().map_or(0.0, |l| l.tick);
        let points = self.points_end().max(locator);
        if end <= start || (self.clips_end(&map) <= start && points < start) {
            return false;
        }
        self.arrange_time(&[(0.0, start), (end, f64::INFINITY)], time);
        true
    }

    /// Put the time ranges `parts` (start and end ticks) of the song one after
    /// the other from tick 0. Time that is in no range goes away, time that is
    /// in two ranges comes two times. The end of the last range can be
    /// infinite.
    ///
    /// The clips of all tracks, of their take lanes and of the originals of
    /// frozen tracks, the automation of the tracks, the return tracks and the
    /// master, the locators, the tempo points and the time signature changes
    /// move. A clip over an edge is cut there (see [`TimelineClip::part`]):
    /// the first part keeps the clip ID. Session slots do not change.
    pub fn arrange_time(&mut self, parts: &[(f64, f64)], time: &SongTime<'_>) {
        self.touch();
        let map = self.song.timeline(48_000.0, time.tempo, time.signature);
        let next_clip = &mut self.next_clip;
        let mut new_id = || {
            let id = ClipId(*next_clip);
            *next_clip += 1;
            id
        };
        for track in self.tracks.iter_mut().chain(&mut self.frozen) {
            for clips in std::iter::once(&mut track.clips)
                .chain(track.takes.iter_mut().map(|l| &mut l.clips))
            {
                *clips = arrange_clips(clips, parts, &map, &mut new_id);
            }
            let mut lanes = std::mem::take(&mut track.automation);
            arrange_lanes(&mut lanes, parts, |target| {
                (time.holds)(Some(track), &track.devices, target)
            });
            track.automation = lanes;
        }
        for ret in &mut self.returns {
            let devices = &ret.devices;
            arrange_lanes(&mut ret.automation, parts, |target| {
                (time.holds)(None, devices, target)
            });
        }
        let devices = &self.master_devices;
        arrange_lanes(&mut self.song.master_automation, parts, |target| {
            (time.holds)(None, devices, target)
        });
        self.song.arrange(parts, time.tempo, time.signature);
    }

    /// Insert `length` ticks of silence at `at` on `tracks`: the clips after
    /// `at` move later, and a clip over `at` is cut in two. The clips of the
    /// take lanes, the automation points and the originals of frozen tracks
    /// move the same way. `map` is the tempo map.
    pub fn insert_time(&mut self, tracks: &[TrackId], at: f64, length: f64, map: &TempoTimeline) {
        self.touch();
        let next_clip = &mut self.next_clip;
        for track in self.tracks.iter_mut().chain(&mut self.frozen) {
            if !tracks.contains(&track.id) {
                continue;
            }
            for clips in std::iter::once(&mut track.clips)
                .chain(track.takes.iter_mut().map(|l| &mut l.clips))
            {
                for clip in std::mem::take(clips) {
                    let (first, right) = insert_time_into(clip, at, length, map);
                    clips.push(first);
                    if let Some(mut right) = right {
                        right.id = ClipId(*next_clip);
                        *next_clip += 1;
                        clips.push(right);
                    }
                }
                clips.sort_by(|a, b| a.start().total_cmp(&b.start()));
            }
            for lane in &mut track.automation {
                lane.envelope.insert_time(at, length);
            }
        }
    }
}

/// Give the clips of the time ranges `parts` at their new places, sorted by start.
fn arrange_clips(
    clips: &[TimelineClip],
    parts: &[(f64, f64)],
    map: &TempoTimeline,
    new_id: &mut impl FnMut() -> ClipId,
) -> Vec<TimelineClip> {
    let mut new: Vec<TimelineClip> = Vec::with_capacity(clips.len());
    let mut used = std::collections::HashSet::new();
    let mut at = 0.0;
    for &(start, end) in parts.iter().filter(|p| p.1 > p.0) {
        for clip in clips {
            // A clip that sticks out of a range by a part of a tick is not in the next one.
            let begins = clip.start() > start - 1.0 && clip.start() <= end - 1.0;
            let goes_on = clip.start() <= start - 1.0 && clip.end_on(map) >= start + 1.0;
            if !(begins || goes_on) {
                continue;
            }
            let Some(mut part) = clip.part(start, end, map) else {
                continue;
            };
            if !used.insert(clip.id) {
                part.id = new_id();
            }
            part.set_start((part.start() - start + at).max(at));
            new.push(part);
        }
        at += end - start;
    }
    new.sort_by(|a, b| a.start().total_cmp(&b.start()));
    new
}

/// Put the time ranges `parts` of automation lanes one after the other.
fn arrange_lanes(
    lanes: &mut [AutomationLane],
    parts: &[(f64, f64)],
    holds: impl Fn(AutomationTarget) -> bool,
) {
    for lane in lanes {
        lane.envelope.arrange(parts, holds(lane.target));
    }
}

/// Insert `length` ticks of time at `at` into one clip. Give the clip, or its
/// left part, and the right part that needs a new ID.
///
/// A part shorter than [`MIN_CLIP_TICKS`] is not cut off: the whole clip
/// moves (a short left part) or stays (a short right part).
fn insert_time_into(
    mut clip: TimelineClip,
    at: f64,
    length: f64,
    map: &TempoTimeline,
) -> (TimelineClip, Option<TimelineClip>) {
    if clip.end_on(map) <= at {
        return (clip, None);
    }
    if clip.start() < at {
        if let Some((left, mut right)) = clip.split(at, map) {
            right.set_start(right.start() + length);
            return (left, Some(right));
        }
        if at - clip.start() >= MIN_CLIP_TICKS {
            return (clip, None);
        }
    }
    clip.set_start(clip.start() + length);
    (clip, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::{AutomationPoint, Envelope};
    use crate::midi::{MidiArrangementClip, MidiClip, Note};
    use crate::song::Locator;
    use crate::takes::TakeLane;
    use crate::timeline::TimelineContent;

    const BAR: f64 = 3_840.0;

    fn time() -> SongTime<'static> {
        SongTime {
            tempo: 120.0,
            signature: TimeSignature::default(),
            holds: &|_, _, target| target.is_toggle(),
        }
    }

    fn map(project: &Project) -> TempoTimeline {
        project
            .song
            .timeline(48_000.0, 120.0, TimeSignature::default())
    }

    /// A MIDI clip with a note of `pitch` on each beat.
    fn clip(project: &mut Project, pitch: u8, start: f64, length: f64) -> TimelineClip {
        let notes = (0..(length / 960.0) as u32)
            .map(|i| Note::new(f64::from(i) * 960.0, 480.0, pitch + i as u8, 100))
            .collect();
        let id = ClipId(project.next_clip);
        project.next_clip += 1;
        let content = MidiArrangementClip {
            clip: std::sync::Arc::new(MidiClip::new(notes, length, false)),
            start,
            offset: 0.0,
            length,
        };
        TimelineClip {
            id,
            name: "m".into(),
            color: None,
            file: None,
            content: TimelineContent::Midi(content),
            envelopes: Vec::new(),
        }
    }

    /// Intro (no locator) in bar 1, Verse in bars 2 and 3, Drop in bar 4.
    fn song() -> (Project, TrackId) {
        let mut project = Project::new();
        let track = project.add_midi_track("keys", None);
        let clips = vec![
            clip(&mut project, 40, 0.0, BAR),
            clip(&mut project, 50, BAR, 2.0 * BAR),
            clip(&mut project, 60, 3.0 * BAR, BAR),
        ];
        project.track_mut(track).unwrap().clips = clips;
        project.song.locators.push(Locator {
            tick: BAR,
            name: "Verse".into(),
        });
        project.song.locators.push(Locator {
            tick: 3.0 * BAR,
            name: "Drop".into(),
        });
        (project, track)
    }

    fn places(clips: &[TimelineClip]) -> Vec<(u32, f64, f64)> {
        clips
            .iter()
            .map(|c| (c.id.0, c.start(), c.length(120.0)))
            .collect()
    }

    #[test]
    fn sections_go_from_locator_to_locator_and_to_the_song_end() {
        let (mut project, _) = song();
        let names = |project: &Project| -> Vec<(String, f64, f64)> {
            let sections = project.sections(&map(project));
            sections
                .into_iter()
                .map(|s| (s.name, s.start, s.end))
                .collect()
        };
        assert_eq!(
            names(&project),
            [
                ("Verse".into(), BAR, 3.0 * BAR),
                ("Drop".into(), 3.0 * BAR, 4.0 * BAR)
            ]
        );
        // A locator after all clips has a section of one bar.
        project.song.locators.push(Locator {
            tick: 6.0 * BAR,
            name: "End".into(),
        });
        assert_eq!(names(&project)[2], ("End".into(), 6.0 * BAR, 7.0 * BAR));
        project.song.locators.clear();
        assert_eq!(names(&project), []);
    }

    #[test]
    fn a_new_order_moves_clips_takes_automation_and_locators() {
        let (mut project, track) = song();
        let take = clip(&mut project, 70, 3.0 * BAR, BAR);
        let model = project.track_mut(track).unwrap();
        model.takes = vec![TakeLane {
            name: "Take 1".into(),
            clips: vec![take],
        }];
        project.song.master_automation = vec![AutomationLane {
            overridden: false,
            target: AutomationTarget::Volume,
            envelope: Envelope::new(vec![
                AutomationPoint::new(BAR, 0.2),
                AutomationPoint::new(3.0 * BAR, 0.8),
            ]),
        }];
        project.arrange_sections(&[1, 0], &time());
        let model = project.track(track).unwrap();
        assert_eq!(
            places(&model.clips),
            [(1, 0.0, BAR), (3, BAR, BAR), (2, 2.0 * BAR, 2.0 * BAR)]
        );
        assert_eq!(places(&model.takes[0].clips), [(4, BAR, BAR)]);
        let master = &project.song.master_automation[0].envelope;
        assert_eq!(master.value_at(BAR, false), Some(0.8));
        assert_eq!(master.value_at(2.0 * BAR, false), Some(0.2));
        let sections = project.sections(&map(&project));
        assert_eq!(sections[0].name, "Drop");
        assert_eq!((sections[1].start, sections[1].end), (2.0 * BAR, 4.0 * BAR));
    }

    #[test]
    fn a_copy_gets_new_clip_ids_and_a_missing_section_goes() {
        let (mut project, track) = song();
        project.arrange_sections(&[0, 1, 0], &time());
        let clips = places(&project.track(track).unwrap().clips);
        assert_eq!(clips[1], (2, BAR, 2.0 * BAR));
        assert_eq!(clips[3], (4, 4.0 * BAR, 2.0 * BAR));
        assert_eq!(project.sections(&map(&project)).len(), 3);

        project.arrange_sections(&[1], &time());
        let clips = places(&project.track(track).unwrap().clips);
        assert_eq!(clips, [(1, 0.0, BAR), (3, BAR, BAR)]);
    }

    #[test]
    fn a_clip_over_an_edge_is_cut_and_each_part_moves_with_its_section() {
        let (mut project, track) = song();
        let long = clip(&mut project, 60, 2.0 * BAR, 2.0 * BAR);
        project.track_mut(track).unwrap().clips = vec![long];
        project.arrange_sections(&[1, 0], &time());
        let clips = &project.track(track).unwrap().clips;
        // The Drop has the second half, the last bar of the Verse the first one.
        let content: Vec<(f64, f64, f64)> = clips
            .iter()
            .map(|c| match &c.content {
                TimelineContent::Midi(m) => (m.start, m.offset, m.length),
                TimelineContent::Audio(_) => panic!("a MIDI clip"),
            })
            .collect();
        assert_eq!(content, [(BAR, BAR, BAR), (3.0 * BAR, 0.0, BAR)]);
        assert_ne!(clips[0].id, clips[1].id);
    }

    #[test]
    fn time_edits_change_the_original_of_a_frozen_track() {
        let (mut project, track) = song();
        project.frozen = vec![project.track(track).unwrap().clone()];
        project.delete_time(0.0, BAR, &time());
        assert_eq!(project.frozen[0].clips[0].start(), 0.0);
        let map = map(&project);
        project.insert_time(&[track], 0.0, BAR, &map);
        assert_eq!(
            places(&project.frozen[0].clips),
            places(&project.tracks[0].clips)
        );
        assert_eq!(project.frozen[0].clips[0].start(), BAR);
    }

    #[test]
    fn the_first_part_and_a_short_clip_stay() {
        let (mut project, track) = song();
        let mut short = clip(&mut project, 60, 100.0, 960.0);
        short.stretch(1.0 / 16.0, &map(&project)).unwrap();
        if let TimelineContent::Midi(midi) = &mut short.content {
            midi.length = 30.0;
        }
        project.track_mut(track).unwrap().clips.push(short.clone());
        project.arrange_sections(&[1, 0], &time());
        let clips = &project.track(track).unwrap().clips;
        assert!(places(clips).contains(&places(&[short])[0]));
    }
}
