//! Standard MIDI files (`.mid`): read a file into a MIDI clip, write a clip into a file.
//!
//! The read takes files of type 0, 1 and 2 with a metrical time base. All
//! tracks and all channels of the file go into one clip. The clip length is
//! the end of the last event, rounded up to a whole bar of 4/4. The write
//! makes a file of type 0 with 960 ticks for each quarter note (the tick of
//! Sounder), the tempo, the time signature, the notes and the controller values.
//! The song write ([`write_song`]) makes a file of type 1: one track with the
//! tempo map and the time signatures, then one track for each MIDI track.
//!
//! MPE: a clip with note bends or note slides goes out as an MPE file (lower
//! zone, a channel from 2 to 16 for each note, see [`MpeOutput`]). A file with
//! notes on two or more channels from 2 to 16 and a pitch bend on such a
//! channel reads as MPE: the bend, CC 74 and pressure of a channel belong to its last note.

use std::path::Path;

use midly::num::{u4, u7, u14, u15, u24, u28};
use midly::{
    Format, Header, MetaMessage, MidiMessage, PitchBend, Smf, Timing, TrackEvent, TrackEventKind,
};
use sounder_core::midi::MidiEvent;
use sounder_core::midi::{ControlKind, ControlPoint};
use sounder_core::time::{TICKS_PER_QUARTER, TimeSignature};
use sounder_engine::{MidiMessage as EngineMessage, MpeOutput};
use sounder_model::{MidiClip, Note};

/// The file name extensions of MIDI files, in lower case.
pub const EXTENSIONS: [&str; 2] = ["mid", "midi"];

/// A MIDI file as a clip.
#[derive(Debug, Clone, PartialEq)]
pub struct MidiFile {
    /// The notes and controller values of all tracks and channels.
    pub clip: MidiClip,
    /// The first tempo of the file in BPM, or `None`.
    pub tempo: Option<f64>,
    /// The first track name of the file, or `None`.
    pub name: Option<String>,
}

