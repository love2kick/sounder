//! What about 100 actions of all subjects do to a small project: the undo step, the text of the
//! message and the changed lines of the project file.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use sounder_core::midi::{ControlKind, ControlPoint, Scale};
use sounder_engine::{
    ChannelParam, ChannelTarget, DeviceId, DeviceKind, InstrumentKind, LaunchMode, Quantization,
    ReturnId, TrackId,
};
use sounder_model::{
    AutomationOwner, AutomationTarget, ClipId, Crossfade, FollowAction, FollowKind, Monitor, Note,
    ProjectScale,
};
use sounder_test_dir::TestDir;

use super::super::*;
use crate::controller::{ClipRef, DeviceChoice, InstrumentChoice, NewTrack, offline_controller};

/// The most changed lines of the project file that the list shows for one action.
const SHOWN_LINES: usize = 14;

const SYNTH: TrackId = TrackId(1);
const DRUMS: TrackId = TrackId(2);
const AUDIO: TrackId = TrackId(3);

/// Write a WAV file of one second.
fn write_loop(path: &Path) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    for frame in 0..48_000_i32 {
        let sample = (frame * 200 % 16_000 - 8_000) as i16;
        writer.write_sample(sample).unwrap();
    }
    writer.finalize().unwrap();
}

/// Give a small project in `folder`: a synth with two MIDI clips, a drum machine, and an
/// audio track with a clip and a slot.
fn small_project(folder: &Path) -> Controller {
    let mut c = offline_controller();
    c.save_project(Some(folder.join("steps"))).unwrap();
    for kind in [InstrumentKind::Synth, InstrumentKind::Drums] {
        let choice = InstrumentChoice::Builtin(kind);
        c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
    }
    c.add_track(NewTrack::Audio, None).unwrap();
    c.add_scenes_until(3);
    for start in [0.0, 7_680.0] {
        c.insert_timeline_midi_clip(SYNTH, start, 3_840.0).unwrap();
    }
    c.insert_midi_clip(SYNTH, 0, None).unwrap();
    let file = folder.join("loop.wav");
    write_loop(&file);
    c.add_clip_from_file(AUDIO, file.clone(), 0.0).unwrap();
    c.load_into_slot(file, AUDIO, 0, true).unwrap();
    assert!(c.wait_for_imports(Duration::from_secs(30)));
    c
}

/// The actions of the transport and the song.
fn song_actions() -> Vec<(&'static str, Action)> {
    let three_four = TimeSignature::new(3, 4).unwrap();
    let scale = ProjectScale {
        root: 2,
        scale: Scale::Minor,
    };
    vec![
        ("tempo", Action::Song(SongAction::Tempo(128.0))),
        ("signature", Action::Song(SongAction::Signature(three_four))),
        (
            "loop range",
            Action::Transport(TransportAction::LoopRange {
                start_bar: 2,
                bars: 4,
            }),
        ),
        (
            "loop on",
            Action::Transport(TransportAction::LoopEnabled(true)),
        ),
        (
            "metronome",
            Action::Transport(TransportAction::Metronome(true)),
        ),
        (
            "quantization",
            Action::Transport(TransportAction::LaunchQuantization(Quantization::Quarter)),
        ),
        ("add locator", Action::Song(SongAction::AddLocator(3_840.0))),
        (
            "rename locator",
            Action::Song(SongAction::RenameLocator(0, "Verse".into())),
        ),
        (
            "move locator",
            Action::Song(SongAction::MoveLocator(0, 1_920.0)),
        ),
        (
            "add tempo point",
            Action::Song(SongAction::AddTempoPoint(960.0, 90.0, false)),
        ),
        (
            "move tempo point",
            Action::Song(SongAction::MoveTempoPoint(0, 1_920.0, 95.0)),
        ),
        (
            "tempo ramp",
            Action::Song(SongAction::SetTempoRamp(0, true)),
        ),
        (
            "add signature change",
            Action::Song(SongAction::AddSignatureChange(
                5_760.0,
                TimeSignature::default(),
            )),
        ),
        ("add groove", Action::Song(SongAction::AddFactoryGroove(1))),
        (
            "project scale",
            Action::Song(SongAction::Scale(Some(scale))),
        ),
    ]
}

