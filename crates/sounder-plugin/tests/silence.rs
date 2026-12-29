//! The skip of silence (`sounder_dsp::silence`): an engine that skips the work
//! of silent tracks gives the same samples, bit for bit, as an engine that does
//! all the work. Each Sounder synth, the drum machine and the effects run here.

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use clack_host::prelude::PluginEntry;
use sounder_dsp::param::defaults;
use sounder_dsp::silence;
use sounder_engine::{
    ChannelTarget, Command, DeviceKind, Engine, EngineSettings, MidiMessage, TimedMidi,
    compile_with, device_params,
};
use sounder_model::{
    AutomationLane, AutomationPoint, AutomationTarget, ClipLaunch, DeviceId, Envelope,
    InstrumentKind, InstrumentModel, LaunchMode, MidiArrangementClip, MidiClip, Note, Project,
    SlotClip, SlotModel, TimelineContent, TrackId,
};
use sounder_plugin::{Catalog, PluginHost, catalog};
use sounder_synths::{SynthDef, SynthEntry};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;
/// One bar at 120 BPM in ticks and in frames.
const BAR: f64 = 3_840.0;
const BLOCK: usize = 512;
const BLOCKS_PER_BAR: f64 = 187.5;

/// The switch is for the whole process: one test at a time.
static SWITCH: Mutex<()> = Mutex::new(());

/// The parameter changes of an instrument: name and value.
type Changes<'a> = &'a [(&'a str, f32)];

fn insert<D: SynthDef>(host: &mut PluginHost, name: &std::ffi::CStr) {
    let path = PathBuf::from(name.to_str().unwrap());
    let entry = PluginEntry::load_from_clack::<SynthEntry<D>>(name).unwrap();
    host.insert_entry(Path::new(&path), entry);
}

/// Make a host with all Sounder synths.
fn host() -> PluginHost {
    let mut plugins = Vec::new();
    macro_rules! describe {
        ($($synth:ty => $path:literal),*) => {$(
            let entry = PluginEntry::load_from_clack::<SynthEntry<$synth>>($path).unwrap();
            let path = PathBuf::from($path.to_str().unwrap());
            plugins.extend(catalog::describe_entry(&entry, &path).unwrap());
        )*};
    }
    describe!(
        sounder_sketch::Sketch => c"/sounder-tests/sketch.clap",
        sounder_mono::Mono => c"/sounder-tests/mono.clap",
        sounder_mdrc::Mdrc => c"/sounder-tests/mdrc.clap",
        sounder_supernova::Supernova => c"/sounder-tests/supernova.clap",
        sounder_fm6::Fm6 => c"/sounder-tests/fm6.clap",
        sounder_workstation::Workstation => c"/sounder-tests/workstation.clap"
    );
    let mut host = PluginHost::new(Catalog::from_plugins(plugins));
    insert::<sounder_sketch::Sketch>(&mut host, c"/sounder-tests/sketch.clap");
    insert::<sounder_mono::Mono>(&mut host, c"/sounder-tests/mono.clap");
    insert::<sounder_mdrc::Mdrc>(&mut host, c"/sounder-tests/mdrc.clap");
    insert::<sounder_supernova::Supernova>(&mut host, c"/sounder-tests/supernova.clap");
    insert::<sounder_fm6::Fm6>(&mut host, c"/sounder-tests/fm6.clap");
    insert::<sounder_workstation::Workstation>(&mut host, c"/sounder-tests/workstation.clap");
    host
}

/// Make the model of the synth `id` (empty: the drum machine).
fn instrument(host: &mut PluginHost, id: &str, changes: Changes<'_>) -> InstrumentModel {
    let mut model = InstrumentModel {
        kind: InstrumentKind::Drums,
        params: defaults(sounder_dsp::drums::params()),
        samples: vec![None; sounder_dsp::drums::PADS],
        plugin: None,
        rack: None,
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        compare: None,
    };
    if id.is_empty() {
        return model;
    }
    let (plugin, mut params) = host.describe(id).unwrap();
    for (name, value) in changes {
        let index = plugin.params.iter().position(|p| p.name == *name);
        params[index.unwrap_or_else(|| panic!("no parameter {name}"))] = *value;
    }
    model.kind = InstrumentKind::Plugin;
    model.params = params;
    model.plugin = Some(plugin);
    model
}

fn clip(notes: &[(f64, u8)], bars: f64) -> Arc<MidiClip> {
    let notes = notes
        .iter()
        .map(|&(at, key)| Note::new(at, 300.0, key, 100));
    Arc::new(MidiClip::new(notes.collect(), bars * BAR, false))
}

/// The song of the tests: a chord in bar 1, a silence, a note in bar 7 that
/// starts inside a block, and a slot clip. The effects have a filter that an
/// automation lane moves in the silence, and a send to a delay.
fn song(host: &mut PluginHost, id: &str, changes: Changes<'_>) -> (Project, TrackId, DeviceId) {
    let mut project = Project::new();
    project.add_scene("Line");
    let model = instrument(host, id, changes);
    let track = project.add_midi_track("Synth", Some(model));
    let target = ChannelTarget::Track(track);
    let mut filter = DeviceId(0);
    for kind in [
        DeviceKind::Filter,
        DeviceKind::Eq,
        DeviceKind::Overdrive,
        DeviceKind::Distortion,
        DeviceKind::Compressor,
        DeviceKind::Glue,
        DeviceKind::Redux,
        DeviceKind::Saturator,
        DeviceKind::Chorus,
        DeviceKind::Delay,
        DeviceKind::Reverb,
        DeviceKind::Utility,
    ] {
        let mut params = defaults(device_params(kind));
        if kind == DeviceKind::Redux {
            params[2] = 0.5; // Jitter: a random hold clock.
        }
        if kind == DeviceKind::Distortion {
            // The gate, the dynamics and the feedback end in the silence too.
            let band = sounder_dsp::effects::distortion::BAND[1];
            params[band.gate] = -50.0;
            params[band.dynamics] = -0.5;
            params[band.feedback] = 0.5;
        }
        if kind == DeviceKind::Reverb {
            params = sounder_dsp::effects::reverb::start_values();
            params[sounder_dsp::effects::reverb::DECAY] = 0.3;
        }
        if kind == DeviceKind::Delay {
            params[2] = 0.1; // Feedback: the echoes end in the silence.
        }
        let device = project.add_device(target, kind, params).unwrap();
        if kind == DeviceKind::Filter {
            filter = device;
        }
    }
    let send = project.add_return("Delay");
    let params = defaults(device_params(DeviceKind::Delay));
    project.add_device(ChannelTarget::Return(send), DeviceKind::Delay, params);
    project.set_send(track, send, 0.5, false).unwrap();
    for (bar, notes) in [
        (0.0, [(0.0, 48), (0.0, 36)]),
        (6.0, [(333.3, 48), (777.7, 38)]),
    ] {
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip: clip(&notes, 1.0),
            start: bar * BAR,
            length: BAR,
            offset: 0.0,
        });
        project.add_clip(track, "Clip", None, content).unwrap();
    }
    let points = [(3.0, 900.0), (4.0, 5_000.0), (5.0, 5_000.0), (6.5, 700.0)];
    let points = points.map(|(bar, value)| AutomationPoint::new(bar * BAR, value));
    project
        .track_mut(track)
        .unwrap()
        .automation
        .push(AutomationLane {
            target: AutomationTarget::Device(filter, 1),
            envelope: Envelope::new(points.to_vec()),
            overridden: false,
        });
    let slot = SlotModel {
        color: None,
        name: "slot".into(),
        file: None,
        clip: SlotClip::Midi(clip(&[(100.0, 60), (900.0, 48)], 1.0)),
        mode: LaunchMode::Trigger,
        envelopes: Vec::new(),
        launch: ClipLaunch::default(),
        line: None,
    };
    project.set_slot(track, 0, Some(slot));
    (project, track, filter)
}

