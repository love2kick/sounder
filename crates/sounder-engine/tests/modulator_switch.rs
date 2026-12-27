//! The on switch and the polarity of the modulators (RP-11) in the running engine.
//!
//! A sine of a constant level goes through a track with an LFO on the volume. The
//! LFO gives a square of a very low rate: its output stays at 1.

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::effects::filter;
use sounder_dsp::modulator::{follower, lfo};
use sounder_dsp::param::defaults;
use sounder_engine::{
    ClipParams, ClipSource, Command, Engine, EngineHandle, EngineSettings, compile, device_params,
};
use sounder_model::{
    AutomationTarget, ChannelTarget, ClipModel, DeviceId, DeviceKind, ModulationTarget, Project,
    TrackId,
};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

/// The level of the sine.
const LEVEL: f32 = 0.5;

/// Make a track with a sine and a modulator of `kind` with `params`.
fn song(kind: DeviceKind, params: Vec<f32>) -> (Project, TrackId, DeviceId) {
    let mut project = Project::new();
    let sine = (0..RATE as usize * 20)
        .map(|i| LEVEL * (std::f32::consts::TAU * 100.0 * i as f32 / RATE as f32).sin())
        .collect();
    let buffer = Arc::new(AudioBuffer::new(RATE, vec![sine]));
    let clip = ClipModel {
        params: ClipParams {
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(buffer.frames() as u64, 0.0, RATE as f32)
        },
        source: ClipSource::Memory(buffer),
        sample_rate: RATE,
    };
    let track = project.add_audio_track("sine", None, clip);
    let source = project
        .add_device(ChannelTarget::Track(track), kind, params)
        .unwrap();
    (project, track, source)
}

/// Give the values of an LFO whose output stays at 1 for the test.
fn high() -> Vec<f32> {
    let mut params = defaults(&lfo::PARAMS);
    params[lfo::SHAPE] = 4.0;
    params[lfo::RATE] = 0.01;
    params
}

/// An engine that plays a project.
struct Player {
    engine: Engine,
    handle: EngineHandle,
}

impl Player {
    fn new(project: &Project) -> Self {
        let settings = EngineSettings {
            metronome: false,
            ..EngineSettings::default()
        };
        let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
        engine.set_graph(compile(project, RATE));
        handle.send(Command::Play).unwrap();
        Self { engine, handle }
    }

    fn send(&mut self, command: Command) {
        self.handle.send(command).unwrap();
    }

    /// Give the left samples of the next `blocks` blocks.
    fn play(&mut self, blocks: usize) -> Vec<f32> {
        self.play_of(BLOCK, blocks)
    }

    /// Give the left samples of the next `blocks` blocks of `frames` frames.
    fn play_of(&mut self, frames: usize, blocks: usize) -> Vec<f32> {
        let mut left = Vec::new();
        let mut block = vec![0.0; frames * 2];
        for _ in 0..blocks {
            self.engine.process(&mut block, 2);
            left.extend(block.iter().step_by(2));
            while self.handle.pop_status().is_some() {}
        }
        left
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, s| peak.max(s.abs()))
}

/// Give the largest step between two samples.
fn largest_step(samples: &[f32]) -> f32 {
    let steps = samples.windows(2).map(|w| (w[1] - w[0]).abs());
    steps.fold(0.0, f32::max)
}

/// The switch brings the volume back to its value and to the movement in a fade.
/// A jump gives a step of the half level.
#[test]
fn the_switch_fades_the_modulation_out_and_in() {
    let (mut project, _, source) = song(DeviceKind::Lfo, high());
    let plain = peak(&Player::new(&project).play(40)[BLOCK * 8..]);
    project
        .set_modulation(source, AutomationTarget::Volume, Some(-0.5))
        .unwrap();
    let mut player = Player::new(&project);
    let quiet = peak(&player.play(40)[BLOCK * 8..]);
    assert!(quiet < 0.1 * plain, "{quiet} {plain}");
    for (bypass, level) in [(true, plain), (false, quiet)] {
        player.send(Command::SetDeviceBypass(source, bypass));
        let moved = player.play(40);
        // The sine alone has steps of 0.0065 at the full level. The fade of 10 ms goes on a dB scale.
        assert!(largest_step(&moved) < 0.02, "{}", largest_step(&moved));
        let after = peak(&moved[BLOCK * 8..]);
        assert!((after / level - 1.0).abs() < 1e-3, "{after} {level}");
    }
}

