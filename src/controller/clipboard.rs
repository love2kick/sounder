//! The clipboard of the Arrangement view: copy, cut and paste of clips and of
//! time ranges, and the edits of a time range (delete, duplicate).
//!
//! A copy keeps the rows of its clips: a paste on a track puts the clips of
//! the first copied track there and the other clips on the tracks below it.

use sounder_core::time::TimeSignature;
use sounder_engine::{DeviceId, TrackId};
use sounder_model::{ClipId, MIN_CLIP_TICKS, TimelineClip, TimelineContent, TrackModel};

use super::Controller;

/// Clips on the clipboard, with their places relative to the copy.
#[derive(Debug, Clone)]
pub(super) struct ClipCopy {
    /// Each clip with its row below the first copied track (0 is that track).
    /// The start of each clip is relative to the start of the copy.
    clips: Vec<(usize, TimelineClip)>,
    /// The length of the copy in ticks: the time range, or from the first
    /// clip start to the last clip end.
    length: f64,
}

impl ClipCopy {
    /// The number of clips.
    fn count(&self) -> usize {
        self.clips.len()
    }
}

/// Give the text for an amount of clips, for example "1 clip" or "2 clips".
pub fn clips_word(count: usize) -> String {
    if count == 1 {
        String::from("1 clip")
    } else {
        format!("{count} clips")
    }
}

/// Give the text for a length in ticks in bars, for example "1 bar" or
/// "2.5 bars".
pub fn bars_text(length: f64, signature: TimeSignature) -> String {
    let bars = length / f64::from(signature.ticks_per_bar());
    if (bars - bars.round()).abs() < 0.05 {
        let bars = bars.round();
        if bars == 1.0 {
            String::from("1 bar")
        } else {
            format!("{bars} bars")
        }
    } else {
        format!("{bars:.1} bars")
    }
}

/// Give the text for an amount of clips and their length, for example
/// "2 clips (4 bars)".
pub fn clips_text(count: usize, length: f64, signature: TimeSignature) -> String {
    format!("{} ({})", clips_word(count), bars_text(length, signature))
}

impl Controller {
    /// The row of a track in the track order, or `None`.
    fn track_row(&self, track: TrackId) -> Option<usize> {
        self.project.tracks().iter().position(|t| t.id == track)
    }

    /// Make a copy of the clips `ids`. Missing clips are ignored.
    fn clips_copy(&self, ids: &[ClipId]) -> Option<ClipCopy> {
        let tempo = self.settings.tempo;
        let clips: Vec<(usize, TimelineClip)> = ids
            .iter()
            .filter_map(|id| self.project.clip(*id))
            .filter_map(|(track, clip)| Some((self.track_row(track)?, clip.clone())))
            .collect();
        let top = clips.iter().map(|(row, _)| *row).min()?;
        let start = clips.iter().map(|(_, c)| c.start()).reduce(f64::min)?;
        let end = clips.iter().map(|(_, c)| c.end(tempo)).reduce(f64::max)?;
        Some(ClipCopy {
            clips: clips
                .into_iter()
                .map(|(row, mut clip)| {
                    clip.set_start(clip.start() - start);
                    (row - top, clip)
                })
                .collect(),
            length: end - start,
        })
    }

    /// Make a copy of the content of `tracks` from `start` to `end` ticks.
    /// Clips over a range edge lose the part outside the range.
    fn range_copy(&self, tracks: &[TrackId], start: f64, end: f64) -> Option<ClipCopy> {
        let tempo = self.settings.tempo;
        let rows: Vec<(usize, TrackId)> = tracks
            .iter()
            .filter_map(|t| Some((self.track_row(*t)?, *t)))
            .collect();
        let top = rows.iter().map(|(row, _)| *row).min()?;
        let mut clips = Vec::new();
        for (row, track) in rows {
            let Some(model) = self.project.track(track) else {
                continue;
            };
            for clip in &model.clips {
                if clip.start() >= end || clip.end(tempo) <= start {
                    continue;
                }
                let Some(mut part) = clip.part(start, end, tempo) else {
                    continue;
                };
                part.set_start(part.start() - start);
                clips.push((row - top, part));
            }
        }
        Some(ClipCopy {
            clips,
            length: end - start,
        })
    }

