use super::*;

#[test]
fn mpe_output_gives_each_note_a_channel() {
    let mut mpe = MpeOutput::default();
    let on = |pitch| MidiEvent::NoteOn {
        pitch,
        velocity: 100,
    };
    let [bend, start] = mpe.messages(on(60));
    assert_eq!(
        bend,
        Some(MidiMessage::PitchBend {
            channel: 1,
            value: sounder_core::midi::BEND_CENTER
        })
    );
    assert_eq!(
        start,
        Some(MidiMessage::NoteOn {
            channel: 1,
            pitch: 60,
            velocity: 100
        })
    );
    let [_, second] = mpe.messages(on(64));
    assert!(matches!(
        second,
        Some(MidiMessage::NoteOn { channel: 2, .. })
    ));
    // The bend of a note goes to its channel, a channel value to the master channel.
    let bend = MidiEvent::Control {
        kind: ControlKind::NoteBend(64),
        value: 9_000,
    };
    assert_eq!(
        mpe.messages(bend)[0],
        Some(MidiMessage::PitchBend {
            channel: 2,
            value: 9_000
        })
    );
    let wheel = MidiEvent::Control {
        kind: ControlKind::Cc(1),
        value: 5,
    };
    assert!(matches!(
        mpe.messages(wheel)[0],
        Some(MidiMessage::ControlChange { channel: 0, .. })
    ));
    assert_eq!(
        mpe.messages(MidiEvent::note_off(60))[0],
        Some(MidiMessage::NoteOff {
            channel: 1,
            pitch: 60,
            velocity: DEFAULT_RELEASE_VELOCITY,
        })
    );
    // The freed channel 1 was used longest ago, but channel 3 was never used.
    let [_, third] = mpe.messages(on(67));
    assert!(matches!(
        third,
        Some(MidiMessage::NoteOn { channel: 3, .. })
    ));
    // A value of a note that ended goes nowhere.
    let late = MidiEvent::Control {
        kind: ControlKind::NoteSlide(60),
        value: 1,
    };
    assert_eq!(mpe.messages(late), [None, None]);
}

#[test]
fn mpe_input_gives_note_expressions() {
    let mut mpe = MpeInput::default();
    let control = |kind, value| Some(MidiEvent::Control { kind, value });
    // A value on a note channel before its first note is ignored.
    assert_eq!(
        mpe.event(MidiMessage::PitchBend {
            channel: 1,
            value: 9000
        }),
        None
    );
    let on = MidiMessage::NoteOn {
        channel: 1,
        pitch: 60,
        velocity: 90,
    };
    assert_eq!(mpe.event(on), on.event());
    mpe.event(MidiMessage::NoteOn {
        channel: 2,
        pitch: 64,
        velocity: 90,
    });
    assert_eq!(
        mpe.event(MidiMessage::PitchBend {
            channel: 1,
            value: 9000
        }),
        control(ControlKind::NoteBend(60), 9000)
    );
    assert_eq!(
        mpe.event(MidiMessage::ControlChange {
            channel: 2,
            controller: 74,
            value: 33
        }),
        control(ControlKind::NoteSlide(64), 33)
    );
    assert_eq!(
        mpe.event(MidiMessage::ChannelPressure {
            channel: 2,
            value: 70
        }),
        control(ControlKind::PolyPressure(64), 70)
    );
    // The master channel is for all notes.
    assert_eq!(
        mpe.event(MidiMessage::PitchBend {
            channel: 0,
            value: 100
        }),
        control(ControlKind::PitchBend, 100)
    );
    // Another controller on a note channel stays a controller.
    assert_eq!(
        mpe.event(MidiMessage::ControlChange {
            channel: 2,
            controller: 1,
            value: 5
        }),
        control(ControlKind::Cc(1), 5)
    );
}

