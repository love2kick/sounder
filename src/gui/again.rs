//! "Again" (F4) and "Again on the next" (Shift+F4): the last command of the
//! person for another clip, track or device.
//!
//! The window keeps a command after it ran, also if it came from a menu or a key.
//! [`repeat_of`] names the actions that can run again. Actions that remove an
//! object, and actions of the transport, the views, the window and the files, are
//! not in it.

use sounder_core::time::TICKS_PER_QUARTER;
use sounder_engine::{ChannelTarget, DeviceId, InstrumentKind, TrackId};
use sounder_model::ClipId;

use super::actions::{Action, EditAction, RoutingAction};
use super::audio_panel;
use super::clip_editor::{NoteCommand, clip_label};
use super::commands::{Command, Run, console_entries};
use super::shortcuts::Shortcut;
use crate::controller::{ClipRef, Controller, RenderMode};

/// A command for a clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClipCommand {
    /// Split at the play position.
    Split,
    /// Put a copy after or under it.
    Duplicate,
    /// Put a copy into the slot below.
    DuplicateSlot,
    /// Copy the slot clip to the timeline.
    PutOnTimeline,
    /// Make one new clip of it.
    Consolidate,
    /// Move the hits to the grid of 1/16.
    QuantizeAudio,
    /// Turn warp on or off.
    Warp(bool),
    /// Cut it to its loop.
    Crop,
    /// Repeat its loop one time.
    DuplicateLoop,
    /// A command for the notes of a MIDI clip.
    Notes(NoteCommand),
}

/// A command for a track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackCommand {
    /// Arm or disarm it.
    Arm(bool),
    /// Put a copy after or under it.
    Duplicate,
    /// Render it to audio.
    Freeze,
    /// Change its classic synth into the new synth.
    ConvertSynth,
}

/// A command for a device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DeviceCommand {
    /// Put a copy after or under it.
    Duplicate,
    /// Put it into a rack.
    GroupIntoRack,
}

/// A command that can run again, without its object.
#[derive(Debug, Clone, PartialEq)]
pub enum Repeat {
    /// A command for a clip.
    Clip(ClipCommand),
    /// A command for a track.
    Track(TrackCommand),
    /// A command for a device.
    Device(DeviceCommand),
    /// A console line of the palette. The line names its object.
    Console(String),
}

/// The object of a command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Object {
    /// A clip.
    Clip(ClipRef),
    /// A track.
    Track(TrackId),
    /// A device.
    Device(DeviceId),
}

/// What "Again" does for an object.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Apply this action.
    Action(Action),
    /// Run this command for the notes of the clip.
    Notes(ClipRef, NoteCommand),
    /// The object has the state of the command: nothing changes.
    Nothing,
}

/// The kept command and the place of its last clip.
#[derive(Debug, Default)]
pub struct Again {
    last: Option<Repeat>,
    /// The track and the start of the last clip in ticks: "Consolidate" puts a new
    /// clip in the place of the old one, and the next clip counts from there.
    place: Option<(TrackId, f64)>,
}

impl Again {
    /// Give the kept command.
    pub fn last(&self) -> Option<&Repeat> {
        self.last.as_ref()
    }

    /// Keep a command.
    pub fn keep(&mut self, repeat: Repeat) {
        self.last = Some(repeat);
    }

    /// Keep the place of the clip of the command that runs now.
    pub fn keep_place(&mut self, controller: &Controller, clip: ClipRef) {
        if let ClipRef::Timeline(id) = clip
            && let Some((track, model)) = controller.project().clip(id)
        {
            self.place = Some((track, model.start()));
        }
    }

    /// The track and the start in ticks of the clip of the last command.
    pub fn place(&self) -> Option<(TrackId, f64)> {
        self.place
    }

    /// Forget the objects of the project before. A command without an object stays.
    pub fn new_project(&mut self) {
        self.place = None;
        self.last.take_if(|last| matches!(last, Repeat::Console(_)));
    }

    /// Put the kept command into the first row of the palette `list`.
    pub fn show_in(&self, list: &mut Vec<Command>) {
        let Some(last) = &self.last else {
            return;
        };
        let run = Run::Shortcut(Shortcut::Again);
        list.retain(|command| command.run != run);
        let row = Command {
            group: "Global".to_owned(),
            name: format!("Again: {} · {}", last.group(), last.name()),
            keys: "F4",
            run,
        };
        list.insert(0, row);
    }
}