    /// Put the clips of `copy` at `at` ticks, the first row on `track`. Give
    /// the IDs of the new clips.
    ///
    /// # Errors
    ///
    /// Gives a message with the fix if a row of the copy has no track or a
    /// track of the other kind (audio or MIDI).
    fn place_copy(
        &mut self,
        copy: ClipCopy,
        track: TrackId,
        at: f64,
        label: &str,
    ) -> Result<Vec<ClipId>, String> {
        let top = self
            .track_row(track)
            .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
        let order: Vec<TrackId> = self.project.tracks().iter().map(|t| t.id).collect();
        let rows = copy.clips.iter().map(|(row, _)| row + 1).max().unwrap_or(1);
        let mut places = Vec::new();
        for (row, clip) in &copy.clips {
            let to = *order.get(top + row).ok_or_else(|| {
                format!(
                    "The copy has clips on {rows} tracks. Select a track with {} more tracks \
                     below it and paste again.",
                    rows - 1
                )
            })?;
            let is_midi = matches!(clip.content, TimelineContent::Midi(_));
            if self
                .project
                .track(to)
                .is_none_or(|t| t.is_midi() != is_midi)
            {
                return Err(if is_midi {
                    "A MIDI clip needs a MIDI track. Select a MIDI track and paste again."
                } else {
                    "An audio clip needs an audio track. Select an audio track and paste again."
                }
                .into());
            }
            places.push(to);
        }
        if places.is_empty() {
            return Ok(Vec::new());
        }
        self.checkpoint(label, None);
        let mut ids = Vec::new();
        for ((_, mut clip), to) in copy.clips.into_iter().zip(places) {
            clip.id = self.project.new_clip_id();
            clip.set_start(at.max(0.0) + clip.start());
            ids.push(clip.id);
            self.project.insert_clip(to, clip);
        }
        self.rebuild_graph();
        Ok(ids)
    }

    /// Copy a clip to the clipboard.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip does not exist.
    pub fn copy_clip(&mut self, id: ClipId) -> Result<(), String> {
        self.copy_clips(&[id]).map(|_| ())
    }

    /// Copy the clips `ids` to the clipboard with their tracks and their
    /// distances. Give the number of copied clips.
    ///
    /// # Errors
    ///
    /// Gives a message if no clip of `ids` exists.
    pub fn copy_clips(&mut self, ids: &[ClipId]) -> Result<usize, String> {
        let copy = self
            .clips_copy(ids)
            .ok_or("No clip to copy. Select a clip first.")?;
        let count = copy.count();
        self.timeline.clipboard = Some(copy);
        Ok(count)
    }

    /// Copy the content of `tracks` from `start` to `end` ticks to the
    /// clipboard. Give the number of copied clips.
    ///
    /// # Errors
    ///
    /// Gives a message if the range is empty or has no clip.
    pub fn copy_range(
        &mut self,
        tracks: &[TrackId],
        start: f64,
        end: f64,
    ) -> Result<usize, String> {
        let copy = self
            .range_copy(tracks, start, end)
            .filter(|c| end > start && c.count() > 0)
            .ok_or("The time selection has no clip.")?;
        let count = copy.count();
        self.timeline.clipboard = Some(copy);
        Ok(count)
    }

    /// Copy the clips `ids` to the clipboard and remove them in one undo
    /// step. Give the number of clips.
    ///
    /// # Errors
    ///
    /// Gives a message if no clip of `ids` exists.
    pub fn cut_clips(&mut self, ids: &[ClipId]) -> Result<usize, String> {
        let count = self.copy_clips(ids)?;
        self.checkpoint("Cut clips", None);
        for id in ids {
            self.project.remove_clip(*id);
        }
        self.rebuild_graph();
        Ok(count)
    }

    /// Copy the content of a time range to the clipboard and clear the range
    /// in one undo step. Give the number of clips.
    ///
    /// # Errors
    ///
    /// Gives a message if the range has no clip.
    pub fn cut_range(&mut self, tracks: &[TrackId], start: f64, end: f64) -> Result<usize, String> {
        let count = self.copy_range(tracks, start, end)?;
        self.clear_ranges(tracks, start, end, "Cut time");
        Ok(count)
    }

    /// Remove the content of `tracks` from `start` to `end` ticks. Clips over
    /// a range edge keep the part outside the range.
    pub fn delete_range(&mut self, tracks: &[TrackId], start: f64, end: f64) {
        let tempo = self.settings.tempo;
        let has_clips = tracks.iter().any(|t| {
            self.project.track(*t).is_some_and(|model| {
                model
                    .clips
                    .iter()
                    .any(|c| c.start() < end && c.end(tempo) > start)
            })
        });
        if has_clips && end > start {
            self.clear_ranges(tracks, start, end, "Delete time");
        }
    }

