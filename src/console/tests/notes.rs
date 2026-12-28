//! MIDI, notes and the MIDI tools.

use sounder_core::midi::{ControlKind, OffsetKind, Scale};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_engine::InstrumentKind;
use sounder_model::Monitor;
use sounder_model::generate::ChordKind;
use sounder_model::transform::ArpOrder;

use super::*;

#[test]
fn reads_midi_commands() {
    assert_eq!(
        parse("miditrack synth"),
        Ok(Some(ConsoleCommand::Instruments(
            InstrumentCommand::MidiTrack(Some(InstrumentKind::Synth2), None)
        )))
    );
    assert_eq!(
        parse("miditrack classic"),
        Ok(Some(ConsoleCommand::Instruments(
            InstrumentCommand::MidiTrack(Some(InstrumentKind::Synth), None)
        )))
    );
    assert_eq!(
        parse("convertsynth 2"),
        Ok(Some(ConsoleCommand::Instruments(
            InstrumentCommand::ConvertSynth(TrackId(2))
        )))
    );
    assert!(parse("miditrack organ").is_err());
    assert_eq!(
        parse("miditrack none"),
        Ok(Some(ConsoleCommand::Instruments(
            InstrumentCommand::MidiTrack(None, None)
        )))
    );
    assert_eq!(
        parse("instrument 4 sampler"),
        Ok(Some(ConsoleCommand::Instruments(
            InstrumentCommand::Instrument(TrackId(4), Some(InstrumentKind::Sampler))
        )))
    );
    assert!(parse("instrument 4 plugin").is_err());
    assert_eq!(
        parse("midiin 2"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::MidiIn(
            Some(1),
            true
        ))))
    );
    assert_eq!(
        parse("midiin 2 off"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::MidiIn(
            Some(1),
            false
        ))))
    );
    assert_eq!(
        parse("midiout off"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::MidiOut(
            None, false
        ))))
    );
    assert_eq!(
        parse("monitor 3 in"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::Monitor(
            TrackId(3),
            Monitor::In
        ))))
    );
    assert_eq!(
        parse("midiroute 3 in 2 10"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::InputRoute(
            TrackId(3),
            PortChoice::Port(1),
            Some(9),
            false
        ))))
    );
    assert_eq!(
        parse("midiroute 3 in keyboard"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::InputRoute(
            TrackId(3),
            PortChoice::Keyboard,
            None,
            false
        ))))
    );
    assert_eq!(
        parse("midiroute 3 out all 16"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::OutputRoute(
            TrackId(3),
            Some(PortChoice::All),
            15,
            false
        ))))
    );
    assert_eq!(
        parse("midiroute 3 out all mpe"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::OutputRoute(
            TrackId(3),
            Some(PortChoice::All),
            0,
            true
        ))))
    );
    assert!(parse("midiroute 3 out keyboard").is_err());
    assert!(parse("midiroute 3 in all 17").is_err());
    assert_eq!(
        parse("bend -8192"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::Control(
            ControlKind::PitchBend,
            0
        ))))
    );
    assert_eq!(
        parse("cc 64 127"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::Control(
            ControlKind::Cc(64),
            127
        ))))
    );
    assert!(parse("bend 9000").is_err());
    assert_eq!(
        parse("overdub on"),
        Ok(Some(ConsoleCommand::Recording(RecordingCommand::Overdub(
            true
        ))))
    );
    assert_eq!(
        parse("follow off"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::Follow(None))))
    );
    assert_eq!(
        parse("clock 1 on"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::Clock(0, true))))
    );
    assert!(parse("midiin 0").is_err());
    assert_eq!(
        parse("arm 3 on"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::Arm(
            TrackId(3),
            true
        ))))
    );
    assert_eq!(
        parse("note 60"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::Note(60, 100))))
    );
    assert_eq!(
        parse("note 64 30"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::Note(64, 30))))
    );
    assert!(parse("note 128").is_err());
    assert!(parse("note 60 0").is_err());
    assert_eq!(
        parse("noteoff 60"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::NoteOff(60))))
    );
    // A text note: its first word can be a number, and quotes and spaces stay.
    for text in [
        "hat too loud here",
        "4 bars too long",
        "the \"big\"  drop",
        "бас тише",
    ] {
        let command = ConsoleCommand::TextNotes(TextNoteCommand::AddTextNote(text.into()));
        assert_eq!(parse(&format!(" note  {text} ")), Ok(Some(command)));
    }
    assert!(parse("note").is_err());
    assert_eq!(
        parse("notes"),
        Ok(Some(ConsoleCommand::TextNotes(TextNoteCommand::TextNotes)))
    );
    let done = ConsoleCommand::TextNotes(TextNoteCommand::TextNoteDone(3));
    assert_eq!(parse("notedone 3"), Ok(Some(done)));
    let remove = ConsoleCommand::TextNotes(TextNoteCommand::RemoveTextNote(3));
    assert_eq!(parse("notedel 3"), Ok(Some(remove)));
    assert!(parse("notedone 0").is_err());
    assert!(parse("notedel").is_err());
    assert_eq!(
        parse("record 2 1"),
        Ok(Some(ConsoleCommand::Recording(RecordingCommand::Record(
            TrackId(2),
            0,
            RecordLength::Line
        ))))
    );
    assert_eq!(
        parse("recquant 1/16"),
        Ok(Some(ConsoleCommand::Recording(
            RecordingCommand::RecordQuantization(Quantization::Sixteenth)
        )))
    );
}

