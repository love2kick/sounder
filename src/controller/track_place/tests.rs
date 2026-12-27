use sounder_engine::{DeviceKind, InstrumentKind};
use sounder_model::{ChannelTarget, Sidechain, Tap};

use super::*;
use crate::browser::BrowserItem;
use crate::controller::browser::Place;
use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack, offline_controller};

fn synth() -> NewTrack {
    NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2)))
}

fn order(c: &Controller) -> Vec<TrackId> {
    c.project().tracks().iter().map(|t| t.id).collect()
}

/// Make Drums (Kick, Hats (Open)) and Lead. Give the IDs in this order.
fn groups() -> (Controller, [TrackId; 5]) {
    let mut c = offline_controller();
    let [kick, open, lead] = ["Kick", "Open", "Lead"].map(|_| c.add_track(synth(), None).unwrap());
    let hats = c.group_tracks(&[open]).unwrap();
    let drums = c.group_tracks(&[kick, hats]).unwrap();
    for (id, name) in [(kick, "Kick"), (open, "Open"), (lead, "Lead")] {
        c.rename_track(id, name).unwrap();
    }
    c.rename_track(hats, "Hats").unwrap();
    c.rename_track(drums, "Drums").unwrap();
    assert_eq!(order(&c), [drums, kick, hats, open, lead]);
    (c, [drums, kick, hats, open, lead])
}

fn preset(path: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("presets")
        .join(path)
}

fn drum_preset() -> BrowserItem {
    BrowserItem::Preset {
        device: "builtin.drums".into(),
        path: preset("builtin.drums/Tight.sounderpreset"),
    }
}

#[test]
fn a_new_track_next_to_a_member_joins_its_group() {
    for new in [NewTrack::Audio, synth()] {
        let (mut c, [drums, kick, hats, open, lead]) = groups();
        c.set_track_heights(&[(kick, Some(90.0))]);
        let place = c.place_next_to(Some(kick)).unwrap();
        let id = c.add_track(new, Some(kick)).unwrap();
        assert_eq!(order(&c), [drums, kick, id, hats, open, lead]);
        assert_eq!(c.project().group_of(id), Some(drums));
        assert_eq!(c.project().track(id).unwrap().height, Some(90.0));
        let text = c.place_text(&place);
        assert_eq!(text, format!("after {kick} Kick, in the group Drums"));
    }
    // A track outside a group gets no group.
    let (mut c, [.., lead]) = groups();
    let id = c.add_track(synth(), Some(lead)).unwrap();
    assert_eq!(order(&c).last(), Some(&id));
    assert_eq!(c.project().group_of(id), None);
}

/// A member that stands alone, and a member with an output that is no
/// group: the new track goes directly after it, in the group.
#[test]
fn a_new_track_next_to_a_distant_member_joins_its_group() {
    let (mut c, [drums, kick, hats, open, lead]) = groups();
    let bus = c.add_track(NewTrack::Audio, None).unwrap();
    c.set_track_output(bus, Some(drums)).unwrap();
    c.set_track_output(lead, Some(bus)).unwrap();
    let id = c.add_track(synth(), Some(lead)).unwrap();
    assert_eq!(order(&c), [drums, kick, hats, open, lead, id, bus]);
    let output = c.project().track(id).unwrap().routing.output;
    assert_eq!(output, Some(drums), "the group, not the chosen output");
}

#[test]
fn a_new_track_on_a_group_header_is_the_last_member_and_unfolds_it() {
    let (mut c, [drums, kick, hats, open, lead]) = groups();
    c.set_folded(drums, true).unwrap();
    let steps = c.history_depth();
    let place = c.place_next_to(Some(drums)).unwrap();
    assert_eq!(c.place_text(&place), "at the end of the group Drums");
    let id = c.add_track(synth(), Some(drums)).unwrap();
    assert_eq!(order(&c), [drums, kick, hats, open, id, lead]);
    assert_eq!(c.project().group_of(id), Some(drums));
    assert!(!c.project().is_hidden(id));
    assert_eq!(c.history_depth(), steps + 1);
}

#[test]
fn a_new_track_in_a_nested_group_joins_the_inner_group() {
    let (mut c, [drums, kick, hats, open, lead]) = groups();
    c.set_folded(hats, true).unwrap();
    c.set_folded(drums, true).unwrap();
    let id = c.add_track(NewTrack::Audio, Some(open)).unwrap();
    assert_eq!(order(&c), [drums, kick, hats, open, id, lead]);
    assert_eq!(c.project().group_of(id), Some(hats));
    assert!(!c.project().is_hidden(id), "both groups unfold");
    // Outside the groups: after the frame of the outer group.
    let place = c.place_outside_groups(kick).unwrap();
    assert_eq!((place.index, place.group), (5, None));
}

