//! Tracks, mixer, returns and effects.

use super::*;

#[test]
fn reads_track_commands() {
    assert_eq!(parse("tracks"), Ok(Some(ConsoleCommand::Tracks)));
    assert_eq!(
        parse("remove 2"),
        Ok(Some(ConsoleCommand::Remove(TrackId(2))))
    );
    assert_eq!(
        parse("cliploop c3 4"),
        Ok(Some(ConsoleCommand::ClipLoop(ClipId(3), Some(4))))
    );
    assert_eq!(
        parse("cliploop 3 off"),
        Ok(Some(ConsoleCommand::ClipLoop(ClipId(3), None)))
    );
    assert!(parse("remove 0").is_err());
}

#[test]
fn reads_channel_gain() {
    assert_eq!(
        parse("gain 1 2"),
        Ok(Some(ConsoleCommand::Gain(
            ChannelTarget::Track(TrackId(1)),
            2.0
        )))
    );
    let Ok(Some(ConsoleCommand::Gain(target, gain))) = parse("gain r2 6db") else {
        panic!("`gain r2 6db` must give a gain");
    };
    assert_eq!(target, ChannelTarget::Return(ReturnId(2)));
    assert!((gain - 1.995).abs() < 1e-3);
    assert!(parse("gain 1 13db").is_err());
    assert!(parse("gain 1 5").is_err());
    assert!(parse("gain r0 1").is_err());
}

#[test]
fn reads_mixer_commands() {
    let master = ChannelTarget::Master;
    assert_eq!(
        parse("pan master -0.5"),
        Ok(Some(ConsoleCommand::Pan(master, -0.5)))
    );
    assert_eq!(
        parse("padmute 2 16 on"),
        Ok(Some(ConsoleCommand::PadMute(TrackId(2), 15, true)))
    );
    assert_eq!(
        parse("padsolo 2 1 off"),
        Ok(Some(ConsoleCommand::PadSolo(TrackId(2), 0, false)))
    );
    assert_eq!(
        parse("padclear 2"),
        Ok(Some(ConsoleCommand::PadClear(TrackId(2))))
    );
    assert!(parse("padmute 2 17 on").is_err());
    assert_eq!(
        parse("mute m on"),
        Ok(Some(ConsoleCommand::Mute(master, true)))
    );
    assert_eq!(
        parse("solo 3 off"),
        Ok(Some(ConsoleCommand::Solo(
            ChannelTarget::Track(TrackId(3)),
            false
        )))
    );
    assert_eq!(parse("mixer"), Ok(Some(ConsoleCommand::Mixer)));
    assert_eq!(parse("meters"), Ok(Some(ConsoleCommand::Meters)));
    assert!(parse("pan 1 2").is_err());
    assert!(parse("mute 1").is_err());
}

#[test]
fn reads_return_commands() {
    assert_eq!(
        parse("addreturn"),
        Ok(Some(ConsoleCommand::AddReturn(String::new())))
    );
    assert_eq!(
        parse("addreturn Long Reverb"),
        Ok(Some(ConsoleCommand::AddReturn("Long Reverb".into())))
    );
    assert_eq!(
        parse("removereturn r2"),
        Ok(Some(ConsoleCommand::RemoveReturn(ReturnId(2))))
    );
    assert!(parse("removereturn 2").is_err());
}

#[test]
fn reads_fx_commands() {
    assert_eq!(
        parse("fx r1"),
        Ok(Some(ConsoleCommand::Fx(ChannelTarget::Return(ReturnId(1)))))
    );
    assert_eq!(
        parse("addfx master reverb"),
        Ok(Some(ConsoleCommand::AddFx(
            ChannelTarget::Master,
            DeviceKind::Reverb
        )))
    );
    assert_eq!(
        parse("removefx d3"),
        Ok(Some(ConsoleCommand::RemoveFx(DeviceId(3))))
    );
    assert_eq!(
        parse("movefx 3 1"),
        Ok(Some(ConsoleCommand::MoveFx(DeviceId(3), 0)))
    );
    assert_eq!(
        parse("bypass d2 on"),
        Ok(Some(ConsoleCommand::Bypass(DeviceId(2), true)))
    );
    assert_eq!(
        parse("fxparam d2 1 -24"),
        Ok(Some(ConsoleCommand::FxParam(DeviceId(2), 0, "-24".into())))
    );
    assert_eq!(
        parse("learnfx d2 3"),
        Ok(Some(ConsoleCommand::LearnFx(DeviceId(2), 2)))
    );
    assert!(parse("addfx 1 flute").is_err());
    assert!(parse("removefx d0").is_err());
    assert!(parse("movefx d1 0").is_err());
    assert_eq!(
        parse("movefxto d3 2"),
        Ok(Some(ConsoleCommand::MoveFxTo(
            DeviceId(3),
            ChannelTarget::Track(TrackId(2))
        )))
    );
    assert_eq!(
        parse("dupfx d3"),
        Ok(Some(ConsoleCommand::DupFx(DeviceId(3))))
    );
    assert_eq!(
        parse("copyfx d3"),
        Ok(Some(ConsoleCommand::CopyFx(DeviceId(3))))
    );
    assert_eq!(
        parse("pastefx m"),
        Ok(Some(ConsoleCommand::PasteFx(ChannelTarget::Master)))
    );
    assert_eq!(
        parse("favorite d4 2"),
        Ok(Some(ConsoleCommand::Favorite(DeviceId(4), 1)))
    );
    assert!(parse("favorite d4 0").is_err());
}

#[test]
fn reads_send() {
    assert_eq!(
        parse("send 1 r1 -6db pre"),
        Ok(Some(ConsoleCommand::Send {
            track: TrackId(1),
            target: ReturnId(1),
            level: sounder_core::level::db_to_gain(-6.0),
            pre_fader: true
        }))
    );
    let Ok(Some(ConsoleCommand::Send { pre_fader, .. })) = parse("send 1 r1 0.5") else {
        panic!("`send 1 r1 0.5` must give a send");
    };
    assert!(!pre_fader);
    assert!(parse("send 1 r1 0.5 middle").is_err());
    assert!(parse("latency 2 256").is_err());
}

#[test]
fn reads_track_edit_commands() {
    assert_eq!(
        parse("audiotrack"),
        Ok(Some(ConsoleCommand::AudioTrack(None)))
    );
    assert_eq!(
        parse("audiotrack after 3"),
        Ok(Some(ConsoleCommand::AudioTrack(Some(TrackId(3)))))
    );
    assert_eq!(
        parse("miditrack none after 3"),
        Ok(Some(ConsoleCommand::MidiTrack(None, Some(TrackId(3)))))
    );
    assert_eq!(
        parse("plugintrack 1 after 3"),
        Ok(Some(ConsoleCommand::PluginTrack(
            "1".into(),
            Some(TrackId(3))
        )))
    );
    assert!(parse("audiotrack 3").is_err());
    assert!(parse("miditrack synth before 3").is_err());
    assert_eq!(
        parse("duptrack 2"),
        Ok(Some(ConsoleCommand::DuplicateTrack(TrackId(2))))
    );
    assert_eq!(
        parse("rename 2 Lead synth"),
        Ok(Some(ConsoleCommand::Rename(
            TrackId(2),
            "Lead synth".into()
        )))
    );
    assert!(parse("rename 2").is_err());
}