#[test]
fn reads_note_commands() {
    assert_eq!(
        parse("notes 10:2"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::Notes(
            ClipRef::Slot(TrackId(10), 1)
        ))))
    );
    assert_eq!(
        parse("addnote c4 1.2 480 60"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::AddNote {
            clip: ClipRef::Timeline(ClipId(4)),
            start: BarPosition {
                bar: 1,
                beat: 2,
                tick: 0
            },
            length: 480.0,
            pitch: 60,
            velocity: 100,
        })))
    );
    assert_eq!(
        parse("delnote c4 3"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::DeleteNote(
            ClipRef::Timeline(ClipId(4)),
            2
        ))))
    );
    assert_eq!(
        parse("quantize c4 1/16 50 ends swing=40"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::Quantize(
            ClipRef::Timeline(ClipId(4)),
            Quantization::Sixteenth,
            0.5,
            0.4,
            true
        ))))
    );
    assert_eq!(
        parse("quantize 3:1 1/8"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::Quantize(
            ClipRef::Slot(TrackId(3), 0),
            Quantization::Eighth,
            1.0,
            0.0,
            false
        ))))
    );
    assert_eq!(
        parse("humanize c4 10 20"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::Humanize(
            ClipRef::Timeline(ClipId(4)),
            10.0,
            20
        ))))
    );
    assert!(parse("quantize c4 1/16 150").is_err());
    assert!(parse("addnote c4 1 0 60").is_err());
}

