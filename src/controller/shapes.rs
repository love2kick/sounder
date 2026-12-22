//! Automation shapes, and the scale and the stretch of automation points.
//!
//! A shape writes normal points: the user can change each of them later.

use sounder_model::automation::{lane, lane_or_insert};
use sounder_model::{AutomationOwner, AutomationPoint, AutomationTarget};

use super::{Controller, ValueScale};

/// The shortest cycle of a shape in ticks.
const MIN_CYCLE: f64 = 30.0;

/// The most points that one shape writes.
const MAX_POINTS: usize = 20_000;

/// The points of one cycle of a sine.
const SINE_POINTS: u32 = 16;

/// The samples of one cycle of a shape on a stepped parameter.
const HOLD_SAMPLES: u32 = 64;

/// A shape of an automation curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomationShape {
    /// One line from the low to the high value over the full range.
    RampUp,
    /// One line from the high to the low value over the full range.
    RampDown,
    /// Each cycle goes from the low to the high value and jumps back.
    Saw,
    /// Each cycle goes up in its first half and down in its second half.
    Triangle,
    /// Each cycle is a sine that starts in the middle and goes up.
    Sine,
    /// Each cycle is high in its first half and low in its second half.
    Square,
    /// Each cycle drops to the low value and comes back in three quarters of
    /// its length: the sound of a side-chain compressor.
    Pump,
}

impl AutomationShape {
    /// All shapes in the order of the menu.
    pub const ALL: [Self; 7] = [
        Self::RampUp,
        Self::RampDown,
        Self::Saw,
        Self::Triangle,
        Self::Sine,
        Self::Square,
        Self::Pump,
    ];

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::RampUp => "Ramp up",
            Self::RampDown => "Ramp down",
            Self::Saw => "Saw",
            Self::Triangle => "Triangle",
            Self::Sine => "Sine",
            Self::Square => "Square",
            Self::Pump => "Pump",
        }
    }

    /// Tell if the shape repeats with a cycle length. A ramp does not.
    pub fn repeats(self) -> bool {
        !matches!(self, Self::RampUp | Self::RampDown)
    }

    /// Give the points of one cycle of `length` ticks: the tick, the level
    /// from 0 (low) to 1 (high) and the curve of the segment after it. A jump
    /// takes the last tick before it.
    fn cycle(self, length: f64) -> Vec<(f64, f32, f32)> {
        let last = length - 1.0;
        match self {
            Self::RampUp | Self::Saw => vec![(0.0, 0.0, 0.0), (last, 1.0, 0.0)],
            Self::RampDown => vec![(0.0, 1.0, 0.0), (last, 0.0, 0.0)],
            Self::Triangle => vec![(0.0, 0.0, 0.0), (length / 2.0, 1.0, 0.0)],
            Self::Sine => (0..SINE_POINTS)
                .map(|i| {
                    let part = f64::from(i) / f64::from(SINE_POINTS);
                    let level = 0.5 + 0.5 * (std::f64::consts::TAU * part).sin();
                    (length * part, level as f32, 0.0)
                })
                .collect(),
            Self::Square => {
                let half = length / 2.0;
                vec![
                    (0.0, 1.0, 0.0),
                    (half - 1.0, 1.0, 0.0),
                    (half, 0.0, 0.0),
                    (last, 0.0, 0.0),
                ]
            }
            Self::Pump => vec![
                (0.0, 0.0, -0.1),
                (length * 0.75, 1.0, 0.0),
                (last, 1.0, 0.0),
            ],
        }
    }
}

/// The value that stays the same when points are scaled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScaleFrom {
    /// The highest value: the depth below it changes.
    Top,
    /// The middle between the highest and the lowest value.
    #[default]
    Middle,
    /// The lowest value: the height above it changes.
    Bottom,
}

/// Where a shape goes and how it looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeEdit {
    /// The shape.
    pub shape: AutomationShape,
    /// The start and the end in ticks.
    pub range: (f64, f64),
    /// The length of one cycle in ticks. A ramp ignores it.
    pub cycle: f64,
    /// The low and the high value in the units of the target, or `None` for
    /// [`Controller::shape_values`].
    pub values: Option<(f32, f32)>,
}

