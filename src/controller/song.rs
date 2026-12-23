//! Song edits: locators, the tempo map, the groove pool, automation curves
//! and edits of more than one clip or automation point.
//!
//! Each edit is one undo step. A change of the tempo map compiles a new render
//! graph (the graph carries the tempo changes to the transport) and renders the
//! warped clips again for the tempo at their start.

use sounder_core::time::{MAX_TEMPO, MIN_TEMPO, TimeSignature};
use sounder_engine::TrackId;
use sounder_model::automation::lane_or_insert;
use sounder_model::{
    AutomationOwner, AutomationPoint, AutomationTarget, ClipGroove, ClipId, Groove, GrooveAmounts,
    Locator, POINT_EPSILON, SignatureChange, TempoPoint, TimelineContent,
};

use super::automation::ClipRef;
use super::{Controller, NoticeKind};

/// The longest groove pattern in grid steps.
pub const MAX_GROOVE_STEPS: usize = 64;

impl Controller {
    // --- Locators ---

    /// Add a locator at `tick`. An empty name gives "Locator N". Give its index.
    pub fn add_locator(&mut self, tick: f64, name: &str) -> usize {
        self.checkpoint("Add locator", None);
        let song = self.project.song_mut();
        let name = if name.trim().is_empty() {
            format!("Locator {}", song.locators.len() + 1)
        } else {
            name.trim().to_owned()
        };
        let tick = tick.max(0.0);
        song.locators.push(Locator { tick, name });
        song.sort();
        song.locators
            .iter()
            .rposition(|l| l.tick == tick)
            .unwrap_or_default()
    }

    /// Rename the locator at `index`.
    ///
    /// # Errors
    ///
    /// Gives a message if the locator does not exist or the name is empty.
    pub fn rename_locator(&mut self, index: usize, name: &str) -> Result<(), String> {
        self.locator(index)?;
        if name.trim().is_empty() {
            return Err("A locator needs a name.".into());
        }
        self.checkpoint("Rename locator", None);
        self.project.song_mut().locators[index].name = name.trim().to_owned();
        Ok(())
    }

    /// Move the locator at `index` to `tick`. Give its new index.
    ///
    /// # Errors
    ///
    /// Gives a message if the locator does not exist.
    pub fn move_locator(&mut self, index: usize, tick: f64) -> Result<usize, String> {
        let name = self.locator(index)?.name.clone();
        self.checkpoint("Move locator", Some(&format!("move locator {name}")));
        let song = self.project.song_mut();
        song.locators[index].tick = tick.max(0.0);
        song.sort();
        Ok(song
            .locators
            .iter()
            .position(|l| l.name == name && l.tick == tick.max(0.0))
            .unwrap_or_default())
    }

    /// Remove the locator at `index`.
    ///
    /// # Errors
    ///
    /// Gives a message if the locator does not exist.
    pub fn remove_locator(&mut self, index: usize) -> Result<(), String> {
        self.locator(index)?;
        self.checkpoint("Remove locator", None);
        self.project.song_mut().locators.remove(index);
        Ok(())
    }

    /// Go to the locator at `index`.
    ///
    /// # Errors
    ///
    /// Gives a message if the locator does not exist.
    pub fn locate_locator(&mut self, index: usize) -> Result<(), String> {
        let tick = self.locator(index)?.tick;
        self.locate(tick);
        Ok(())
    }

    /// Go to the next locator after the play position (`next`), or to the
    /// last one before it. Give the locator position in ticks.
    ///
    /// # Errors
    ///
    /// Gives a message if there is no such locator.
    pub fn jump_to_locator(&mut self, next: bool) -> Result<f64, String> {
        let position = self.settings.position;
        let song = self.project.song();
        let locator = if next {
            song.next_locator(position)
        } else {
            song.previous_locator(position)
        };
        let tick = locator.map(|l| l.tick).ok_or_else(|| {
            if next {
                "No locator after the play position.".to_owned()
            } else {
                "No locator before the play position.".to_owned()
            }
        })?;
        self.locate(tick);
        Ok(tick)
    }

    fn locator(&self, index: usize) -> Result<&Locator, String> {
        self.project
            .song()
            .locators
            .get(index)
            .ok_or_else(|| format!("Locator {} is gone. Select another locator.", index + 1))
    }

    // --- Tempo map ---

