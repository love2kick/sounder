//! Recordings: the arrangement, the clip slots and the overdub.

use sounder_engine::{Quantization, TrackId};
use sounder_model::SlotState;

use super::args::{
    parse_clip_ref, parse_number, parse_on_off, parse_quantization, parse_scene, parse_track,
};
use super::{Access, Line, Subject};
use crate::controller::{ClipRef, Controller, RecordLength};

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  rec on|off          Start or stop the arrangement recording: the audio input goes to the
                      armed audio tracks, and the session clips that play go to the timeline.
                      With no armed track, the notes of the keys track record.
";

/// The help lines of the recordings into clip slots.
pub(super) const HELP_SLOTS: &str =
    "  newclip <TRACK>:<SCENE> [BARS]  Put an empty MIDI clip into a slot. Without BARS
                      it has the length of its scene.
  captureslot <TRACK>:<SCENE>  Make a clip in an empty slot of the notes that you
                      played on the track while the transport ran.
  recslot <TRACK>:<SCENE> [BARS|open]  Launch the scene and record MIDI into an empty slot (after
                      a count-in from stop). It ends by itself after BARS, or after the length of
                      the scene. `recslot` on the same slot ends it at the next bar.
                      `open`: record until then, without a length and without the scene.
  cancelrec <TRACK>   Cancel the slot recording of a track: no clip comes of it.
  overdubclip <TRACK>:<SCENE>  Record the notes that you play into this MIDI clip only. The clip
                      plays. The same command ends the overdub.
";

/// The help lines of the MIDI recordings.
pub(super) const HELP_MIDI: &str = "  overdub on|off      Record the MIDI input of the armed tracks into the session clips that play.
                      With no armed MIDI track, the keys track records.
  record <TRACK> <SCENE> [BARS|open]  The same as `recslot`. `launch` on the slot ends it too.
  recquant <Q>        Set the record quantization: none, 1/16, 1/8, 1/4, 1, 2 or 4.
";

/// A command of the recordings.
#[derive(Debug, Clone, PartialEq)]
pub enum RecordingCommand {
    /// Start or stop the arrangement recording.
    ArrangementRecord(bool),
    /// Put an empty MIDI clip into a slot (track, scene index).
    NewClip(TrackId, usize, Option<u32>),
    /// Make a clip in a slot of the notes that its track played (track, scene index).
    CaptureMidiToSlot(TrackId, usize),
    /// Record into an empty slot (track, scene index), or end the recording of the slot.
    RecordSlot(TrackId, usize, RecordLength),
    /// Cancel the slot recording of a track.
    CancelRecord(TrackId),
    /// Start the overdub of the MIDI clip in a slot (track, scene index), or end it.
    OverdubClip(TrackId, usize),
    /// Turn the overdub on or off.
    Overdub(bool),
    /// Record MIDI into an empty slot (track, scene index).
    Record(TrackId, usize, RecordLength),
    /// Set the record quantization.
    RecordQuantization(Quantization),
}

