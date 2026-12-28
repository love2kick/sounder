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
use super::undo::Step;
use super::{Controller, NoticeKind};

/// The longest groove pattern in grid steps.
pub const MAX_GROOVE_STEPS: usize = 64;

impl Controller {
    // --- Locators ---

    /// Add a locator at `tick`. An empty name gives "Locator N". Give its index.
    pub fn add_locator(&mut self, tick: f64, name: &str) -> usize {
        self.edit(Step::quiet("Add locator"), |project| {
            let song = project.song_mut();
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
        })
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
        self.edit(Step::quiet("Rename locator"), |project| {
            project.song_mut().locators[index].name = name.trim().to_owned();
        });
        Ok(())
    }

    /// Move the locator at `index` to `tick`. Give its new index.
    ///
    /// # Errors
    ///
    /// Gives a message if the locator does not exist.
    pub fn move_locator(&mut self, index: usize, tick: f64) -> Result<usize, String> {
        let name = self.locator(index)?.name.clone();
        let step = Step::quiet("Move locator").merge(format!("move locator {name}"));
        let index = self.edit(step, |project| {
            let song = project.song_mut();
            song.locators[index].tick = tick.max(0.0);
            song.sort();
            song.locators
                .iter()
                .position(|l| l.name == name && l.tick == tick.max(0.0))
                .unwrap_or_default()
        });
        Ok(index)
    }

    /// Remove the locator at `index`.
    ///
    /// # Errors
    ///
    /// Gives a message if the locator does not exist.
    pub fn remove_locator(&mut self, index: usize) -> Result<(), String> {
        self.locator(index)?;
        self.edit(Step::quiet("Remove locator"), |project| {
            project.song_mut().locators.remove(index);
        });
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
        let index = self.edit(Step::quiet("Add tempo point"), |project| {
            let tick = tick.max(0.0);
            let song = project.song_mut();
            song.tempo.retain(|p| (p.tick - tick).abs() > POINT_EPSILON);
            song.tempo.push(TempoPoint { tick, tempo, ramp });
            song.sort();
            song.tempo
                .iter()
                .position(|p| p.tick == tick)
                .unwrap_or_default()
        });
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
        let step = Step::quiet("Move tempo point").merge(format!("move tempo point {index}"));
        let new_index = self.edit(step, |project| {
            let tick = tick.max(0.0);
            let song = project.song_mut();
            song.tempo.remove(index);
            song.tempo.retain(|p| (p.tick - tick).abs() > POINT_EPSILON);
            song.tempo.push(TempoPoint { tick, tempo, ramp });
            song.sort();
            song.tempo
                .iter()
                .position(|p| p.tick == tick)
                .unwrap_or_default()
        });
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
        self.edit(Step::quiet("Tempo ramp"), |project| {
            project.song_mut().tempo[index].ramp = ramp;
        });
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
        self.edit(Step::quiet("Remove tempo point"), |project| {
            project.song_mut().tempo.remove(index);
        });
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
        let index = self.edit(Step::quiet("Add time signature change"), |project| {
            let song = project.song_mut();
            song.signatures
                .retain(|c| (c.tick - tick).abs() > POINT_EPSILON);
            song.signatures.push(SignatureChange {
                tick,
                numerator: signature.numerator(),
                denominator: signature.denominator(),
            });
            song.sort();
            song.signatures
                .iter()
                .position(|c| c.tick == tick)
                .unwrap_or_default()
        });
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
        self.edit(Step::quiet("Remove time signature change"), |project| {
            project.song_mut().signatures.remove(index);
        });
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
        let index = self.edit(Step::quiet("Add groove"), |project| {
            let grooves = &mut project.song_mut().grooves;
            grooves.push(groove);
            grooves.len() - 1
        });
        Ok(index)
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
        let index = self.edit(Step::quiet("Extract groove"), |project| {
            let grooves = &mut project.song_mut().grooves;
            grooves.push(groove);
            grooves.len() - 1
        });
        Ok(index)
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
        self.edit(Step::quiet("Remove groove"), |project| {
            project.song_mut().grooves.remove(index);
        });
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
mod tests;
