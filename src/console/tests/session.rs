//! Slots, scenes and follow actions.

use sounder_model::{ClipRepeat, FollowKind};

use super::*;

#[test]
fn reads_session_commands() {
    use ConsoleCommand as C;
    assert_eq!(parse("session"), Ok(Some(C::Session)));
    assert_eq!(parse("launch 2 3"), Ok(Some(C::LaunchSlot(TrackId(2), 2))));
    assert_eq!(
        parse("release 2 1"),
        Ok(Some(C::ReleaseSlot(TrackId(2), 0)))
    );
    assert_eq!(parse("scene 1"), Ok(Some(C::LaunchScene(Some(0)))));
    assert_eq!(parse("stopclip all"), Ok(Some(C::StopClip(None))));
    assert_eq!(parse("stopclip 4"), Ok(Some(C::StopClip(Some(TrackId(4))))));
    assert_eq!(parse("arrangement"), Ok(Some(C::BackToArrangement)));
    assert_eq!(
        parse("quant 1/16"),
        Ok(Some(C::Quantization(Quantization::Sixteenth)))
    );
    assert_eq!(
        parse("quant none"),
        Ok(Some(C::Quantization(Quantization::None)))
    );
    assert_eq!(parse("addscene Drop"), Ok(Some(C::AddScene("Drop".into()))));
    assert_eq!(
        parse("slotmode 1 2 gate"),
        Ok(Some(C::SlotMode(TrackId(1), 1, LaunchMode::Gate)))
    );
    assert_eq!(
        parse("slotloop 1 2 off"),
        Ok(Some(C::SlotLoop(
            TrackId(1),
            1,
            SlotLoop::Set(ClipRepeat::Once)
        )))
    );
    let value = |text: &str| match parse(&format!("slotloop 1 2 {text}")) {
        Ok(Some(C::SlotLoop(_, _, value))) => Some(value),
        _ => None,
    };
    assert_eq!(value("on"), Some(SlotLoop::On));
    assert_eq!(value("fill"), Some(SlotLoop::Set(ClipRepeat::Fill)));
    assert_eq!(value("free"), Some(SlotLoop::Set(ClipRepeat::Loop)));
    assert_eq!(value("3"), Some(SlotLoop::Set(ClipRepeat::Times(3))));
    assert_eq!((value("0"), value("65"), value("x")), (None, None, None));
    assert!(parse("scene 0").is_err());
    assert!(parse("quant 3").is_err());
    assert!(parse("slotmode 1 1 hold").is_err());
    assert!(parse("launch 1").is_err());
}

#[test]
fn reads_loadslot_with_spaces_in_path() {
    assert_eq!(
        parse("loadslot 3 2 /tmp/my loop.wav"),
        Ok(Some(ConsoleCommand::LoadSlot(
            TrackId(3),
            1,
            PathBuf::from("/tmp/my loop.wav")
        )))
    );
    assert!(parse("loadslot 3 2").is_err());
    assert!(parse("loadslot x 2 /a.wav").is_err());
}

#[test]
fn reads_scene_commands() {
    use ConsoleCommand as C;
    assert_eq!(parse("scene"), Ok(Some(C::LaunchScene(None))));
    assert_eq!(
        parse("selscene up"),
        Ok(Some(C::SelectScene(SceneChoice::Up)))
    );
    assert_eq!(
        parse("selscene 3"),
        Ok(Some(C::SelectScene(SceneChoice::Index(2))))
    );
    assert_eq!(parse("movescene 1 3"), Ok(Some(C::MoveScene(0, 2))));
    assert_eq!(
        parse("renamescene 2 Big drop"),
        Ok(Some(C::RenameScene(1, "Big drop".into())))
    );
    assert_eq!(parse("scenetempo 1 off"), Ok(Some(C::SceneTempo(0, None))));
    assert_eq!(
        parse("samplewarp 3 92"),
        Ok(Some(C::SampleWarp(TrackId(3), Some(92.0))))
    );
    assert_eq!(
        parse("samplewarp 3 on"),
        Ok(Some(C::SampleWarpOn(TrackId(3))))
    );
    assert_eq!(
        parse("samplewarp 3 off"),
        Ok(Some(C::SampleWarp(TrackId(3), None)))
    );
    assert_eq!(parse("cue -6"), Ok(Some(C::Cue(Some(-6.0)))));
    assert_eq!(parse("cue off"), Ok(Some(C::Cue(None))));
    assert_eq!(parse("dim on"), Ok(Some(C::Dim(true))));
    assert_eq!(parse("dim 20"), Ok(Some(C::DimLevel(-20.0))));
    assert_eq!(parse("dim -6dB"), Ok(Some(C::DimLevel(-6.0))));
    assert_eq!(parse("mono off"), Ok(Some(C::Mono(false))));
    assert_eq!(parse("ref on"), Ok(Some(C::Reference(true))));
    let song = PathBuf::from("/songs/a b.flac");
    assert_eq!(
        parse("ref \"/songs/a b.flac\""),
        Ok(Some(C::ReferenceFile(song)))
    );
    for wrong in ["dim", "dim 0", "dim 90", "dim NaN", "mono", "ref"] {
        assert!(parse(wrong).is_err(), "{wrong}");
    }
    assert_eq!(
        parse("scenetempo 1 90"),
        Ok(Some(C::SceneTempo(0, Some(90.0))))
    );
    assert_eq!(
        parse("scenesig 1 7/8"),
        Ok(Some(C::SceneSignature(0, TimeSignature::new(7, 8))))
    );
    assert_eq!(
        parse("moveslot 2 1 3 4 copy"),
        Ok(Some(C::MoveSlot((TrackId(2), 0), (TrackId(3), 3), true)))
    );
    assert_eq!(
        parse("slotgrid 2 1 global"),
        Ok(Some(C::SlotGrid(TrackId(2), 0, None)))
    );
    assert_eq!(
        parse("slotvelocity 2 1 50"),
        Ok(Some(C::SlotVelocity(TrackId(2), 0, 0.5)))
    );
    assert!(parse("moveslot 2 1 3 4 move").is_err());
    assert!(parse("renamescene 2").is_err());
}

#[test]
fn reads_follow_actions() {
    use ConsoleCommand as C;
    let spec = |a, b, chance_a, bars| FollowSpec {
        a,
        b,
        chance_a,
        bars,
    };
    assert_eq!(
        parse("scenefollow 1 off"),
        Ok(Some(C::SceneFollow(0, None)))
    );
    assert_eq!(
        parse("scenefollow 1 next"),
        Ok(Some(C::SceneFollow(
            0,
            Some(spec(FollowKind::Next, FollowKind::None, 1.0, Some(1.0)))
        )))
    );
    assert_eq!(
        parse("slotfollow 2 1 other stop 75% 0.5"),
        Ok(Some(C::SlotFollow(
            TrackId(2),
            0,
            Some(spec(FollowKind::Other, FollowKind::Stop, 0.75, Some(0.5)))
        )))
    );
    assert_eq!(
        parse("slotfollow 2 1 again linked"),
        Ok(Some(C::SlotFollow(
            TrackId(2),
            0,
            Some(spec(FollowKind::Again, FollowKind::None, 1.0, None))
        )))
    );
    assert!(parse("scenefollow 1 jump").is_err());
    assert!(parse("scenefollow 1 next 0").is_err());
    assert!(parse("scenefollow 1 next 2 3").is_err());
    let action = spec(FollowKind::Next, FollowKind::None, 1.0, Some(0.5))
        .action(TimeSignature::new(3, 4).unwrap());
    assert_eq!(action.time, 1_440.0);
    assert!(!action.linked);
}