#[test]
fn reads_midi_tool_commands() {
    let slot = ClipRef::Slot(TrackId(2), 0);
    assert_eq!(
        parse("transform 2:1 arp 240 down notes=1,3"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::Transform(
            slot,
            NoteTool::Arpeggiate(240.0, ArpOrder::Down),
            Some(vec![0, 2])
        ))))
    );
    assert_eq!(
        parse("transform 2:1 humanize 10 5 20"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::Transform(
            slot,
            NoteTool::Humanize {
                timing: 10.0,
                velocity: 5,
                length: 0.2
            },
            None
        ))))
    );
    assert_eq!(
        parse("transform 2:1 mute on"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::Transform(
            slot,
            NoteTool::Mute(true),
            None
        ))))
    );
    for (text, kind, value) in [
        ("pitchoffset -7", OffsetKind::Pitch, -7),
        ("panoffset 30", OffsetKind::Pan, 30),
        ("decayoffset -100", OffsetKind::Decay, -100),
    ] {
        assert_eq!(
            parse(&format!("transform 2:1 {text}")),
            Ok(Some(ConsoleCommand::Notes(NotesCommand::Transform(
                slot,
                NoteTool::Offset(kind, value),
                None
            ))))
        );
    }
    assert!(parse("transform 2:1 pitchoffset 25").is_err());
    assert!(parse("transform 2:1 panoffset").is_err());
    assert_eq!(
        parse("bouncerange 1,3 5-8 inplace"),
        Ok(Some(ConsoleCommand::Routing(RoutingCommand::BounceRange(
            vec![TrackId(1), TrackId(3)],
            ExportRange::Bars(5, 8),
            true,
            true
        ))))
    );
    assert!(parse("bouncerange 1 5-8 wrong").is_err());
    assert_eq!(
        parse("savetrack 2 My kick"),
        Ok(Some(ConsoleCommand::Project(
            ProjectCommand::SaveTrackPreset(TrackId(2), "My kick".into())
        )))
    );
    assert!(parse("transform 2:1 wobble").is_err());
    assert!(parse("transform 2:1 stretch").is_err());
    let Ok(Some(ConsoleCommand::Notes(NotesCommand::Generate(
        clip,
        Generator::Chords(chords),
        from,
        to,
        add,
    )))) = parse("generate 2:1 chords 1,6,4,5 seventh inv=1 to=3 add")
    else {
        panic!("a chord generator");
    };
    assert_eq!(clip, slot);
    assert_eq!(chords.degrees, [1, 6, 4, 5]);
    assert_eq!(chords.kind, ChordKind::Seventh);
    assert_eq!(chords.inversion, 1);
    assert_eq!(from, None);
    assert_eq!(to.map(|p| p.bar), Some(3));
    assert!(add);
    assert!(matches!(
        parse("generate c1 euclid 16 5 0 36 240"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::Generate(
            _,
            Generator::Euclid(_),
            None,
            None,
            false
        ))))
    ));
    assert_eq!(
        parse("scale f# harmonic minor"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::Scale(Some(
            Some(ProjectScale {
                root: 6,
                scale: Scale::HarmonicMinor
            })
        )))))
    );
    assert_eq!(
        parse("scale off"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::Scale(Some(None)))))
    );
    assert!(parse("scale h major").is_err());
    assert!(matches!(
        parse("deletetime 2:1 2 960"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::ShiftTime(_, _, ticks)))) if ticks == -960.0
    ));
    assert_eq!(
        parse("captureslot 2:1"),
        Ok(Some(ConsoleCommand::Recording(
            RecordingCommand::CaptureMidiToSlot(TrackId(2), 0)
        )))
    );
    assert_eq!(
        parse("recslot 2:3"),
        Ok(Some(ConsoleCommand::Recording(
            RecordingCommand::RecordSlot(TrackId(2), 2, RecordLength::Line)
        )))
    );
    for (text, length) in [("8", RecordLength::Bars(8)), ("open", RecordLength::Open)] {
        let command =
            ConsoleCommand::Recording(RecordingCommand::RecordSlot(TrackId(2), 2, length));
        assert_eq!(parse(&format!("recslot 2:3 {text}")), Ok(Some(command)));
    }
    assert!(parse("recslot 2:3 long").is_err());
    for (text, bars) in [("newclip 2:3", None), ("newclip 2:3 8", Some(8))] {
        let command = ConsoleCommand::Recording(RecordingCommand::NewClip(TrackId(2), 2, bars));
        assert_eq!(parse(text), Ok(Some(command)));
    }
    let all = |place| ConsoleCommand::Scenes(SceneCommand::ToSong(GridPart::AllLines, place));
    let one = |place| ConsoleCommand::Scenes(SceneCommand::ToSong(GridPart::Lines(vec![1]), place));
    for (text, command) in [
        (
            "scenerepeats 2 3",
            ConsoleCommand::Scenes(SceneCommand::SceneRepeats(1, 3)),
        ),
        (
            "playlines",
            ConsoleCommand::Scenes(SceneCommand::PlayLines(None)),
        ),
        (
            "playlines 2",
            ConsoleCommand::Scenes(SceneCommand::PlayLines(Some(1))),
        ),
        (
            "playlines off",
            ConsoleCommand::Scenes(SceneCommand::LeaveLineOrder),
        ),
        ("tosong all", all(ArrangePlace::End)),
        ("tosong all replace", all(ArrangePlace::Replace)),
        (
            "tosong all replace nocopy",
            all(ArrangePlace::ReplaceNoCopy),
        ),
        ("tosong 2 end", one(ArrangePlace::End)),
        ("tosong 2 9", one(ArrangePlace::Bar(9))),
        (
            "sectiontoscene 1",
            ConsoleCommand::Scenes(SceneCommand::SectionToLine(0)),
        ),
    ] {
        assert_eq!(parse(text), Ok(Some(command)), "{text}");
    }
    assert!(parse("tosong").is_err() && parse("tosong 1 x").is_err());
    assert!(parse("tosong 1 3 nocopy").is_err() && parse("tosong all nocopy").is_err());
    for (text, bars) in [("scenelength 1 auto", None), ("scenelength 1 8", Some(8))] {
        assert_eq!(
            parse(text),
            Ok(Some(ConsoleCommand::Scenes(SceneCommand::SceneBars(
                0, bars
            ))))
        );
    }
    assert_eq!(
        parse("cancelrec 2"),
        Ok(Some(ConsoleCommand::Recording(
            RecordingCommand::CancelRecord(TrackId(2))
        )))
    );
    assert_eq!(
        parse("overdubclip 2:3"),
        Ok(Some(ConsoleCommand::Recording(
            RecordingCommand::OverdubClip(TrackId(2), 2)
        )))
    );
    assert_eq!(
        parse("keystrack 2"),
        Ok(Some(ConsoleCommand::Midi(MidiCommand::KeysTrack(TrackId(
            2
        )))))
    );
    assert_eq!(
        parse("noterepeat 3 1/16"),
        Ok(Some(ConsoleCommand::Drums(DrumCommand::NoteRepeat(
            TrackId(3),
            Some(f64::from(TICKS_PER_QUARTER) / 4.0)
        ))))
    );
    assert_eq!(
        parse("noterepeat 3 off"),
        Ok(Some(ConsoleCommand::Drums(DrumCommand::NoteRepeat(
            TrackId(3),
            None
        ))))
    );
    assert!(parse("noterepeat 3 1/3").is_err());
}
