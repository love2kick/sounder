//! A project with a file in each part that can keep a path.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::zones::{ZoneDef, ZoneMap, encode_zones};

use crate::clip::{ClipModel, ClipParams, ClipSource};
use crate::compare::Compare;
use crate::device::{DeviceId, DeviceKind, DeviceModel};
use crate::midi::{InstrumentKind, InstrumentModel, SamplerSample};
use crate::plugin::PluginRef;
use crate::project::{Project, ProjectParts, TrackId, TrackModel};
use crate::project_file::{ProjectFile, TransportFile};
use crate::rack::{ChainInstrument, RackChain, RackModel};
use crate::session::{Quantization, SlotClip, SlotModel};
use crate::takes::TakeLane;
use crate::timeline::{AudioTimelineClip, ClipId, TimelineClip, TimelineContent};

/// The folder of all files.
const FOLDER: &str = "/home/someone/sounds";

/// Gives a new file for each part.
struct Places {
    names: RefCell<Vec<String>>,
    next: RefCell<u32>,
}

impl Places {
    fn file(&self, name: &str) -> PathBuf {
        self.names.borrow_mut().push(name.to_owned());
        Path::new(FOLDER).join(name)
    }

    fn id(&self) -> u32 {
        *self.next.borrow_mut() += 1;
        *self.next.borrow()
    }

    fn reverb(&self, name: &str) -> DeviceModel {
        DeviceModel {
            id: DeviceId(self.id()),
            kind: DeviceKind::Convolution,
            params: Vec::new(),
            bypass: false,
            plugin: None,
            rack: None,
            sidechain: None,
            modulation: Vec::new(),
            modulator: None,
            impulse: Some(self.file(name)),
            patch: None,
            old_ranges: false,
        }
    }

    fn zones(&self, name: &str) -> Vec<u8> {
        let zone = ZoneDef {
            file: Some(self.file(name).to_string_lossy().into_owned()),
            ..ZoneDef::default()
        };
        encode_zones(&ZoneMap { zones: vec![zone] }).into_bytes()
    }

    fn workstation(&self, name: &str) -> PluginRef {
        PluginRef {
            id: "workstation".into(),
            name: "Workstation".into(),
            vendor: String::new(),
            version: String::new(),
            params: Vec::new(),
            state: Some(self.zones(name)),
            favorites: Vec::new(),
            isolated: false,
            format: Default::default(),
        }
    }

    fn chain(&self, part: &str) -> RackChain {
        let instrument = ChainInstrument {
            kind: InstrumentKind::Plugin,
            params: Vec::new(),
            plugin: Some(self.workstation(&format!("{part} chain zone.wav"))),
            id: Some(DeviceId(self.id())),
            sample: None,
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            patch_samples: Vec::new(),
            compare: Some(Compare::new(
                true,
                self.zones(&format!("{part} chain other side.wav")),
            )),
        };
        RackChain {
            instrument: Some(instrument),
            devices: vec![self.reverb(&format!("{part} chain hall.wav"))],
            ..RackChain::new("Chain")
        }
    }

    fn instrument(&self, part: &str) -> InstrumentModel {
        let audio = Arc::new(AudioBuffer::new(48_000, Vec::new()));
        let sample = SamplerSample::new(audio, Some(self.file(&format!("{part} sample.wav"))));
        InstrumentModel {
            kind: InstrumentKind::Rack,
            params: Vec::new(),
            samples: vec![None, Some(sample)],
            plugin: Some(self.workstation(&format!("{part} zone.wav"))),
            rack: Some(Box::new(RackModel {
                chains: vec![self.chain(part)],
                ..RackModel::default()
            })),
            pad_chains: vec![vec![self.reverb(&format!("{part} pad hall.wav"))]],
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: Some(Compare::new(
                false,
                self.zones(&format!("{part} other side.wav")),
            )),
        }
    }

    fn clip(&self, name: &str) -> TimelineClip {
        TimelineClip {
            id: ClipId(self.id()),
            name: "clip".into(),
            file: Some(self.file(name)),
            content: TimelineContent::Audio(AudioTimelineClip::new(audio())),
            color: None,
            envelopes: Vec::new(),
        }
    }

