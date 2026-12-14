//! User actions of the window and their effect on the controller.
//!
//! The views read the controller state and give a list of actions. The
//! window applies the actions after the views. Thus the views need only a
//! shared reference to the controller.

use std::path::PathBuf;

use sounder_core::time::TimeSignature;
use sounder_engine::{
    ChannelParam, ChannelTarget, ClipParams, DeviceId, DeviceKind, InstrumentKind, LaunchMode,
    LoopRange, Quantization, ReturnId, TrackId,
};

use crate::controller::{Controller, LearnTarget};

/// The file name extensions for the file dialog.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "wav", "wave", "aif", "aiff", "flac", "mp3", "ogg", "oga", "m4a", "mp4", "aac", "caf",
];

/// A change that the user asks for in the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Start to play.
    Play,
    /// Stop, or go to the start if already stopped.
    Stop,
    /// Go to bar 1.
    ToStart,
    /// Set the tempo in BPM.
    Tempo(f64),
    /// Set the time signature.
    Signature(TimeSignature),
    /// Turn the loop on or off.
    LoopEnabled(bool),
    /// Set the loop range in bars. The loop state (on or off) does not change.
    LoopRange {
        /// The first bar. Bars start at 1.
        start_bar: u64,
        /// The length in bars.
        bars: u64,
    },
    /// Turn the metronome on or off.
    Metronome(bool),
    /// Open the file dialog.
    OpenFileDialog,
    /// Open or close the MIDI window.
    OpenMidiWindow,
    /// Load audio files into new tracks.
    Load(Vec<PathBuf>),
    /// Remove a track.
    RemoveTrack(TrackId),
    /// Move a clip to the start of a bar.
    MoveClip(TrackId, u64),
    /// Repeat a clip for a number of bars, or play it one time (`None`).
    ClipLoop(TrackId, Option<u64>),
    /// Change a mixer channel.
    Channel(ChannelTarget, ChannelParam),
    /// Set a send.
    Send {
        /// The track.
        track: TrackId,
        /// The return track.
        target: ReturnId,
        /// The level as a linear gain.
        level: f32,
        /// Tells if the send is pre-fader.
        pre_fader: bool,
    },
    /// Add a return track.
    AddReturn,
    /// Remove a return track.
    RemoveReturn(ReturnId),
    /// Press a clip slot (track, scene index).
    PressSlot(TrackId, usize),
    /// Release a clip slot (track, scene index).
    ReleaseSlot(TrackId, usize),
    /// Launch a scene (scene index).
    LaunchScene(usize),
    /// Stop the session clip of a track, or of all tracks for `None`.
    StopClips(Option<TrackId>),
    /// Stop all session clips and play the arrangement again.
    BackToArrangement,
    /// Set the launch grid.
    Quantization(Quantization),
    /// Add a scene.
    AddScene,
    /// Remove a scene (scene index).
    RemoveScene(usize),
    /// Open the file dialog for a clip slot (track, scene index).
    OpenSlotDialog(TrackId, usize),
    /// Load an audio file into a clip slot. The clip is looped.
    LoadSlot(PathBuf, TrackId, usize),
    /// Empty a clip slot (track, scene index).
    ClearSlot(TrackId, usize),
    /// Set the launch mode of a clip slot (track, scene index).
    SlotMode(TrackId, usize, LaunchMode),
    /// Set if the clip of a slot repeats (track, scene index).
    SlotLoop(TrackId, usize, bool),
    /// Add a MIDI track with an instrument.
    AddMidiTrack(InstrumentKind),
    /// Set a parameter of the instrument of a track (track, parameter index, value).
    InstrumentParam(TrackId, usize, f32),
    /// Open the file dialog for the sample of a sampler track.
    OpenSampleDialog(TrackId),
    /// Load a sample into the sampler of a track.
    LoadSample(PathBuf, TrackId),
    /// Arm a track for the MIDI input, or disarm it.
    Arm(TrackId, bool),
    /// Send the notes of a track to the MIDI output, or stop it.
    MidiOut(TrackId, bool),
    /// Record into an empty clip slot (track, scene index).
    RecordSlot(TrackId, usize),
    /// Set the grid for the note starts of a recording.
    RecordQuantization(Quantization),
    /// Copy the MIDI clip of a slot (track, scene index) to the timeline at bar 1, four times.
    PutOnTimeline(TrackId, usize),
    /// Start a note on the armed track (pitch, velocity).
    NoteOn(u8, u8),
    /// End a note on the armed track.
    NoteOff(u8),
    /// Open a MIDI input port by its ID, or close the input.
    MidiInput(Option<String>),
    /// Open a MIDI output port by its ID, or close the output.
    MidiOutput(Option<String>),
    /// Wait for a MIDI controller for a target.
    Learn(LearnTarget),
    /// Stop the wait of MIDI learn.
    CancelLearn,
    /// Remove the MIDI controller connection of a target.
    ForgetLearn(LearnTarget),
    /// Add an effect device at the end of the chain of a channel.
    AddDevice(ChannelTarget, DeviceKind),
    /// Remove an effect device.
    RemoveDevice(DeviceId),
    /// Move an effect device to a position (from 0) in its chain.
    MoveDevice(DeviceId, usize),
    /// Turn the bypass of an effect device on or off.
    DeviceBypass(DeviceId, bool),
    /// Set a parameter of an effect device (device, parameter index, value).
    DeviceParam(DeviceId, usize, f32),
}