/// Tell if a path has the extension of a MIDI file.
pub fn is_midi_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Read a MIDI file from its bytes.
///
/// # Errors
///
/// Gives a message if the bytes are not a MIDI file, or if the file uses a
/// time base in SMPTE frames.
pub fn read(bytes: &[u8]) -> Result<MidiFile, String> {
    let smf = Smf::parse(bytes).map_err(|e| format!("not a MIDI file: {e}"))?;
    let Timing::Metrical(ppq) = smf.header.timing else {
        return Err("MIDI files with a time base in SMPTE frames are not supported.".into());
    };
    let scale = f64::from(TICKS_PER_QUARTER) / f64::from(u16::from(ppq).max(1));
    let mut notes = Vec::new();
    let mut controls = Vec::new();
    let mut tempo = None;
    let mut name = None;
    let mut end = 0.0_f64;
    let mpe = is_mpe(&smf);
    for track in &smf.tracks {
        // The notes that play: channel, key, start tick and velocity.
        let mut open: Vec<(u8, u8, f64, u8)> = Vec::new();
        // The last note of each channel, for the MPE values.
        let mut channel_note: [Option<u8>; 16] = [None; 16];
        let mut tick: u64 = 0;
        for event in track {
            tick += u64::from(u32::from(event.delta));
            let at = tick as f64 * scale;
            end = end.max(at);
            match event.kind {
                TrackEventKind::Midi { channel, message } => {
                    let channel = u8::from(channel);
                    let note_end =
                        |key: u8, open: &mut Vec<(u8, u8, f64, u8)>, notes: &mut Vec<Note>| {
                            if let Some(index) = open
                                .iter()
                                .position(|(c, k, ..)| *c == channel && *k == key)
                            {
                                let (_, _, start, velocity) = open.remove(index);
                                notes.push(Note {
                                    start,
                                    length: (at - start).max(1.0),
                                    pitch: key,
                                    velocity,
                                    chance: sounder_model::FULL_CHANCE,
                                    ..Default::default()
                                });
                            }
                        };
                    match message {
                        MidiMessage::NoteOn { key, vel } if u8::from(vel) > 0 => {
                            note_end(u8::from(key), &mut open, &mut notes);
                            open.push((channel, u8::from(key), at, u8::from(vel)));
                            channel_note[usize::from(channel & 0x0f)] = Some(u8::from(key));
                        }
                        MidiMessage::NoteOn { key, .. } | MidiMessage::NoteOff { key, .. } => {
                            note_end(u8::from(key), &mut open, &mut notes);
                        }
                        other => {
                            let member = mpe && channel != 0;
                            let note = channel_note[usize::from(channel & 0x0f)].filter(|_| member);
                            if let Some((kind, value)) = control(other)
                                // A value of a member channel before its first note has no note.
                                && (!member || note.is_some())
                            {
                                let kind = match (note, kind) {
                                    (Some(pitch), ControlKind::PitchBend) => {
                                        ControlKind::NoteBend(pitch)
                                    }
                                    (
                                        Some(pitch),
                                        ControlKind::Cc(sounder_core::midi::CC_SLIDE),
                                    ) => ControlKind::NoteSlide(pitch),
                                    (Some(pitch), ControlKind::ChannelPressure) => {
                                        ControlKind::PolyPressure(pitch)
                                    }
                                    _ => kind,
                                };
                                controls.push(ControlPoint {
                                    tick: at,
                                    kind,
                                    value,
                                });
                            }
                        }
                    }
                }
                TrackEventKind::Meta(MetaMessage::Tempo(micros)) if tempo.is_none() => {
                    let micros = f64::from(u32::from(micros)).max(1.0);
                    tempo = Some(60.0e6 / micros);
                }
                TrackEventKind::Meta(MetaMessage::TrackName(text)) if name.is_none() => {
                    let text = String::from_utf8_lossy(text).trim().to_owned();
                    name = (!text.is_empty()).then_some(text);
                }
                _ => {}
            }
        }
        // A note without an end ends with its track.
        let track_end = tick as f64 * scale;
        for (_, key, start, velocity) in open {
            notes.push(Note {
                start,
                length: (track_end - start).max(1.0),
                pitch: key,
                velocity,
                chance: sounder_model::FULL_CHANCE,
                ..Default::default()
            });
        }
    }
    for note in &notes {
        end = end.max(note.start + note.length);
    }
    let bar = f64::from(TimeSignature::default().ticks_per_bar());
    let length = ((end / bar).ceil() * bar).max(bar);
    let clip = MidiClip::new(notes, length, true).with_controls(controls);
    Ok(MidiFile { clip, tempo, name })
}

