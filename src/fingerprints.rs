//! Fingerprints of the sound: one hash for each device and each factory preset.
//!
//! They show that a change of the code keeps each sample. Compare the output of two builds on
//! the same computer with the same Rust version (see "Fingerprints" in
//! `docs/development.md`). No hash is in the repository: another Rust version or another
//! processor gives other last bits. The fingerprints of the Session and of the commands are in
//! `crates/sounder-engine/tests/fingerprints.rs`.

use std::convert::Infallible;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use sounder_core::buffer::AudioBuffer;
use sounder_engine::{EngineSettings, RenderSettings, render_with};
use sounder_model::{
    AutomationTarget, ChannelTarget, ClipModel, ClipParams, ClipSource, DeviceId, DeviceKind,
    InstrumentKind, MidiArrangementClip, MidiClip, Note, Project, SamplerSample, Sidechain, Tap,
    TimelineContent, TrackId,
};
use sounder_plugin::catalog::{self, Scanner};
use sounder_plugin::{Catalog, Owner, PluginHost};

use crate::controller::{
    Controller, DeviceChoice, InstrumentChoice, NewTrack, offline_controller,
    register_builtin_synths,
};

mod swaps;

const RATE: u32 = 48_000;

/// The length of the test song in ticks: one bar, 2 s at 120 BPM.
const BAR: f64 = 3_840.0;

/// Give noise with three tones that starts again in each beat.
fn sound(hz: f32, frames: usize) -> Arc<AudioBuffer> {
    let mut state = 0x9E37_79B9_u32;
    let side = |phase: f32| -> Vec<f32> {
        (0..frames)
            .map(|n| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let noise = state as f32 / u32::MAX as f32 - 0.5;
                let time = n as f32 / RATE as f32;
                let tones = [1.0, 1.26, 4.5]
                    .map(|part| (std::f32::consts::TAU * hz * part * time + phase).sin());
                let level = (-5.0 * (time % 0.5)).exp();
                (0.15 * tones.iter().sum::<f32>() + 0.2 * noise) * level
            })
            .collect()
    };
    Arc::new(AudioBuffer::new(RATE, [0.0, 0.7].map(side).to_vec()))
}

/// Put the sound of the test on the timeline of an audio track.
fn add_audio(project: &mut Project, track: TrackId, hz: f32) {
    let frames = 2 * RATE as usize;
    let clip = ClipModel {
        source: ClipSource::Memory(sound(hz, frames)),
        sample_rate: RATE,
        params: ClipParams::full(frames as u64, 0.0, RATE as f32),
    };
    let content = TimelineContent::Audio(clip.into());
    project.add_clip(track, "sound", None, content).unwrap();
}

/// Put notes on the timeline of a MIDI track: a chord, then low and high notes that overlap.
/// A sampler and a drum machine get samples.
fn add_notes(project: &mut Project, track: TrackId) {
    let instrument = project.track_mut(track).unwrap().instrument.as_mut();
    if let Some(instrument) = instrument
        && matches!(
            instrument.kind,
            InstrumentKind::Sampler | InstrumentKind::Drums
        )
    {
        let sample = |n: u8| SamplerSample::new(sound(110.0 + 30.0 * f32::from(n), 24_000), None);
        instrument.samples = (0..16).map(|n| Some(sample(n))).collect();
    }
    let notes = [
        (0.0, 1_400.0, 60, 100),
        (0.0, 1_400.0, 64, 70),
        (0.0, 900.0, 38, 120),
        (960.0, 700.0, 36, 110),
        (1_440.0, 1_200.0, 67, 40),
        (1_920.0, 600.0, 42, 90),
        (2_400.0, 1_000.0, 72, 127),
    ];
    let notes =
        notes.map(|(start, length, pitch, velocity)| Note::new(start, length, pitch, velocity));
    let content = TimelineContent::Midi(MidiArrangementClip {
        clip: Arc::new(MidiClip::new(notes.to_vec(), BAR, false)),
        start: 0.0,
        length: BAR,
        offset: 0.0,
    });
    project.add_clip(track, "notes", None, content).unwrap();
}

