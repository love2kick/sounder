use super::*;
use crate::controller::offline_controller;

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
