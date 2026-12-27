//! The changes of the automation lanes.

use sounder_engine::ChannelTarget;
use sounder_model::{AutomationOwner, AutomationTarget};

use crate::controller::{Controller, ScaleFrom, ShapeEdit};

/// A change of the automation lanes.
#[derive(Debug, Clone, PartialEq)]
pub enum AutomationAction {
    /// Turn the automation recording on or off.
    Write(bool),
    /// Use the latch mode (`true`) or the touch mode for the automation recording.
    Latch(bool),
    /// Turn on again the lanes that a manual change turned off.
    Reenable,
    /// Show the automation lanes of a channel as one thin strip (`true`) or all of them.
    FoldLanes(ChannelTarget, bool),
    /// Remove an automation lane with its points.
    RemoveLane(AutomationOwner, AutomationTarget),
    /// Add an automation point (position in ticks, value).
    AddPoint(AutomationOwner, AutomationTarget, f64, f32),
    /// Move an automation point (index, new position in ticks, new value).
    MovePoint(AutomationOwner, AutomationTarget, usize, f64, f32),
    /// Remove an automation point (index).
    RemovePoint(AutomationOwner, AutomationTarget, usize),
    /// Remove the points of one lane, or of all lanes of the owner.
    Clear(AutomationOwner, Option<AutomationTarget>),
    /// Set the curve of the segment after an automation point (index, curve).
    SetCurve(AutomationOwner, AutomationTarget, usize, f32),
    /// Move automation points (indexes, ticks, value change).
    MovePoints(AutomationOwner, AutomationTarget, Vec<usize>, f64, f32),
    /// Remove automation points (indexes).
    RemovePoints(AutomationOwner, AutomationTarget, Vec<usize>),
    /// Draw automation points (tick and value of each).
    Draw(AutomationOwner, AutomationTarget, Vec<(f64, f32)>),
    /// Write an automation shape into a time range of a lane.
    WriteShape(AutomationOwner, AutomationTarget, ShapeEdit),
    /// Scale the values of automation points (indexes, factor, the value that stays).
    ScalePoints(
        AutomationOwner,
        AutomationTarget,
        Vec<usize>,
        f32,
        ScaleFrom,
    ),
    /// Stretch automation points in time from the first one (indexes, factor).
    StretchPoints(AutomationOwner, AutomationTarget, Vec<usize>, f64),
}

impl AutomationAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::FoldLanes(channel, folded) => controller.set_lanes_folded(channel, folded)?,
            Self::RemoveLane(owner, target) => {
                controller.remove_automation_lane(owner, target)?;
            }
            Self::AddPoint(owner, target, tick, value) => {
                controller.add_automation_point(owner, target, tick, value)?;
            }
            Self::MovePoint(owner, target, index, tick, value) => {
                controller.move_automation_point(owner, target, index, tick, value)?;
            }
            Self::RemovePoint(owner, target, index) => {
                controller.remove_automation_point(owner, target, index)?;
            }
            Self::Clear(owner, target) => controller.clear_automation(owner, target)?,
            Self::SetCurve(owner, target, index, curve) => {
                controller.set_automation_curve(owner, target, index, curve)?;
            }
            Self::MovePoints(owner, target, indexes, ticks, value) => {
                controller.move_automation_points(owner, target, &indexes, ticks, value)?;
            }
            Self::RemovePoints(owner, target, indexes) => {
                controller.remove_automation_points(owner, target, &indexes)?;
            }
            Self::Draw(owner, target, points) => {
                controller.draw_automation(owner, target, &points, false)?;
            }
            Self::WriteShape(owner, target, edit) => {
                controller.write_automation_shape(owner, target, edit)?;
            }
            Self::ScalePoints(owner, target, indexes, factor, from) => {
                controller.scale_automation_points(owner, target, &indexes, factor, from)?;
            }
            Self::StretchPoints(owner, target, indexes, factor) => {
                controller.stretch_automation_points(owner, target, &indexes, factor)?;
            }
            Self::Write(on) => controller.set_automation_write(on),
            Self::Latch(on) => controller.set_automation_latch(on),
            Self::Reenable => controller.reenable_automation(),
        }
        Ok(())
    }
}
