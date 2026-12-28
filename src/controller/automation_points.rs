//! Edits of the points of an automation lane: the curve of a segment, and moves, deletes and
//! draws of more than one point. Each edit is one undo step.

use sounder_model::automation::lane_or_insert;
use sounder_model::{AutomationOwner, AutomationPoint, AutomationTarget, POINT_EPSILON};

use super::Controller;

impl Controller {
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
}

#[cfg(test)]
mod tests;
