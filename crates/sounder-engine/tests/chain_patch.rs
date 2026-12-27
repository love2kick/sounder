//! A Sounder Patch in a chain of an instrument rack.
//!
//! The patch in a chain with neutral values gives the same samples as the
//! patch on a track: with samples, automation, a modulator and a macro. It
//! needs no allocation, and a value change needs no new graph.
//!
//! `assert_no_alloc` works only in debug builds (see `realtime_safety.rs`).
#![cfg(debug_assertions)]

use std::convert::Infallible;
use std::sync::Arc;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::modulator::lfo;
use sounder_dsp::param::defaults;
use sounder_engine::{
    Command, DeviceStatus, Engine, EngineHandle, EngineSettings, RenderSettings, Status, compile,
    device_params,
};
use sounder_model::{
    AutomationLane, AutomationPoint, AutomationTarget, ChainInstrument, ChannelTarget, DeviceId,
    DeviceKind, InstrumentKind, InstrumentModel, MacroMap, MacroTarget, MidiArrangementClip,
    MidiClip, Note, Project, RackChain, RackModel, SamplerSample, TimelineContent, TrackId,
};
use sounder_patch::{Patch, PatchKind, factory, library::DEVICE_PARAMS};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;
/// Two bars at 4/4 and 120 BPM: 4 seconds.
const TWO_BARS: f64 = 960.0 * 8.0;
/// The ID of the patch in the chain.
const PATCH: DeviceId = DeviceId(500);

/// Give an empty instrument of `kind`.
fn instrument(kind: InstrumentKind, params: Vec<f32>) -> InstrumentModel {
    InstrumentModel {
        kind,
        params,
        samples: Vec::new(),
        plugin: None,
        rack: None,
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        compare: None,
    }
}

/// Give a sine of one second as the sample of the patch.
fn sample() -> SamplerSample {
    let sine = (0..RATE).map(|i| (i as f32 * 0.03).sin() * 0.5).collect();
    SamplerSample::new(Arc::new(AudioBuffer::new(RATE, vec![sine])), None)
}

/// Give `patch` with `params` as the instrument of a track, with a sample.
fn on_track(patch: &Patch, params: &[f32]) -> InstrumentModel {
    let mut model = instrument(InstrumentKind::Patch, params.to_vec());
    model.patch = Some(Box::new(patch.clone()));
    model.set_sample(0, Some(sample()));
    model
}

/// Give `patch` with `params` as the instrument of the only chain of a rack.
/// Its first slot has the sample with the index 3.
fn in_chain(patch: &Patch, params: &[f32]) -> InstrumentModel {
    let rack_params = defaults(device_params(DeviceKind::AudioRack));
    let mut model = instrument(InstrumentKind::Rack, rack_params);
    model.set_sample(3, Some(sample()));
    let mut chain = RackChain::new("Patch");
    chain.instrument = Some(ChainInstrument {
        kind: InstrumentKind::Patch,
        params: params.to_vec(),
        plugin: None,
        id: Some(PATCH),
        sample: None,
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: Some(Box::new(patch.clone())),
        patch_samples: vec![Some(3)],
        compare: None,
    });
    model.rack = Some(Box::new(RackModel {
        chains: vec![chain],
        ..RackModel::default()
    }));
    model
}

/// Give a project with a MIDI track that has `model` and plays some notes.
fn project(model: InstrumentModel) -> (Project, TrackId) {
    let mut project = Project::new();
    let track = project.add_midi_track("synth", Some(model));
    let notes = (0..12)
        .map(|n| Note {
            // Off the block grid: each note starts at its exact frame.
            start: f64::from(n) * 517.3,
            length: 700.0,
            pitch: 40 + 5 * n as u8,
            velocity: 60 + 5 * n as u8,
            ..Note::default()
        })
        .collect();
    let content = TimelineContent::Midi(MidiArrangementClip {
        clip: Arc::new(MidiClip::new(notes, TWO_BARS, false)),
        start: 0.0,
        length: TWO_BARS,
        offset: 0.0,
    });
    project.add_clip(track, "notes", None, content);
    (project, track)
}

