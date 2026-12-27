//! Tests of the A/B compare in the project and in the file.

use sounder_core::zones::{ZoneDef, ZoneMap, decode_zones, replace_zones};

use super::*;
use crate::midi::InstrumentKind;
use crate::project::TrackId;
use crate::project_file::{ProjectFile, TransportFile};
use crate::rack::{ChainInstrument, RackChain};

/// An instrument of `kind` without values and with the A/B compare `compare`.
fn instrument(kind: InstrumentKind, compare: Option<Compare>) -> InstrumentModel {
    InstrumentModel {
        kind,
        params: vec![0.5],
        samples: Vec::new(),
        plugin: None,
        rack: None,
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        compare,
    }
}

/// A project with the compare `compare` in a synth and in a chain of a rack.
fn project(compare: &Compare) -> (Project, [TrackId; 2]) {
    let mut project = Project::new();
    let synth = instrument(InstrumentKind::Synth2, Some(compare.clone()));
    let synth = project.add_midi_track("Synth", Some(synth));
    let mut chain = RackChain::new("Chain 1");
    chain.instrument = Some(ChainInstrument {
        kind: InstrumentKind::Synth2,
        params: vec![0.25],
        plugin: None,
        id: None,
        sample: None,
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        patch_samples: Vec::new(),
        compare: Some(compare.clone()),
    });
    let mut rack = instrument(InstrumentKind::Rack, None);
    rack.rack = Some(Box::new(RackModel {
        chains: vec![chain],
        ..RackModel::default()
    }));
    let rack = project.add_midi_track("Rack", Some(rack));
    (project, [synth, rack])
}

/// The compares of the project in the order of the tracks: a synth, then its chains.
fn compares(project: &Project) -> Vec<Option<Compare>> {
    let instruments = project
        .tracks()
        .iter()
        .filter_map(|t| t.instrument.as_ref());
    instruments
        .flat_map(|i| {
            let chains = i.rack.iter().flat_map(|r| r.chain_instruments());
            std::iter::once(i.compare.clone()).chain(chains.map(|c| c.compare.clone()))
        })
        .collect()
}

/// The text of the project file of `project` in the folder `base`.
fn text(project: &Project, base: Option<&Path>) -> String {
    let transport = TransportFile {
        tempo: 120.0,
        numerator: 4,
        denominator: 4,
        loop_enabled: false,
        loop_start: 0.0,
        loop_end: 3_840.0,
        metronome: false,
        launch_quantization: Default::default(),
    };
    let (file, _) = ProjectFile::new(project, transport, base);
    file.to_text().unwrap()
}

/// Open the project file `text`.
fn open(text: &str, base: Option<&Path>) -> Project {
    ProjectFile::from_text(text)
        .unwrap()
        .into_project(base)
        .project
}

#[test]
fn text_and_other_bytes_survive_the_file() {
    for (state, words) in [
        ("Cutoff = 0.5\n\"quote\" NaN \\ é\n".into(), "text: "),
        (vec![0, 159, 146, 150], "data: "),
    ] {
        for b in [false, true] {
            let compare = Compare::new(b, Vec::clone(&state));
            let (project, _) = project(&compare);
            let text = text(&project, None);
            assert!(text.contains(words), "{text}");
            let saved = Some(compare);
            let expected = [saved.clone(), None, saved];
            assert_eq!(compares(&open(&text, None)), expected);
        }
    }
}

#[test]
fn a_project_without_a_compare_has_no_word_of_it() {
    let (mut project, _) = project(&Compare::new(true, vec![65]));
    let before = project.revision();
    project.retain_compares(|_, _, _| true);
    assert_eq!(project.revision(), before);
    let mut seen = Vec::new();
    project.retain_compares(|track, instrument, compare| {
        assert_eq!(instrument.compare, None);
        seen.push((track.to_owned(), instrument.params[0], compare.b));
        false
    });
    let expected = [("Synth".to_owned(), 0.5, true), ("Rack".into(), 0.25, true)];
    assert_eq!(seen, expected);
    assert_ne!(project.revision(), before);
    let text = text(&project, None);
    assert!(!text.contains("compare"), "{text}");
    assert_eq!(compares(&open(&text, None)), [None, None, None]);
}