/// The actions of the tracks and the mixer.
fn track_actions() -> Vec<(&'static str, Action)> {
    let synth = ChannelTarget::Track(SYNTH);
    vec![
        (
            "rename track",
            Action::Track(TrackAction::Rename(SYNTH, "Lead".into())),
        ),
        (
            "track color",
            Action::Track(TrackAction::Color(SYNTH, Some(3))),
        ),
        ("arm", Action::Track(TrackAction::Arm(SYNTH, true))),
        (
            "monitor",
            Action::Track(TrackAction::Monitor(SYNTH, Monitor::In)),
        ),
        (
            "duplicate track",
            Action::Track(TrackAction::Duplicate(SYNTH)),
        ),
        ("add return", Action::Mixer(MixerAction::AddReturn)),
        (
            "volume",
            Action::Mixer(MixerAction::Channel(synth, ChannelParam::Volume(0.5))),
        ),
        (
            "pan",
            Action::Mixer(MixerAction::Channel(synth, ChannelParam::Pan(-0.25))),
        ),
        (
            "send",
            Action::Mixer(MixerAction::Send {
                track: SYNTH,
                target: ReturnId(1),
                level: 0.5,
                pre_fader: true,
            }),
        ),
        (
            "solo safe",
            Action::Mixer(MixerAction::SoloSafe(ReturnId(1), true)),
        ),
        (
            "solo exclusive",
            Action::Mixer(MixerAction::SoloExclusive(synth)),
        ),
        ("group", Action::Routing(RoutingAction::Group(DRUMS))),
        (
            "track delay",
            Action::Routing(RoutingAction::Delay(SYNTH, 12.0)),
        ),
        (
            "crossfade",
            Action::Routing(RoutingAction::Crossfade(SYNTH, Crossfade::B)),
        ),
        (
            "remove return",
            Action::Mixer(MixerAction::RemoveReturn(ReturnId(1))),
        ),
    ]
}

/// The actions of the clips on the timeline: `midi` has the notes, `audio` the sound.
fn clip_actions(midi: ClipId, audio: ClipId) -> Vec<(&'static str, Action)> {
    let clip = ClipRef::Timeline(midi);
    let notes = vec![
        Note::new(0.0, 480.0, 60, 100),
        Note::new(960.0, 480.0, 64, 90),
    ];
    let bend = ControlPoint {
        tick: 480.0,
        kind: ControlKind::Cc(1),
        value: 64,
    };
    vec![
        (
            "set notes",
            Action::MidiClip(MidiClipAction::SetNotes(clip, notes, "Draw".into())),
        ),
        (
            "set controls",
            Action::MidiClip(MidiClipAction::SetControls(
                clip,
                vec![bend],
                "Wheel".into(),
            )),
        ),
        (
            "rename clip",
            Action::Clip(ClipAction::Rename(clip, "Riff".into())),
        ),
        ("clip color", Action::Clip(ClipAction::Color(clip, Some(2)))),
        (
            "clip length",
            Action::MidiClip(MidiClipAction::Length(clip, 1_920.0)),
        ),
        (
            "clip loop",
            Action::Clip(ClipAction::Loop(midi, Some(3_840.0))),
        ),
        (
            "move clip",
            Action::Clip(ClipAction::Move(midi, 960.0, None)),
        ),
        (
            "trim clip start",
            Action::Clip(ClipAction::TrimStart(midi, 1_200.0)),
        ),
        (
            "trim clip end",
            Action::Clip(ClipAction::TrimEnd(midi, 3_600.0)),
        ),
        ("split clip", Action::Clip(ClipAction::Split(midi, 2_400.0))),
        ("duplicate clip", Action::Clip(ClipAction::Duplicate(audio))),
        (
            "nudge clips",
            Action::Clip(ClipAction::Nudge(vec![audio], 240.0, false)),
        ),
        ("gain", Action::Edit(EditAction::Gain(audio, -3.0))),
        ("transpose", Action::Edit(EditAction::Transpose(audio, 5.0))),
        ("fades", Action::Edit(EditAction::Fades(audio, 10.0, 20.0))),
        ("reverse", Action::Edit(EditAction::Reverse(audio, true))),
        ("warp", Action::Clip(ClipAction::Warp(audio, Some(100.0)))),
        ("delete clip", Action::Clip(ClipAction::Delete(audio))),
        (
            "delete clips",
            Action::Clip(ClipAction::DeleteAll(vec![midi])),
        ),
    ]
}