    fn clear_ranges(&mut self, tracks: &[TrackId], start: f64, end: f64, label: &str) {
        self.checkpoint(label, None);
        let tempo = self.settings.tempo;
        for track in tracks {
            self.project.clear_range(*track, start, end, tempo);
        }
        self.rebuild_graph();
    }

    /// Put a copy of the content of `tracks` from `start` to `end` ticks
    /// directly after the range. The clipboard does not change. Give the IDs
    /// of the copies.
    ///
    /// # Errors
    ///
    /// Gives a message if the range has no clip.
    pub fn duplicate_range(
        &mut self,
        tracks: &[TrackId],
        start: f64,
        end: f64,
    ) -> Result<Vec<ClipId>, String> {
        let copy = self
            .range_copy(tracks, start, end)
            .filter(|c| end > start && c.count() > 0)
            .ok_or("The time selection has no clip.")?;
        let top = tracks
            .iter()
            .copied()
            .min_by_key(|t| self.track_row(*t).unwrap_or(usize::MAX))
            .ok_or("The time selection has no track.")?;
        self.place_copy(copy, top, end, "Duplicate time")
    }

    /// Insert `length` ticks of silence at `at` on `tracks`: the clips after
    /// `at` move later, and a clip over `at` is cut in two. The clips of the
    /// take lanes and the automation points of the tracks move the same way.
    pub fn insert_time(&mut self, tracks: &[TrackId], at: f64, length: f64) {
        let tempo = self.settings.tempo;
        let changes = |track: &TrackModel| {
            let later = |clips: &[TimelineClip]| clips.iter().any(|c| c.end(tempo) > at);
            later(&track.clips)
                || track.takes.iter().any(|take| later(&take.clips))
                || track
                    .automation
                    .iter()
                    .any(|lane| lane.envelope.points().iter().any(|p| p.tick >= at))
        };
        let tracks: Vec<TrackId> = tracks
            .iter()
            .copied()
            .filter(|t| self.project.track(*t).is_some_and(changes))
            .collect();
        if length <= 0.0 || tracks.is_empty() {
            return;
        }
        self.checkpoint("Insert time", None);
        for track in tracks {
            let Some(model) = self.project.track(track) else {
                continue;
            };
            let later: Vec<ClipId> = model
                .clips
                .iter()
                .filter(|c| c.end(tempo) > at)
                .map(|c| c.id)
                .collect();
            for id in later {
                let Some((_, clip)) = self.project.remove_clip(id) else {
                    continue;
                };
                let (first, right) = insert_time_into(clip, at, length, tempo);
                self.project.insert_clip(track, first);
                if let Some(mut right) = right {
                    right.id = self.project.new_clip_id();
                    self.project.insert_clip(track, right);
                }
            }
            let takes = self.project.track(track).map_or(0, |t| t.takes.len());
            for lane in 0..takes {
                let Some(model) = self.project.track_mut(track) else {
                    continue;
                };
                let clips = std::mem::take(&mut model.takes[lane].clips);
                let mut parts = Vec::with_capacity(clips.len());
                for clip in clips {
                    let (first, right) = insert_time_into(clip, at, length, tempo);
                    parts.push(first);
                    if let Some(mut right) = right {
                        right.id = self.project.new_clip_id();
                        parts.push(right);
                    }
                }
                parts.sort_by(|a, b| a.start().total_cmp(&b.start()));
                if let Some(model) = self.project.track_mut(track) {
                    model.takes[lane].clips = parts;
                }
            }
            if let Some(model) = self.project.track_mut(track) {
                for lane in &mut model.automation {
                    lane.envelope.insert_time(at, length);
                }
            }
        }
        self.rebuild_graph();
    }

    /// Delete the time from `start` to `end` ticks on the full song and close
    /// the gap: the content of all tracks in the range goes, and all later
    /// clips, automation points, locators, tempo points and time signature
    /// changes move earlier. One undo step. Give `false` if nothing comes at
    /// or after `start`.
    pub fn delete_time(&mut self, start: f64, end: f64) -> bool {
        let tempo = self.settings.tempo;
        let start = start.max(0.0);
        if end.is_nan() || end <= start {
            return false;
        }
        let mut copy = self.project.clone();
        if !copy.delete_time(start, end, tempo) {
            return false;
        }
        self.checkpoint("Delete time (close the gap)", None);
        let song = self.project.song().clone();
        self.project.delete_time(start, end, tempo);
        if self.project.song().tempo != song.tempo
            || self.project.song().signatures != song.signatures
        {
            self.tempo_map_changed();
        } else {
            self.rebuild_graph();
        }
        true
    }