/// Render the two bars of `project` with `workers` worker threads.
fn render(project: &Project, workers: usize) -> Vec<f32> {
    let range = RenderSettings {
        sample_rate: RATE,
        start: 0.0,
        end: TWO_BARS,
        tail_seconds: 0.5,
        limiter: false,
        workers,
    };
    let mut out = Vec::new();
    let Ok(_) = sounder_engine::render(
        project,
        &EngineSettings::default(),
        &range,
        |block| {
            out.extend_from_slice(block);
            Ok::<(), Infallible>(())
        },
        |_| {},
    );
    out
}

/// Check that both renders have the same samples and that they are not silent.
#[track_caller]
fn assert_same(track: &[f32], chain: &[f32], what: &str) {
    assert!(track.iter().any(|s| s.abs() > 0.01), "{what}: silence");
    let first = track.iter().zip(chain).position(|(a, b)| a != b);
    assert_eq!(
        (first, track.len()),
        (None, chain.len()),
        "{what}: another sample"
    );
}

#[test]
fn a_patch_in_a_neutral_chain_gives_the_samples_of_the_track() {
    let params = defaults(&DEVICE_PARAMS);
    for patch in factory::all() {
        if patch.kind != PatchKind::Instrument {
            continue;
        }
        let track = render(&project(on_track(&patch, &params)).0, 0);
        let chain = project(in_chain(&patch, &params)).0;
        assert_same(&track, &render(&chain, 0), &patch.name);
        assert_same(&track, &render(&chain, 3), &patch.name);
    }
}

#[test]
fn automation_and_a_modulator_move_a_patch_in_a_chain() {
    let params = defaults(&DEVICE_PARAMS);
    let patch = factory::subtractive();
    let plain = render(&project(in_chain(&patch, &params)).0, 0);
    let moved = |model: InstrumentModel, target: &dyn Fn(usize) -> AutomationTarget| {
        let (mut project, track) = project(model);
        let mut lane = AutomationLane::new(target(0));
        lane.envelope.insert(AutomationPoint::new(0.0, 0.1));
        lane.envelope.insert(AutomationPoint::new(TWO_BARS, 0.9));
        project.track_mut(track).unwrap().automation.push(lane);
        let lfo = project
            .add_device(
                ChannelTarget::Track(track),
                DeviceKind::Lfo,
                defaults(&lfo::PARAMS),
            )
            .unwrap();
        project
            .set_modulation(lfo, target(1), Some(0.4))
            .expect("the target exists");
        render(&project, 0)
    };
    let track = moved(on_track(&patch, &params), &AutomationTarget::Instrument);
    let chain = moved(in_chain(&patch, &params), &|index| {
        AutomationTarget::Device(PATCH, index)
    });
    assert_same(&track, &chain, "automation and an LFO");
    assert!(plain != chain, "the lane and the LFO move the knobs");
}

/// Process `blocks` blocks and give the samples. The audio callback must not allocate.
fn play(engine: &mut Engine, blocks: usize) -> Vec<f32> {
    let mut out = vec![0.0; blocks * 512];
    for block in out.chunks_mut(512) {
        assert_no_alloc(|| engine.process(block, 2));
    }
    out
}

/// Give an engine that plays `project` and its handle.
fn running(project: &Project) -> (Engine, EngineHandle) {
    let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
    engine.set_graph(compile(project, RATE));
    handle.send(Command::Play).expect("the queue has room");
    (engine, handle)
}

