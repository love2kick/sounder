//! Version 58 keeps the source of a MIDI learn connection: a controller, a note or a transport
//! message. A connection of an older file has a channel and a controller number.

use super::transport;
use crate::mapping::{LearnTarget, MidiMapping};
use crate::midi_source::MidiSource;
use crate::project::{ChannelTarget, Project};
use crate::project_file::{FORMAT_NAME, FORMAT_VERSION, ProjectFile};

#[test]
fn midi_sources_round_trip_and_version_57_files_have_controllers() {
    let sources = [
        MidiSource::Control(2, 7),
        MidiSource::Note(9, 36),
        MidiSource::Machine(2),
        MidiSource::Start,
    ];
    let (mut file, _) = ProjectFile::new(&Project::new(), transport(), None);
    let mapping = |(scene, source)| MidiMapping {
        source,
        target: LearnTarget::LaunchScene(scene),
    };
    file.midi_map = sources.into_iter().enumerate().map(mapping).collect();
    let text = file.to_text().unwrap();
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    assert_eq!(read.midi_map, file.midi_map);

    let old = format!(
        r#"(format: "{FORMAT_NAME}", version: 57,
            transport: (tempo: 120.0, numerator: 4, denominator: 4, loop_start: 0.0, loop_end: 3840.0,
                loop_enabled: false, metronome: false, launch_quantization: Bar),
            master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
            midi_map: [(channel: 2, controller: 7, target: Volume(Master))])"#
    );
    let read = ProjectFile::from_text(&old).unwrap();
    let volume = LearnTarget::Volume(ChannelTarget::Master);
    assert_eq!(read.midi_map, [MidiMapping::control(2, 7, volume)]);
}