impl Controller {
    /// Give the low and the high value that a shape of a lane gets in the
    /// range from `start` to `end` ticks, or `None` for a target that is gone.
    ///
    /// They are the lowest and the highest value of the lane there. A flat
    /// lane gives the bottom of the scale and its value: a shape on a volume
    /// is then never louder than the volume was. A flat pan gives the full
    /// width, a flat lane at the bottom the full scale.
    pub fn shape_values(
        &self,
        owner: AutomationOwner,
        target: AutomationTarget,
        (start, end): (f64, f64),
    ) -> Option<(f32, f32)> {
        let scale = self.target_info(owner.channel(), target)?.scale;
        let base = self.target_value(owner.channel(), target)?;
        let envelope = lane(self.project.lanes(owner)?, target).map(|l| &l.envelope);
        let at = |tick: f64| {
            envelope
                .and_then(|e| e.value_at(tick, scale.holds()))
                .unwrap_or(base)
        };
        let inside = envelope
            .iter()
            .flat_map(|e| e.points())
            .filter(|p| p.tick > start && p.tick < end)
            .map(|p| p.value);
        let (low, high) = inside
            .chain([at(start), at(end)])
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), v| {
                (low.min(v), high.max(v))
            });
        if scale.position_of(high) - scale.position_of(low) > 0.001 {
            return Some((low, high));
        }
        Some(match scale {
            ValueScale::Pan | ValueScale::Toggle => (scale.value_at(0.0), scale.value_at(1.0)),
            _ if scale.position_of(high) < 0.01 => (scale.value_at(0.0), scale.value_at(1.0)),
            _ => (scale.value_at(0.0), high),
        })
    }

    /// Write a shape into a range of a lane: normal points in one undo step.
    /// The points of the range go, the values outside the range do not
    /// change. A missing lane is added with the value of the fader or the knob.
    ///
    /// # Errors
    ///
    /// Gives a message if the target does not exist, or the range or the
    /// cycle is not valid.
    pub fn write_automation_shape(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
        edit: ShapeEdit,
    ) -> Result<(), String> {
        let gone = || format!("The {} has no {target}.", owner.channel());
        let scale = self
            .target_info(owner.channel(), target)
            .ok_or_else(gone)?
            .scale;
        let base = self
            .target_value(owner.channel(), target)
            .ok_or_else(gone)?;
        let (start, end) = edit.range;
        if !(start.is_finite() && end.is_finite() && start >= 0.0 && end - start >= MIN_CYCLE) {
            return Err("The range of the shape is too short. Select a longer range.".into());
        }
        let cycle = if edit.shape.repeats() {
            edit.cycle
        } else {
            end - start
        };
        if !(cycle.is_finite() && cycle >= MIN_CYCLE) {
            return Err("The cycle of the shape is too short. Use 1/32 of a beat or more.".into());
        }
        let (low, high) = edit
            .values
            .or_else(|| self.shape_values(owner, target, edit.range))
            .ok_or_else(gone)?;
        if !(low.is_finite() && high.is_finite()) {
            return Err("The low and the high value must be numbers.".into());
        }
        let (low, high) = (scale.clamp(low), scale.clamp(high));
        let points = shape_points(edit.shape, (start, end), cycle, (low, high), scale)?;
        self.project
            .lanes(owner)
            .ok_or_else(|| format!("The {owner} is gone. Select another one."))?;
        self.checkpoint("Automation shape", None);
        let envelope = &mut lane_or_insert(self.lanes_mut(owner)?, target).envelope;
        envelope.replace_range((start, end), &points, base, scale.holds());
        self.rebuild_graph();
        Ok(())
    }

    /// Scale the values of the points at `indexes` by `factor` on the scale of
    /// the lane, from the value that `from` names. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the lane or the points do not exist, or the factor
    /// is not valid.
    pub fn scale_automation_points(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
        indexes: &[usize],
        factor: f32,
        from: ScaleFrom,
    ) -> Result<(), String> {
        check_factor(f64::from(factor))?;
        let scale = self
            .target_info(owner.channel(), target)
            .ok_or_else(|| format!("The {} has no {target}.", owner.channel()))?
            .scale;
        let (lane, points) = self.selected_points(owner, target, indexes)?;
        let positions = || points.iter().map(|(_, p)| scale.position_of(p.value));
        let low = positions().fold(f32::INFINITY, f32::min);
        let high = positions().fold(f32::NEG_INFINITY, f32::max);
        let fixed = match from {
            ScaleFrom::Top => high,
            ScaleFrom::Middle => (low + high) / 2.0,
            ScaleFrom::Bottom => low,
        };
        self.checkpoint("Scale automation points", None);
        let envelope = &mut self.lanes_mut(owner)?[lane].envelope;
        for (index, point) in points {
            let position = scale.position_of(point.value);
            if position == fixed {
                continue;
            }
            let value = scale.value_at(fixed + (position - fixed) * factor);
            envelope.move_point(index, AutomationPoint { value, ..point });
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Stretch the points at `indexes` in time by `factor` from the first of
    /// them. The other points that the stretched points cover go. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the lane or the points do not exist, or the factor
    /// is not valid.
    pub fn stretch_automation_points(
        &mut self,
        owner: AutomationOwner,
        target: AutomationTarget,
        indexes: &[usize],
        factor: f64,
    ) -> Result<(), String> {
        check_factor(factor)?;
        let (lane, points) = self.selected_points(owner, target, indexes)?;
        let first = points.first().map_or(0.0, |(_, p)| p.tick);
        let last = points.last().map_or(first, |(_, p)| p.tick);
        self.checkpoint("Stretch automation points", None);
        let envelope = &mut self.lanes_mut(owner)?[lane].envelope;
        envelope.remove_many(&points.iter().map(|(i, _)| *i).collect::<Vec<_>>());
        envelope.clear_range(first, first + (last - first) * factor);
        for (_, point) in points {
            envelope.insert(AutomationPoint {
                tick: first + (point.tick - first) * factor,
                ..point
            });
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Give the lane index and the points at `indexes` with their indexes, sorted.
    fn selected_points(
        &self,
        owner: AutomationOwner,
        target: AutomationTarget,
        indexes: &[usize],
    ) -> Result<(usize, Vec<(usize, AutomationPoint)>), String> {
        let lane = self.lane_index(owner, target)?;
        let points = self
            .project
            .lanes(owner)
            .map_or(&[][..], |lanes| lanes[lane].envelope.points());
        let mut indexes = indexes.to_vec();
        indexes.sort_unstable();
        indexes.dedup();
        let selected: Vec<_> = indexes
            .into_iter()
            .filter_map(|i| points.get(i).map(|p| (i, *p)))
            .collect();
        if selected.len() < 2 {
            return Err("Select two or more points first (Shift+drag on the lane).".into());
        }
        Ok((lane, selected))
    }
}

/// Check the factor of a scale or a stretch.
fn check_factor(factor: f64) -> Result<(), String> {
    if factor.is_finite() && factor > 0.0 {
        Ok(())
    } else {
        Err("The factor must be a number above 0.".into())
    }
}

/// Give the points of a shape from `start` past `end`, with the values from
/// `low` to `high` on `scale`.
fn shape_points(
    shape: AutomationShape,
    (start, end): (f64, f64),
    cycle: f64,
    (low, high): (f32, f32),
    scale: ValueScale,
) -> Result<Vec<AutomationPoint>, String> {
    let (bottom, top) = (scale.position_of(low), scale.position_of(high));
    // The ends of the shape have the exact values.
    let value = |level: f32| match level {
        0.0 => low,
        1.0 => high,
        _ => scale.value_at(bottom + (top - bottom) * level),
    };
    let one: Vec<(f64, f32, f32)> = if scale.holds() {
        held_cycle(shape, cycle)
    } else {
        shape.cycle(cycle)
    };
    let cycles = ((end - start) / cycle - 1e-9).ceil().max(1.0) as usize;
    if cycles.saturating_mul(one.len()) > MAX_POINTS {
        return Err(
            "The shape has too many points. Select a shorter range or a longer cycle.".into(),
        );
    }
    // One cycle more: the last segment of the range goes to its first point.
    let points = (0..=cycles).flat_map(|n| {
        let at = start + n as f64 * cycle;
        one.iter()
            .map(move |&(tick, level, curve)| (at + tick, level, curve))
    });
    let mut out: Vec<AutomationPoint> = Vec::new();
    for (tick, level, curve) in points {
        let value = value(level);
        // A held value needs a point only where it changes.
        if scale.holds() && out.last().is_some_and(|p| p.value == value) {
            continue;
        }
        out.push(AutomationPoint { tick, value, curve });
    }
    Ok(out)
}

/// Give one cycle of a shape as held steps: the level of the shape in the
/// middle of each step.
fn held_cycle(shape: AutomationShape, cycle: f64) -> Vec<(f64, f32, f32)> {
    let points = shape.cycle(cycle);
    let next = points.first().map_or(0.0, |p| p.1);
    let envelope = sounder_model::Envelope::new(
        points
            .iter()
            .map(|&(tick, value, curve)| AutomationPoint { tick, value, curve })
            .chain([AutomationPoint::new(cycle, next)])
            .collect(),
    );
    (0..HOLD_SAMPLES)
        .map(|i| {
            let tick = cycle * f64::from(i) / f64::from(HOLD_SAMPLES);
            let middle = tick + cycle * 0.5 / f64::from(HOLD_SAMPLES);
            let level = envelope.value_at(middle, false).unwrap_or_default();
            (tick, level, 0.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use sounder_model::TrackId;

    use super::*;
    use crate::controller::{NewTrack, offline_controller};

    const BEAT: f64 = 960.0;
    const VOLUME: AutomationTarget = AutomationTarget::Volume;

    fn setup() -> (Controller, AutomationOwner) {
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Midi(None), None).unwrap();
        (c, AutomationOwner::Track(track))
    }

    fn edit(shape: AutomationShape, range: (f64, f64)) -> ShapeEdit {
        ShapeEdit {
            shape,
            range,
            cycle: BEAT,
            values: Some((0.25, 1.0)),
        }
    }

    fn value(c: &Controller, owner: AutomationOwner, tick: f64) -> f32 {
        let lane = lane(c.project().lanes(owner).unwrap(), VOLUME).unwrap();
        lane.envelope.value_at(tick, false).unwrap()
    }

    #[test]
    fn each_shape_has_its_values_and_keeps_the_values_outside() {
        for owner in [AutomationOwner::Track(TrackId(1)), AutomationOwner::Master] {
            for shape in AutomationShape::ALL {
                let (mut c, _) = setup();
                c.add_automation_point(owner, VOLUME, 0.0, 0.5).unwrap();
                c.add_automation_point(owner, VOLUME, 8.0 * BEAT, 0.9)
                    .unwrap();
                let old = |tick: f64| 0.5 + 0.4 * (tick / (8.0 * BEAT)).min(1.0) as f32;
                let before = c.project_file_text();
                let range = (2.0 * BEAT, 4.0 * BEAT);
                c.write_automation_shape(owner, VOLUME, edit(shape, range))
                    .unwrap();
                for tick in [0.0, BEAT, range.0, range.1, range.1 + 1.0, 9.0 * BEAT] {
                    let now = value(&c, owner, tick);
                    assert!((now - old(tick)).abs() < 1e-3, "{shape:?} {tick}: {now}");
                }
                // The values at parts of the first cycle (a ramp: of the range).
                let (first, middle, last) = match shape {
                    AutomationShape::RampUp | AutomationShape::Saw => (0.25, None, 1.0),
                    AutomationShape::RampDown => (1.0, None, 0.25),
                    AutomationShape::Triangle => (0.25, Some(1.0), 0.25),
                    AutomationShape::Sine => (f32::NAN, None, f32::NAN),
                    AutomationShape::Square => (1.0, Some(0.25), 0.25),
                    AutomationShape::Pump => (0.25, None, 1.0),
                };
                let length = if shape.repeats() { BEAT } else { 2.0 * BEAT };
                let near = |tick: f64, wanted: f32| {
                    let now = value(&c, owner, tick);
                    assert!(
                        wanted.is_nan() || (now - wanted).abs() < 0.02,
                        "{shape:?} {tick}: {now} {wanted}"
                    );
                };
                near(range.0 + 1.0, first);
                near(range.0 + length - 2.0, last);
                if let Some(middle) = middle {
                    near(range.0 + length / 2.0, middle);
                }
                assert!(c.undo().is_ok());
                assert_eq!(c.project_file_text(), before);
            }
        }
    }

    #[test]
    fn a_shape_on_a_new_lane_uses_the_fader_as_its_high_value() {
        let (mut c, owner) = setup();
        let (low, high) = c.shape_values(owner, VOLUME, (0.0, BEAT)).unwrap();
        assert_eq!((low, high), (0.0, 1.0));
        c.write_automation_shape(
            owner,
            VOLUME,
            ShapeEdit {
                values: None,
                ..edit(AutomationShape::Pump, (BEAT, 3.0 * BEAT))
            },
        )
        .unwrap();
        assert_eq!(value(&c, owner, 0.0), 1.0);
        assert!(value(&c, owner, BEAT + 1.0) < 0.01);
        assert_eq!(value(&c, owner, 9.0 * BEAT), 1.0);
        let pan = AutomationTarget::Pan;
        assert_eq!(c.shape_values(owner, pan, (0.0, BEAT)), Some((-1.0, 1.0)));
    }

    #[test]
    fn a_clip_envelope_and_a_toggle_take_shapes() {
        let (mut c, owner) = setup();
        let AutomationOwner::Track(track) = owner else {
            panic!("a track");
        };
        let clip = c.insert_timeline_midi_clip(track, 0.0, 4.0 * BEAT).unwrap();
        let clip = AutomationOwner::Clip(track, clip);
        c.write_automation_shape(
            clip,
            VOLUME,
            edit(AutomationShape::Square, (0.0, 2.0 * BEAT)),
        )
        .unwrap();
        assert_eq!(value(&c, clip, 100.0), 1.0);
        assert_eq!(value(&c, clip, 0.75 * BEAT), 0.25);

        let mute = AutomationTarget::Mute;
        let shape = ShapeEdit {
            values: None,
            ..edit(AutomationShape::Square, (0.0, 2.0 * BEAT))
        };
        c.write_automation_shape(owner, mute, shape).unwrap();
        let points = lane(c.project().lanes(owner).unwrap(), mute)
            .unwrap()
            .envelope
            .points();
        let steps: Vec<_> = points.iter().map(|p| (p.tick, p.value)).collect();
        assert_eq!(
            steps,
            [(0.0, 1.0), (480.0, 0.0), (960.0, 1.0), (1_440.0, 0.0)]
        );
    }

    #[test]
    fn bad_ranges_and_cycles_give_a_message() {
        let (mut c, owner) = setup();
        let good = edit(AutomationShape::Sine, (0.0, BEAT));
        for bad in [
            ShapeEdit {
                range: (BEAT, BEAT),
                ..good
            },
            ShapeEdit {
                range: (f64::NAN, BEAT),
                ..good
            },
            ShapeEdit { cycle: 0.0, ..good },
            ShapeEdit {
                range: (0.0, 1e9),
                ..good
            },
            ShapeEdit {
                values: Some((f32::NAN, 1.0)),
                ..good
            },
        ] {
            assert!(
                c.write_automation_shape(owner, VOLUME, bad).is_err(),
                "{bad:?}"
            );
        }
        assert!(c.project().lanes(owner).unwrap().is_empty());
    }

    #[test]
    fn points_scale_from_a_fixed_value_and_stretch_from_the_first() {
        let (mut c, owner) = setup();
        let pan = AutomationTarget::Pan;
        for (tick, value) in [
            (0.0, -0.8),
            (BEAT, 0.8),
            (3.0 * BEAT, 0.5),
            (9.0 * BEAT, 0.1),
        ] {
            c.add_automation_point(owner, pan, tick, value).unwrap();
        }
        let points = |c: &Controller| -> Vec<(f64, f32)> {
            let lane = lane(c.project().lanes(owner).unwrap(), pan).unwrap();
            let points = lane.envelope.points();
            points
                .iter()
                .map(|p| (p.tick, (p.value * 100.0).round() / 100.0))
                .collect()
        };
        for (from, wanted) in [
            (ScaleFrom::Top, [0.0, 0.8]),
            (ScaleFrom::Middle, [-0.4, 0.4]),
            (ScaleFrom::Bottom, [-0.8, 0.0]),
        ] {
            c.scale_automation_points(owner, pan, &[0, 1], 0.5, from)
                .unwrap();
            assert_eq!([points(&c)[0].1, points(&c)[1].1], wanted, "{from:?}");
            c.undo().unwrap();
        }
        // The stretch covers the third point.
        c.stretch_automation_points(owner, pan, &[1, 0], 4.0)
            .unwrap();
        assert_eq!(
            points(&c),
            [(0.0, -0.8), (4.0 * BEAT, 0.8), (9.0 * BEAT, 0.1)]
        );
        assert!(
            c.scale_automation_points(owner, pan, &[0], 0.5, ScaleFrom::Top)
                .is_err()
        );
        assert!(
            c.stretch_automation_points(owner, pan, &[0, 1], -1.0)
                .is_err()
        );
    }
}