    /// Give a track with a file in each of its parts. `part` starts the names.
    fn track(&self, part: &str) -> TrackModel {
        let mut project = Project::new();
        project.add_track("Track");
        let mut track = project.tracks()[0].clone();
        track.id = TrackId(1);
        track.midi = true;
        track.instrument = Some(self.instrument(part));
        track.clips = vec![self.clip(&format!("{part} clip.wav"))];
        track.takes = vec![TakeLane {
            name: "Take 1".into(),
            clips: vec![self.clip(&format!("{part} take.wav"))],
        }];
        let slot = SlotClip::Audio(AudioTimelineClip::new(audio()));
        let file = self.file(&format!("{part} slot.wav"));
        track.slots = vec![Some(SlotModel::new("slot", Some(file), slot))];
        let mut rack = self.reverb(&format!("{part} rack device.wav"));
        rack.kind = DeviceKind::AudioRack;
        rack.rack = Some(Box::new(RackModel {
            chains: vec![RackChain {
                devices: vec![self.reverb(&format!("{part} rack hall.wav"))],
                ..RackChain::new("A")
            }],
            ..RackModel::default()
        }));
        track.devices = vec![self.reverb(&format!("{part} hall.wav")), rack];
        track
    }
}

fn audio() -> ClipModel {
    ClipModel {
        source: ClipSource::placeholder(48_000),
        sample_rate: 48_000,
        params: ClipParams::full(4_800, 0.0, 48_000.0),
    }
}

/// Give the project and the names of its files.
fn full_project() -> (Project, BTreeSet<String>) {
    let places = Places {
        names: RefCell::default(),
        next: RefCell::new(10),
    };
    let mut project = Project::new();
    project.add_scene("");
    project.add_return("Bus");
    let mut returns = project.returns().to_vec();
    returns[0].devices = vec![places.reverb("return hall.wav")];
    let project = Project::from_parts(ProjectParts {
        tracks: vec![places.track("track")],
        frozen: vec![places.track("original")],
        returns,
        scenes: project.scenes().to_vec(),
        master: *project.master(),
        master_devices: vec![places.reverb("master hall.wav")],
    });
    (project, places.names.take().into_iter().collect())
}

fn names(files: &[PathBuf]) -> BTreeSet<String> {
    let name = |file: &PathBuf| file.file_name().unwrap().to_string_lossy().into_owned();
    files.iter().map(name).collect()
}

fn transport() -> TransportFile {
    TransportFile {
        tempo: 120.0,
        numerator: 4,
        denominator: 4,
        loop_start: 0.0,
        loop_end: 3_840.0,
        loop_enabled: false,
        metronome: false,
        launch_quantization: Quantization::Bar,
    }
}

#[test]
fn the_list_has_the_file_of_each_part_one_time() {
    let (project, expected) = full_project();
    let files = project.files();
    assert_eq!(names(&files), expected);
    assert_eq!(files.len(), expected.len());
    assert!(expected.len() >= 28, "{expected:?}");
}

/// The list and the project file know the same places: a new place in the file that the list
/// does not have fails here.
#[test]
fn the_reader_of_a_project_file_finds_the_same_files() {
    let (project, expected) = full_project();
    let (file, warnings) = ProjectFile::new(&project, transport(), None);
    assert_eq!(warnings, Vec::<String>::new());
    let text = file.to_text().unwrap();
    let found = RefCell::new(Vec::new());
    let file = ProjectFile::from_text(&text).unwrap();
    let loaded = file.into_project_with(None, &|file| {
        found.borrow_mut().push(file.to_owned());
        file.to_owned()
    });
    assert_eq!(names(&found.take()), expected);
    assert_eq!(names(&loaded.project.files()), expected);
}

#[test]
fn the_plugins_of_racks_and_originals_are_in_the_list() {
    let (mut project, _) = full_project();
    // The track instrument and its chain, two times: the track and its original.
    assert_eq!(project.plugins().len(), 4);
    let plugin = project.plugins()[0].clone();
    project.frozen[0].devices[1].rack.as_mut().unwrap().chains[0].devices[0].plugin =
        Some(plugin.clone());
    project.returns[0].devices[0].plugin = Some(plugin.clone());
    project.master_devices[0].plugin = Some(plugin);
    assert_eq!(project.plugins().len(), 7);
}

#[test]
fn a_change_reaches_each_file() {
    let (mut project, expected) = full_project();
    let old = project.revision();
    project.change_files(&|file| Path::new("/new/audio").join(file.file_name().unwrap()));
    assert_ne!(project.revision(), old);
    let files = project.files();
    assert_eq!(names(&files), expected);
    assert!(files.iter().all(|file| file.starts_with("/new/audio")));
    let (file, _) = ProjectFile::new(&project, transport(), Some(Path::new("/new")));
    let text = file.to_text().unwrap();
    assert!(!text.contains("someone") && !text.contains("/new"));
}