/// Read a MIDI file.
///
/// # Errors
///
/// Gives a message if the file cannot be read or is not a MIDI file.
pub fn load(path: &Path) -> Result<MidiFile, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    read(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Tell if a file is an MPE file: notes on two or more channels from 2 to 16
/// and a pitch bend on one of them.
fn is_mpe(smf: &Smf<'_>) -> bool {
    let mut note_channels = 0u16;
    let mut bend_channels = 0u16;
    for event in smf.tracks.iter().flatten() {
        if let TrackEventKind::Midi { channel, message } = event.kind {
            let bit = 1u16 << u8::from(channel);
            match message {
                MidiMessage::NoteOn { .. } => note_channels |= bit,
                MidiMessage::PitchBend { .. } => bend_channels |= bit,
                _ => {}
            }
        }
    }
    // Channel 1 (bit 0) is the master channel.
    let members = note_channels & !1;
    members.count_ones() >= 2 && bend_channels & members != 0
}

/// Give the controller kind and value of a channel message, or `None` for other messages.
fn control(message: MidiMessage) -> Option<(ControlKind, u16)> {
    Some(match message {
        MidiMessage::Controller { controller, value } => (
            ControlKind::Cc(u8::from(controller)),
            u16::from(u8::from(value)),
        ),
        MidiMessage::PitchBend { bend } => (ControlKind::PitchBend, u16::from(bend.0)),
        MidiMessage::ChannelAftertouch { vel } => {
            (ControlKind::ChannelPressure, u16::from(u8::from(vel)))
        }
        MidiMessage::Aftertouch { key, vel } => (
            ControlKind::PolyPressure(u8::from(key)),
            u16::from(u8::from(vel)),
        ),
        _ => return None,
    })
}

/// Give the channel message of a controller value.
fn control_message(point: &ControlPoint) -> MidiMessage {
    let byte = |value: u16| u7::new(value.min(127) as u8);
    match point.kind {
        // The plain file has one channel: a note bend becomes the channel
        // bend, a note slide becomes CC 74. A clip with them goes out as MPE (`mpe_events`).
        ControlKind::PitchBend | ControlKind::NoteBend(_) => MidiMessage::PitchBend {
            bend: PitchBend(u14::new(point.value.min(0x3fff))),
        },
        ControlKind::NoteSlide(_) => MidiMessage::Controller {
            controller: u7::new(sounder_core::midi::CC_SLIDE),
            value: byte(point.value),
        },
        ControlKind::Cc(controller) => MidiMessage::Controller {
            controller: u7::new(controller & 0x7f),
            value: byte(point.value),
        },
        ControlKind::ChannelPressure => MidiMessage::ChannelAftertouch {
            vel: byte(point.value),
        },
        ControlKind::PolyPressure(key) => MidiMessage::Aftertouch {
            key: u7::new(key & 0x7f),
            vel: byte(point.value),
        },
    }
}

/// Write a clip as a MIDI file of type 0 on channel 1.
///
/// `tempo` is in BPM. The file has the track name `name`.
pub fn write(clip: &MidiClip, tempo: f64, signature: TimeSignature, name: &str) -> Vec<u8> {
    let mut track = vec![
        meta(MetaMessage::TrackName(name.as_bytes())),
        meta(MetaMessage::Tempo(tempo_value(tempo))),
        meta(signature_message(signature)),
    ];
    let end = push_events(&mut track, clip_events(clip), 0);
    let end = tick(clip.length()).max(end);
    end_track(&mut track, end);
    to_bytes(Format::SingleTrack, vec![track])
}

/// One track of a song file: the name and the notes and controller values.
pub struct SongTrack<'a> {
    /// The track name.
    pub name: &'a str,
    /// The notes and controller values, with ticks from the song start.
    pub clip: &'a MidiClip,
}

