use sounder_model::Step;

use super::step_paint::StepPaint;
use super::step_toolbar::resolution_name;
use super::step_view::Pages;
use super::*;

#[test]
fn a_step_drag_fills_its_range_and_keeps_the_values_of_set_steps() {
    let mut paint = StepPaint {
        clip: ClipRef::Slot(TrackId(1), 0),
        pad: 2,
        set: true,
        origin: 0.0,
        first: 4,
        last: 4,
        pass: 0,
    };
    paint.reach(9);
    paint.reach(6);
    assert_eq!((paint.first, paint.last), (4, 9));
    let old = Step {
        velocity: 33,
        ..Step::default()
    };
    assert_eq!(paint.step((2, 5), Some(old), 100), Some(old));
    assert_eq!(paint.step((2, 9), None, 100).unwrap().velocity, 100);
    assert_eq!(paint.step((2, 10), None, 100), None);
    assert_eq!(paint.step((3, 5), None, 100), None);
    paint.set = false;
    assert_eq!(paint.step((2, 5), Some(old), 100), None);
    assert_eq!(paint.step((3, 5), Some(old), 100), Some(old));
}

#[test]
fn resolution_names_match_step_lengths() {
    let quarter = f64::from(TICKS_PER_QUARTER);
    assert_eq!(resolution_name(quarter / 4.0), "1/16");
    assert_eq!(resolution_name(quarter / 8.0), "1/32");
    assert_eq!(resolution_name(quarter), "1/4");
    assert_eq!(resolution_name(100.0), "other");
}

#[test]
fn pages_divide_the_steps_at_the_bars() {
    let pages = |bar_steps, count, size| Pages {
        bar_steps,
        count,
        size,
    };
    let long = pages(16.0, 128, 2);
    assert_eq!(long.bars(), 8);
    assert_eq!(long.steps(0), 0..32);
    assert_eq!(
        long.steps(5),
        64..96,
        "bar 6 is on the page of the bars 5 and 6"
    );
    assert_eq!((long.first(5), long.bar_of(95), long.columns()), (4, 5, 32));
    // The last page is shorter, and a lost bar gives the last page.
    let odd = pages(16.0, 40, 2);
    assert_eq!(
        (odd.bars(), odd.steps(2), odd.steps(9)),
        (3, 32..40, 32..40)
    );
    // A short clip has one page with its own steps.
    assert_eq!(
        (pages(16.0, 8, 4).columns(), pages(16.0, 8, 4).bars()),
        (8, 1)
    );
    // 7/8 with steps of 1/4: a bar has 3.5 steps.
    let uneven = pages(3.5, 14, 1);
    let starts: Vec<usize> = (0..=4).map(|bar| uneven.start(bar)).collect();
    assert_eq!(starts, [0, 4, 7, 11, 14]);
    assert!((0..14).all(|s| uneven.steps(uneven.bar_of(s)).contains(&s)));
}
