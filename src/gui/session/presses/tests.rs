use sounder_engine::TrackId;

use super::*;

const SLOT: Cell = (TrackId(3), 1);

/// Press `cell` for two frames from `time` and release it. Give what each frame of the press
/// tells, and the slot of the release.
fn click(
    presses: &mut Presses,
    (cell, empty): (Cell, bool),
    time: f64,
) -> ([bool; 2], Option<Cell>) {
    let sent = [0.0, 0.01].map(|later| {
        let pointer = Pointer {
            down: true,
            time: time + later,
            double_click: 0.3,
        };
        presses.start_frame();
        let sent = presses.press(cell, empty, pointer);
        assert_eq!(presses.end_frame(pointer.time), None);
        sent
    });
    presses.start_frame();
    (sent, presses.end_frame(time + 0.02))
}

#[test]
fn a_press_counts_one_time_and_its_slot_comes_back() {
    let mut presses = Presses::default();
    assert_eq!(
        click(&mut presses, (SLOT, false), 1.0),
        ([true, false], Some(SLOT))
    );
    assert_eq!(
        click(&mut presses, (SLOT, false), 1.1),
        ([true, false], Some(SLOT)),
        "a full slot takes each press"
    );
}

#[test]
fn a_double_click_on_an_empty_slot_counts_one_time() {
    let mut presses = Presses::default();
    let other = (TrackId(3), 2);
    for (cell, time, first) in [
        (SLOT, 1.0, true),
        (SLOT, 1.2, false),
        (other, 1.3, true),
        (SLOT, 1.4, true),
        (SLOT, 1.8, true),
    ] {
        let (sent, released) = click(&mut presses, (cell, true), time);
        assert_eq!(sent, [first, false], "{time}");
        assert_eq!(released, Some(cell));
    }
}
