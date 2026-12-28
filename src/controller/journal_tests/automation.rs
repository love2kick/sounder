//! Edits of the automation lanes.

use sounder_model::{AutomationOwner, AutomationTarget};

use super::Journal;
use super::test_song::{BAR, BEAT, Parts};
use crate::controller::{AutomationShape, ScaleFrom, ShapeEdit};

pub(super) fn edits(j: &mut Journal, p: &Parts) {
    let owner = AutomationOwner::Track(p.synth);
    let volume = AutomationTarget::Volume;
    j.edit("add_automation_lane", |c| {
        c.add_automation_lane(owner, AutomationTarget::Pan)
    });
    j.edit("add_automation_lane, no target", |c| {
        c.add_automation_lane(owner, AutomationTarget::Instrument(9_999))
    });
    j.edit("add_automation_point", |c| {
        c.add_automation_point(owner, volume, BEAT, 0.5)
    });
    j.edit("add_automation_point, clip", |c| {
        let clip = AutomationOwner::Clip(p.synth, p.midi[0]);
        c.add_automation_point(clip, volume, BEAT, 0.5)
    });
    j.edit("add_automation_point, slot", |c| {
        let slot = AutomationOwner::Slot(p.synth, 0);
        c.add_automation_point(slot, volume, BEAT, 0.5)
    });
    j.edit("draw_automation", |c| {
        c.draw_automation(owner, volume, &[(0.0, 0.2), (BEAT, 0.8)], false)
    });
    j.edit("draw_automation, one stroke", |c| {
        [0.2, 0.4, 0.6].map(|value| c.draw_automation(owner, volume, &[(BEAT, value)], true))
    });
    let shape = ShapeEdit {
        shape: AutomationShape::Triangle,
        range: (0.0, BAR),
        cycle: BEAT,
        values: Some((0.25, 0.75)),
    };
    j.edit("write_automation_shape", |c| {
        c.write_automation_shape(owner, volume, shape)
    });
    j.prepare(|c| {
        let points = [(0.0, 0.2), (BEAT, 0.8), (BAR, 0.4)];
        c.draw_automation(owner, volume, &points, false).unwrap();
    });
    j.edit("move_automation_point", |c| {
        c.move_automation_point(owner, volume, 1, 2.0 * BEAT, 0.6)
    });
    j.edit("move_automation_point, one drag", |c| {
        [0.5, 0.6].map(|value| c.move_automation_point(owner, volume, 1, BEAT, value))
    });
    j.edit("remove_automation_point", |c| {
        c.remove_automation_point(owner, volume, 1)
    });
    j.edit("remove_automation_point, gone", |c| {
        c.remove_automation_point(owner, volume, 9)
    });
    j.edit("set_automation_curve", |c| {
        c.set_automation_curve(owner, volume, 0, 0.5)
    });
    j.edit("move_automation_points", |c| {
        c.move_automation_points(owner, volume, &[0, 1], BEAT, 0.1)
    });
    j.edit("remove_automation_points", |c| {
        c.remove_automation_points(owner, volume, &[0, 1])
    });
    j.edit("scale_automation_points", |c| {
        c.scale_automation_points(owner, volume, &[0, 1, 2], 0.5, ScaleFrom::Middle)
    });
    j.edit("stretch_automation_points", |c| {
        c.stretch_automation_points(owner, volume, &[0, 1, 2], 2.0)
    });
    j.edit("clear_automation", |c| {
        c.clear_automation(owner, Some(volume))
    });
    j.edit("clear_automation, all", |c| c.clear_automation(owner, None));
    j.edit("remove_automation_lane", |c| {
        c.remove_automation_lane(owner, volume)
    });
    j.edit("remove_automation_lane, gone", |c| {
        c.remove_automation_lane(owner, AutomationTarget::Pan)
    });
    j.prepare(|c| c.undo().unwrap());
}
