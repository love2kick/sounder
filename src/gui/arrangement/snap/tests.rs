use super::*;
#[test]
fn new_clips_follow_the_snap() {
    let signature = TimeSignature::default();
    let bar = f64::from(signature.ticks_per_bar());
    let mut state = ArrangementUi::default();
    assert_eq!(state.new_clip_length(signature), bar, "one bar at 1/4");
    state.snap = Quantization::Bar;
    assert_eq!(state.new_clip_length(signature), 2.0 * bar);
    // A drag to the left draws the clip from the end of the drag.
    assert_eq!(
        state.drawn_clip(4.0 * bar, bar, signature),
        (bar, 3.0 * bar)
    );
    // A short drag gives one snap step.
    assert_eq!(state.drawn_clip(bar, bar, signature), (bar, bar));
}