/// The number of times that "put on timeline" repeats a clip.
const TIMELINE_REPEATS: u32 = 4;

/// Apply an action. The file dialog actions are not applied here: the window opens the dialog.
///
/// # Errors
///
/// Gives a message for the user if the controller rejects the action.
pub fn apply(controller: &mut Controller, action: Action) -> Result<(), String> {
    match action {
        Action::Play => controller.play(),
        Action::Stop => controller.stop(),
        Action::ToStart => controller.locate_bar(1),
        Action::Tempo(bpm) => controller.set_tempo(bpm),
        Action::Signature(signature) => controller.set_signature(signature),
        Action::LoopEnabled(enabled) => controller.set_loop_enabled(enabled),
        Action::LoopRange { start_bar, bars } => {
            let enabled = controller.settings().loop_enabled;
            controller.set_loop_bars(start_bar, bars)?;
            if !enabled {
                controller.set_loop_enabled(false);
            }
        }
        Action::Metronome(enabled) => controller.set_metronome(enabled),
        Action::OpenFileDialog
        | Action::OpenMidiWindow
        | Action::OpenSlotDialog(..)
        | Action::OpenSampleDialog(_) => {}
        Action::Load(paths) => {
            for path in paths {
                controller.load(path)?;
            }
        }
        Action::RemoveTrack(id) => controller.remove_track(id)?,
        Action::MoveClip(id, bar) => controller.move_clip(id, bar)?,
        Action::ClipLoop(id, bars) => controller.set_clip_loop(id, bars)?,
        Action::Channel(target, param) => controller.set_channel(target, param)?,
        Action::Send {
            track,
            target,
            level,
            pre_fader,
        } => controller.set_send(track, target, level, pre_fader)?,
        Action::AddReturn => {
            controller.add_return("");
        }
        Action::RemoveReturn(id) => controller.remove_return(id)?,
        Action::PressSlot(track, scene) => controller.press_slot(track, scene),
        Action::ReleaseSlot(track, scene) => controller.release_slot(track, scene),
        Action::LaunchScene(scene) => controller.launch_scene(scene)?,
        Action::StopClips(track) => controller.stop_clips(track),
        Action::BackToArrangement => controller.back_to_arrangement(),
        Action::Quantization(quantization) => controller.set_launch_quantization(quantization),
        Action::AddScene => {
            controller.add_scene("");
        }
        Action::RemoveScene(scene) => controller.remove_scene(scene)?,
        Action::LoadSlot(path, track, scene) => {
            controller.load_into_slot(path, track, scene, true)?;
        }
        Action::ClearSlot(track, scene) => controller.clear_slot(track, scene)?,
        Action::SlotMode(track, scene, mode) => controller.set_slot_mode(track, scene, mode)?,
        Action::SlotLoop(track, scene, looped) => {
            controller.set_slot_looped(track, scene, looped)?;
        }
        Action::AddMidiTrack(kind) => {
            controller.add_midi_track(kind);
        }
        Action::InstrumentParam(track, index, value) => {
            controller.set_instrument_param(track, index, value)?;
        }
        Action::LoadSample(path, track) => controller.load_sample(track, path)?,
        Action::Arm(track, armed) => controller.set_armed(track, armed)?,
        Action::MidiOut(track, enabled) => controller.set_midi_out(track, enabled)?,
        Action::RecordSlot(track, scene) => controller.record_slot(track, scene)?,
        Action::RecordQuantization(quantization) => {
            controller.set_record_quantization(quantization);
        }
        Action::PutOnTimeline(track, scene) => {
            controller.put_on_timeline(track, scene, 1, TIMELINE_REPEATS)?;
        }
        Action::NoteOn(pitch, velocity) => controller.play_note(pitch, velocity),
        Action::NoteOff(pitch) => controller.release_note(pitch),
        Action::MidiInput(id) => controller.open_midi_input(id.as_deref())?,
        Action::MidiOutput(id) => controller.open_midi_output(id.as_deref())?,
        Action::Learn(target) => controller.start_learn(target),
        Action::CancelLearn => controller.cancel_learn(),
        Action::ForgetLearn(target) => controller.forget_learn(target),
        Action::AddDevice(target, kind) => {
            controller.add_device(target, kind)?;
        }
        Action::RemoveDevice(id) => controller.remove_device(id)?,
        Action::MoveDevice(id, position) => controller.move_device(id, position)?,
        Action::DeviceBypass(id, bypass) => controller.set_device_bypass(id, bypass)?,
        Action::DeviceParam(id, index, value) => {
            controller.set_device_param(id, index, value)?;
        }
    }
    Ok(())
}

