use super::*;

#[test]
fn a_section_has_the_words_that_its_names_start_with() {
    assert_eq!(common_words(&["Filter attack", "Filter decay"]), "Filter");
    assert_eq!(common_words(&["Op 1 rate 1", "Op 1 level 1"]), "Op 1");
    assert_eq!(common_words(&["Amp attack", "Volume"]), "");
    assert_eq!(common_words(&["Cutoff"]), "");
}
