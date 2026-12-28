use super::*;

#[test]
fn follow_time_round_trips_bars_and_beats() {
    let three_four = TimeSignature::new(3, 4).unwrap();
    let ticks = follow_ticks(2, 1, three_four);
    assert_eq!(ticks, 2.0 * 2_880.0 + 960.0);
    assert_eq!(bars_and_beats(ticks, three_four), (2, 1));
    assert_eq!(bars_and_beats(3_840.0, TimeSignature::default()), (1, 0));
}
