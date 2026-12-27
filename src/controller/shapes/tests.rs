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