/// Play the song and the live actions, with the skip of silence or without
/// it. Give the samples and the time of the blocks in the silence of the song.
fn play(id: &str, changes: Changes<'_>, skips: bool) -> (Vec<f32>, Duration) {
    let mut host = host();
    let (project, track, filter) = song(&mut host, id, changes);
    let settings = EngineSettings {
        tempo: 120.0,
        metronome: false,
        playing: true,
        ..EngineSettings::default()
    };
    let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
    engine.set_limiter_enabled(false);
    let mut graph = compile_with(&project, RATE, &mut host);
    let (tempo, signature) = (settings.tempo, settings.time_signature);
    graph.set_tempo_timeline(&project.song().timeline(f64::from(RATE), tempo, signature));
    engine.set_graph(graph);
    let mut keys = handle.take_midi_input().unwrap();
    silence::set_skips(skips);
    let block_nanos = BLOCK as u64 * 1_000_000_000 / u64::from(RATE);
    let mut out = Vec::new();
    let mut quiet_time = Duration::ZERO;
    let at = |bar: f64| (bar * BLOCKS_PER_BAR) as u64;
    for block in 0..at(13.0) {
        let now = (block + 1) * block_nanos;
        let command = match block {
            // Changes in the silence of the song.
            b if b == at(4.3) => Some(Command::SetInstrumentParam(track, 1, 0.4)),
            b if b == at(4.6) => Some(Command::SetDeviceParam(filter, 2, 0.3)),
            // After the song: the live play, then a launch of the grid.
            b if b == at(8.0) => Some(Command::SetArmed(track, true)),
            b if b == at(10.7) => Some(Command::PressSlot(track, 0)),
            _ => None,
        };
        if let Some(command) = command {
            handle.send(command).unwrap();
        }
        for (bar, on) in [(9.0, true), (9.3, false)] {
            if block == at(bar) {
                let (channel, pitch) = (0, 48);
                let message = if on {
                    MidiMessage::NoteOn {
                        channel,
                        pitch,
                        velocity: 90,
                    }
                } else {
                    MidiMessage::NoteOff {
                        channel,
                        pitch,
                        velocity: 0,
                    }
                };
                // 3 ms before the end of the block: inside the block.
                let time = now - 3_000_000;
                keys.push(TimedMidi {
                    time,
                    message,
                    port: 0,
                })
                .unwrap();
            }
        }
        let mut samples = [0.0; BLOCK * 2];
        let started = Instant::now();
        assert_no_alloc(|| engine.process_at(&mut samples, 2, now));
        if (at(4.7)..at(5.9)).contains(&block) {
            quiet_time += started.elapsed();
        }
        out.extend(samples);
        while handle.pop_status().is_some() {}
        while handle.pop_returned().is_some() {}
    }
    silence::set_skips(true);
    (out, quiet_time)
}