#[test]
fn a_new_track_is_one_undo_step_and_undo_restores_the_order() {
    let items = [
        BrowserItem::Instrument(InstrumentChoice::Builtin(InstrumentKind::Sampler)),
        drum_preset(),
        BrowserItem::Track(preset("tracks/Acid bass.soundertrack")),
        BrowserItem::Kit(a_kit()),
        BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Reverb)),
    ];
    let (mut c, [drums, kick, ..]) = groups();
    let before = order(&c);
    for item in items {
        let steps = c.history_depth();
        c.use_item(&item, Place::After(kick)).unwrap();
        assert_eq!(c.history_depth(), steps + 1, "{item:?}");
        let after = order(&c);
        assert_eq!(after.len(), before.len() + 1);
        assert_eq!(after[..2], before[..2]);
        assert_eq!(c.project().group_of(after[2]), Some(drums), "{item:?}");
        c.undo().unwrap();
        assert_eq!(order(&c), before);
        c.redo().unwrap();
        assert_eq!(order(&c), after);
        assert_eq!(c.project().group_of(after[2]), Some(drums));
        c.undo().unwrap();
    }
}

fn a_kit() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/kits/electro.sounderkit")
}

/// B-2: Ctrl+Z after a browser item takes the whole track away, also when
/// the history is full.
#[test]
fn each_browser_item_on_a_new_track_is_one_undo_step() {
    let mut c = offline_controller();
    let instrument = BrowserItem::Instrument(InstrumentChoice::Builtin(InstrumentKind::Sampler));
    let items = [
        instrument,
        drum_preset(),
        BrowserItem::Track(preset("tracks/Acid bass.soundertrack")),
        BrowserItem::Kit(a_kit()),
        BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Reverb)),
    ];
    for item in &items {
        let steps = c.history_depth();
        c.use_item(item, Place::NewTrack).unwrap();
        assert_eq!(c.history_depth(), steps + 1, "{item:?}");
    }
    while c.history_depth() < 200 {
        c.add_track(NewTrack::Audio, None).unwrap();
    }
    let before = order(&c);
    c.use_item(&items[1], Place::NewTrack).unwrap();
    assert_eq!(
        c.undo_label(),
        Some("Make a new MIDI track with Drum machine · preset Tight")
    );
    c.undo().unwrap();
    assert_eq!(order(&c), before);
}

/// A preset that does not load leaves no track and no undo or redo step.
#[test]
fn a_failed_item_leaves_no_track() {
    let mut c = offline_controller();
    let bad = BrowserItem::Preset {
        device: "builtin.drums".into(),
        path: "/no/such.sounderpreset".into(),
    };
    assert!(c.use_item(&bad, Place::NewTrack).is_err());
    assert!(c.project().tracks().is_empty());
    assert_eq!((c.history_depth(), c.redo_label()), (0, None));
}

/// The routing of a track preset never takes the track out of the group.
#[test]
fn a_copy_of_a_group_goes_after_its_tracks() {
    let (mut c, [drums, kick, hats, open, lead]) = groups();
    let copy = c.duplicate_track(hats).unwrap();
    assert_eq!(order(&c), [drums, kick, hats, open, copy, lead]);
    assert_eq!(c.project().group_of(copy), Some(drums));
}

#[test]
fn move_to_group_changes_place_and_output_and_refuses_a_side_chain_source() {
    let (mut c, [drums, kick, hats, open, lead]) = groups();
    let steps = c.history_depth();
    let drop = c.group_drop(lead, Some(hats));
    c.drop_track(lead, drop).unwrap();
    assert_eq!(order(&c), [drums, kick, hats, open, lead]);
    assert_eq!(c.project().group_of(lead), Some(hats));
    c.undo().unwrap();
    c.drop_track(lead, c.group_drop(lead, Some(drums))).unwrap();
    assert_eq!(c.project().group_of(lead), Some(drums));
    // Out of the group: after the whole outer group.
    c.drop_track(kick, c.group_drop(kick, None)).unwrap();
    assert_eq!(order(&c), [drums, hats, open, lead, kick]);
    assert_eq!(c.project().group_of(kick), None);
    assert_eq!(c.history_depth(), steps + 2);
    // The kick has a compressor that listens to the group.
    let target = ChannelTarget::Track(kick);
    let choice = DeviceChoice::Builtin(DeviceKind::Compressor);
    let device = c.insert_device(target, None, &choice).unwrap();
    let sidechain = Sidechain {
        track: drums,
        tap: Tap::PostMixer,
    };
    c.set_sidechain(device, Some(sidechain)).unwrap();
    let reason = c.plan_track_drop(kick, c.group_drop(kick, Some(drums)));
    assert!(
        reason
            .unwrap_err()
            .contains("it takes a signal of the group")
    );
    assert!(c.drop_track(kick, c.group_drop(kick, Some(drums))).is_err());
    assert_eq!(c.project().group_of(kick), None);
    // A group does not go into itself.
    assert!(
        c.plan_track_drop(drums, c.group_drop(drums, Some(hats)))
            .is_err()
    );
}