/// The actions of the scenes and the slots.
fn grid_actions() -> Vec<(&'static str, Action)> {
    let follow = FollowAction {
        a: FollowKind::Next,
        ..FollowAction::default()
    };
    vec![
        (
            "rename scene",
            Action::Scene(SceneAction::Rename(0, "Drop".into())),
        ),
        ("scene color", Action::Scene(SceneAction::Color(0, Some(4)))),
        (
            "scene tempo",
            Action::Scene(SceneAction::Tempo(0, Some(140.0))),
        ),
        ("scene bars", Action::Scene(SceneAction::Bars(0, Some(8)))),
        ("scene repeats", Action::Scene(SceneAction::Repeats(0, 3))),
        (
            "scene follow",
            Action::Scene(SceneAction::Follow(0, Some(follow))),
        ),
        ("move scene", Action::Scene(SceneAction::Move(0, 1))),
        ("duplicate scene", Action::Scene(SceneAction::Duplicate(1))),
        (
            "slot mode",
            Action::Slot(SlotAction::Mode(SYNTH, 1, LaunchMode::Gate)),
        ),
        ("slot loop", Action::Slot(SlotAction::Loop(SYNTH, 1, false))),
        ("slot gain", Action::Slot(SlotAction::Gain(AUDIO, 1, -6.0))),
        (
            "slot transpose",
            Action::Slot(SlotAction::Transpose(AUDIO, 1, 7.0)),
        ),
        (
            "slot fades",
            Action::Slot(SlotAction::Fades(AUDIO, 1, 5.0, 15.0)),
        ),
        (
            "slot reverse",
            Action::Slot(SlotAction::Reverse(AUDIO, 1, true)),
        ),
        (
            "midi clip in a free row",
            Action::Slot(SlotAction::InsertMidiClip(DRUMS, 6)),
        ),
        (
            "move slot",
            Action::Slot(SlotAction::Move((SYNTH, 1), (SYNTH, 3), false)),
        ),
        (
            "put on timeline",
            Action::Slot(SlotAction::PutOnTimeline(SYNTH, 3)),
        ),
        ("clear slot", Action::Slot(SlotAction::Clear(SYNTH, 3))),
        (
            "clear slots",
            Action::Slot(SlotAction::ClearBlock(vec![AUDIO], 0..4)),
        ),
        ("remove scene", Action::Scene(SceneAction::Remove(5))),
    ]
}