/// Write a song as a MIDI file of type 1.
///
/// The first track has the tempo map (`tempos`: tick and BPM) and the time
/// signature changes (`signatures`: tick and signature). Each [`SongTrack`]
/// becomes one more track on channel 1 (an MPE clip uses its channels).
pub fn write_song(
    tempos: &[(f64, f64)],
    signatures: &[(f64, TimeSignature)],
    tracks: &[SongTrack<'_>],
    name: &str,
) -> Vec<u8> {
    let mut conductor = vec![meta(MetaMessage::TrackName(name.as_bytes()))];
    let mut timed: Vec<(u64, u8, TrackEventKind<'static>)> = Vec::new();
    for (at, signature) in signatures {
        timed.push((
            tick(*at),
            0,
            TrackEventKind::Meta(signature_message(*signature)),
        ));
    }
    for (at, bpm) in tempos {
        timed.push((
            tick(*at),
            1,
            TrackEventKind::Meta(MetaMessage::Tempo(tempo_value(*bpm))),
        ));
    }
    timed.sort_by_key(|(at, order, _)| (*at, *order));
    let end = push_events(&mut conductor, timed, 0);
    end_track(&mut conductor, end);
    let mut file = vec![conductor];
    for track in tracks {
        let mut events = vec![meta(MetaMessage::TrackName(track.name.as_bytes()))];
        let end = push_events(&mut events, clip_events(track.clip), 0);
        end_track(&mut events, tick(track.clip.length()).max(end));
        file.push(events);
    }
    to_bytes(Format::Parallel, file)
}

/// Give a position in ticks as a whole file tick.
fn tick(ticks: f64) -> u64 {
    ticks.max(0.0).round() as u64
}

/// Give the tempo meta value of a tempo in BPM: microseconds for each quarter note.
fn tempo_value(tempo: f64) -> u24 {
    let micros = (60.0e6 / tempo.max(1.0)).round() as u32;
    u24::new(micros.min(0xff_ffff))
}

/// Give the time signature meta message of a signature.
fn signature_message(signature: TimeSignature) -> MetaMessage<'static> {
    let denominator = u8::try_from(signature.denominator().max(1).trailing_zeros()).unwrap_or(2);
    MetaMessage::TimeSignature(signature.numerator(), denominator, 24, 8)
}

/// Add timed events to a track as delta times after `last`. Give the tick of the last event.
fn push_events<'a>(
    track: &mut Vec<TrackEvent<'a>>,
    events: Vec<(u64, u8, TrackEventKind<'a>)>,
    mut last: u64,
) -> u64 {
    for (at, _, kind) in events {
        track.push(TrackEvent {
            delta: u28::new(delta(at, last)),
            kind,
        });
        last = at;
    }
    last
}

/// End a track at the tick `end`. `end` must not be before the last event.
fn end_track(track: &mut Vec<TrackEvent<'_>>, end: u64) {
    let last: u64 = track.iter().map(|e| u64::from(u32::from(e.delta))).sum();
    track.push(TrackEvent {
        delta: u28::new(delta(end.max(last), last)),
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });
}

/// Give the bytes of a file with 960 ticks for each quarter note.
fn to_bytes(format: Format, tracks: Vec<Vec<TrackEvent<'_>>>) -> Vec<u8> {
    let ppq = u15::new(TICKS_PER_QUARTER as u16);
    let smf = Smf {
        header: Header::new(format, Timing::Metrical(ppq)),
        tracks,
    };
    let mut bytes = Vec::new();
    // A write into memory does not fail.
    let _ = smf.write_std(&mut bytes);
    bytes
}

/// Give the events of a clip, sorted: tick, order at the same tick and kind.
fn clip_events(clip: &MidiClip) -> Vec<(u64, u8, TrackEventKind<'static>)> {
    // Controller values come first, then note ends, then note starts: a note
    // end and a new start of the same key at the same tick stay in the right order.
    let mpe = clip
        .controls()
        .iter()
        .any(|c| matches!(c.kind, ControlKind::NoteBend(_) | ControlKind::NoteSlide(_)));
    let mut events: Vec<(u64, u8, TrackEventKind<'_>)> =
        if mpe { mpe_events(clip) } else { Vec::new() };
    let channel = u4::new(0);
    for point in clip.controls().iter().filter(|_| !mpe) {
        let message = control_message(point);
        events.push((
            tick(point.tick),
            0,
            TrackEventKind::Midi { channel, message },
        ));
    }
    for note in clip.notes().iter().filter(|_| !mpe) {
        let key = u7::new(note.pitch & 0x7f);
        let start = TrackEventKind::Midi {
            channel,
            message: MidiMessage::NoteOn {
                key,
                vel: u7::new(note.velocity.clamp(1, 127)),
            },
        };
        let end = TrackEventKind::Midi {
            channel,
            message: MidiMessage::NoteOff {
                key,
                vel: u7::new(64),
            },
        };
        events.push((tick(note.start), 2, start));
        events.push((tick(note.start + note.length), 1, end));
    }
    events.sort_by_key(|(at, order, _)| (*at, *order));
    events
}

/// Give the events of an MPE file of a clip: tick, order at the same tick and kind.
///
/// At the same tick, note ends come first, then note starts, then the
/// controller values, so a bend at a note start goes to the channel of that note.
fn mpe_events(clip: &MidiClip) -> Vec<(u64, u8, TrackEventKind<'static>)> {
    let mut timed: Vec<(u64, u8, MidiEvent)> = Vec::new();
    for note in clip.notes() {
        let start = MidiEvent::NoteOn {
            pitch: note.pitch,
            velocity: note.velocity.clamp(1, 127),
        };
        timed.push((tick(note.start), 1, start));
        let end = MidiEvent::note_off(note.pitch);
        timed.push((tick(note.start + note.length), 0, end));
    }
    for point in clip.controls() {
        let event = MidiEvent::Control {
            kind: point.kind,
            value: point.value,
        };
        timed.push((tick(point.tick), 2, event));
    }
    timed.sort_by_key(|(at, order, _)| (*at, *order));
    let mut output = MpeOutput::default();
    let mut events = Vec::new();
    for (at, order, event) in timed {
        for message in output.messages(event).into_iter().flatten() {
            if let Some(kind) = file_event(message) {
                events.push((at, order, kind));
            }
        }
    }
    events
}

/// Give the file event of an engine channel message, or `None` for a system message.
fn file_event(message: EngineMessage) -> Option<TrackEventKind<'static>> {
    let byte = |value: u8| u7::new(value & 0x7f);
    let (channel, message) = match message {
        EngineMessage::NoteOn {
            channel,
            pitch,
            velocity,
        } => (
            channel,
            MidiMessage::NoteOn {
                key: byte(pitch),
                vel: byte(velocity),
            },
        ),
        EngineMessage::NoteOff {
            channel,
            pitch,
            velocity,
        } => (
            channel,
            MidiMessage::NoteOff {
                key: byte(pitch),
                vel: u7::new(velocity.min(127)),
            },
        ),
        EngineMessage::ControlChange {
            channel,
            controller,
            value,
        } => (
            channel,
            MidiMessage::Controller {
                controller: byte(controller),
                value: byte(value),
            },
        ),
        EngineMessage::PitchBend { channel, value } => (
            channel,
            MidiMessage::PitchBend {
                bend: PitchBend(u14::new(value.min(0x3fff))),
            },
        ),
        EngineMessage::ChannelPressure { channel, value } => {
            (channel, MidiMessage::ChannelAftertouch { vel: byte(value) })
        }
        EngineMessage::PolyPressure {
            channel,
            pitch,
            value,
        } => (
            channel,
            MidiMessage::Aftertouch {
                key: byte(pitch),
                vel: byte(value),
            },
        ),
        _ => return None,
    };
    Some(TrackEventKind::Midi {
        channel: u4::new(channel & 0x0f),
        message,
    })
}

/// Give the tick distance from `last` to `at`, limited to the 28-bit range of a MIDI file.
fn delta(at: u64, last: u64) -> u32 {
    (at - last).min(0x0fff_ffff) as u32
}

fn meta(message: MetaMessage<'_>) -> TrackEvent<'_> {
    TrackEvent {
        delta: u28::new(0),
        kind: TrackEventKind::Meta(message),
    }
}

#[cfg(test)]
mod tests {
    use sounder_core::midi::ControlKind;

    use super::*;

    fn note(start: f64, length: f64, pitch: u8, velocity: u8) -> Note {
        Note {
            start,
            length,
            pitch,
            velocity,
            chance: sounder_model::FULL_CHANCE,
            ..Default::default()
        }
    }

    #[test]
    fn write_and_read_give_the_same_clip() {
        let point = |tick: f64, kind: ControlKind, value: u16| ControlPoint { tick, kind, value };
        let clip = MidiClip::new(
            vec![
                note(0.0, 480.0, 60, 100),
                note(480.0, 480.0, 60, 90),
                note(960.0, 240.0, 64, 1),
            ],
            3_840.0,
            true,
        )
        .with_controls(vec![
            point(0.0, ControlKind::PitchBend, 0),
            point(100.0, ControlKind::PitchBend, 16_383),
            point(200.0, ControlKind::Cc(64), 127),
            point(300.0, ControlKind::ChannelPressure, 50),
            point(400.0, ControlKind::PolyPressure(60), 70),
        ]);
        let bytes = write(&clip, 128.0, TimeSignature::default(), "Bass");
        let file = read(&bytes).unwrap();
        assert_eq!(file.clip, clip);
        assert_eq!(file.name.as_deref(), Some("Bass"));
        assert!((file.tempo.unwrap() - 128.0).abs() < 0.01);
    }

    #[test]
    fn mpe_clip_goes_through_a_file() {
        let point = |tick: f64, kind: ControlKind, value: u16| ControlPoint { tick, kind, value };
        let clip = MidiClip::new(
            vec![note(0.0, 960.0, 60, 100), note(0.0, 960.0, 64, 90)],
            3_840.0,
            true,
        )
        .with_controls(vec![
            point(240.0, ControlKind::NoteBend(64), 10_000),
            point(480.0, ControlKind::NoteSlide(60), 90),
            point(600.0, ControlKind::PolyPressure(60), 40),
            point(700.0, ControlKind::Cc(1), 20),
        ]);
        let bytes = write(&clip, 120.0, TimeSignature::default(), "MPE");
        let file = read(&bytes).unwrap();
        assert_eq!(file.clip.notes(), clip.notes());
        // The write sets the bend of each note channel to the center at the note start.
        let kept: Vec<ControlPoint> = file
            .clip
            .controls()
            .iter()
            .filter(|p| !(p.tick == 0.0 && matches!(p.kind, ControlKind::NoteBend(_))))
            .copied()
            .collect();
        assert_eq!(kept, clip.controls());
    }

    #[test]
    fn read_scales_the_time_base_and_merges_tracks() {
        // Type 1, 96 ticks for each quarter note, two tracks, a note without an end.
        let on = |key: u8| TrackEventKind::Midi {
            channel: u4::new(1),
            message: MidiMessage::NoteOn {
                key: u7::new(key),
                vel: u7::new(100),
            },
        };
        let off = |key: u8| TrackEventKind::Midi {
            channel: u4::new(1),
            message: MidiMessage::NoteOn {
                key: u7::new(key),
                vel: u7::new(0),
            },
        };
        let event = |delta: u32, kind| TrackEvent {
            delta: u28::new(delta),
            kind,
        };
        let smf = Smf {
            header: Header::new(Format::Parallel, Timing::Metrical(u15::new(96))),
            tracks: vec![
                vec![event(0, on(60)), event(96, off(60))],
                vec![
                    event(192, on(62)),
                    event(480, TrackEventKind::Meta(MetaMessage::EndOfTrack)),
                ],
            ],
        };
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        let file = read(&bytes).unwrap();
        assert_eq!(
            file.clip.notes(),
            [note(0.0, 960.0, 60, 100), note(1_920.0, 4_800.0, 62, 100)]
        );
        // The last event at tick 6720 gives two bars.
        assert_eq!(file.clip.length(), 7_680.0);
        assert_eq!(file.tempo, None);
    }

    #[test]
    fn other_bytes_give_an_error() {
        assert!(read(b"RIFF....").is_err());
        assert!(read(b"not midi").is_err());
        assert!(is_midi_file(Path::new("a/song.MID")));
        assert!(!is_midi_file(Path::new("song.wav")));
    }

    #[test]
    fn cut_and_damaged_files_give_an_error_or_a_clip_and_no_panic() {
        let clip = MidiClip::new(
            vec![note(0.0, 480.0, 60, 100), note(960.0, 240.0, 64, 1)],
            3_840.0,
            true,
        );
        let bytes = write(&clip, 120.0, TimeSignature::default(), "Test");
        for end in 0..bytes.len() {
            if let Ok(file) = read(&bytes[..end]) {
                check_clip(&file.clip);
            }
        }
        // A time base of 0 ticks for each quarter note.
        let mut zero = bytes.clone();
        zero[12] = 0;
        zero[13] = 0;
        check_clip(&read(&zero).unwrap().clip);
        // Large delta times: the largest variable length value.
        for (index, byte) in bytes.iter().enumerate().skip(22) {
            let mut damaged = bytes.clone();
            damaged[index] = byte ^ 0xff;
            if let Ok(file) = read(&damaged) {
                check_clip(&file.clip);
            }
        }
    }

    /// Check that all note times and lengths are finite and not negative.
    fn check_clip(clip: &MidiClip) {
        assert!(clip.length().is_finite() && clip.length() >= 0.0);
        for note in clip.notes() {
            assert!(note.start.is_finite() && note.start >= 0.0, "{note:?}");
            assert!(note.length.is_finite() && note.length > 0.0, "{note:?}");
        }
    }
}
