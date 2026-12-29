//! Fingerprints with new render graphs while the notes sound: the same values again, a change
//! of the values, a new graph in the middle of a ramp, and the same with automation.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use sounder_engine::{Command, Engine, EngineSettings, compile_with};
use sounder_model::{
    AutomationLane, AutomationOwner, AutomationPoint, AutomationTarget, Envelope, MidiClip, Note,
    Project, TimelineContent, TrackId,
};
use sounder_plugin::{Catalog, Owner, PluginHost};

use super::{BAR, RATE};

/// The frames of an engine call.
const BLOCK: usize = 256;

/// The number of engine calls: 1.9 s.
const CALLS: usize = 350;

/// The engine calls that get a new graph, and which values it has.
const SWAPS: [(usize, Values); 9] = [
    (30, Values::Same),
    (60, Values::Few),
    // The ramps of the call before still run.
    (61, Values::Few),
    (62, Values::Same),
    (120, Values::All),
    (121, Values::All),
    (180, Values::All),
    (240, Values::Same),
    (300, Values::Same),
];

/// The parameter values of a graph.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Values {
    /// The values of the project.
    Same,
    /// Each seventh value is lower.
    Few,
    /// All values are lower, as after a change of the preset.
    All,
}

/// Give the parameter values of `owner`.
fn params(project: &mut Project, owner: Owner) -> Option<&mut Vec<f32>> {
    match owner {
        Owner::Device(id) => project.device_mut(id).map(|device| &mut device.params),
        Owner::Chain(id) => (project.chain_instrument_mut(id)).map(|chain| &mut chain.params),
        Owner::Instrument(track) => {
            let instrument = project.track_mut(track)?.instrument.as_mut();
            instrument.map(|instrument| &mut instrument.params)
        }
    }
}

/// Give `project` with other values of `owner`.
fn with_values(project: &Project, owner: Owner, values: Values) -> Project {
    let mut project = project.clone();
    let step = match values {
        Values::Same => return project,
        Values::Few => 7,
        Values::All => 1,
    };
    for value in params(&mut project, owner)
        .into_iter()
        .flatten()
        .step_by(step)
    {
        *value *= 0.8;
    }
    project
}

/// Automate each third parameter of `owner`: a line down, then a value that stays.
pub(super) fn automate(project: &mut Project, track: TrackId, owner: Owner) {
    let values = params(project, owner).cloned().unwrap_or_default();
    let lanes = values.iter().enumerate().step_by(3).map(|(index, &value)| {
        let target = match owner {
            Owner::Device(id) => AutomationTarget::Device(id, index),
            _ => AutomationTarget::Instrument(index),
        };
        let points = [(0.0, value), (700.0, 0.9 * value), (1_500.0, 0.9 * value)];
        let points = points.map(|(time, value)| AutomationPoint::new(time, value));
        AutomationLane {
            target,
            envelope: Envelope::new(points.to_vec()),
            overridden: false,
        }
    });
    let lanes = lanes.collect();
    if let Some(all) = project.lanes_mut(AutomationOwner::Track(track)) {
        *all = lanes;
    }
}

/// Give the hash of the sound of `project` with the new graphs of [`SWAPS`].
fn hash(project: &Project, owner: Owner, catalog: &Catalog) -> u64 {
    let mut host = PluginHost::new(catalog.clone());
    let mut graph = |values| {
        let project = with_values(project, owner, values);
        compile_with(&project, RATE, &mut host)
    };
    let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
    engine.set_graph(graph(Values::Same));
    handle.send(Command::Play).unwrap();
    let mut hash = DefaultHasher::new();
    let mut block = [0.0; BLOCK * 2];
    for call in 0..CALLS {
        if let Some((_, values)) = SWAPS.iter().find(|(swap, _)| *swap == call) {
            handle.send(Command::SwapGraph(graph(*values))).unwrap();
        }
        engine.process(&mut block, 2);
        for sample in block {
            sample.to_bits().hash(&mut hash);
        }
        while handle.pop_status().is_some() {}
        while handle.pop_returned().is_some() {}
    }
    hash.finish()
}

/// Print the fingerprints of `project` with new graphs, and with new graphs and automation.
pub(super) fn print(
    name: &str,
    project: &Project,
    track: TrackId,
    owner: Owner,
    catalog: &Catalog,
) {
    println!("{:016x} swaps {name}", hash(project, owner, catalog));
    let mut project = project.clone();
    automate(&mut project, track, owner);
    println!("{:016x} lanes {name}", hash(&project, owner, catalog));
}

/// The engine calls that get a new graph with the same project: while a chord sounds, two
/// calls one after the other, and between the ends of the notes.
const SAME: [usize; 5] = [30, 60, 61, 128, 220];

/// Give the sound of `project`, with a new graph of the same project at the engine calls `swaps`.
fn sound(project: &Project, swaps: &[usize], catalog: &Catalog) -> Vec<f32> {
    let mut host = PluginHost::new(catalog.clone());
    let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
    engine.set_graph(compile_with(project, RATE, &mut host));
    handle.send(Command::Play).unwrap();
    let mut sound = vec![0.0; CALLS * BLOCK * 2];
    for (call, block) in sound.chunks_mut(BLOCK * 2).enumerate() {
        if swaps.contains(&call) {
            let graph = compile_with(project, RATE, &mut host);
            handle.send(Command::SwapGraph(graph)).unwrap();
        }
        engine.process(block, 2);
        while handle.pop_status().is_some() {}
        while handle.pop_returned().is_some() {}
    }
    sound
}

/// Give `project` with 120 notes that overlap in place of its notes: an instrument with 16
/// voices steals some of them.
pub(super) fn with_many_notes(project: &Project, track: TrackId) -> Project {
    let notes = (0..120_u8).map(|n| {
        let length = if n % 3 == 0 { 900.0 } else { 200.0 };
        let pitch = 36 + (u32::from(n) * 7 % 48) as u8;
        let velocity = 40 + (u32::from(n) * 13 % 80) as u8;
        Note::new(30.0 * f64::from(n), length, pitch, velocity)
    });
    let notes = Arc::new(MidiClip::new(notes.collect(), BAR, false));
    let mut project = project.clone();
    for clip in &mut project.track_mut(track).unwrap().clips {
        if let TimelineContent::Midi(midi) = &mut clip.content {
            midi.clip = Arc::clone(&notes);
        }
    }
    project
}

/// Give the largest difference of a sample of `project` with and without new graphs of the same
/// project, and the highest sample.
pub(super) fn change(project: &Project, catalog: &Catalog) -> (f32, f32) {
    let steady = sound(project, &[], catalog);
    let swapped = sound(project, &SAME, catalog);
    let peak = steady.iter().fold(0.0_f32, |peak, x| peak.max(x.abs()));
    let pairs = steady.iter().zip(&swapped);
    let change = pairs.fold(0.0_f32, |most, (a, b)| most.max((a - b).abs()));
    (change, peak)
}