    /// Add a tempo point. A point at the same position gets the new values.
    /// Give its index.
    ///
    /// # Errors
    ///
    /// Gives a message if the tempo is not 20 to 999 BPM.
    pub fn add_tempo_point(&mut self, tick: f64, tempo: f64, ramp: bool) -> Result<usize, String> {
        check_tempo(tempo)?;
        self.checkpoint("Add tempo point", None);
        let tick = tick.max(0.0);
        let song = self.project.song_mut();
        song.tempo.retain(|p| (p.tick - tick).abs() > POINT_EPSILON);
        song.tempo.push(TempoPoint { tick, tempo, ramp });
        song.sort();
        let index = song
            .tempo
            .iter()
            .position(|p| p.tick == tick)
            .unwrap_or_default();
        self.tempo_map_changed();
        Ok(index)
    }

    /// Move the tempo point at `index` to `tick` with the tempo `tempo`. Give its new index.
    ///
    /// # Errors
    ///
    /// Gives a message if the point does not exist or the tempo is not valid.
    pub fn move_tempo_point(
        &mut self,
        index: usize,
        tick: f64,
        tempo: f64,
    ) -> Result<usize, String> {
        check_tempo(tempo)?;
        let ramp = self.tempo_point(index)?.ramp;
        self.checkpoint(
            "Move tempo point",
            Some(&format!("move tempo point {index}")),
        );
        let tick = tick.max(0.0);
        let song = self.project.song_mut();
        song.tempo.remove(index);
        song.tempo.retain(|p| (p.tick - tick).abs() > POINT_EPSILON);
        song.tempo.push(TempoPoint { tick, tempo, ramp });
        song.sort();
        let new_index = song
            .tempo
            .iter()
            .position(|p| p.tick == tick)
            .unwrap_or_default();
        self.tempo_map_changed();
        Ok(new_index)
    }

    /// Turn the ramp to the next tempo point on or off.
    ///
    /// # Errors
    ///
    /// Gives a message if the point does not exist.
    pub fn set_tempo_ramp(&mut self, index: usize, ramp: bool) -> Result<(), String> {
        self.tempo_point(index)?;
        self.checkpoint("Tempo ramp", None);
        self.project.song_mut().tempo[index].ramp = ramp;
        self.tempo_map_changed();
        Ok(())
    }

    /// Remove the tempo point at `index`.
    ///
    /// # Errors
    ///
    /// Gives a message if the point does not exist.
    pub fn remove_tempo_point(&mut self, index: usize) -> Result<(), String> {
        self.tempo_point(index)?;
        self.checkpoint("Remove tempo point", None);
        self.project.song_mut().tempo.remove(index);
        self.tempo_map_changed();
        Ok(())
    }

    /// Add a time signature change at the bar line at or after `tick`. Give its index.
    ///
    /// # Errors
    ///
    /// Gives a message if the time signature is not valid.
    pub fn add_signature_change(
        &mut self,
        tick: f64,
        signature: TimeSignature,
    ) -> Result<usize, String> {
        // The change starts on a bar line of the signature before it.
        let state = self.tempo_timeline_48k().state_at(tick.max(0.0));
        let bar = f64::from(state.signature.ticks_per_bar());
        let tick =
            state.bar_origin + ((tick.max(0.0) - state.bar_origin) / bar - 1e-9).ceil() * bar;
        self.checkpoint("Add time signature change", None);
        let song = self.project.song_mut();
        song.signatures
            .retain(|c| (c.tick - tick).abs() > POINT_EPSILON);
        song.signatures.push(SignatureChange {
            tick,
            numerator: signature.numerator(),
            denominator: signature.denominator(),
        });
        song.sort();
        let index = song
            .signatures
            .iter()
            .position(|c| c.tick == tick)
            .unwrap_or_default();
        self.tempo_map_changed();
        Ok(index)
    }

    /// Remove the time signature change at `index`.
    ///
    /// # Errors
    ///
    /// Gives a message if the change does not exist.
    pub fn remove_signature_change(&mut self, index: usize) -> Result<(), String> {
        if index >= self.project.song().signatures.len() {
            return Err(format!(
                "Time signature change {} is gone. Select another change.",
                index + 1
            ));
        }
        self.checkpoint("Remove time signature change", None);
        self.project.song_mut().signatures.remove(index);
        self.tempo_map_changed();
        Ok(())
    }

    /// Give the tempo (BPM) that plays: of the grid, or of the song at its position.
    pub fn tempo_at_position(&self) -> f64 {
        if self.is_grid_playing() {
            return self.play_tempo();
        }
        self.tempo_timeline_48k().tempo_at(self.settings.position)
    }