/// Render the test song of `project` and print its hash, its highest sample and `name`.
fn print(name: &str, project: &Project, catalog: &Catalog) {
    let settings = RenderSettings {
        sample_rate: RATE,
        start: 0.0,
        end: BAR,
        tail_seconds: 0.5,
        limiter: false,
        workers: 0,
    };
    let mut hash = DefaultHasher::new();
    let mut peak = 0.0_f32;
    let sink = |block: &[f32]| {
        for sample in block {
            peak = peak.max(sample.abs());
            sample.to_bits().hash(&mut hash);
        }
        Ok::<(), Infallible>(())
    };
    let mut host = PluginHost::new(catalog.clone());
    let song = EngineSettings::default();
    render_with(project, &song, &settings, &mut host, sink, |_| {}).unwrap();
    println!("{:016x} {peak:.3} {name}", hash.finish());
}

/// The place of a device: its track and its owner.
type Place = (TrackId, Owner);

/// The walk over the devices of a test.
struct Walk<'a> {
    catalog: &'a Catalog,
    /// Tells if the walk visits the factory presets too, not only the start values.
    presets: bool,
    /// What the test does with a project: its name, the project, and the place of the device.
    visit: &'a (dyn Fn(&str, &Project, Place) + Sync),
}

/// Print the fingerprints of `project`, also with new graphs.
fn print_all(name: &str, project: &Project, (track, owner): Place, catalog: &Catalog) {
    print(name, project, catalog);
    swaps::print(name, project, track, owner, catalog);
}

/// Give the start values and each factory preset of the device `owner` on `track` to `walk`.
/// `prepare` adds the sound or the notes to the project.
fn visit_presets(
    controller: &mut Controller,
    (track, owner): Place,
    prepare: impl Fn(&mut Project),
    walk: &Walk<'_>,
) {
    let id = controller.preset_id(owner).unwrap();
    let mut project = controller.project().clone();
    prepare(&mut project);
    (walk.visit)(&id, &project, (track, owner));
    if !walk.presets {
        return;
    }
    for preset in controller.presets(owner) {
        let loaded = controller.project_with_preset(owner, &preset.path);
        let (mut project, name) = loaded.unwrap();
        prepare(&mut project);
        (walk.visit)(&format!("{id}/{name}"), &project, (track, owner));
    }
}

/// Give an effect, a MIDI effect or a modulator to `walk`.
fn visit_device(kind: DeviceKind, walk: &Walk<'_>) {
    let mut controller = controller(walk.catalog);
    let synth = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth)));
    let new = if kind.is_midi() {
        synth
    } else {
        NewTrack::Audio
    };
    let track = controller.add_track(new, None).unwrap();
    let key = controller.add_track(NewTrack::Audio, None).unwrap();
    let device = DeviceChoice::Builtin(kind);
    let device = controller
        .insert_device(ChannelTarget::Track(track), None, &device)
        .unwrap();
    let prepare = |project: &mut Project| prepare_device(project, kind, device, [track, key]);
    let place = (track, Owner::Device(device));
    visit_presets(&mut controller, place, prepare, walk);
}

/// Give the device its input: a sound or notes, a side-chain and a target.
fn prepare_device(
    project: &mut Project,
    kind: DeviceKind,
    device: DeviceId,
    [track, key]: [TrackId; 2],
) {
    if kind.is_midi() {
        add_notes(project, track);
    } else {
        add_audio(project, track, 220.0);
    }
    if kind.takes_sidechain() {
        add_audio(project, key, 90.0);
        let source = Sidechain {
            track: key,
            tap: Tap::PostFx,
        };
        project.set_sidechain(device, Some(source)).unwrap();
    }
    if kind.is_modulator() {
        project
            .set_modulation(device, AutomationTarget::Volume, Some(-0.8))
            .unwrap();
    }
}