impl Repeat {
    /// The command `command` for the notes of a MIDI clip.
    pub fn notes(command: NoteCommand) -> Self {
        Self::Clip(ClipCommand::Notes(command))
    }

    /// The group of the command in the palette.
    pub fn group(&self) -> &'static str {
        match self {
            Self::Clip(_) => "Clip",
            Self::Track(_) => "Track",
            Self::Device(_) => "Device",
            Self::Console(_) => "Console",
        }
    }

    /// The name of the command for people.
    pub fn name(&self) -> &str {
        match self {
            Self::Clip(command) => match command {
                ClipCommand::Split => "Split at the play position",
                ClipCommand::Duplicate => "Duplicate the clip",
                ClipCommand::DuplicateSlot => "Duplicate the slot clip",
                ClipCommand::PutOnTimeline => "Put on the timeline",
                ClipCommand::Consolidate => "Consolidate",
                ClipCommand::QuantizeAudio => "Quantize audio to 1/16",
                ClipCommand::Warp(true) => "Warp on",
                ClipCommand::Warp(false) => "Warp off",
                ClipCommand::Crop => "Crop to the loop",
                ClipCommand::DuplicateLoop => "Duplicate the loop",
                ClipCommand::Notes(command) => command.label(),
            },
            Self::Track(command) => match command {
                TrackCommand::Arm(true) => "Arm the track",
                TrackCommand::Arm(false) => "Disarm the track",
                TrackCommand::Duplicate => "Duplicate the track",
                TrackCommand::Freeze => "Freeze the track to audio",
                TrackCommand::ConvertSynth => "Convert to the new synth",
            },
            Self::Device(command) => match command {
                DeviceCommand::Duplicate => "Duplicate the device",
                DeviceCommand::GroupIntoRack => "Group the device into a rack",
            },
            Self::Console(line) => line,
        }
    }

    /// Tell if the edit of the command can come later: a worker renders the audio.
    pub fn may_wait(&self) -> bool {
        matches!(
            self,
            Self::Clip(ClipCommand::Consolidate) | Self::Track(TrackCommand::Freeze)
        )
    }

    /// Give what the command does for `object`.
    ///
    /// # Errors
    ///
    /// Gives the kind of object that the command needs, for example "a MIDI clip".
    pub fn step(
        &self,
        controller: &Controller,
        object: Option<Object>,
    ) -> Result<Step, &'static str> {
        match self {
            Self::Clip(command) => {
                let clip = match object {
                    Some(Object::Clip(clip)) => Some(clip),
                    _ => None,
                };
                clip_step(controller, *command, clip)
            }
            Self::Track(command) => {
                let Some(Object::Track(track)) = object else {
                    return Err("a track");
                };
                track_step(controller, *command, track)
            }
            Self::Device(command) => {
                let Some(Object::Device(device)) = object else {
                    return Err("a device");
                };
                Ok(Step::Action(match command {
                    DeviceCommand::Duplicate => Action::DuplicateDevice(device),
                    DeviceCommand::GroupIntoRack => Action::GroupIntoRack(device),
                }))
            }
            Self::Console(_) => Ok(Step::Nothing),
        }
    }
}

/// Give what `command` does for `clip` (see [`Repeat::step`]).
fn clip_step(
    controller: &Controller,
    command: ClipCommand,
    clip: Option<ClipRef>,
) -> Result<Step, &'static str> {
    let timeline = || match clip {
        Some(ClipRef::Timeline(id)) => {
            let (track, model) = controller.project().clip(id).ok_or(TIMELINE)?;
            Ok((id, track, model))
        }
        _ => Err(TIMELINE),
    };
    let slot = || match clip {
        Some(ClipRef::Slot(track, scene)) if controller.project().slot(track, scene).is_some() => {
            Ok((track, scene))
        }
        _ => Err("a clip in the Session view"),
    };
    let midi = || {
        clip.filter(|&clip| controller.midi_clip(clip).is_some())
            .ok_or("a MIDI clip")
    };
    let audio = || {
        clip.and_then(|clip| Some((clip, audio_panel::audio_of(controller, clip)?)))
            .ok_or("an audio clip")
    };
    let settings = controller.settings();
    Ok(Step::Action(match command {
        ClipCommand::Split => Action::SplitClip(timeline()?.0, settings.position),
        ClipCommand::Duplicate => Action::DuplicateClip(timeline()?.0),
        ClipCommand::DuplicateSlot => {
            let (track, scene) = slot()?;
            Action::DuplicateSlot(track, scene)
        }
        ClipCommand::PutOnTimeline => {
            let (track, scene) = slot()?;
            Action::PutOnTimeline(track, scene)
        }
        ClipCommand::Consolidate => {
            let (_, track, model) = timeline()?;
            let end = model.end(settings.tempo);
            Action::Edit(EditAction::Consolidate(track, model.start(), end))
        }
        ClipCommand::QuantizeAudio => {
            audio()?;
            Action::Edit(quantize_audio(timeline()?.0))
        }
        ClipCommand::Warp(on) => {
            let (clip, model) = audio()?;
            if model.warp.is_some() == on {
                return Ok(Step::Nothing);
            }
            audio_panel::warp_action(clip, on)
        }
        ClipCommand::Crop => Action::CropMidiClip(midi()?),
        ClipCommand::DuplicateLoop => Action::DuplicateMidiLoop(midi()?),
        ClipCommand::Notes(command) => return Ok(Step::Notes(midi()?, command)),
    }))
}

