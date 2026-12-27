use super::*;
use crate::automation::{AutomationOwner, AutomationPoint, AutomationTarget, Envelope};
use crate::device::{DeviceId, DeviceKind};
use crate::midi::Note;
use crate::project::{ChannelTarget, ReturnId};
use crate::session::{FollowAction, FollowKind};

mod paths;
mod round_trip;
mod versions_1_30;
mod versions_31_57;

pub(super) fn transport() -> TransportFile {
    TransportFile {
        tempo: 128.0,
        numerator: 7,
        denominator: 8,
        loop_start: 960.0,
        loop_end: 7_680.0,
        loop_enabled: true,
        metronome: false,
        launch_quantization: Quantization::Quarter,
    }
}

fn audio_clip(frames: u64, start: f64) -> ClipModel {
    ClipModel {
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(
            44_100,
            vec![vec![0.0; frames as usize]],
        ))),
        sample_rate: 44_100,
        params: ClipParams {
            looped: true,
            loop_length: 3_840.0,
            loop_offset: 7,
            gain: 0.5,
            ..ClipParams::full(frames, start, 44_100.0)
        },
    }
}

fn midi_clip() -> MidiClip {
    let note = |start, pitch| Note {
        start,
        length: 240.0,
        pitch,
        velocity: 99,
        chance: crate::midi::FULL_CHANCE,
        ..Default::default()
    };
    let special = Note {
        muted: true,
        velocity_range: -20,
        release_velocity: 30,
        ..note(960.0, 67)
    };
    // An MPE note bend and slide belong to one note.
    let controls = vec![
        sounder_core::midi::ControlPoint {
            tick: 10.0,
            kind: sounder_core::midi::ControlKind::NoteBend(60),
            value: 9_000,
        },
        sounder_core::midi::ControlPoint {
            tick: 20.0,
            kind: sounder_core::midi::ControlKind::NoteSlide(64),
            value: 90,
        },
    ];
    MidiClip::new(vec![note(0.0, 60), note(480.0, 64), special], 3_840.0, true)
        .with_loop(960.0, 3_840.0)
        .with_controls(controls)
}

/// Give the absolute path of `path`: on Windows with the drive.
fn absolute(path: &str) -> PathBuf {
    std::path::absolute(path).unwrap()
}
