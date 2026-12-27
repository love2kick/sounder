use super::*;

const BEAT: f64 = 960.0;

/// A line of `bars` bars of `beats` beats.
fn line(bars: f64, beats: f64) -> LineGrid {
    LineGrid {
        length: bars * beats * BEAT,
        bar: beats * BEAT,
        beat: BEAT,
    }
}

/// The start, the length and the loop flag of each round in one pass of the line, in beats.
fn rounds(repeat: LineRepeat, beats: f64, line: &LineGrid) -> Vec<(f64, f64, bool)> {
    let plan = RepeatPlan::new(repeat, beats * BEAT, true, line);
    let rounds = plan.rounds(line.length);
    rounds
        .map(|r| (r.start / BEAT, r.length / BEAT, r.looped))
        .collect()
}

#[test]
fn the_step_is_whole_beats_that_divide_the_bar_or_whole_bars() {
    let steps = |beats: f64| {
        let line = line(4.0, beats);
        [0.1, 0.97, 1.0, 1.05, 1.5, 2.5, 3.0, 4.05, 4.5, 5.0, 9.3]
            .map(|content| line.step(content * BEAT) / BEAT)
    };
    let four = [1.0, 1.0, 1.0, 1.0, 2.0, 4.0, 3.0, 4.0, 8.0, 5.0, 12.0];
    assert_eq!(steps(4.0), four);
    let three = [1.0, 1.0, 1.0, 1.0, 3.0, 3.0, 3.0, 6.0, 6.0, 5.0, 12.0];
    assert_eq!(steps(3.0), three);
}

#[test]
fn fill_repeats_to_the_line_end() {
    let four = line(4.0, 4.0);
    // Whole bars that divide the line: one round until a stop.
    assert!(RepeatPlan::new(LineRepeat::Fill, 8.0 * BEAT, true, &four).is_endless());
    // 3 bars in 4 bars, and 3 beats: the line end cuts the last pass.
    assert_eq!(
        rounds(LineRepeat::Fill, 12.0, &four),
        [(0.0, 16.0, true)],
        "one round for all passes"
    );
    assert_eq!(rounds(LineRepeat::Fill, 3.0, &four), [(0.0, 16.0, true)]);
    // No whole beats: a start on each second bar, with silence between.
    let odd = [(0.0, 5.3, false), (8.0, 5.3, false)];
    assert_eq!(rounds(LineRepeat::Fill, 5.3, &four), odd);
    assert_eq!(rounds(LineRepeat::Fill, 0.3, &four).len(), 16);
    // A clip that is a little too long is cut at its step.
    assert_eq!(rounds(LineRepeat::Fill, 8.05, &four)[1], (8.0, 8.0, false));
    // A clip with a long fade plays its fade in each pass.
    let faded = RepeatPlan::new(LineRepeat::Fill, 8.0 * BEAT, false, &four);
    assert_eq!(faded.rounds(four.length).count(), 2);
}

#[test]
fn a_number_of_times_is_silent_after_them() {
    let four = line(4.0, 4.0);
    assert_eq!(
        rounds(LineRepeat::Times(3), 4.0, &four),
        [(0.0, 12.0, true)]
    );
    assert_eq!(
        rounds(LineRepeat::Times(1), 4.0, &four),
        [(0.0, 4.0, false)]
    );
    let twice = [(0.0, 1.3, false), (2.0, 1.3, false)];
    assert_eq!(rounds(LineRepeat::Times(2), 1.3, &four), twice);
    // More times than the line holds.
    assert_eq!(rounds(LineRepeat::Times(9), 5.3, &four).len(), 2);
    let plan = RepeatPlan::new(LineRepeat::Times(2), 1.3 * BEAT, true, &four);
    let at = |beats: f64| {
        plan.position(beats * BEAT)
            .map(|p| (p / BEAT * 10.0).round() / 10.0)
    };
    assert_eq!(
        [0.0, 1.0, 1.5, 2.5, 4.0, 16.0, 18.1].map(at),
        [
            Some(0.0),
            Some(1.0),
            None,
            Some(0.5),
            None,
            Some(0.0),
            Some(0.1)
        ]
    );
}

#[test]
fn the_next_pass_of_the_line_starts_the_rounds_again() {
    let four = line(4.0, 4.0);
    let plan = RepeatPlan::new(LineRepeat::Fill, 5.3 * BEAT, true, &four);
    let starts: Vec<f64> =
        std::iter::successors(Some(plan.round_at(0.0)), |r| Some(plan.round_at(r.next)))
            .take(5)
            .map(|r| r.start / BEAT)
            .collect();
    assert_eq!(starts, [0.0, 8.0, 16.0, 24.0, 32.0]);
    assert!(plan.fits(four.length));
    // A clip that is longer than its line keeps its length: the period is its own.
    let long = RepeatPlan::new(LineRepeat::Fill, 5.3 * BEAT, true, &line(1.0, 4.0));
    assert_eq!(long.round_at(9.0 * BEAT).start, 8.0 * BEAT);
    assert!(!long.fits(4.0 * BEAT));
    assert_eq!(long.rounds(4.0 * BEAT).next().unwrap().length, 4.0 * BEAT);
}

#[test]
fn a_new_plan_starts_its_round_where_the_old_one_ended() {
    let plan = RepeatPlan::new(LineRepeat::Fill, 5.3 * BEAT, true, &line(4.0, 4.0));
    let round = plan.round_from(4.0 * BEAT);
    assert_eq!((round.start, round.next), (4.0 * BEAT, 8.0 * BEAT));
    assert_eq!(round.length, 4.0 * BEAT);
    assert_eq!(plan.round_from(8.0 * BEAT), plan.round_at(8.0 * BEAT));
}