    fn tempo_point(&self, index: usize) -> Result<TempoPoint, String> {
        self.project
            .song()
            .tempo
            .get(index)
            .copied()
            .ok_or_else(|| format!("Tempo point {} is gone. Select another point.", index + 1))
    }

    /// Send the new tempo map to the engine and render the warped clips again.
    pub(super) fn tempo_map_changed(&mut self) {
        self.rebuild_graph();
        self.refresh_warp();
    }

    // --- Automation curves and point selections ---

    /// Set the curve of the segment after the point at `index`: 0 is a
    /// straight line, positive values start slow, negative values start fast.
    ///
    /// # Errors
    ///
    /// Gives a message if the lane or the point does not exist.
    pub fn set_automation_curve(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
        index: usize,
        curve: f32,
    ) -> Result<(), String> {
        let lane = self.lane_index(owner, target)?;
        let count = self
            .project
            .lanes(owner)
            .map_or(0, |l| l[lane].envelope.points().len());
        if index + 1 >= count {
            return Err(format!("Point {} has no segment after it.", index + 1));
        }
        self.checkpoint(
            "Automation curve",
            Some(&format!("automation curve {owner} {target} {index}")),
        );
        let lanes = self.lanes_mut(owner)?;
        lanes[lane].envelope.set_curve(index, curve);
        self.rebuild_graph();
        Ok(())
    }

    /// Remove the points at `indexes` from a lane.
    ///
    /// # Errors
    ///
    /// Gives a message if the lane does not exist.
    pub fn remove_automation_points(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
        indexes: &[usize],
    ) -> Result<(), String> {
        let lane = self.lane_index(owner, target)?;
        if indexes.is_empty() {
            return Ok(());
        }
        self.checkpoint("Remove automation points", None);
        let lanes = self.lanes_mut(owner)?;
        lanes[lane].envelope.remove_many(indexes);
        self.rebuild_graph();
        Ok(())
    }

    /// Move the points at `indexes` by `ticks` and `value` (in the units of
    /// the target). The values are clamped to the range of the target. Give the
    /// new indexes of the points.
    ///
    /// # Errors
    ///
    /// Gives a message if the lane does not exist.
    pub fn move_automation_points(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
        indexes: &[usize],
        ticks: f64,
        value: f32,
    ) -> Result<Vec<usize>, String> {
        let info = self
            .target_info(owner.channel(), target)
            .ok_or_else(|| format!("The {} has no {target}.", owner.channel()))?;
        let lane = self.lane_index(owner, target)?;
        let points = self
            .project
            .lanes(owner)
            .map_or_else(Vec::new, |l| l[lane].envelope.points().to_vec());
        let selected: Vec<&AutomationPoint> =
            indexes.iter().filter_map(|&i| points.get(i)).collect();
        // One shift for all points: the first point stops at tick 0, and the
        // points keep their distances.
        let first = selected
            .iter()
            .map(|p| p.tick)
            .fold(f64::INFINITY, f64::min);
        let ticks = if first.is_finite() {
            ticks.max(-first)
        } else {
            ticks
        };
        let moved: Vec<AutomationPoint> = selected
            .into_iter()
            .map(|p| AutomationPoint {
                tick: (p.tick + ticks).max(0.0),
                value: info.scale.clamp(p.value + value),
                curve: p.curve,
            })
            .collect();
        if moved
            .iter()
            .any(|p| !p.tick.is_finite() || !p.value.is_finite())
        {
            return Err(
                "The move is not valid. Give a number for the distance and the value.".into(),
            );
        }
        self.checkpoint(
            "Move automation points",
            Some(&format!("move automation points {owner} {target}")),
        );
        let lanes = self.lanes_mut(owner)?;
        let envelope = &mut lanes[lane].envelope;
        envelope.remove_many(indexes);
        let new = moved
            .into_iter()
            .filter_map(|point| envelope.insert(point).map(|_| point.tick))
            .collect::<Vec<_>>();
        let result = new
            .iter()
            .filter_map(|tick| {
                envelope
                    .points()
                    .iter()
                    .position(|p| (p.tick - tick).abs() <= POINT_EPSILON)
            })
            .collect();
        self.rebuild_graph();
        Ok(result)
    }

