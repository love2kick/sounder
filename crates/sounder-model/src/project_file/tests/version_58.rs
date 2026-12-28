//! Version 58 keeps the source of a MIDI learn connection: a controller, a note or a transport
//! message. A connection of an older file has a channel and a controller number. Each instrument in
//! a rack chain has an ID.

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

/// The instruments of the chains get their IDs at the load of an older file, and keep them after.
#[test]
fn chain_instruments_of_version_57_files_get_ids() {
    use crate::midi::{InstrumentKind, InstrumentModel};
    use crate::rack::{ChainInstrument, RackChain, RackModel};
    let ids = |project: &Project| -> Vec<_> {
        let instrument = project.tracks()[0].instrument.as_ref().unwrap();
        let chains = &instrument.rack.as_ref().unwrap().chains;
        chains
            .iter()
            .map(|chain| chain.instrument.as_ref().unwrap().id)
            .collect()
    };
    let chain = || {
        let mut chain = RackChain::new("synth");
        chain.instrument = Some(ChainInstrument {
            kind: InstrumentKind::Synth,
            params: Vec::new(),
            plugin: None,
            id: None,
            sample: None,
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            patch_samples: Vec::new(),
            compare: None,
        });
        chain
    };
    let rack = InstrumentModel {
        kind: InstrumentKind::Rack,
        params: Vec::new(),
        samples: Vec::new(),
        plugin: None,
        rack: Some(Box::new(RackModel {
            chains: vec![chain(), chain()],
            ..RackModel::default()
        })),
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        compare: None,
    };
    let mut project = Project::new();
    project.add_midi_track("Rack", Some(rack));
    let new = ids(&project);
    assert!(new[0].is_some() && new[0] != new[1], "{new:?}");
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let read = ProjectFile::from_text(&text).unwrap().into_project(None);
    assert_eq!(ids(&read.project), new, "the file keeps the IDs");

    // An older version writes no ID.
    let track = project.tracks()[0].id;
    let instrument = project.track_mut(track).unwrap().instrument.as_mut();
    let rack = instrument.unwrap().rack.as_mut().unwrap();
    for chain in &mut rack.chains {
        chain.instrument.as_mut().unwrap().id = None;
    }
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let old = file.to_text().unwrap();
    let old = old.replacen(&format!("version: {FORMAT_VERSION}"), "version: 57", 1);
    let read = ProjectFile::from_text(&old).unwrap().into_project(None);
    let given = ids(&read.project);
    assert!(given[0].is_some() && given[0] != given[1], "{given:?}");
}
