//! Edits of more than one timeline clip: move, copy, nudge, duplicate, and delete with or
//! without the gap. Each edit is one undo step.

use sounder_engine::TrackId;
use sounder_model::{ClipId, TimelineContent};

use super::Controller;
use super::undo::Step;

impl Controller {
    /// Remove the clips `ids` from the timeline. Missing clips are ignored.
    pub fn delete_clips(&mut self, ids: &[ClipId]) {
        let ids: Vec<ClipId> = ids
            .iter()
            .copied()
            .filter(|id| self.project.clip(*id).is_some())
            .collect();
        if ids.is_empty() {
            return;
        }
        self.edit(Step::graph("Delete clips"), |project| {
            for id in ids {
                project.remove_clip(id);
            }
        });
    }

    /// Move the clips `ids` by `ticks` on the timeline and by `tracks` rows
    /// (in the track order). Clips stay on tracks of their kind (audio or MIDI).
    ///
    /// # Errors
    ///
    /// Gives a message if a clip would go before the timeline start, to a row
    /// that does not exist, or to a track of the other kind.
    pub fn move_clips(&mut self, ids: &[ClipId], ticks: f64, tracks: isize) -> Result<(), String> {
        let moves = self.clip_places(ids, ticks, tracks)?;
        if moves.is_empty() {
            return Ok(());
        }
        self.edit(Step::graph("Move clips"), |project| {
            for (id, to, start) in moves {
                if let Some((_, mut clip)) = project.remove_clip(id) {
                    clip.set_start(start);
                    project.insert_clip(to, clip);
                }
            }
        });
        Ok(())
    }

    /// Put copies of the clips `ids` at the places that a move by `ticks` and
    /// by `tracks` rows gives: Ctrl+drag on the timeline. The clips stay. A
    /// copy has the fades and the envelopes of its clip. One undo step. Give
    /// the IDs of the copies in the order of `ids`.
    ///
    /// # Errors
    ///
    /// Gives a message in the same cases as [`Controller::move_clips`]. Then
    /// no clip changes.
    pub fn copy_clips_by(
        &mut self,
        ids: &[ClipId],
        ticks: f64,
        tracks: isize,
    ) -> Result<Vec<ClipId>, String> {
        let places = self.clip_places(ids, ticks, tracks)?;
        if places.is_empty() {
            return Ok(Vec::new());
        }
        let copies = self.edit(Step::graph("Copy clips"), |project| {
            let mut copies = Vec::new();
            for (id, to, start) in places {
                if let Some((_, clip)) = project.clip(id) {
                    let mut clip = clip.clone();
                    clip.id = project.new_clip_id();
                    clip.set_start(start);
                    copies.push(clip.id);
                    project.insert_clip(to, clip);
                }
            }
            copies
        });
        Ok(copies)
    }

    /// Give the track and the start of each clip of `ids` after a move by
    /// `ticks` and by `tracks` rows.
    ///
    /// # Errors
    ///
    /// Gives a message if a clip does not exist or has no place there.
    fn clip_places(
        &self,
        ids: &[ClipId],
        ticks: f64,
        tracks: isize,
    ) -> Result<Vec<(ClipId, TrackId, f64)>, String> {
        let order: Vec<TrackId> = self.project.tracks().iter().map(|t| t.id).collect();
        let mut places = Vec::new();
        for &id in ids {
            let (track, clip) = self
                .project
                .clip(id)
                .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
            let start = clip.start() + ticks;
            if start < 0.0 {
                return Err("The clips cannot go before the timeline start.".into());
            }
            let row = order.iter().position(|t| *t == track).unwrap_or_default() as isize + tracks;
            let to = usize::try_from(row)
                .ok()
                .and_then(|row| order.get(row))
                .copied()
                .ok_or("The clips cannot go below the last track or above the first track.")?;
            let is_midi = matches!(clip.content, TimelineContent::Midi(_));
            if self
                .project
                .track(to)
                .is_none_or(|t| t.is_midi() != is_midi)
            {
                return Err("A MIDI clip needs a MIDI track, an audio clip an audio track.".into());
            }
            places.push((id, to, start));
        }
        Ok(places)
    }

    /// Move the clips `ids` by `ticks` on their tracks: the clip nudge keys.
    /// The first clip stops at the timeline start. With `ripple`, the later
    /// clips of each track move with them. The nudges of one selection that
    /// come fast one after the other give one undo step. Give the distance of
    /// the move in ticks: 0 if the clips do not move.
    pub fn nudge_clips(&mut self, ids: &[ClipId], ticks: f64, ripple: bool) -> f64 {
        let mut ids: Vec<ClipId> = ids
            .iter()
            .copied()
            .filter(|id| self.project.clip(*id).is_some())
            .collect();
        ids.sort_by_key(|id| id.0);
        ids.dedup();
        let moving = self.moving_clips(&ids, ripple);
        let first = moving
            .iter()
            .filter_map(|id| self.project.clip(*id).map(|(_, c)| c.start()))
            .fold(f64::INFINITY, f64::min);
        let ticks = ticks.max(-first);
        if ids.is_empty() || !ticks.is_finite() || ticks.abs() < 1e-9 {
            return 0.0;
        }
        let key = format!("nudge {ids:?} {ripple}");
        self.checkpoint("Nudge clips", Some(&key));
        self.shift_clips(&moving, ticks);
        ticks
    }

