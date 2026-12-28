use super::*;

#[test]
fn an_lfo_shape_has_the_name_of_its_step() {
    assert_eq!(lfo_shape("saw down"), LfoShape::SawDown);
    assert_eq!(lfo_shape("Wobble"), LfoShape::Sine);
}