/// The actions of the instruments, the devices, the racks and the automation. `device` is
/// the ID that the first new device gets.
fn device_actions(device: u32) -> Vec<(&'static str, Action)> {
    let channel = ChannelTarget::Track(SYNTH);
    let id = DeviceId(device);
    let add = |kind| {
        Action::Device(DeviceAction::Insert(
            channel,
            None,
            DeviceChoice::Builtin(kind),
        ))
    };
    let (owner, volume) = (AutomationOwner::Track(SYNTH), AutomationTarget::Volume);
    vec![
        (
            "instrument value",
            Action::Instrument(InstrumentAction::Param(SYNTH, 1, 0.5)),
        ),
        (
            "pad mute",
            Action::Sample(SampleAction::PadMute(DRUMS, 2, true)),
        ),
        (
            "pad solo",
            Action::Sample(SampleAction::PadSolo(DRUMS, 3, true)),
        ),
        (
            "clear pad mutes",
            Action::Sample(SampleAction::ClearPadMutes(DRUMS)),
        ),
        ("insert device", add(DeviceKind::Vocoder)),
        (
            "device value",
            Action::Device(DeviceAction::Param(id, 0, 0.5)),
        ),
        ("bypass", Action::Device(DeviceAction::Bypass(id, true))),
        (
            "edit device",
            Action::Device(DeviceAction::Edit(id, "Edit", vec![(1, 0.25)])),
        ),
        // A drag with one label is one undo step, also with other parameters.
        (
            "draw bands",
            Action::Device(DeviceAction::Draw(id, "Bands", vec![(4, 0.5)])),
        ),
        (
            "draw on",
            Action::Device(DeviceAction::Draw(id, "Bands", vec![(5, 0.75)])),
        ),
        (
            "draw other bands",
            Action::Device(DeviceAction::Draw(id, "Others", vec![(6, 0.25)])),
        ),
        // A drag with a number is one undo step for each number.
        (
            "draw values",
            Action::Device(DeviceAction::DrawStroke(id, 1, vec![(7, 0.5)])),
        ),
        (
            "draw values on",
            Action::Device(DeviceAction::DrawStroke(id, 1, vec![(8, 0.75)])),
        ),
        (
            "draw values again",
            Action::Device(DeviceAction::DrawStroke(id, 2, vec![(9, 0.25)])),
        ),
        (
            "duplicate device",
            Action::Device(DeviceAction::Duplicate(id)),
        ),
        ("move device", Action::Device(DeviceAction::Move(id, 1))),
        ("group into a rack", Action::Rack(RackAction::Group(id))),
        (
            "remove device",
            Action::Device(DeviceAction::Remove(DeviceId(device + 1))),
        ),
        (
            "add point",
            Action::Automation(AutomationAction::AddPoint(owner, volume, 960.0, 0.5)),
        ),
        (
            "add point 2",
            Action::Automation(AutomationAction::AddPoint(owner, volume, 1_920.0, 0.75)),
        ),
        (
            "move point",
            Action::Automation(AutomationAction::MovePoint(owner, volume, 0, 480.0, 0.25)),
        ),
        (
            "curve",
            Action::Automation(AutomationAction::SetCurve(owner, volume, 0, 0.5)),
        ),
        (
            "remove point",
            Action::Automation(AutomationAction::RemovePoint(owner, volume, 1)),
        ),
        (
            "remove lane",
            Action::Automation(AutomationAction::RemoveLane(owner, volume)),
        ),
        (
            "no instrument",
            Action::Instrument(InstrumentAction::Set(SYNTH, None)),
        ),
        ("remove track", Action::Track(TrackAction::Remove(AUDIO))),
        (
            "remove a lost track",
            Action::Track(TrackAction::Remove(TrackId(99))),
        ),
        ("undo", Action::History(HistoryAction::Undo)),
        ("redo", Action::History(HistoryAction::Redo)),
        ("step history", Action::History(HistoryAction::Step(-2))),
    ]
}

/// Give the project file with one value in each line. A number has at most four digits after
/// the point: the last bits of a number are not the same on each system.
fn parts(controller: &Controller) -> String {
    let short = |part: &str| {
        let part = part.trim();
        let start = part.rfind(' ').map_or(0, |space| space + 1);
        let (name, value) = part.split_at(start);
        let digits = value.trim_end_matches([',', ')', ']']);
        match digits.parse::<f64>() {
            Ok(number) if digits.contains('.') => {
                format!("{name}{}\n", (number * 10_000.0).round() / 10_000.0)
            }
            _ => format!("{part}\n"),
        }
    };
    let text = controller.project_file_text();
    let lines = text.lines().flat_map(|line| line.split_inclusive(", "));
    lines.map(short).collect()
}

