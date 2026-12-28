use super::*;

/// M-5: each knob that a modulator can move has a page. The matrix and the
/// step parameters of the effect chain have none.
#[test]
fn each_knob_has_a_page() {
    for (index, info) in s2::PARAMS.iter().enumerate() {
        let own = (s2::MATRIX..s2::VOICE_MODE).contains(&index)
            || (s2::SLOT_ON1..s2::OSC_WARPS).contains(&index)
            || !info.steps.is_empty();
        assert!(own || page_of(index).is_some(), "{}", info.name);
    }
    assert_eq!(page_of(s2::FILTER1 + s2::CUTOFF), Some(2));
    assert_eq!(page_of(s2::insert_param(1, 1)), Some(ROUTE_PAGE));
    assert_eq!(page_of(s2::DELAY_MIX), Some(FX_PAGE));
    assert_eq!(fx_of(s2::DELAY_MIX), Some(s2::Fx::Delay));
}
