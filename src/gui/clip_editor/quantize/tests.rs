use super::*;

#[test]
fn quantize_text_counts_moved_notes() {
    assert_eq!(quantize_text(0), "Quantize: no note moved");
    assert_eq!(quantize_text(1), "Quantize: 1 note moved");
    assert_eq!(quantize_text(12), "Quantize: 12 notes moved");
}
