//! Window tests of what the panels show of the running engine.

use super::super::filter_panel::{dots, lines, report_point};
use super::*;
use sounder_dsp::{ModulatorTrace, Movement, TracePoint};

/// A point of the engine with one output.
fn point(seconds: f32, output: f32, phase: f32, input: f32) -> TracePoint {
    TracePoint {
        seconds,
        movement: Movement {
            lfo: [output; 2],
            phase,
            ..Movement::NONE
        },
        modulator: Some(ModulatorTrace::of(output, input)),
        ..TracePoint::SILENCE
    }
}

/// The dot is at the place in the cycle and at the output, for both polarities.
#[test]
fn the_dot_of_the_lfo_is_at_its_output() {
    for (unipolar, output) in [(0.0, 0.5), (1.0, 0.75)] {
        let (mut harness, id) = open(&CASES[0]);
        edit(&mut harness, id, &[(lfo::POLARITY, unipolar)]);
        assert_eq!(dots(&harness, control(&harness, LFO)), []);
        report_point(&mut harness, id, point(0.03, output, 0.25, 0.0));
        let shown = dots(&harness, control(&harness, LFO));
        let place = at(&harness, LFO, 0.25, 0.5);
        assert!(!shown.is_empty());
        assert!(
            shown.iter().all(|dot| dot.distance(place) < 0.6),
            "{shown:?}"
        );
        // A modulator that is off does not run.
        controller_mut(&mut harness)
            .set_device_bypass(id, true)
            .unwrap();
        frames(&mut harness, 2);
        assert_eq!(dots(&harness, control(&harness, LFO)), []);
    }
}

/// The dot of the steps is in the step that plays, on the line with the glide.
#[test]
fn the_steps_show_the_step_that_plays() {
    let (mut harness, id) = open(&CASES[2]);
    edit(&mut harness, id, &[(steps::GLIDE, 0.5)]);
    // Three quarters of step 3: the half of the glide from 0 to -0.5.
    let phase = 2.75 / 8.0;
    report_point(&mut harness, id, point(0.03, -0.25, phase, 0.0));
    let area = control(&harness, STEPS);
    let shown = dots(&harness, area);
    let place = at(&harness, STEPS, phase, -0.25);
    assert!(
        shown.len() == 1 && shown[0].distance(place) < 0.6,
        "{shown:?}"
    );
    let (_, line) = lines(&harness, area).swap_remove(0);
    let far = line.iter().map(|p| p.distance(place));
    assert!(far.fold(f32::MAX, f32::min) < 1.5);
}

/// The history has the newest point at the right edge and the older ones to the left of it.
#[test]
fn the_history_shows_the_last_seconds() {
    for (case, picture) in [(3, RANDOM), (1, LEVELS)] {
        let (mut harness, id) = open(&CASES[case]);
        frames(&mut harness, 2);
        let early = [point(0.01, 0.25, 0.0, 0.5); 200];
        let late = [point(0.01, 0.75, 0.0, 0.5); 200];
        controller_mut(&mut harness).report_trace(id, &early);
        controller_mut(&mut harness).report_trace(id, &late);
        frames(&mut harness, 1);
        let area = control(&harness, picture);
        let shown = lines(&harness, area);
        let (_, line) = shown.iter().find(|(width, _)| *width == 1.5).unwrap();
        let (first, last) = (line[0], line[line.len() - 1]);
        assert!(last.y < first.y - 5.0, "{first} {last}");
        // Four of five seconds.
        let width = control(&harness, picture).width() - 49.0;
        assert!(((last.x - first.x) / width - 0.8).abs() < 0.02);
        let dot = dots(&harness, area);
        assert!(dot.len() == 1 && dot[0].distance(last) < 1.5, "{dot:?}");
    }
}

/// The engine sends the points only while a panel shows them.
#[test]
fn only_a_shown_panel_asks_for_the_points() {
    for case in &CASES {
        let (mut harness, id) = open(case);
        frames(&mut harness, 3);
        assert!(controller(&harness).level_history(id).is_some());
        controller_mut(&mut harness).remove_device(id).unwrap();
        frames(&mut harness, 3);
        assert!(controller(&harness).level_history(id).is_none());
    }
}

/// The time of the panels. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_modulator_panels() {
    for (case, changes) in CASES.iter().zip([
        vec![
            (lfo::SHAPE, 7.0),
            (lfo::LINE, 1.0),
            (lfo::POINT_COUNT, 16.0),
        ],
        vec![],
        vec![(steps::LENGTH, 32.0), (steps::GLIDE, 1.0)],
        vec![],
    ]) {
        let (mut harness, id) = open(case);
        edit(&mut harness, id, &changes);
        // Points of 32 frames over five seconds.
        for n in 0..7_500 {
            let output = (n as f32 * 0.05).sin();
            let point = point(1.0 / 1_500.0, output, 0.3, output.abs());
            controller_mut(&mut harness).report_trace(id, &[point]);
        }
        let with = mean_ui_ms(&mut harness);
        controller_mut(&mut harness).remove_device(id).unwrap();
        let without = mean_ui_ms(&mut harness);
        println!("{:?}: {:.2} ms of {with:.2} ms", case.kind, with - without);
        assert!(with - without < 1.5);
    }
}
