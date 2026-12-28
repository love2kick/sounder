use super::*;

#[test]
fn bars_and_beats_parse() {
    assert_eq!(parse_bars_beats("2", 4.0), Some(8.0));
    assert_eq!(parse_bars_beats("1.3", 4.0), Some(7.0));
    assert_eq!(parse_bars_beats("0.2", 4.0), Some(2.0));
    assert_eq!(parse_bars_beats("0.0", 4.0), None);
    assert_eq!(parse_bars_beats("x", 4.0), None);
}