    /// Draw a line of points into a lane: the points between the first and
    /// the last tick of `points` go, then the new points come in. A missing
    /// lane is added. `merge` makes one undo step of a full drag.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner or the target does not exist.
    pub fn draw_automation(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
        points: &[(f64, f32)],
        merge: bool,
    ) -> Result<(), String> {
        let info = self
            .target_info(owner.channel(), target)
            .ok_or_else(|| format!("The {} has no {target}.", owner.channel()))?;
        self.project
            .lanes(owner)
            .ok_or_else(|| format!("The {owner} is gone. Select another one."))?;
        let (Some(first), Some(last)) = (
            points.iter().map(|p| p.0).reduce(f64::min),
            points.iter().map(|p| p.0).reduce(f64::max),
        ) else {
            return Ok(());
        };
        let key = format!("draw automation {owner} {target}");
        self.checkpoint("Draw automation", merge.then_some(key.as_str()));
        let lanes = self.lanes_mut(owner)?;
        let envelope = &mut lane_or_insert(lanes, target).envelope;
        envelope.clear_range(first - 2.0 * POINT_EPSILON, last);
        for &(tick, value) in points {
            envelope.insert(AutomationPoint::new(tick.max(0.0), info.scale.clamp(value)));
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Give the value that automation sets now for a target, or `None` if
    /// no lane plays it: the lane is missing, empty or off, the grid plays,
    /// or the track left the arrangement.
    pub fn automated_value(&self, owner: AutomationOwner, target: AutomationTarget) -> Option<f32> {
        let lane = sounder_model::automation::lane(self.project.lanes(owner)?, target)?;
        if lane.overridden {
            return None;
        }
        if self.is_grid_playing() {
            return None;
        }
        if let Some(track) = owner.track()
            && self.lane_status(track).is_some_and(|l| !l.arrangement)
        {
            return None;
        }
        lane.envelope
            .value_at(self.settings.position, target.is_toggle())
    }

    // --- Clip selections ---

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
        self.checkpoint("Delete clips", None);
        for id in ids {
            self.project.remove_clip(id);
        }
        self.rebuild_graph();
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
        self.checkpoint("Move clips", None);
        for (id, to, start) in moves {
            if let Some((_, mut clip)) = self.project.remove_clip(id) {
                clip.set_start(start);
                self.project.insert_clip(to, clip);
            }
        }
        self.rebuild_graph();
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
        self.checkpoint("Copy clips", None);
        let mut copies = Vec::new();
        for (id, to, start) in places {
            if let Some((_, clip)) = self.project.clip(id) {
                let mut clip = clip.clone();
                clip.id = self.project.new_clip_id();
                clip.set_start(start);
                copies.push(clip.id);
                self.project.insert_clip(to, clip);
            }
        }
        self.rebuild_graph();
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
        self.checkpoint("Delete clips (ripple)", None);
        for id in ids {
            self.project.remove_clip(*id);
        }
        let tracks: Vec<TrackId> = self.project.tracks().iter().map(|t| t.id).collect();
        for track in tracks {
            let gaps: Vec<(f64, f64)> = gaps
                .iter()
                .filter(|g| g.0 == track)
                .map(|g| (g.1, g.2))
                .collect();
            if gaps.is_empty() {
                continue;
            }
            let shifts: Vec<(ClipId, f64)> = self
                .project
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
                self.project
                    .change_clip(id, |clip| clip.set_start((clip.start() - shift).max(0.0)));
            }
        }
        self.rebuild_graph();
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
        self.checkpoint("Duplicate clips", None);
        let mut copies = Vec::new();
        for (track, mut clip) in clips {
            clip.id = self.project.new_clip_id();
            clip.set_start(clip.start() + shift);
            copies.push(clip.id);
            self.project.insert_clip(track, clip);
        }
        self.rebuild_graph();
        copies
    }

    // --- Groove pool ---

    /// Add a factory groove (see [`Groove::factory`]) to the groove pool. Give its index.
    ///
    /// # Errors
    ///
    /// Gives a message if the factory groove does not exist.
    pub fn add_factory_groove(&mut self, index: usize) -> Result<usize, String> {
        let groove = Groove::factory().into_iter().nth(index).ok_or_else(|| {
            format!(
                "Factory groove {} is not known. Select another groove.",
                index + 1
            )
        })?;
        self.checkpoint("Add groove", None);
        let grooves = &mut self.project.song_mut().grooves;
        grooves.push(groove);
        Ok(grooves.len() - 1)
    }

