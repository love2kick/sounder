//! Clips on the timeline and automation.

use super::*;

#[test]
fn reads_load_with_spaces_in_path() {
    assert_eq!(
        parse("load /tmp/my song.wav"),
        Ok(Some(ConsoleCommand::Tracks(TrackCommand::Load(
            PathBuf::from("/tmp/my song.wav")
        ))))
    );
    assert_eq!(
        parse("load \"/tmp/a b.flac\""),
        Ok(Some(ConsoleCommand::Tracks(TrackCommand::Load(
            PathBuf::from("/tmp/a b.flac")
        ))))
    );
    assert!(parse("load").is_err());
    assert!(parse("loader").is_err());
}

fn pos(bar: u64, beat: u32, tick: u32) -> BarPosition {
    BarPosition { bar, beat, tick }
}

#[test]
fn reads_bar_positions() {
    assert_eq!(parse_bar_position("5"), Ok(pos(5, 1, 0)));
    assert_eq!(parse_bar_position("5.3"), Ok(pos(5, 3, 0)));
    assert_eq!(parse_bar_position("5.3.240"), Ok(pos(5, 3, 240)));
    assert!(parse_bar_position("0").is_err());
    assert!(parse_bar_position("2.0").is_err());
    assert!(parse_bar_position("2.1.0.1").is_err());
    assert!(parse_bar_position("x").is_err());
    let four_four = TimeSignature::default();
    assert_eq!(pos(2, 3, 10).ticks(four_four), 3_840.0 + 1_920.0 + 10.0);
}

#[test]
fn reads_timeline_commands() {
    assert_eq!(
        parse("clips"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::Clips)))
    );
    assert_eq!(
        parse("move c2 5.2"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::Move(
            ClipId(2),
            pos(5, 2, 0),
            None
        ))))
    );
    assert_eq!(
        parse("move c2 5 3"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::Move(
            ClipId(2),
            pos(5, 1, 0),
            Some(TrackId(3))
        ))))
    );
    assert_eq!(
        parse("trim c1 end 9"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::Trim(
            ClipId(1),
            false,
            pos(9, 1, 0)
        ))))
    );
    assert!(parse("trim c1 middle 9").is_err());
    assert_eq!(
        parse("split c4 3.3"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::Split(
            ClipId(4),
            pos(3, 3, 0)
        ))))
    );
    assert_eq!(
        parse("dup c4"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::Duplicate(
            ClipId(4)
        ))))
    );
    assert_eq!(
        parse("copy 4"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::Copy(
            ClipId(4)
        ))))
    );
    assert_eq!(
        parse("paste 2 7"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::Paste(
            TrackId(2),
            pos(7, 1, 0)
        ))))
    );
    assert_eq!(
        parse("del c4"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::Delete(
            ClipId(4)
        ))))
    );
    assert_eq!(
        parse("warp c4 128"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::Warp(
            ClipId(4),
            Some(128.0)
        ))))
    );
    assert_eq!(
        parse("warp c4 off"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::Warp(
            ClipId(4),
            None
        ))))
    );
    assert_eq!(
        parse("undo"),
        Ok(Some(ConsoleCommand::History(HistoryCommand::Undo)))
    );
    assert_eq!(
        parse("redo"),
        Ok(Some(ConsoleCommand::History(HistoryCommand::Redo)))
    );
    assert_eq!(
        parse("rec on"),
        Ok(Some(ConsoleCommand::Recording(
            RecordingCommand::ArrangementRecord(true)
        )))
    );
    assert_eq!(
        parse("addclip 2 3.2 /tmp/a b.wav"),
        Ok(Some(ConsoleCommand::Timeline(TimelineCommand::AddClip(
            TrackId(2),
            pos(3, 2, 0),
            PathBuf::from("/tmp/a b.wav")
        ))))
    );
    assert!(parse("addclip 2 3.2").is_err());
    assert!(parse("move c0 1").is_err());
}

#[test]
fn reads_sample_and_timeline_commands() {
    assert_eq!(
        parse("sample 2 /tmp/my kick.wav"),
        Ok(Some(ConsoleCommand::Instruments(
            InstrumentCommand::Sample(TrackId(2), 0, PathBuf::from("/tmp/my kick.wav"))
        )))
    );
    assert_eq!(
        parse("sample 2:16 /tmp/hat.wav"),
        Ok(Some(ConsoleCommand::Instruments(
            InstrumentCommand::Sample(TrackId(2), 15, PathBuf::from("/tmp/hat.wav"))
        )))
    );
    assert!(parse("sample 2:17 /tmp/hat.wav").is_err());
    assert!(parse("sample 2").is_err());
    assert_eq!(
        parse("totimeline 1 2 5"),
        Ok(Some(ConsoleCommand::Slots(SlotCommand::ToTimeline(
            TrackId(1),
            1,
            5,
            1
        ))))
    );
    assert_eq!(
        parse("totimeline 1 2 5 8"),
        Ok(Some(ConsoleCommand::Slots(SlotCommand::ToTimeline(
            TrackId(1),
            1,
            5,
            8
        ))))
    );
}

#[test]
fn reads_automation_commands() {
    let Ok(Some(ConsoleCommand::Automation(AutomationCommand::AutoPoint(
        owner,
        target,
        position,
        value,
    )))) = parse("autopoint 2 volume 3.1 -6db")
    else {
        panic!("`autopoint` must give a point");
    };
    assert_eq!(owner, AutomationOwner::Track(TrackId(2)));
    assert_eq!(target, AutomationTarget::Volume);
    assert_eq!(position.bar, 3);
    assert_eq!(value, "-6db");
    assert!((parse_automation_value(&value).unwrap() - 0.501).abs() < 1e-3);
    assert_eq!(
        parse("autopoint 2:1 mute 1 on"),
        Ok(Some(ConsoleCommand::Automation(
            AutomationCommand::AutoPoint(
                AutomationOwner::Slot(TrackId(2), 0),
                AutomationTarget::Mute,
                BarPosition {
                    bar: 1,
                    beat: 1,
                    tick: 0
                },
                "on".into()
            )
        )))
    );
    assert_eq!(
        parse("autodel 2 d3:1 2"),
        Ok(Some(ConsoleCommand::Automation(
            AutomationCommand::AutoDelete(
                AutomationOwner::Track(TrackId(2)),
                AutomationTarget::Device(DeviceId(3), 0),
                1
            )
        )))
    );
    assert_eq!(
        parse("autoclear 2"),
        Ok(Some(ConsoleCommand::Automation(
            AutomationCommand::AutoClear(AutomationOwner::Track(TrackId(2)), None)
        )))
    );
    assert_eq!(
        parse("autorec on"),
        Ok(Some(ConsoleCommand::Automation(
            AutomationCommand::AutoRecord(true)
        )))
    );
    assert_eq!(
        parse("reenable"),
        Ok(Some(ConsoleCommand::Automation(
            AutomationCommand::Reenable
        )))
    );
    assert_eq!(
        parse("auto 4"),
        Ok(Some(ConsoleCommand::Automation(
            AutomationCommand::Automation(AutomationOwner::Track(TrackId(4)))
        )))
    );
    assert!(parse("autopoint 2 gain 1 0.5").is_err());
}