#[test]
fn parses_channel_messages() {
    assert_eq!(
        MidiMessage::parse(&[0x91, 60, 100]),
        Some(MidiMessage::NoteOn {
            channel: 1,
            pitch: 60,
            velocity: 100
        })
    );
    assert_eq!(
        MidiMessage::parse(&[0x90, 60, 0]),
        Some(MidiMessage::NoteOff {
            channel: 0,
            pitch: 60,
            velocity: DEFAULT_RELEASE_VELOCITY,
        })
    );
    assert_eq!(
        MidiMessage::parse(&[0x82, 61, 20]),
        Some(MidiMessage::NoteOff {
            channel: 2,
            pitch: 61,
            velocity: 20,
        })
    );
    assert_eq!(
        MidiMessage::parse(&[0xb0, 7, 90]),
        Some(MidiMessage::ControlChange {
            channel: 0,
            controller: 7,
            value: 90
        })
    );
    assert_eq!(MidiMessage::parse(&[0xf8]), Some(MidiMessage::Clock));
    assert_eq!(
        MidiMessage::parse(&[0xe0, 0x00, 0x40]),
        Some(MidiMessage::PitchBend {
            channel: 0,
            value: 8192
        })
    );
    assert_eq!(
        MidiMessage::parse(&[0xd3, 77]),
        Some(MidiMessage::ChannelPressure {
            channel: 3,
            value: 77
        })
    );
    assert_eq!(MidiMessage::parse(&[0xf0, 1, 2]), None);
    assert_eq!(MidiMessage::parse(&[0x90, 60]), None);
    assert_eq!(MidiMessage::parse(&[]), None);
}

#[test]
fn bytes_round_trip() {
    for message in [
        MidiMessage::NoteOn {
            channel: 3,
            pitch: 64,
            velocity: 1,
        },
        MidiMessage::NoteOff {
            channel: 15,
            pitch: 0,
            velocity: 30,
        },
        MidiMessage::ControlChange {
            channel: 0,
            controller: 74,
            value: 127,
        },
        MidiMessage::PitchBend {
            channel: 2,
            value: 16_383,
        },
        MidiMessage::PitchBend {
            channel: 2,
            value: 1,
        },
        MidiMessage::ChannelPressure {
            channel: 9,
            value: 5,
        },
        MidiMessage::PolyPressure {
            channel: 1,
            pitch: 60,
            value: 99,
        },
        MidiMessage::Clock,
        MidiMessage::Start,
        MidiMessage::Continue,
        MidiMessage::Stop,
        MidiMessage::SongPosition(1_000),
    ] {
        assert_eq!(
            MidiMessage::parse(message.to_bytes().as_slice()),
            Some(message)
        );
        if let Some(event) = message.event() {
            let channel = message.channel().unwrap();
            assert_eq!(MidiMessage::from_event(channel, event), message);
        }
    }
}

#[test]
fn input_frames_keep_time_distances() {
    // A block of 480 frames at 48 kHz is 10 ms.
    let now = 1_000_000_000;
    let at = |ms: f64| (now as f64 - 10.0e6 + ms * 1.0e6) as u64;
    assert_eq!(input_frame(at(0.0), now, 480, 48_000.0), 0);
    assert_eq!(input_frame(at(5.0), now, 480, 48_000.0), 240);
    assert_eq!(input_frame(at(9.99), now, 480, 48_000.0), 479);
    // Late and early messages stay in the block.
    assert_eq!(input_frame(0, now, 480, 48_000.0), 0);
    assert_eq!(input_frame(now + 5_000_000, now, 480, 48_000.0), 479);
}

#[test]
fn note_buffer_drops_events_when_full() {
    let mut buffer = NoteBuffer::default();
    for pitch in 0..100 {
        buffer.note_on(pitch, 0);
    }
    assert_eq!(buffer.events().len(), NOTE_BUFFER_CAPACITY);
    assert_eq!(
        buffer.events()[0],
        MidiEvent::NoteOn {
            pitch: 0,
            velocity: 1
        }
    );
    buffer.clear();
    assert!(buffer.events().is_empty());
}