/// What a command of the timeline needs.
const TIMELINE: &str = "a clip in the Arrangement view";

/// Give what `command` does for `track` (see [`Repeat::step`]).
fn track_step(
    controller: &Controller,
    command: TrackCommand,
    track: TrackId,
) -> Result<Step, &'static str> {
    let model = controller.project().track(track).ok_or("a track")?;
    Ok(Step::Action(match command {
        TrackCommand::Arm(on) if model.armed == on => return Ok(Step::Nothing),
        TrackCommand::Arm(on) => Action::Arm(track, on),
        TrackCommand::Duplicate => Action::DuplicateTrack(track),
        TrackCommand::Freeze if controller.is_frozen(track) => return Ok(Step::Nothing),
        TrackCommand::Freeze if !model.is_midi() => return Err("a MIDI track"),
        TrackCommand::Freeze => Action::Routing(RoutingAction::Render(track, RenderMode::Freeze)),
        TrackCommand::ConvertSynth => {
            let kind = model.instrument.as_ref().map(|i| i.kind);
            if kind != Some(InstrumentKind::Synth) {
                return Err("a track with the classic synth");
            }
            Action::ConvertSynth(track)
        }
    }))
}

/// The edit of "Quantize audio to 1/16".
fn quantize_audio(clip: ClipId) -> EditAction {
    EditAction::QuantizeAudio(clip, f64::from(TICKS_PER_QUARTER) / 4.0, 1.0)
}

/// Give the command of `action` if it can run again: a command of the groups
/// "Clip", "Track" and "Device" that removes nothing and opens nothing.
pub fn repeat_of(controller: &Controller, action: &Action) -> Option<Repeat> {
    let clip = |command| Some(Repeat::Clip(command));
    let track = |command| Some(Repeat::Track(command));
    let device = |command| Some(Repeat::Device(command));
    match action {
        // A split at another place is not the command of the palette.
        Action::SplitClip(_, at) if *at == controller.settings().position => {
            clip(ClipCommand::Split)
        }
        Action::DuplicateClip(_) | Action::DuplicateClips(_) => clip(ClipCommand::Duplicate),
        Action::DuplicateSlot(..) | Action::DuplicateSlots(..) => clip(ClipCommand::DuplicateSlot),
        Action::PutOnTimeline(..) => clip(ClipCommand::PutOnTimeline),
        Action::Edit(EditAction::Consolidate(..)) => clip(ClipCommand::Consolidate),
        Action::Edit(edit @ EditAction::QuantizeAudio(id, ..)) if *edit == quantize_audio(*id) => {
            clip(ClipCommand::QuantizeAudio)
        }
        Action::WarpOn(_) | Action::SlotWarpOn(..) => clip(ClipCommand::Warp(true)),
        Action::Warp(_, None) | Action::SlotWarp(_, _, None) => clip(ClipCommand::Warp(false)),
        Action::WarpClips(_, on) => clip(ClipCommand::Warp(*on)),
        Action::CropMidiClip(_) => clip(ClipCommand::Crop),
        Action::DuplicateMidiLoop(_) => clip(ClipCommand::DuplicateLoop),
        Action::Arm(_, on) => track(TrackCommand::Arm(*on)),
        Action::DuplicateTrack(_) => track(TrackCommand::Duplicate),
        Action::ConvertSynth(_) => track(TrackCommand::ConvertSynth),
        Action::Routing(RoutingAction::Render(_, RenderMode::Freeze)) => {
            track(TrackCommand::Freeze)
        }
        Action::DuplicateDevice(_) => device(DeviceCommand::Duplicate),
        Action::GroupIntoRack(_) => device(DeviceCommand::GroupIntoRack),
        _ => None,
    }
}