    /// Tell if the clipboard has clips.
    pub fn has_clipboard(&self) -> bool {
        self.timeline.clipboard.is_some()
    }

    /// Put the clips of the clipboard at `at` ticks: the clips of the first
    /// copied track on `track`, the other clips on the tracks below it. Give
    /// the IDs of the new clips.
    ///
    /// # Errors
    ///
    /// Gives a message if the clipboard is empty, or a message with the fix if
    /// the tracks do not fit the clips.
    pub fn paste_clip(&mut self, track: TrackId, at: f64) -> Result<Vec<ClipId>, String> {
        let copy = self
            .timeline
            .clipboard
            .clone()
            .ok_or("The clipboard is empty. Copy a clip first.")?;
        let label = if copy.count() == 1 {
            "Paste clip"
        } else {
            "Paste clips"
        };
        self.place_copy(copy, track, at, label)
    }

    /// Copy a device to the clipboard and remove it. Give its name.
    ///
    /// # Errors
    ///
    /// Gives a message if the device does not exist.
    pub fn cut_device(&mut self, id: DeviceId) -> Result<String, String> {
        self.copy_device(id)?;
        let name = self
            .project
            .device(id)
            .map(|d| d.name().to_string())
            .unwrap_or_default();
        self.remove_device(id)?;
        Ok(name)
    }