fn controller(catalog: &Catalog) -> Controller {
    let mut controller = offline_controller();
    controller.set_plugin_catalog(catalog.clone());
    controller
}

/// Give an instrument to `walk`.
fn visit_instrument(instrument: InstrumentChoice, walk: &Walk<'_>) {
    let mut controller = controller(walk.catalog);
    let new = NewTrack::Midi(Some(instrument));
    let track = controller.add_track(new, None).unwrap();
    let place = (track, Owner::Instrument(track));
    let prepare = |project: &mut Project| add_notes(project, track);
    visit_presets(&mut controller, place, prepare, walk);
}

/// One kind of device or instrument.
enum Kind {
    Device(DeviceKind),
    Instrument(InstrumentChoice),
}

impl Kind {
    /// All kinds of the program and the Sounder synths of `catalog`.
    fn all(catalog: &Catalog) -> Vec<Self> {
        let devices = DeviceKind::ALL.into_iter().chain(DeviceKind::MIDI_EFFECTS);
        let racks = [DeviceKind::AudioRack, DeviceKind::MidiRack];
        let synths = catalog
            .instruments()
            .map(|plugin| InstrumentChoice::Plugin(plugin.id.clone()));
        let built_in = InstrumentKind::ALL.map(InstrumentChoice::Builtin);
        let instruments = built_in.into_iter().chain(synths);
        (devices.chain(racks).map(Self::Device))
            .chain(instruments.map(Self::Instrument))
            .collect()
    }

    /// Give the kind to `walk`.
    fn visit(&self, walk: &Walk<'_>) {
        match self {
            Self::Device(kind) => visit_device(*kind, walk),
            Self::Instrument(choice) => visit_instrument(choice.clone(), walk),
        }
    }
}

#[test]
#[ignore = "prints the fingerprints to compare two builds"]
fn print_fingerprints() {
    register_builtin_synths();
    let catalog = catalog::scan(&[], &Scanner::InProcess, None, false);
    let walk = Walk {
        catalog: &catalog,
        presets: true,
        visit: &|name, project, place| print_all(name, project, place, &catalog),
    };
    for kind in Kind::all(&catalog) {
        kind.visit(&walk);
    }
}

/// Check that a new graph of the same project changes no sample of a device, also with notes
/// that steal voices and with automation.
fn check_same_project(presets: bool) {
    register_builtin_synths();
    let catalog = catalog::scan(&[], &Scanner::InProcess, None, false);
    let changed = Mutex::new(Vec::new());
    let check = |name: &str, project: &Project, (track, owner): Place| {
        let mut automated = swaps::with_many_notes(project, track);
        swaps::automate(&mut automated, track, owner);
        for (case, project) in [("plain", project), ("automated", &automated)] {
            let (change, peak) = swaps::change(project, &catalog);
            if change > 0.0 {
                let line = format!("{name}, {case}: {change} of {peak}");
                changed.lock().unwrap().push(line);
            }
        }
    };
    let walk = Walk {
        catalog: &catalog,
        presets,
        visit: &check,
    };
    let kinds = Kind::all(&catalog);
    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism().map_or(2, usize::from);
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(kind) = kinds.get(next.fetch_add(1, Ordering::Relaxed)) {
                    kind.visit(&walk);
                }
            });
        }
    });
    let changed = changed.into_inner().unwrap();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// An edit of another track makes a new graph: the held notes, the echoes, the arpeggiators
/// and the LFOs of all devices go on.
#[test]
fn a_new_graph_of_the_same_project_changes_no_sample() {
    check_same_project(false);
}

#[test]
#[ignore = "takes some minutes: all factory presets"]
fn a_new_graph_of_the_same_project_changes_no_sample_of_a_preset() {
    check_same_project(true);
}