/// Give the command of the console line `line` that made the edit `label`, or `None`
/// if it cannot run again: a line of the transport, the project or the browser, undo,
/// redo, and a line that removes something.
pub fn repeat_of_line(line: &str, label: &str) -> Option<Repeat> {
    const SECTIONS: [&str; 6] = [
        "Transport",
        "Project",
        "Browser",
        "Key map and control",
        "Test tone",
        "Other",
    ];
    const REMOVES: [&str; 5] = ["Delete", "Remove", "Clear", "Cut", "Unfreeze"];
    let name = line.split_whitespace().next()?.to_lowercase();
    let removes = |word: &str| {
        let word = word.to_lowercase();
        ["del", "remove", "clear", "ungroup"]
            .iter()
            .any(|r| word.starts_with(r))
            || ["del", "clear"].iter().any(|r| word.ends_with(r))
            || matches!(word.as_str(), "disconnect" | "unlink")
    };
    if matches!(name.as_str(), "undo" | "redo") || removes(&name) {
        return None;
    }
    // The second or the third word is the verb of a line like `mod 1 remove 2`.
    if line.split_whitespace().skip(1).take(2).any(removes) {
        return None;
    }
    let entries = console_entries(crate::console::HELP);
    let entry = entries.iter().find(|entry| entry.name == name)?;
    let removes = REMOVES.iter().any(|word| label.starts_with(word));
    let kept = !SECTIONS.contains(&entry.section) && !removes;
    kept.then(|| Repeat::Console(line.trim().to_owned()))
}

/// Give the name of an object for the status bar: "clip Amen 2" or "3 Bass".
pub fn object_name(controller: &Controller, object: Object) -> String {
    match object {
        Object::Clip(clip) => {
            let label = clip_label(controller, clip);
            format!("clip {}", label.unwrap_or_default())
        }
        Object::Track(track) => track_name(controller, track),
        Object::Device(device) => {
            let device = controller.project().device(device);
            device.map_or_else(String::new, |device| device.name().into_owned())
        }
    }
}

/// Give the number and the name of a track, as its header shows them.
pub fn track_name(controller: &Controller, track: TrackId) -> String {
    let model = controller.project().track(track);
    model.map_or_else(String::new, |t| format!("{} {}", t.id, t.name))
}

/// Give the clip of `track` on the timeline after the tick `start`, or the clip before it.
pub fn clip_beside(
    controller: &Controller,
    track: TrackId,
    start: f64,
    next: bool,
) -> Option<ClipId> {
    let clips = &controller.project().track(track)?.clips;
    let clip = if next {
        clips.iter().find(|clip| clip.start() > start)
    } else {
        clips.iter().rfind(|clip| clip.start() < start)
    };
    clip.map(|clip| clip.id)
}

/// Give the next slot with a clip under the slot (track, scene index).
pub fn slot_below(
    controller: &Controller,
    (track, scene): (TrackId, usize),
) -> Option<(TrackId, usize)> {
    let slots = &controller.project().track(track)?.slots;
    let rows = slots.iter().enumerate().skip(scene + 1);
    let mut filled = rows.filter(|(_, slot)| slot.is_some());
    filled.next().map(|(row, _)| (track, row))
}

/// Give the track under `track`, without the tracks of folded groups.
pub fn track_below(controller: &Controller, track: TrackId) -> Option<TrackId> {
    let project = controller.project();
    let mut tracks = project.tracks().iter().map(|t| t.id);
    tracks.find(|id| *id == track)?;
    tracks.find(|id| !project.is_hidden(*id))
}

/// Give the object of the selected device.
pub fn device_object(device: Option<(ChannelTarget, DeviceId)>) -> Option<Object> {
    device.map(|(_, id)| Object::Device(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_console_line_that_removes_or_moves_the_song_is_not_kept() {
        assert_eq!(
            repeat_of_line(" transpose c3 5 ", "Transpose"),
            Some(Repeat::Console("transpose c3 5".into()))
        );
        for (line, label) in [
            ("undo", "Transpose"),
            ("play", "Transpose"),
            ("save", "Transpose"),
            ("transpose c3 5", "Delete clip"),
            ("delnote c3 1", "Notes"),
            ("mod 1 remove 2", "Mod route"),
            ("autoclear 1", "Automation"),
            ("no-such-command", "Transpose"),
            ("", "Transpose"),
        ] {
            assert_eq!(repeat_of_line(line, label), None, "{line}");
        }
    }
}
