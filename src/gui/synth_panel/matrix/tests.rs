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