/// The instruments of the tests: ID and parameter changes. The LFOs run free
/// and move the sound, so a lost LFO phase changes the notes.
const CASES: [(&str, Changes<'static>); 13] = [
    ("", &[]),
    (
        sounder_sketch::ID,
        &[("LFO to cutoff", 2.0), ("LFO rate", 3.7), ("Release", 0.05)],
    ),
    (
        sounder_sketch::ID,
        &[
            ("LFO to cutoff", 2.0),
            ("LFO sync", 2.0),
            ("LFO shape", 5.0),
            ("Chorus", 0.6),
        ],
    ),
    (
        sounder_mono::ID,
        &[
            ("LFO 1 to pitch", 3.0),
            ("LFO 1 sync", 7.0),
            ("LFO 1 shape", 6.0),
            ("Vibrato", 0.5),
        ],
    ),
    (
        sounder_mono::ID,
        &[
            ("LFO 1 to cutoff", 3.0),
            ("LFO 1 shape", 5.0),
            ("Arp mode", 1.0),
        ],
    ),
    (sounder_mdrc::ID, &[("Vibrato depth", 30.0)]),
    (
        sounder_mdrc::ID,
        &[
            ("Osc 1 ring", 1.0),
            ("Osc 1 wave", 1.0),
            ("Osc 2 wave", 8.0),
            ("Osc 3 semitones", 5.0),
            ("Hard restart", 1.0),
        ],
    ),
    (
        sounder_supernova::ID,
        &[
            ("LFO 1 to pitch", 5.0),
            ("LFO 2 to cutoff", 2.0),
            ("LFO 2 sync", 3.0),
        ],
    ),
    (
        sounder_supernova::ID,
        &[
            ("LFO 1 to pitch", 5.0),
            ("LFO 1 shape", 5.0),
            ("Arp mode", 3.0),
            ("Chorus mix", 0.5),
            ("Delay mix", 0.4),
            ("Delay feedback", 0.1),
        ],
    ),
    (
        sounder_fm6::ID,
        &[
            ("LFO key sync", 0.0),
            ("LFO pitch depth", 60.0),
            ("LFO wave", 5.0),
        ],
    ),
    (sounder_workstation::ID, &[("LFO to pitch", 50.0)]),
    (
        sounder_workstation::ID,
        &[("FX 1 type", 4.0), ("FX 2 type", 3.0), ("FX 2 B", 0.1)],
    ),
    (
        sounder_workstation::ID,
        &[("FX 1 type", 4.0), ("FX 2 type", 2.0), ("FX routing", 1.0)],
    ),
];

#[test]
fn a_skip_of_silence_gives_the_same_samples() {
    let _one = SWITCH.lock().unwrap_or_else(PoisonError::into_inner);
    for (id, changes) in CASES {
        let (skipped, _) = play(id, changes, true);
        let (full, _) = play(id, changes, false);
        let frames = |bar: f64| (bar * BLOCKS_PER_BAR) as usize * BLOCK * 2;
        // The first note, the note after the silence, the live key and the slot sound.
        for bar in [0.0, 6.0, 9.0, 11.0] {
            let peak = full[frames(bar)..frames(bar + 1.0)]
                .iter()
                .fold(0.0_f32, |p, x| p.max(x.abs()));
            assert!(peak > 1e-3, "{id} {changes:?}: no sound in bar {bar}");
        }
        // A filter state under -600 dB counts as silence.
        let same = |a: f32, b: f32| a == b || silence::is_silent(a) && silence::is_silent(b);
        let first = (skipped.iter().zip(&full)).position(|(&a, &b)| !same(a, b));
        let differs = first.map(|n| (n / 2, skipped[n], full[n]));
        assert_eq!(differs, None, "{id} {changes:?}");
    }
}

/// The time of the silence with the skip and without it. Run it in a release build:
/// `cargo test --release -p sounder-plugin --test silence -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn silence_time() {
    let _one = SWITCH.lock().unwrap_or_else(PoisonError::into_inner);
    for (id, changes) in CASES {
        let best = |skips| (0..3).map(|_| play(id, changes, skips).1).min().unwrap();
        let (full, skipped) = (best(false), best(true));
        let part = 100.0 * skipped.as_secs_f64() / full.as_secs_f64();
        println!("{id:24} {full:>10.2?} -> {skipped:>10.2?} ({part:.0} %)");
    }
}
