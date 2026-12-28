use super::*;

#[test]
fn a_filter_type_name_gives_its_output() {
    assert_eq!(filter_tap("High pass"), SvfTap::High);
    assert_eq!(filter_tap("Low pass 24"), SvfTap::Low);
    assert_eq!(filter_tap("Band"), SvfTap::Band);
    assert_eq!(filter_tap("Notch"), SvfTap::Notch);
}