/// Give the changed lines from `old` to `new`: the lines only in `old` with "-", the lines
/// only in `new` with "+", in the order of the longest common part.
fn changed_lines(old: &str, new: &str) -> Vec<String> {
    let (old, new): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    let same = |(a, b): &(&&str, &&str)| a == b;
    let head = old.iter().zip(&new).take_while(same).count();
    let (old, new) = (&old[head..], &new[head..]);
    let tail = old.iter().rev().zip(new.iter().rev());
    let tail = tail.take_while(same).count();
    let (old, new) = (&old[..old.len() - tail], &new[..new.len() - tail]);
    // `common[a][b]`: the length of the longest common part of `old[a..]` and `new[b..]`.
    let mut common = vec![vec![0_u32; new.len() + 1]; old.len() + 1];
    for a in (0..old.len()).rev() {
        for b in (0..new.len()).rev() {
            common[a][b] = if old[a] == new[b] {
                common[a + 1][b + 1] + 1
            } else {
                common[a + 1][b].max(common[a][b + 1])
            };
        }
    }
    let (mut a, mut b) = (0, 0);
    let mut lines = Vec::new();
    while a < old.len() || b < new.len() {
        if a < old.len() && b < new.len() && old[a] == new[b] {
            (a, b) = (a + 1, b + 1);
        } else if b == new.len() || a < old.len() && common[a + 1][b] >= common[a][b + 1] {
            lines.push(format!("- {}", old[a].trim()));
            a += 1;
        } else {
            lines.push(format!("+ {}", new[b].trim()));
            b += 1;
        }
    }
    lines
}

/// Apply `actions` and write what each of them does.
fn write_steps(controller: &mut Controller, actions: Vec<(&str, Action)>, text: &mut String) {
    for (name, action) in actions {
        let before = parts(controller);
        let message = action.undo_text(controller.project());
        let steps = controller.history_labels().0.len();
        let result = apply(controller, action);
        let (undo, redo) = controller.history_labels();
        let label = undo.last().copied().unwrap_or_default();
        let steps = undo.len() as i64 - steps as i64;
        writeln!(text, "\n{name}: {steps:+} \"{label}\", redo {}", redo.len()).unwrap();
        if let Some(message) = message {
            writeln!(text, "  message: {message}").unwrap();
        }
        if let Err(error) = result {
            writeln!(text, "  error: {error}").unwrap();
        }
        let lines = changed_lines(&before, &parts(controller));
        for line in lines.iter().take(SHOWN_LINES) {
            writeln!(text, "  {line}").unwrap();
        }
        if let Some(more @ 1..) = lines.len().checked_sub(SHOWN_LINES) {
            writeln!(text, "  … {more} more").unwrap();
        }
    }
}

/// The undo steps and the project of the actions are as before. After a planned change,
/// write the list again with `SOUNDER_UPDATE_SNAPSHOT=1 cargo test actions_make_the_same_steps`.
#[test]
fn actions_make_the_same_steps() {
    let folder = TestDir::new("action-steps");
    let mut c = small_project(&folder);
    let clip_of = |c: &Controller, track| c.project().track(track).unwrap().clips[0].id;
    let (midi, audio) = (clip_of(&c, SYNTH), clip_of(&c, AUDIO));

    let mut text = "What the actions of steps.rs do.\n".to_owned();
    write_steps(&mut c, song_actions(), &mut text);
    write_steps(&mut c, track_actions(), &mut text);
    write_steps(&mut c, clip_actions(midi, audio), &mut text);
    write_steps(&mut c, grid_actions(), &mut text);
    write_steps(&mut c, device_actions(1), &mut text);

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gui/actions/tests/steps.txt");
    if std::env::var_os("SOUNDER_UPDATE_SNAPSHOT").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    for (kept, now) in kept.lines().zip(text.lines()) {
        assert_eq!(kept, now, "see {}", path.display());
    }
    assert_eq!(kept.lines().count(), text.lines().count());
}