    /// The text of the clipboards for the status bar, for example
    /// "2 clips (4 bars) · EQ", or `None` when both are empty.
    pub fn clipboard_text(&self) -> Option<String> {
        let clips = self
            .timeline
            .clipboard
            .as_ref()
            .map(|copy| clips_text(copy.count(), copy.length, self.settings.time_signature));
        let device = self.device_clipboard.as_ref().map(|d| d.name().to_string());
        let parts: Vec<String> = clips.into_iter().chain(device).collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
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
    tempo: f64,
) -> (TimelineClip, Option<TimelineClip>) {
    if clip.end(tempo) <= at {
        return (clip, None);
    }
    if clip.start() < at {
        if let Some((left, mut right)) = clip.split(at, tempo) {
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
    use sounder_engine::DeviceKind;
    use sounder_model::ChannelTarget;

    use super::*;
    use crate::controller::{DeviceChoice, NewTrack, offline_controller};

    const BAR: f64 = 3_840.0;

    /// Give a controller with a MIDI, a MIDI and an audio track, and a clip of
    /// one bar at bar 1 on each MIDI track.
    fn setup() -> (Controller, [TrackId; 3], [ClipId; 2]) {
        let mut controller = offline_controller();
        let a = controller.add_track(NewTrack::Midi(None), None).unwrap();
        let b = controller.add_track(NewTrack::Midi(None), None).unwrap();
        let audio = controller.add_track(NewTrack::Audio, None).unwrap();
        let ca = controller.insert_timeline_midi_clip(a, 0.0, BAR).unwrap();
        let cb = controller.insert_timeline_midi_clip(b, BAR, BAR).unwrap();
        (controller, [a, b, audio], [ca, cb])
    }

    fn starts(controller: &Controller, track: TrackId) -> Vec<f64> {
        let mut starts: Vec<f64> = controller
            .project()
            .track(track)
            .unwrap()
            .clips
            .iter()
            .map(TimelineClip::start)
            .collect();
        starts.sort_by(f64::total_cmp);
        starts
    }

    #[test]
    fn insert_time_moves_automation_and_takes() {
        // D41: only the clips of the main lane moved.
        use sounder_model::{AutomationOwner, AutomationTarget, automation::lane};

        let (mut controller, [a, _, _], [ca, _]) = setup();
        let owner = AutomationOwner::Track(a);
        for tick in [0.0, 2.0 * BAR] {
            controller
                .add_automation_point(owner, AutomationTarget::Pan, tick, 0.5)
                .unwrap();
        }
        let take = controller.project().clip(ca).unwrap().1.clone();
        let mut later = take.clone();
        later.set_start(2.0 * BAR);
        controller.project.add_take(a, &[take, later]).unwrap();
        controller.insert_time(&[a], BAR, BAR);
        let lanes = controller.project().lanes(owner).unwrap();
        let ticks: Vec<f64> = lane(lanes, AutomationTarget::Pan)
            .unwrap()
            .envelope
            .points()
            .iter()
            .map(|p| p.tick)
            .collect();
        // A point at the insert position keeps the curve before it.
        assert_eq!(ticks, [0.0, BAR, 3.0 * BAR]);
        let takes: Vec<f64> = controller.project().track(a).unwrap().takes[0]
            .clips
            .iter()
            .map(TimelineClip::start)
            .collect();
        assert_eq!(takes, [0.0, 3.0 * BAR]);
    }

    #[test]
    fn insert_time_with_no_change_makes_no_undo_step() {
        // D39: the checkpoint came before the check for clips after the position.
        let (mut controller, [a, _, _], _) = setup();
        let depth = controller.history_depth();
        controller.insert_time(&[a], 4.0 * BAR, BAR);
        assert_eq!(controller.history_depth(), depth);
        controller.insert_time(&[a], 0.0, BAR);
        assert_eq!(controller.history_depth(), depth + 1);
    }

    #[test]
    fn two_clips_paste_on_their_rows_and_undo_in_one_step() {
        let (mut controller, [a, b, _], [ca, cb]) = setup();
        assert_eq!(controller.copy_clips(&[ca, cb]).unwrap(), 2);
        assert_eq!(
            controller.clipboard_text().as_deref(),
            Some("2 clips (2 bars)")
        );
        let ids = controller.paste_clip(a, 8.0 * BAR).unwrap();
        assert_eq!(ids.len(), 2);
        assert_eq!(starts(&controller, a), [0.0, 8.0 * BAR]);
        assert_eq!(
            starts(&controller, b),
            [BAR, 9.0 * BAR],
            "the distance stays"
        );
        assert_eq!(controller.undo().unwrap(), "Paste clips");
        assert_eq!(starts(&controller, a), [0.0]);
        assert_eq!(starts(&controller, b), [BAR]);
    }

    #[test]
    fn paste_on_the_wrong_kind_or_past_the_last_track_gives_the_fix() {
        let (mut controller, [_, b, audio], [ca, cb]) = setup();
        controller.copy_clip(ca).unwrap();
        let error = controller.paste_clip(audio, 0.0).unwrap_err();
        assert!(error.contains("Select a MIDI track"), "{error}");
        controller.copy_clips(&[ca, cb]).unwrap();
        // The second row lands on the audio track.
        let error = controller.paste_clip(b, 0.0).unwrap_err();
        assert!(error.contains("MIDI track"), "{error}");
        assert_eq!(starts(&controller, b), [BAR], "nothing changed");
    }

    #[test]
    fn time_range_copy_cut_delete_and_duplicate() {
        let (mut controller, [a, b, _], _) = setup();
        // Half a bar of each clip is in the range from 0.5 to 1.5 bars.
        let (start, end) = (BAR / 2.0, 1.5 * BAR);
        assert_eq!(controller.copy_range(&[a, b], start, end).unwrap(), 2);
        assert_eq!(
            controller.clipboard_text().as_deref(),
            Some("2 clips (1 bar)")
        );
        let copies = controller.duplicate_range(&[a, b], start, end).unwrap();
        assert_eq!(copies.len(), 2);
        assert_eq!(starts(&controller, a), [0.0, 1.5 * BAR]);
        assert_eq!(starts(&controller, b), [BAR, 1.5 * BAR + BAR / 2.0]);
        assert_eq!(controller.undo().unwrap(), "Duplicate time");

        controller.delete_range(&[a], start, end);
        let tempo = controller.settings().tempo;
        let clip = &controller.project().track(a).unwrap().clips[0];
        assert_eq!((clip.start(), clip.end(tempo)), (0.0, start));
        assert_eq!(controller.undo().unwrap(), "Delete time");

        assert_eq!(controller.cut_range(&[b], start, end).unwrap(), 1);
        assert_eq!(starts(&controller, b), [end]);
        assert_eq!(controller.undo().unwrap(), "Cut time");
        assert!(controller.copy_range(&[a], 3.0 * BAR, 4.0 * BAR).is_err());
    }

    #[test]
    fn delete_time_closes_the_gap_on_all_tracks_in_one_step() {
        use sounder_model::{AutomationOwner, AutomationTarget, automation::lane};

        let (mut controller, [a, b, _], [ca, _]) = setup();
        // A clip at bar 3 on a, a take at bar 3, a pan curve, master and
        // return points, a locator, a tempo point and a signature change.
        controller
            .insert_timeline_midi_clip(a, 2.0 * BAR, BAR)
            .unwrap();
        let mut take = controller.project().clip(ca).unwrap().1.clone();
        take.set_start(2.0 * BAR);
        controller.project.add_take(a, &[take]).unwrap();
        let ret = controller.add_return("");
        let owners = [
            AutomationOwner::Track(a),
            AutomationOwner::Master,
            AutomationOwner::Return(ret),
        ];
        for owner in owners {
            for (tick, value) in [(0.0, 0.0), (3.0 * BAR, 1.0)] {
                controller
                    .add_automation_point(owner, AutomationTarget::Pan, tick, value)
                    .unwrap();
            }
        }
        controller.add_locator(3.0 * BAR, "Chorus");
        controller.add_locator(1.25 * BAR, "Gone");
        controller.add_tempo_point(2.0 * BAR, 90.0, false).unwrap();
        controller
            .add_signature_change(4.0 * BAR, TimeSignature::new(3, 4).unwrap())
            .unwrap();
        let steps = controller.history_depth();

        // Delete bar 2 (from 1 to 2 bars).
        assert!(controller.delete_time(BAR, 2.0 * BAR));
        assert_eq!(controller.history_depth(), steps + 1);
        assert_eq!(starts(&controller, a), [0.0, BAR]);
        // The clip of b was in the range: it is gone.
        assert!(starts(&controller, b).is_empty());
        let track = controller.project().track(a).unwrap();
        assert_eq!(track.takes[0].clips[0].start(), BAR);
        for owner in owners {
            let lanes = controller.project().lanes(owner).unwrap();
            let pan = lane(lanes, AutomationTarget::Pan).unwrap();
            let ticks: Vec<f64> = pan.envelope.points().iter().map(|p| p.tick).collect();
            assert_eq!(ticks.last(), Some(&(2.0 * BAR)), "{owner:?}");
        }
        let song = controller.project().song();
        let locators: Vec<(f64, &str)> = song
            .locators
            .iter()
            .map(|l| (l.tick, l.name.as_str()))
            .collect();
        assert_eq!(locators, [(2.0 * BAR, "Chorus")]);
        assert_eq!(song.tempo[0].tick, BAR);
        assert_eq!(song.signatures[0].tick, 3.0 * BAR);

        assert_eq!(controller.undo().unwrap(), "Delete time (close the gap)");
        assert_eq!(starts(&controller, a), [0.0, 2.0 * BAR]);
        assert_eq!(starts(&controller, b), [BAR]);
    }

    #[test]
    fn delete_time_after_the_song_makes_no_undo_step() {
        let (mut controller, _, _) = setup();
        let steps = controller.history_depth();
        assert!(!controller.delete_time(8.0 * BAR, 9.0 * BAR));
        assert!(!controller.delete_time(BAR, BAR));
        assert_eq!(controller.history_depth(), steps);
    }

    #[test]
    fn insert_time_moves_later_clips_and_cuts_a_clip_over_the_place() {
        let (mut controller, [a, b, _], _) = setup();
        controller.insert_time(&[a, b], BAR / 2.0, BAR);
        // The clip on a is cut at half a bar, its second half moves one bar.
        assert_eq!(starts(&controller, a), [0.0, 1.5 * BAR]);
        assert_eq!(starts(&controller, b), [2.0 * BAR]);
        assert_eq!(controller.undo().unwrap(), "Insert time");
        assert_eq!(starts(&controller, a), [0.0]);
    }

    #[test]
    fn cut_clips_and_cut_device_fill_the_clipboards() {
        let (mut controller, [a, _, audio], [ca, _]) = setup();
        assert_eq!(controller.cut_clips(&[ca]).unwrap(), 1);
        assert!(starts(&controller, a).is_empty());
        assert_eq!(controller.undo().unwrap(), "Cut clips");
        let target = ChannelTarget::Track(audio);
        let eq = controller
            .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Eq))
            .unwrap();
        let name = controller.cut_device(eq).unwrap();
        assert!(controller.project().device(eq).is_none());
        assert_eq!(
            controller.clipboard_text(),
            Some(format!("1 clip (1 bar) · {name}"))
        );
    }

    #[test]
    fn clip_text_counts_bars() {
        let four = TimeSignature::new(4, 4).unwrap();
        assert_eq!(clips_text(1, BAR, four), "1 clip (1 bar)");
        assert_eq!(clips_text(3, 2.5 * BAR, four), "3 clips (2.5 bars)");
    }
}
