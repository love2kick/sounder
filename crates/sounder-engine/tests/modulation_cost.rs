//! The block time of a track with 8 modulators on 4 targets each. A timing, so
//! it does not run by default:
//! `cargo test --release -p sounder-engine --test modulation_cost -- --ignored --nocapture`.

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::sync::Arc;
use std::time::Instant;

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::param::defaults;
use sounder_engine::{ClipParams, ClipSource, Command, Engine, EngineSettings, compile};
use sounder_model::{
    AutomationTarget, ChannelTarget, ClipModel, DeviceId, DeviceKind, Project, TrackId,
};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

/// Make a track with noise, an EQ, a filter, a delay and `modulators` modulators, each on 4
/// parameters. Give the modulators.
fn song(modulators: usize) -> (Project, Vec<DeviceId>) {
    let mut project = Project::new();
    let mut state = 1_u32;
    let noise: Vec<f32> = (0..RATE as usize * 60)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1 << 24) as f32 * 0.4 - 0.2
        })
        .collect();
    let buffer = Arc::new(AudioBuffer::new(RATE, vec![noise]));
    let clip = ClipModel {
        params: ClipParams::full(buffer.frames() as u64, 0.0, RATE as f32),
        source: ClipSource::Memory(buffer),
        sample_rate: RATE,
    };
    let track: TrackId = project.add_audio_track("noise", None, clip);
    let mut add = |kind| {
        let params = defaults(sounder_engine::device_params(kind));
        project
            .add_device(ChannelTarget::Track(track), kind, params)
            .unwrap()
    };
    let effects = [DeviceKind::Eq, DeviceKind::Filter, DeviceKind::Delay].map(&mut add);
    let kinds = [
        DeviceKind::Lfo,
        DeviceKind::EnvelopeFollower,
        DeviceKind::StepModulator,
        DeviceKind::RandomModulator,
    ];
    let sources: Vec<DeviceId> = (0..modulators).map(|n| add(kinds[n % 4])).collect();
    for (n, source) in sources.iter().enumerate() {
        for target in [
            AutomationTarget::Volume,
            AutomationTarget::Device(effects[0], 1 + n),
            AutomationTarget::Device(effects[1], n % 3),
            AutomationTarget::Device(effects[2], 3 + n % 4),
        ] {
            project.set_modulation(*source, target, Some(0.1)).unwrap();
        }
    }
    (project, sources)
}

/// Play `project` and give the median, the 99 % and the 99.9 % value, and the lowest maximum of
/// 5 rounds of the block time in microseconds.
fn block_times(project: &Project) -> [f64; 4] {
    let settings = EngineSettings {
        metronome: false,
        ..EngineSettings::default()
    };
    let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
    engine.set_graph(compile(project, RATE));
    handle.send(Command::Play).unwrap();
    let mut block = vec![0.0_f32; BLOCK * 2];
    let mut all = Vec::new();
    let mut highest = f64::MAX;
    for round in 0..6 {
        let mut round_highest = 0.0_f64;
        for _ in 0..1_800 {
            let start = Instant::now();
            engine.process(&mut block, 2);
            let time = start.elapsed().as_secs_f64() * 1e6;
            while handle.pop_status().is_some() {}
            // The first round fills the caches.
            if round > 0 {
                all.push(time);
                round_highest = round_highest.max(time);
            }
        }
        if round > 0 {
            highest = highest.min(round_highest);
        }
    }
    all.sort_by(f64::total_cmp);
    let part = |per_mille: usize| all[all.len() * per_mille / 1_000];
    [part(500), part(990), part(999), highest]
}

#[test]
#[ignore = "a timing"]
fn eight_modulators_on_four_targets() {
    for modulators in [0, 8] {
        let (mut project, sources) = song(modulators);
        let show = |name: &str, project: &Project| {
            let [median, high, higher, highest] = block_times(project);
            println!(
                "{name}: median {median:.1} us, 99 % {high:.1} us, 99.9 % {higher:.1} us, \
                 highest {highest:.1} us"
            );
        };
        show(&format!("{modulators} modulators"), &project);
        if modulators > 0 {
            for source in sources {
                project.device_mut(source).unwrap().bypass = true;
            }
            show("the same, off", &project);
        }
    }
}