    /// Remove the clips `ids`, and close their gaps: the later clips of
    /// their tracks move earlier by the length that went away.
    pub fn ripple_delete_clips(&mut self, ids: &[ClipId]) {
        let tempo = self.settings.tempo;
        let mut gaps: Vec<(TrackId, f64, f64)> = ids
            .iter()
            .filter_map(|id| self.project.clip(*id))
            .map(|(track, clip)| (track, clip.start(), clip.end(tempo)))
            .collect();
        if gaps.is_empty() {
            return;
        }
        gaps.sort_by(|a, b| a.1.total_cmp(&b.1));
        self.edit(Step::graph("Delete clips (ripple)"), |project| {
            for id in ids {
                project.remove_clip(*id);
            }
            let tracks: Vec<TrackId> = project.tracks().iter().map(|t| t.id).collect();
            for track in tracks {
                let gaps: Vec<(f64, f64)> = gaps
                    .iter()
                    .filter(|g| g.0 == track)
                    .map(|g| (g.1, g.2))
                    .collect();
                if gaps.is_empty() {
                    continue;
                }
                let shifts: Vec<(ClipId, f64)> = project
                    .track(track)
                    .map(|t| {
                        t.clips
                            .iter()
                            .map(|c| (c.id, gap_before(&gaps, c.start())))
                            .filter(|(_, shift)| *shift > 0.0)
                            .collect()
                    })
                    .unwrap_or_default();
                for (id, shift) in shifts {
                    project.change_clip(id, |clip| clip.set_start((clip.start() - shift).max(0.0)));
                }
            }
        });
    }

    /// Move the clips `ids` by `ticks` on their tracks, and the later clips of
    /// each track with them (a move with "Ripple" on).
    ///
    /// # Errors
    ///
    /// Gives a message if a clip would go before the timeline start.
    pub fn ripple_move_clips(&mut self, ids: &[ClipId], ticks: f64) -> Result<(), String> {
        let moving = self.moving_clips(ids, true);
        if moving
            .iter()
            .filter_map(|id| self.project.clip(*id))
            .any(|(_, c)| c.start() + ticks < 0.0)
        {
            return Err("The clips cannot go before the timeline start.".into());
        }
        if moving.is_empty() || ticks == 0.0 {
            return Ok(());
        }
        self.checkpoint("Move clips (ripple)", None);
        self.shift_clips(&moving, ticks);
        Ok(())
    }

    /// Give the clips `ids`, and with `ripple` also the clips of their tracks
    /// that start after the first of them.
    fn moving_clips(&self, ids: &[ClipId], ripple: bool) -> Vec<ClipId> {
        let mut moving: Vec<ClipId> = ids
            .iter()
            .copied()
            .filter(|id| self.project.clip(*id).is_some())
            .collect();
        if ripple {
            for track in self.project.tracks() {
                let first = track
                    .clips
                    .iter()
                    .filter(|c| ids.contains(&c.id))
                    .map(|c| c.start())
                    .reduce(f64::min);
                if let Some(first) = first {
                    moving.extend(
                        track
                            .clips
                            .iter()
                            .filter(|c| c.start() > first && !ids.contains(&c.id))
                            .map(|c| c.id),
                    );
                }
            }
        }
        moving
    }

    /// Move the clips `ids` by `ticks` on their tracks.
    fn shift_clips(&mut self, ids: &[ClipId], ticks: f64) {
        for id in ids {
            self.project
                .change_clip(*id, |clip| clip.set_start((clip.start() + ticks).max(0.0)));
        }
        self.rebuild_graph();
    }

    /// Put copies of the clips `ids` directly after the end of the selection,
    /// on the same tracks. Give the IDs of the copies.
    pub fn duplicate_clips(&mut self, ids: &[ClipId]) -> Vec<ClipId> {
        let tempo = self.settings.tempo;
        let clips: Vec<_> = ids
            .iter()
            .filter_map(|id| self.project.clip(*id))
            .map(|(track, clip)| (track, clip.clone()))
            .collect();
        let (Some(start), Some(end)) = (
            clips.iter().map(|(_, c)| c.start()).reduce(f64::min),
            clips.iter().map(|(_, c)| c.end(tempo)).reduce(f64::max),
        ) else {
            return Vec::new();
        };
        let shift = end - start;
        self.edit(Step::graph("Duplicate clips"), |project| {
            let mut copies = Vec::new();
            for (track, mut clip) in clips {
                clip.id = project.new_clip_id();
                clip.set_start(clip.start() + shift);
                copies.push(clip.id);
                project.insert_clip(track, clip);
            }
            copies
        })
    }
}

/// Give the length of the gaps `gaps` (start and end ticks) before `tick`:
/// the distance that a clip at `tick` moves when the gaps close.
fn gap_before(gaps: &[(f64, f64)], tick: f64) -> f64 {
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for &(start, end) in gaps {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
        .iter()
        .map(|(start, end)| (end.min(tick) - start).max(0.0))
        .sum()
}

#[cfg(test)]
mod tests;