/// Each damage inside of the A/B part gives a compare without the other
/// state, and the rest of the file opens.
#[test]
fn a_broken_compare_does_not_stop_the_load() {
    let (project, [synth, _]) = project(&Compare::new(true, b"STATE".to_vec()));
    let text = text(&project, None);
    // The part of the synth has its own lines and ends at the bracket of its indent.
    let indent = " ".repeat(8);
    let start = text.find("compare: (\n").unwrap() + "compare: ".len();
    let end = start + text[start..].find(&format!("\n{indent})")).unwrap() + indent.len() + 2;
    assert!(text[start..end].contains("STATE") && text[end..].starts_with(",\n"));
    for broken in [
        "()",
        "7",
        "\"STATE\"",
        "[1, 2]",
        "(b: true)",
        "(b: 3, text: Some(\"STATE\"))",
        "(b: true, text: Some(12))",
        "(b: true, text: None)",
        "(data: Some(\"%%%\"))",
        "(text: Some(\"STATE\"), data: Some(\"QUJD\"))",
    ] {
        let damaged = format!("{}{broken}{}", &text[..start], &text[end..]);
        let project = open(&damaged, None);
        let found = compares(&project);
        assert_eq!(found[0].as_ref().unwrap().other, None, "{broken}");
        assert_eq!(found[2], compares(&open(&text, None))[2], "{broken}");
        let params = &project.track(synth).unwrap().instrument.as_ref().unwrap();
        assert_eq!(params.params, [0.5]);
    }
}

#[test]
fn the_sample_files_of_the_other_side_get_relative_paths() {
    let absolute = |path: &str| std::path::absolute(path).unwrap();
    let (base, moved) = (absolute("/music/song"), absolute("/disk/song"));
    let map = ZoneMap {
        zones: vec![ZoneDef {
            file: Some(absolute("/music/drums/kick.wav").to_str().unwrap().into()),
            ..ZoneDef::default()
        }],
    };
    let state = replace_zones("sounder-synth 1\n", &map).into_bytes();
    let (project, _) = project(&Compare::new(false, state.clone()));
    let text = text(&project, Some(&base));
    assert_eq!(text.matches("../drums/kick.wav").count(), 2, "{text}");
    let same = compares(&open(&text, Some(&base)));
    assert_eq!(same[0], Some(Compare::new(false, state)));
    // A folder in another place: the other side finds its files there.
    for compare in compares(&open(&text, Some(&moved))).iter().flatten() {
        let state = compare.other.as_deref().unwrap();
        let zones = decode_zones(std::str::from_utf8(state).unwrap());
        let file = zones.zones[0].file.as_deref();
        assert_eq!(file, absolute("/disk/drums/kick.wav").to_str());
    }
}

#[test]
fn copies_keep_the_compare_and_track_presets_have_none() {
    let compare = Compare::new(true, b"STATE".to_vec());
    let (mut project, [synth, rack]) = project(&compare);
    for id in [synth, rack] {
        let preset = project.track_preset(id).unwrap();
        assert!(compares(&preset).iter().all(Option::is_none));
        let copy = project.duplicate_track(id).unwrap();
        let place = project.track_index(copy).unwrap();
        project.move_track(copy, 0);
        assert_ne!(project.track_index(copy), Some(place));
        let instrument = project.track(copy).unwrap().instrument.as_ref().unwrap();
        let chain = instrument
            .rack
            .as_ref()
            .and_then(|r| r.chain_instruments().next());
        let found = chain.map_or(&instrument.compare, |c| &c.compare);
        assert_eq!(found.as_ref(), Some(&compare));
    }
    let text = text(&project, None);
    assert_eq!(compares(&open(&text, None)).iter().flatten().count(), 4);
}

/// The original of a frozen track keeps its compare in the file.
#[test]
fn a_frozen_track_keeps_the_compare_of_its_original() {
    let compare = Compare::new(true, b"STATE".to_vec());
    let (mut project, [synth, _]) = project(&compare);
    let original = project.track(synth).unwrap().clone();
    project.set_instrument(synth, None);
    project.set_frozen_original(original);
    let opened = open(&text(&project, None), None);
    let original = opened.frozen_original(synth).unwrap();
    assert_eq!(original.instrument.as_ref().unwrap().compare, Some(compare));
}

#[test]
fn the_debug_text_has_no_bytes_of_the_state() {
    let text = format!("{:?}", Compare::new(true, vec![b'x'; 5_000]));
    assert!(text.contains("5000 bytes") && text.len() < 100, "{text}");
    assert_ne!(text, format!("{:?}", Compare::new(true, vec![b'y'; 5_000])));
}
