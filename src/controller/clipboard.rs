//! The clipboard of the Arrangement view: copy, cut and paste of clips and of
//! time ranges, and the edits of a time range (delete, duplicate).
//!
//! A copy keeps the rows of its clips: a paste on a track puts the clips of
//! the first copied track there and the other clips on the tracks below it.

use sounder_core::time::TimeSignature;
use sounder_engine::{DeviceId, TrackId};
use sounder_model::{ClipId, TimelineClip, TimelineContent, TrackModel};

use super::Controller;
use super::undo::Step;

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
        let map = self.tempo_timeline_48k();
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
                if clip.start() >= end || clip.end_on(&map) <= start {
                    continue;
                }
                let Some(mut part) = clip.part(start, end, &map) else {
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
        let ids = self.edit(Step::graph(label), |project| {
            let mut ids = Vec::new();
            for ((_, mut clip), to) in copy.clips.into_iter().zip(places) {
                clip.id = project.new_clip_id();
                clip.set_start(at.max(0.0) + clip.start());
                ids.push(clip.id);
                project.insert_clip(to, clip);
            }
            ids
        });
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
        self.edit(Step::graph("Cut clips"), |project| {
            for id in ids {
                project.remove_clip(*id);
            }
        });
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
        let map = self.tempo_timeline_48k();
        let has_clips = tracks.iter().any(|t| {
            self.project.track(*t).is_some_and(|model| {
                model
                    .clips
                    .iter()
                    .any(|c| c.start() < end && c.end_on(&map) > start)
            })
        });
        if has_clips && end > start {
            self.clear_ranges(tracks, start, end, "Delete time");
        }
    }

    fn clear_ranges(&mut self, tracks: &[TrackId], start: f64, end: f64, label: &str) {
        self.checkpoint(label, None);
        let map = self.tempo_timeline_48k();
        for track in tracks {
            self.project.clear_range(*track, start, end, &map);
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
        let map = self.tempo_timeline_48k();
        let changes = |track: &TrackModel| {
            let later = |clips: &[TimelineClip]| clips.iter().any(|c| c.end_on(&map) > at);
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
        self.edit(Step::graph("Insert time"), |project| {
            project.insert_time(&tracks, at, length, &map);
        });
    }

    /// Delete the time from `start` to `end` ticks on the full song and close
    /// the gap: the content of all tracks in the range goes, and all later
    /// clips, automation points, locators, tempo points and time signature
    /// changes move earlier. One undo step. Give `false` if nothing comes at
    /// or after `start`.
    pub fn delete_time(&mut self, start: f64, end: f64) -> bool {
        self.edit_time("Delete time (close the gap)", |project, time| {
            project.delete_time(start.max(0.0), end, time)
        })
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

#[cfg(test)]
mod tests;