    /// Make a groove from the notes of a MIDI clip on a grid of `base` ticks
    /// with a pattern of `steps` grid steps, and add it to the groove pool.
    /// Give its index.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip or has no notes near the grid.
    pub fn extract_groove(
        &mut self,
        clip: ClipRef,
        base: f64,
        steps: usize,
    ) -> Result<usize, String> {
        if base <= 0.0 || steps == 0 || steps > MAX_GROOVE_STEPS {
            return Err(format!(
                "The grid must be more than 0 and the pattern 1 to {MAX_GROOVE_STEPS} steps."
            ));
        }
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let name = format!("Groove {}", self.project.song().grooves.len() + 1);
        let groove = Groove::extract(&name, midi.notes(), base, steps)
            .ok_or("The clip has no notes near the grid.")?;
        self.checkpoint("Extract groove", None);
        let grooves = &mut self.project.song_mut().grooves;
        grooves.push(groove);
        Ok(grooves.len() - 1)
    }

    /// Remove the groove at `index` from the groove pool.
    ///
    /// # Errors
    ///
    /// Gives a message if the groove does not exist.
    pub fn remove_groove(&mut self, index: usize) -> Result<(), String> {
        if index >= self.project.song().grooves.len() {
            return Err(format!(
                "Groove {} is not in the pool. Add a groove first.",
                index + 1
            ));
        }
        self.checkpoint("Remove groove", None);
        self.project.song_mut().grooves.remove(index);
        Ok(())
    }

    /// Give a MIDI clip the groove at pool index `index` as its live groove,
    /// or remove its live groove (`None`). The notes do not change: the engine
    /// plays them with the groove. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the groove does not exist or the clip is not a MIDI clip.
    pub fn set_live_groove(
        &mut self,
        clip: ClipRef,
        index: Option<usize>,
        amounts: GrooveAmounts,
    ) -> Result<(), String> {
        let groove = index
            .map(|index| {
                self.project
                    .song()
                    .grooves
                    .get(index)
                    .cloned()
                    .ok_or_else(|| {
                        format!(
                            "Groove {} is not in the pool. Add a groove first.",
                            index + 1
                        )
                    })
            })
            .transpose()?;
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let live = groove.map(|groove| ClipGroove { groove, amounts });
        let new = midi.with_groove(live);
        self.replace_midi_clip(clip, new, "Live groove");
        Ok(())
    }

    /// Write the groove at `index` into the notes of a MIDI clip ("commit").
    ///
    /// # Errors
    ///
    /// Gives a message if the groove does not exist or the clip is not a MIDI clip.
    pub fn commit_groove(
        &mut self,
        index: usize,
        clip: ClipRef,
        amounts: GrooveAmounts,
    ) -> Result<(), String> {
        let groove = self
            .project
            .song()
            .grooves
            .get(index)
            .cloned()
            .ok_or_else(|| {
                format!(
                    "Groove {} is not in the pool. Add a groove first.",
                    index + 1
                )
            })?;
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let mut notes = midi.notes().to_vec();
        groove.apply(&mut notes, amounts);
        self.set_notes(clip, notes, "Commit groove")?;
        self.notice(
            NoticeKind::Info,
            format!("The groove \"{}\" is in the clip now.", groove.name),
        );
        Ok(())
    }
}

