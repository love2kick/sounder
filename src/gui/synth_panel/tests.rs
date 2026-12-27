use super::*;
use crate::gui::actions::InstrumentAction;

#[test]
fn a_slot_goes_into_the_first_free_place() {
    let values: Vec<f32> = s2::PARAMS.iter().map(|p| p.default).collect();
    let Some(Action::Instrument(InstrumentAction::Params(track, changes))) =
        add_slot(TrackId(2), &values, s2::SRC_LFO1, s2::FILTER2 + s2::CUTOFF)
    else {
        panic!("no slot");
    };
    assert_eq!(track, TrackId(2));
    // The defaults use slots 1 to 3.
    assert_eq!(
        changes[0],
        (s2::slot_param(3, s2::SOURCE), s2::SRC_LFO1 as f32)
    );
    assert_eq!(changes[2].1, NEW_AMOUNT);
    // The volume is not a target.
    assert!(add_slot(TrackId(2), &values, s2::SRC_LFO1, s2::VOLUME).is_none());
}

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