impl Subject for RecordingCommand {
    const WORDS: &'static [&'static str] = &[
        "rec",
        "captureslot",
        "recslot",
        "overdubclip",
        "cancelrec",
        "newclip",
        "overdub",
        "record",
        "recquant",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("rec", [state]) => Self::ArrangementRecord(parse_on_off(state)?),
            ("captureslot", [slot]) => match parse_clip_ref(slot)? {
                ClipRef::Slot(track, scene) => Self::CaptureMidiToSlot(track, scene),
                ClipRef::Timeline(_) => return Err("Type a slot as TRACK:SCENE, like 2:1.".into()),
            },
            ("recslot", [slot, length @ ..]) if length.len() <= 1 => match parse_clip_ref(slot)? {
                ClipRef::Slot(track, scene) => {
                    Self::RecordSlot(track, scene, parse_record_length(length)?)
                }
                ClipRef::Timeline(_) => {
                    return Err("Type `recslot <TRACK>:<SCENE> [BARS|open]`.".into());
                }
            },
            ("overdubclip", [slot]) => match parse_clip_ref(slot)? {
                ClipRef::Slot(track, scene) => Self::OverdubClip(track, scene),
                ClipRef::Timeline(_) => return Err("Type `overdubclip <TRACK>:<SCENE>`.".into()),
            },
            ("cancelrec", [track]) => Self::CancelRecord(parse_track(track)?),
            ("newclip", [slot, bars @ ..]) if bars.len() <= 1 => match parse_clip_ref(slot)? {
                ClipRef::Slot(track, scene) => {
                    let bars = bars.first().map(|bars| parse_number(bars)).transpose()?;
                    Self::NewClip(track, scene, bars)
                }
                ClipRef::Timeline(_) => return Err("Type `newclip <TRACK>:<SCENE> [BARS]`.".into()),
            },
            ("overdub", [state]) => Self::Overdub(parse_on_off(state)?),
            ("record", [track, scene, length @ ..]) if length.len() <= 1 => Self::Record(
                parse_track(track)?,
                parse_scene(scene)?,
                parse_record_length(length)?,
            ),
            ("recquant", [value]) => Self::RecordQuantization(parse_quantization(value)?),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::CaptureMidiToSlot(track, scene) => controller.capture_midi_to_slot(track, scene),
            // A second `recslot` on the slot that records or waits ends it, like a second click.
            Self::RecordSlot(track, scene, length) => record_slot(controller, track, scene, length),
            Self::OverdubClip(track, scene) => controller.toggle_clip_overdub(track, scene),
            Self::CancelRecord(track) => {
                controller.cancel_slot_record(track);
                Ok(())
            }
            Self::NewClip(track, scene, bars) => controller.insert_midi_clip(track, scene, bars),
            Self::ArrangementRecord(on) => controller.set_arrangement_record(on),
            Self::Overdub(on) => {
                controller.set_overdub(on);
                Ok(())
            }
            Self::Record(track, scene, length) => record(controller, track, scene, length),
            Self::RecordQuantization(quantization) => {
                controller.set_record_quantization(quantization);
                Ok(())
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::ArrangementRecord(_)
            | Self::RecordSlot(..)
            | Self::OverdubClip(..)
            | Self::Record(..) => Access::Transport,
            Self::NewClip(..)
            | Self::CaptureMidiToSlot(..)
            | Self::CancelRecord(_)
            | Self::Overdub(_)
            | Self::RecordQuantization(_) => Access::Free,
        }
    }
}

/// Record into a slot. A second command on the slot ends the recording, like a second click.
fn record_slot(
    controller: &mut Controller,
    track: TrackId,
    scene: usize,
    length: RecordLength,
) -> Result<(), String> {
    if controller.project().slot(track, scene).is_none()
        && controller.slot_state(track, scene) != SlotState::Empty
    {
        controller.press_slot(track, scene);
        Ok(())
    } else {
        controller.record_cell(track, scene, length)
    }
}

/// Record into an empty slot and tell how the recording ends.
fn record(
    controller: &mut Controller,
    track: TrackId,
    scene: usize,
    length: RecordLength,
) -> Result<(), String> {
    controller.record_cell(track, scene, length).map(|()| {
        let end = if length == RecordLength::Open {
            ""
        } else {
            "It ends by itself. "
        };
        say!(
            "The recording waits for its start. {end}`launch {track} {}` ends it.",
            scene + 1
        )
    })
}

/// Read the optional length of a slot recording: bars, `open`, or nothing for the
/// length of the scene.
fn parse_record_length(rest: &[&str]) -> Result<RecordLength, String> {
    Ok(match rest.first() {
        None => RecordLength::Line,
        Some(&"open") => RecordLength::Open,
        Some(bars) => RecordLength::Bars(parse_number(bars)?),
    })
}
