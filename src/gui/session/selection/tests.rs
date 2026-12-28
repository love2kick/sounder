use super::*;

const TRACKS: [TrackId; 3] = [TrackId(4), TrackId(2), TrackId(7)];

#[test]
fn the_block_has_the_grid_order_and_forgets_hidden_tracks() {
    let mut selection = SlotSelection::default();
    selection.select((TRACKS[2], 1));
    selection.extend_to((TRACKS[0], 3));
    selection.start_frame(&TRACKS, 8);
    assert_eq!(selection.block(), Some(&(TRACKS.to_vec(), 1..4)));
    assert!(selection.contains((TRACKS[1], 2)));
    assert!(!selection.contains((TRACKS[1], 0)));
    assert!(selection.block_with((TRACKS[1], 2)).is_some());
    assert!(selection.block_with((TRACKS[1], 5)).is_none());

    // The other corner goes with its track, then the slot under the last row.
    selection.start_frame(&TRACKS[..2], 8);
    assert_eq!(selection.ends(), (Some((TRACKS[0], 3)), None));
    assert!(selection.block_with((TRACKS[0], 3)).is_none(), "one slot");
    selection.start_frame(&TRACKS, 3);
    assert_eq!(selection.ends(), (None, None));
    assert_eq!(selection.block(), None);
}

#[test]
fn an_extension_keeps_the_first_corner() {
    let mut selection = SlotSelection::default();
    let [a, b, c] = TRACKS;
    selection.extend_to((a, 0));
    assert_eq!(selection.ends(), (Some((a, 0)), None), "no slot before");
    selection.extend_to((b, 1));
    selection.extend_to((c, 2));
    assert_eq!(selection.ends(), (Some((c, 2)), Some((a, 0))));
    selection.extend_to((a, 0));
    assert_eq!(selection.ends(), (Some((a, 0)), None), "back to one slot");
}
