use super::*;

#[test]
fn the_kinds_without_a_panel_are_the_ones_with_knobs_chains_or_a_patch() {
    let all = DeviceKind::ALL.into_iter().chain(DeviceKind::MIDI_EFFECTS);
    let without: Vec<DeviceKind> = all.filter(|kind| panel_of(*kind).is_none()).collect();
    for kind in &without {
        let is_known = matches!(kind, DeviceKind::Overdrive | DeviceKind::Patch) || kind.is_rack();
        assert!(is_known, "{kind:?} has no panel");
    }
    assert!(without.contains(&DeviceKind::Overdrive));
}

#[test]
fn a_new_large_window_is_not_smaller_than_its_smallest_size() {
    for kind in DeviceKind::ALL.into_iter().chain(DeviceKind::MIDI_EFFECTS) {
        let Some(panel) = panel_of(kind) else {
            continue;
        };
        let (start, min) = panel.window_sizes();
        assert!(
            start[0] >= min[0] && start[1] >= min[1],
            "{kind:?}: {start:?} {min:?}"
        );
    }
}
