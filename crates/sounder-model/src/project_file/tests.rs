use super::migrate::drum_params::{DRUM_PARAMS_25, DRUM_PARAMS_30, PAD_OUTPUT, PAD_PARAMS};
use super::migrate::visit_file_devices;
use super::*;
use crate::automation::AutomationLane;
use crate::automation::{AutomationOwner, AutomationPoint, AutomationTarget, Envelope};
use crate::clip::{ClipModel, ClipParams, ClipSource};
use crate::device::DeviceModel;
use crate::device::{DeviceId, DeviceKind};
use crate::mapping::{KeyMapping, MidiMapping};
use crate::midi::Note;
use crate::midi::{
    InstrumentKind, InstrumentModel, MidiArrangementClip, MidiClip, SampleWarp, SampleZone,
    SamplerSample,
};
use crate::notes::{LastEdits, ProjectNote};
use crate::plugin::PluginRef;
use crate::project::{ChannelTarget, ReturnId};
use crate::project::{MidiInputRoute, MidiOutputRoute, Monitor, Project, TrackId, TrackModel};
use crate::session::{ClipLaunch, LaunchMode, Quantization, SceneModel, SlotClip, SlotModel};
use crate::session::{FollowAction, FollowKind};
use crate::timeline::{AudioTimelineClip, TimelineClip, TimelineContent};
use sounder_core::buffer::AudioBuffer;
use sounder_core::warp::{WarpMarker, WarpMode};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod ids;
mod migration;
mod paths;
mod round_trip;
mod version_52;
mod version_53;
mod version_54;
mod version_55;
mod version_56;
mod version_57;
mod version_58;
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