#[test]
fn a_value_and_a_macro_move_a_running_patch_without_a_new_graph() {
    let params = defaults(&DEVICE_PARAMS);
    let patch = factory::subtractive();
    let (track_project, track) = project(on_track(&patch, &params));
    let mut model = in_chain(&patch, &params);
    model.rack.as_mut().unwrap().maps.push(MacroMap {
        index: 2,
        target: MacroTarget::ChainInstrument(0, 1),
        min: 0.0,
        max: 1.0,
    });
    let (chain_project, chain_track) = project(model);
    let (mut on_track, mut track_handle) = running(&track_project);
    let (mut in_chain, mut chain_handle) = running(&chain_project);
    assert_same(&play(&mut on_track, 60), &play(&mut in_chain, 60), "start");
    let send = |handle: &mut EngineHandle, command| handle.send(command).unwrap();
    send(
        &mut track_handle,
        Command::SetInstrumentParam(track, 0, 0.9),
    );
    send(&mut chain_handle, Command::SetDeviceParam(PATCH, 0, 0.9));
    assert_same(&play(&mut on_track, 60), &play(&mut in_chain, 60), "a knob");
    send(
        &mut track_handle,
        Command::SetInstrumentParam(track, 1, 0.7),
    );
    send(
        &mut chain_handle,
        Command::SetInstrumentParam(chain_track, 2, 0.7),
    );
    assert_same(
        &play(&mut on_track, 60),
        &play(&mut in_chain, 60),
        "a macro",
    );
    assert!(chain_handle.pop_returned().is_none(), "no new graph");
    // The patch has a meter with its ID.
    let peaks = std::iter::from_fn(|| chain_handle.pop_status()).filter_map(|s| match s {
        Status::Device(PATCH, DeviceStatus { peak, .. }) => Some(peak),
        _ => None,
    });
    assert!(peaks.fold(0.0, f32::max) > 0.01);
}

#[test]
fn a_running_patch_keeps_its_voices_on_a_new_graph_and_moves_with_its_chain() {
    let params = defaults(&DEVICE_PARAMS);
    let patch = factory::subtractive();
    let (track_project, _) = project(on_track(&patch, &params));
    let (mut chain_project, track) = project(in_chain(&patch, &params));
    let (mut on_track, mut track_handle) = running(&track_project);
    let (mut in_chain, mut chain_handle) = running(&chain_project);
    play(&mut on_track, 50);
    play(&mut in_chain, 50);
    // The same project again: the voices play on, also after a move of the
    // chain. The other chain is new and has no notes.
    let rack = chain_project.track_mut(track).unwrap().instrument.as_mut();
    let rack = rack.unwrap().rack.as_mut().unwrap();
    let mut other = RackChain::new("Empty");
    other.volume_db = rack.chains[0].volume_db;
    rack.chains.insert(0, other);
    let swap = |handle: &mut EngineHandle, project: &Project| {
        let graph = compile(project, RATE);
        handle.send(Command::SwapGraph(graph)).unwrap();
    };
    swap(&mut track_handle, &track_project);
    swap(&mut chain_handle, &chain_project);
    let (track, chain) = (play(&mut on_track, 100), play(&mut in_chain, 100));
    // The gain of the chain at the new place ramps: compare after the ramp.
    assert_same(&track[4_096..], &chain[4_096..], "after the swap");
}

#[test]
fn an_edit_of_the_patch_and_a_stop_need_no_allocation() {
    let params = defaults(&DEVICE_PARAMS);
    let (mut project, _) = project(in_chain(&factory::subtractive(), &params));
    let (mut engine, mut handle) = running(&project);
    play(&mut engine, 40);
    for step in 0..3 {
        let patch = project.chain_patch_mut(PATCH).unwrap();
        let graph = &mut patch.patch.as_mut().unwrap().graph;
        match step {
            0 => graph.modules[5].params[0] *= 0.5,
            1 => {
                graph.cables.pop();
            }
            _ => patch.patch = None,
        }
        let graph = compile(&project, RATE);
        handle.send(Command::SwapGraph(graph)).unwrap();
        play(&mut engine, 40);
        while handle.pop_returned().is_some() {}
    }
    handle.send(Command::Stop).unwrap();
    play(&mut engine, 400);
    let end = play(&mut engine, 20);
    assert!(end.iter().all(|s| s.abs() < 1e-4), "the patch is silent");
}
