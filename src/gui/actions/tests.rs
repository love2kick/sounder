use super::*;

mod steps;

fn four_four() -> TimeSignature {
    TimeSignature::default()
}

#[test]
fn only_actions_that_add_a_device_can_open_a_plugin_window() {
    let synth = InstrumentChoice::Builtin(InstrumentKind::Synth2);
    assert!(Action::AddTrack(NewTrack::Midi(Some(synth)), None).adds_plugin());
    assert!(!Action::Undo.adds_plugin());
    assert!(!Action::Redo.adds_plugin());
}

#[test]
fn removing_actions_get_an_undo_text() {
    let mut controller = crate::controller::offline_controller();
    let synth = Some(InstrumentChoice::Builtin(InstrumentKind::Synth2));
    let track = controller
        .add_track(NewTrack::Midi(synth.clone()), None)
        .unwrap();
    let audio = controller.add_track(NewTrack::Audio, None).unwrap();
    let project = controller.project();
    let name = project.track(track).unwrap().name.clone();
    let instrument = project
        .track(track)
        .unwrap()
        .instrument
        .as_ref()
        .unwrap()
        .name()
        .to_owned();
    assert_eq!(
        undo_text(project, &Action::RemoveTrack(track)),
        Some(format!("Track \"{name}\" deleted."))
    );
    assert_eq!(
        undo_text(project, &Action::SetInstrument(track, synth)),
        Some(format!("{instrument} replaced."))
    );
    assert_eq!(
        undo_text(project, &Action::SetInstrument(track, None)),
        Some(format!("{instrument} removed."))
    );
    // An audio track has no instrument to replace.
    assert_eq!(
        undo_text(project, &Action::SetInstrument(audio, None)),
        None
    );
    assert_eq!(undo_text(project, &Action::DeleteClips(Vec::new())), None);
    assert_eq!(
        undo_text(project, &Action::DeleteClips(vec![ClipId(1), ClipId(2)])),
        Some("2 clips deleted.".into())
    );
    assert_eq!(undo_text(project, &Action::RemoveTrack(TrackId(999))), None);
    assert_eq!(undo_text(project, &Action::Play), None);
}

#[test]
fn loop_bars_from_range() {
    let range = LoopRange::new(3_840.0 * 2.0, 3_840.0 * 6.0).unwrap();
    assert_eq!(loop_bars(range, four_four()), (3, 4));
}

#[test]
fn loop_bars_has_at_least_one_bar() {
    let range = LoopRange::new(0.0, 100.0).unwrap();
    assert_eq!(loop_bars(range, four_four()), (1, 1));
}

#[test]
fn audio_extensions_are_lower_case() {
    assert!(
        AUDIO_EXTENSIONS
            .iter()
            .all(|e| *e == e.to_ascii_lowercase())
    );
}
