//! Window tests of phase 188b: the switch of the oversampling.

use sounder_dsp::effects::distortion::OVERSAMPLING;
use sounder_model::{AutomationOwner, AutomationTarget};

use super::*;

/// All places of the panel that a change of the oversampling could move.
fn places(harness: &Window) -> Vec<Rect> {
    let labels = [
        PICTURE, CURVE, "2x", "4x", "Large", "Solo", "Output", "Mix all",
    ];
    labels.map(|label| control(harness, label)).to_vec()
}

#[test]
fn the_switch_sets_the_oversampling_in_one_undo_step_and_moves_nothing() {
    let (mut harness, id) = standard();
    assert_eq!(value(&harness, id, OVERSAMPLING), 0.0);
    let (before, steps) = (places(&harness), depth(&harness));
    click(&mut harness, "4x");
    frames(&mut harness, 2);
    // A click on the present step is no change.
    click(&mut harness, "4x");
    frames(&mut harness, 2);
    assert_eq!(value(&harness, id, OVERSAMPLING), 1.0);
    assert_eq!(depth(&harness), steps + 1);
    assert_eq!(places(&harness), before);
    undo(&mut harness);
    assert_eq!(value(&harness, id, OVERSAMPLING), 0.0);
    click(&mut harness, "4x");
    click(&mut harness, "2x");
    assert_eq!(value(&harness, id, OVERSAMPLING), 0.0);
}

/// The latency stays the same, so a lane can move the switch.
#[test]
fn a_lane_can_have_the_oversampling() {
    let (mut harness, id) = standard();
    let target = controller(&harness).project().device_channel(id).unwrap();
    let owner = AutomationOwner::of_channel(target);
    let lane = AutomationTarget::Device(id, OVERSAMPLING);
    let added = controller_mut(&mut harness).add_automation_lane(owner, lane);
    assert!(added.is_ok(), "{added:?}");
}

/// The switch is in the first row of the panel and of the large view, and no text is under it.
#[test]
fn the_switch_fits_in_each_theme_and_size() {
    for (zoom, theme) in [
        (1.0, Theme::Dark),
        (1.0, Theme::HighContrast),
        (1.25, Theme::Light),
        (1.25, Theme::HighContrast),
    ] {
        let size = Vec2::new(1100.0, 700.0);
        let (mut harness, _) = distortion_window(size, NewTrack::Midi(None), |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let area = panel(&harness);
        let [two, four, large] = ["2x", "4x", "Large"].map(|name| control(&harness, name));
        assert!(area.contains_rect(two) && area.contains_rect(four));
        assert!(two.height() <= 18.5, "{two:?}");
        let text = control(&harness, "Double-click a band to split it");
        assert!(text.right() <= two.left(), "{text:?} {two:?}");
        assert!(two.right() <= four.left() && four.right() <= large.left());
        assert_eq!(overlaps(&texts_in(&harness, area)), []);
        click(&mut harness, "Large");
        frames(&mut harness, 3);
        assert_eq!(rects_of(&harness, "4x").len(), 2);
    }
}