/// Check a tempo of a tempo point.
fn check_tempo(tempo: f64) -> Result<(), String> {
    if (MIN_TEMPO..=MAX_TEMPO).contains(&tempo) {
        Ok(())
    } else {
        Err(format!("The tempo must be {MIN_TEMPO} to {MAX_TEMPO} BPM."))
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
mod tests {
    use std::sync::Arc;

    use sounder_core::midi::MidiEvent;
    use sounder_engine::RecordedEvent;
    use sounder_model::{MidiArrangementClip, MidiClip, Note};

    use super::*;
    use crate::controller::{NewTrack, offline_controller};

    fn note(start: f64, velocity: u8) -> Note {
        Note {
            start,
            length: 100.0,
            pitch: 60,
            velocity,
            chance: sounder_model::FULL_CHANCE,
            ..Default::default()
        }
    }

    fn midi_track_with_clip(controller: &mut Controller, notes: Vec<Note>) -> (TrackId, ClipId) {
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        let clip = controller
            .project
            .add_clip(
                track,
                "c",
                None,
                TimelineContent::Midi(MidiArrangementClip {
                    clip: Arc::new(MidiClip::new(notes, 3_840.0, false)),
                    start: 0.0,
                    length: 3_840.0,
                    offset: 0.0,
                }),
            )
            .unwrap();
        (track, clip)
    }

    #[test]
    fn locators_add_rename_jump_and_undo() {
        let mut controller = offline_controller();
        assert_eq!(controller.add_locator(7_680.0, ""), 0);
        assert_eq!(controller.add_locator(3_840.0, "Verse"), 0);
        assert_eq!(controller.project.song().locators[1].name, "Locator 1");
        controller.rename_locator(1, "Chorus").unwrap();
        assert!(controller.rename_locator(5, "x").is_err());
        controller.settings.position = 100.0;
        assert_eq!(controller.jump_to_locator(true), Ok(3_840.0));
        assert!(controller.jump_to_locator(false).is_err());
        assert_eq!(controller.move_locator(0, 10_000.0), Ok(1));
        controller.undo().unwrap();
        assert_eq!(controller.project.song().locators[0].name, "Verse");
    }

    #[test]
    fn tempo_points_and_signature_changes() {
        let mut controller = offline_controller();
        assert!(controller.add_tempo_point(0.0, 5.0, false).is_err());
        controller.add_tempo_point(7_680.0, 90.0, false).unwrap();
        controller.add_tempo_point(3_840.0, 100.0, true).unwrap();
        assert_eq!(controller.project.song().tempo[0].tempo, 100.0);
        // A point at the same position replaces the old one.
        controller.add_tempo_point(7_680.0, 80.0, false).unwrap();
        assert_eq!(controller.project.song().tempo.len(), 2);
        controller.settings.position = 8_000.0;
        assert_eq!(controller.tempo_at_position(), 80.0);
        // A signature change moves to the next bar line.
        let index = controller
            .add_signature_change(4_000.0, TimeSignature::new(3, 4).unwrap())
            .unwrap();
        assert_eq!(controller.project.song().signatures[index].tick, 7_680.0);
        controller.remove_tempo_point(0).unwrap();
        assert_eq!(controller.project.song().tempo.len(), 1);
    }

    #[test]
    fn capture_midi_makes_a_clip_of_played_notes() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        assert!(controller.capture_midi().is_err());
        let event = |tick: f64, event: MidiEvent| RecordedEvent {
            tick,
            event,
            overdub: None,
            captured: true,
            step: false,
            slot: false,
        };
        controller.add_recorded(
            track,
            event(
                4_000.0,
                MidiEvent::NoteOn {
                    pitch: 60,
                    velocity: 90,
                },
            ),
        );
        controller.add_recorded(track, event(4_400.0, MidiEvent::note_off(60)));
        assert!(controller.can_capture());
        assert_eq!(controller.capture_midi().map(|ids| ids.len()), Ok(1));
        let model = controller.project.track(track).unwrap();
        assert_eq!(model.clips.len(), 1);
        assert_eq!(model.clips[0].start(), 3_840.0);
        let TimelineContent::Midi(midi) = &model.clips[0].content else {
            panic!()
        };
        assert_eq!(midi.clip.notes().len(), 1);
        assert!(!controller.can_capture());
    }

    #[test]
    fn groove_extract_and_commit() {
        let mut controller = offline_controller();
        let played = vec![
            note(0.0, 110),
            note(260.0, 90),
            note(480.0, 110),
            note(740.0, 90),
        ];
        let (_, played_clip) = midi_track_with_clip(&mut controller, played);
        let (_, straight_clip) =
            midi_track_with_clip(&mut controller, vec![note(0.0, 100), note(240.0, 100)]);
        let groove = controller
            .extract_groove(ClipRef::Timeline(played_clip), 240.0, 2)
            .unwrap();
        controller
            .commit_groove(
                groove,
                ClipRef::Timeline(straight_clip),
                GrooveAmounts::default(),
            )
            .unwrap();
        let (_, midi) = controller
            .midi_clip(ClipRef::Timeline(straight_clip))
            .unwrap();
        assert!((midi.notes()[1].start - 260.0).abs() < 1e-3);
        assert_eq!(midi.notes()[1].velocity, 90);
        assert_eq!(controller.add_factory_groove(0), Ok(1));
        assert!(controller.add_factory_groove(99).is_err());
    }

    #[test]
    fn automation_curve_points_and_draw() {
        let mut controller = offline_controller();
        let owner = AutomationOwner::Master;
        let target = AutomationTarget::Volume;
        controller
            .draw_automation(
                owner,
                target,
                &[(0.0, 1.0), (960.0, 0.5), (1_920.0, 0.0)],
                false,
            )
            .unwrap();
        controller
            .set_automation_curve(owner, target, 0, 0.5)
            .unwrap();
        assert!(
            controller
                .set_automation_curve(owner, target, 2, 0.5)
                .is_err()
        );
        let moved = controller
            .move_automation_points(owner, target, &[1, 2], 480.0, 0.1)
            .unwrap();
        assert_eq!(moved.len(), 2);
        let points = controller.project.lanes(owner).unwrap()[0]
            .envelope
            .points()
            .to_vec();
        assert_eq!(points[0].curve, 0.5);
        assert_eq!(points[1].tick, 1_440.0);
        assert!((points[1].value - 0.6).abs() < 1e-6);
        controller
            .remove_automation_points(owner, target, &[0, 2])
            .unwrap();
        assert_eq!(
            controller.project.lanes(owner).unwrap()[0]
                .envelope
                .points()
                .len(),
            1
        );
        // The crossfader is a target of the master only.
        assert!(
            controller
                .target_info(
                    sounder_engine::ChannelTarget::Master,
                    AutomationTarget::Crossfader
                )
                .is_some()
        );
    }

    #[test]
    fn clip_selection_moves_duplicates_and_deletes() {
        let mut controller = offline_controller();
        let (a, first) = midi_track_with_clip(&mut controller, vec![note(0.0, 100)]);
        let (b, second) = midi_track_with_clip(&mut controller, vec![note(0.0, 100)]);
        controller.move_clips(&[first], 960.0, 1).unwrap();
        assert_eq!(controller.project.clip(first).unwrap().0, b);
        assert!(controller.move_clips(&[second], -1.0, 0).is_err());
        assert!(controller.move_clips(&[second], 0.0, 5).is_err());
        let copies = controller.duplicate_clips(&[first, second]);
        assert_eq!(copies.len(), 2);
        // The range is 0 to 4800 ticks: the copies start 4800 ticks later.
        assert_eq!(
            controller.project.clip(copies[0]).unwrap().1.start(),
            960.0 + 4_800.0
        );
        controller.delete_clips(&copies);
        assert!(controller.project.clip(copies[0]).is_none());
        assert!(controller.project.track(a).unwrap().clips.is_empty());
    }
    #[test]
    fn live_groove_keeps_the_notes_and_undo_removes_it() {
        let mut controller = offline_controller();
        let notes = vec![note(0.0, 100), note(240.0, 100)];
        let (_, clip) = midi_track_with_clip(&mut controller, notes.clone());
        controller.project.song_mut().grooves = vec![Groove::swing("Swing", 240.0, 0.66)];
        let clip_ref = ClipRef::Timeline(clip);
        controller
            .set_live_groove(clip_ref, Some(0), GrooveAmounts::default())
            .unwrap();
        let (_, midi) = controller.midi_clip(clip_ref).unwrap();
        assert_eq!(midi.groove().unwrap().groove.name, "Swing");
        assert_eq!(midi.notes()[1].start, 240.0);
        // The engine plays the second note later.
        let played = Arc::new(midi.clone()).played();
        assert!(played.notes()[1].start > 240.0);
        assert!(played.groove().is_none());
        assert!(
            controller
                .set_live_groove(clip_ref, Some(5), GrooveAmounts::default())
                .is_err()
        );
        controller.undo().unwrap();
        assert!(controller.midi_clip(clip_ref).unwrap().1.groove().is_none());
    }

    /// Give a controller with one MIDI track and clips of one bar at bars
    /// 1, 3 and 4, and a second MIDI track with a clip at bar 3.
    fn ripple_setup() -> (Controller, [TrackId; 2], [ClipId; 4]) {
        let mut controller = offline_controller();
        let a = controller.add_track(NewTrack::Midi(None), None).unwrap();
        let b = controller.add_track(NewTrack::Midi(None), None).unwrap();
        let clips = [(a, 0.0), (a, 2.0), (a, 3.0), (b, 2.0)].map(|(track, bar)| {
            controller
                .insert_timeline_midi_clip(track, bar * BAR, BAR)
                .unwrap()
        });
        (controller, [a, b], clips)
    }

    const BAR: f64 = 3_840.0;

    fn starts(controller: &Controller, track: TrackId) -> Vec<f64> {
        controller
            .project()
            .track(track)
            .unwrap()
            .clips
            .iter()
            .map(|c| c.start())
            .collect()
    }

    #[test]
    fn nudge_keys_move_the_clips_and_merge_into_one_undo_step() {
        let (mut controller, [a, b], [first, second, _, other]) = ripple_setup();
        let steps = controller.history_depth();
        for _ in 0..3 {
            controller.nudge_clips(&[second, other], 240.0, false);
        }
        assert_eq!(controller.history_depth(), steps + 1, "one undo step");
        assert_eq!(starts(&controller, a), [0.0, 2.0 * BAR + 720.0, 3.0 * BAR]);
        assert_eq!(starts(&controller, b), [2.0 * BAR + 720.0]);
        // A nudge before the timeline start stops at tick 0.
        assert_eq!(controller.nudge_clips(&[first], -480.0, false), 0.0);
        assert_eq!(controller.undo().unwrap(), "Nudge clips");
        assert_eq!(starts(&controller, a), [0.0, 2.0 * BAR, 3.0 * BAR]);
    }

    #[test]
    fn nudge_with_ripple_moves_the_later_clips_of_the_track() {
        let (mut controller, [a, b], [_, second, _, _]) = ripple_setup();
        assert_eq!(controller.nudge_clips(&[second], -BAR, true), -BAR);
        assert_eq!(starts(&controller, a), [0.0, BAR, 2.0 * BAR]);
        assert_eq!(starts(&controller, b), [2.0 * BAR], "other tracks stay");
    }

    #[test]
    fn ripple_delete_closes_the_gap_of_each_track() {
        let (mut controller, [a, b], [first, _, _, other]) = ripple_setup();
        controller.ripple_delete_clips(&[first, other]);
        assert_eq!(starts(&controller, a), [BAR, 2.0 * BAR]);
        assert!(starts(&controller, b).is_empty());
        assert_eq!(controller.undo().unwrap(), "Delete clips (ripple)");
        assert_eq!(starts(&controller, a), [0.0, 2.0 * BAR, 3.0 * BAR]);
    }

    #[test]
    fn ripple_move_moves_the_later_clips_and_stops_at_the_start() {
        let (mut controller, [a, b], [first, second, _, _]) = ripple_setup();
        controller.ripple_move_clips(&[second], BAR).unwrap();
        assert_eq!(starts(&controller, a), [0.0, 3.0 * BAR, 4.0 * BAR]);
        assert_eq!(starts(&controller, b), [2.0 * BAR]);
        assert!(controller.ripple_move_clips(&[first], -BAR).is_err());
        assert_eq!(controller.undo().unwrap(), "Move clips (ripple)");
    }

    #[test]
    fn gaps_before_a_tick_merge_when_they_overlap() {
        let gaps = [(0.0, 100.0), (50.0, 200.0), (300.0, 400.0)];
        assert_eq!(gap_before(&gaps, 250.0), 200.0);
        assert_eq!(gap_before(&gaps, 350.0), 250.0);
        assert_eq!(gap_before(&gaps, 1_000.0), 300.0);
    }

    #[test]
    fn copies_of_clips_keep_the_fades_and_the_envelopes() {
        let (mut controller, [a, b], [first, second, _, _]) = ripple_setup();
        let lane = sounder_model::AutomationLane::new(sounder_model::AutomationTarget::Volume);
        controller
            .project
            .clips_mut()
            .find(|c| c.id == second)
            .unwrap()
            .envelopes = vec![lane];
        let steps = controller.history_depth();
        let copies = controller
            .copy_clips_by(&[first, second], 4.0 * BAR, 1)
            .unwrap();
        assert_eq!(controller.history_depth(), steps + 1, "one undo step");
        assert_eq!(starts(&controller, a), [0.0, 2.0 * BAR, 3.0 * BAR]);
        assert_eq!(starts(&controller, b), [2.0 * BAR, 4.0 * BAR, 6.0 * BAR]);
        let source = controller.project.clip(second).unwrap().1.clone();
        let copy = controller.project.clip(copies[1]).unwrap().1;
        assert_eq!(copy.envelopes, source.envelopes);
        assert_eq!(copy.name, source.name);
        assert!(copies.iter().all(|id| ![first, second].contains(id)));
        assert_eq!(controller.undo().unwrap(), "Copy clips");
        assert_eq!(starts(&controller, b), [2.0 * BAR]);

        // No place for one of the clips: nothing changes.
        let steps = controller.history_depth();
        assert!(controller.copy_clips_by(&[first, second], -BAR, 0).is_err());
        assert!(controller.copy_clips_by(&[first], 0.0, 2).is_err());
        let audio = controller.add_track(NewTrack::Audio, None).unwrap();
        assert!(controller.copy_clips_by(&[first], 0.0, 2).is_err());
        assert!(starts(&controller, audio).is_empty());
        assert_eq!(controller.history_depth(), steps + 1, "only the new track");
    }
}