/// Give the loop start bar (from 1) and the loop length in bars.
///
/// A range that does not start or end on a bar line gives the nearest bars.
pub fn loop_bars(range: LoopRange, signature: TimeSignature) -> (u64, u64) {
    let per_bar = f64::from(signature.ticks_per_bar());
    let start = (range.start() / per_bar).round() as u64 + 1;
    let bars = ((range.end() - range.start()) / per_bar).round().max(1.0) as u64;
    (start, bars)
}

/// Give the bar (from 1) of the clip start. A start between bar lines gives the bar before.
pub fn clip_start_bar(params: &ClipParams, signature: TimeSignature) -> u64 {
    (params.start / f64::from(signature.ticks_per_bar())).floor() as u64 + 1
}

/// Give the loop length of a clip in bars, at least 1.
pub fn clip_loop_bars(params: &ClipParams, signature: TimeSignature) -> u64 {
    (params.loop_length / f64::from(signature.ticks_per_bar()))
        .round()
        .max(1.0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn four_four() -> TimeSignature {
        TimeSignature::default()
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
    fn clip_bars() {
        let params = ClipParams {
            start: 3_840.0 * 4.0 + 10.0,
            looped: true,
            loop_length: 3_840.0 * 2.0,
            ..ClipParams::full(1_000, 0.0, 48_000.0)
        };
        assert_eq!(clip_start_bar(&params, four_four()), 5);
        assert_eq!(clip_loop_bars(&params, four_four()), 2);
        let six_eight = TimeSignature::new(6, 8).unwrap();
        assert_eq!(clip_loop_bars(&params, six_eight), 3);
    }

    #[test]
    fn audio_extensions_are_lower_case() {
        assert!(
            AUDIO_EXTENSIONS
                .iter()
                .all(|e| *e == e.to_ascii_lowercase())
        );
    }
}