/// The value comes back exactly, also if the automation reads are not at the start of
/// the blocks and the fade ends with a block.
#[test]
fn the_value_comes_back_between_the_automation_reads() {
    let (mut project, _, source) = song(DeviceKind::Lfo, high());
    let plain = peak(&Player::new(&project).play(40)[BLOCK * 8..]);
    project
        .set_modulation(source, AutomationTarget::Volume, Some(-0.5))
        .unwrap();
    for (frames, first) in [(32, 31), (96, 7), (240, 15), (256, 16), (480, 16)] {
        let mut player = Player::new(&project);
        player.play_of(first, 1);
        player.play_of(frames, 6_000 / frames);
        player.send(Command::SetDeviceBypass(source, true));
        let after = peak(&player.play_of(frames, 14_000 / frames)[4_000..]);
        assert!(
            (after / plain - 1.0).abs() < 1e-3,
            "{frames} {first}: {after} {plain}"
        );
    }
}

/// A knob change while the modulator is off reaches the sound, and the modulation
/// starts from the new value.
#[test]
fn a_target_takes_new_values_while_the_modulator_is_off() {
    let (mut project, track, source) = song(DeviceKind::Lfo, high());
    let params = defaults(device_params(DeviceKind::Filter));
    let effect = project
        .add_device(ChannelTarget::Track(track), DeviceKind::Filter, params)
        .unwrap();
    let cutoff = AutomationTarget::Device(effect, filter::CUTOFF);
    for target in [AutomationTarget::Volume, cutoff] {
        project.set_modulation(source, target, Some(0.2)).unwrap();
    }
    project.device_mut(source).unwrap().bypass = true;
    let mut player = Player::new(&project);
    let level = peak(&player.play(40)[BLOCK * 8..]);
    player.send(Command::SetDeviceParam(effect, filter::CUTOFF, 20.0));
    let low = peak(&player.play(80)[BLOCK * 40..]);
    assert!(low < 0.3 * level, "{low} {level}");
    player.send(Command::SetChannel(
        ChannelTarget::Track(track),
        sounder_engine::ChannelParam::Volume(0.5),
    ));
    let half = peak(&player.play(80)[BLOCK * 40..]);
    assert!((half / low - 0.5).abs() < 0.01, "{half} {low}");
}

/// Each polarity in the graph, and as a change of the running graph.
#[test]
fn the_polarity_changes_without_a_new_graph() {
    let target = AutomationTarget::Volume;
    // The output of the follower with this gain is 0: only silence comes in from the side.
    let silent = {
        let mut params = defaults(&follower::PARAMS);
        params[follower::GAIN] = -24.0;
        params
    };
    for (kind, params) in [
        (DeviceKind::Lfo, high()),
        (DeviceKind::EnvelopeFollower, silent),
    ] {
        let levels = [None, Some(false), Some(true)].map(|bipolar| {
            let (mut project, _, source) = song(kind, params.clone());
            project.set_modulation(source, target, Some(0.1)).unwrap();
            let mut running = Player::new(&project);
            running.play(8);
            let route = ModulationTarget {
                bipolar,
                ..ModulationTarget::new(target, -0.3)
            };
            running.send(Command::SetModulation(source, route));
            let changed = running.play(40);
            project.set_modulation(source, target, Some(-0.3)).unwrap();
            assert!(project.set_modulation_polarity(source, target, bipolar));
            let compiled = Player::new(&project).play(48);
            let level = peak(&compiled[BLOCK * 24..]);
            let running = peak(&changed[BLOCK * 16..]);
            assert!((running / level - 1.0).abs() < 0.01, "{running} {level}");
            level
        });
        let is_bipolar = kind == DeviceKind::Lfo;
        let native = levels[if is_bipolar { 2 } else { 1 }];
        assert_eq!(levels[0], native, "{kind:?}: the polarity of the kind");
        if is_bipolar {
            assert_eq!(levels[1], levels[2], "the output 1 is the end of both");
        } else {
            assert!(
                levels[2] > 2.0 * levels[1],
                "the output 0 moves up: {levels:?}"
            );
        }
    }
}
