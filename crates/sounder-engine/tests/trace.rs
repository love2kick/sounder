//! The history of the levels of dynamics devices, from the engine to the window.
//!
//! In debug builds the test binary stops if the audio callback allocates.
#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::sync::Arc;

use assert_no_alloc::assert_no_alloc;
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::effects::{clipper, compressor, gate, glue, limiter, multiband};
use sounder_dsp::loudness::Loudness;
use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelTarget, ClipParams, ClipSource, Command, DeviceId, DeviceKind, Engine, EngineHandle,
    EngineSettings, GateState, MAX_TRACED, Status, TracePoint, compile, device_params,
};
use sounder_model::{AudioTimelineClip, ClipModel, Project, Sidechain, Tap, TimelineContent};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const RATE: u32 = 48_000;
const BLOCK: usize = 512;

/// A project with a track that is silent for a second and then has the level
/// 0.5 (-6 dB). Its chain has a compressor, a glue compressor in a rack and an EQ.
fn project() -> (Project, [DeviceId; 3]) {
    let mut project = Project::new();
    let mut samples = vec![0.5; 2 * RATE as usize];
    samples[..RATE as usize].fill(0.0);
    let buffer = AudioBuffer::new(RATE, vec![samples]);
    let frames = buffer.frames() as u64;
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: RATE,
        params: ClipParams {
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(frames, 0.0, RATE as f32)
        },
    };
    let track = project.add_track("Step");
    let content = TimelineContent::Audio(AudioTimelineClip::new(clip));
    project.add_clip(track, "step", None, content);
    let target = ChannelTarget::Track(track);
    let kinds = [DeviceKind::Compressor, DeviceKind::Glue, DeviceKind::Eq];
    let devices = kinds.map(|kind| {
        let mut params = defaults(device_params(kind));
        if kind == DeviceKind::Glue {
            params[glue::THRESHOLD] = -30.0;
        }
        project.add_device(target, kind, params).unwrap()
    });
    let rack = defaults(device_params(DeviceKind::AudioRack));
    (project.group_device(devices[1], DeviceKind::AudioRack, rack)).unwrap();
    (project, devices)
}

/// Give the command that traces some devices.
fn trace(devices: &[DeviceId]) -> Command {
    let mut traced = [None; MAX_TRACED];
    for (place, id) in traced.iter_mut().zip(devices) {
        *place = Some(*id);
    }
    Command::SetTraced(traced)
}

/// An engine that plays the project.
struct Playing {
    engine: Engine,
    handle: EngineHandle,
    block: Vec<f32>,
}

impl Playing {
    fn new(project: &Project) -> Self {
        let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
        engine.set_graph(compile(project, RATE));
        handle.send(Command::SetMetronome(false)).unwrap();
        handle.send(Command::Play).unwrap();
        Self {
            engine,
            handle,
            block: vec![0.0; 2 * BLOCK],
        }
    }

    fn swap(&mut self, project: &Project) {
        let graph = compile(project, RATE);
        self.handle.send(Command::SwapGraph(graph)).unwrap();
    }

    /// Play a time in seconds. Give the points and the sound.
    fn play(&mut self, seconds: f32) -> (Vec<(DeviceId, TracePoint)>, Vec<f32>) {
        let (mut points, mut sound) = (Vec::new(), Vec::new());
        for _ in 0..(seconds * RATE as f32) as usize / BLOCK {
            assert_no_alloc(|| self.engine.process(&mut self.block, 2));
            sound.extend_from_slice(&self.block);
            while let Some(status) = self.handle.pop_status() {
                if let Status::Trace(id, point) = status {
                    points.push((id, point));
                }
            }
            while self.handle.pop_returned().is_some() {}
        }
        (points, sound)
    }
}

fn of(points: &[(DeviceId, TracePoint)], id: DeviceId) -> Vec<TracePoint> {
    let own = points.iter().filter(|(device, _)| *device == id);
    own.map(|(_, point)| *point).collect()
}

/// The points have the level and the reduction at their time, for a device in the chain
/// and for one in a rack. A device without a detector has no points.
#[test]
fn the_points_follow_the_sound_in_steps_of_five_milliseconds() {
    let (project, [compressor, glue, eq]) = project();
    let mut playing = Playing::new(&project);
    playing.handle.send(trace(&[compressor, glue, eq])).unwrap();
    let (points, _) = playing.play(1.5);
    assert!(of(&points, eq).is_empty());
    // The compressor (4:1 at -18 dB) gives -15 dB, the glue compressor has 2:1 at -30 dB.
    for (id, level, reduction) in [(compressor, -6.0, -9.0), (glue, -15.0, -7.5)] {
        let points = of(&points, id);
        let seconds: f32 = points.iter().map(|point| point.seconds).sum();
        assert!((seconds - 1.5).abs() < 0.05, "{seconds} s");
        assert!(points.iter().all(|point| point.seconds < 0.011));
        assert_eq!((points[0].level, points[0].reduction), (-120.0, 0.0));
        let last = points[points.len() - 1];
        assert!((last.level - level).abs() < 0.1, "{last:?}");
        assert!((last.reduction - reduction).abs() < 0.1, "{last:?}");
        // The sound starts after one second.
        let mut time = 0.0;
        let start = points.iter().find(|point| {
            time += point.seconds;
            point.level > -30.0
        });
        assert!(start.is_some() && (time - 1.0).abs() < 0.02, "{time} s");
    }
}

/// Only the devices of the last command have points, and the sound has the
/// same bits with and without them.
#[test]
fn the_trace_ends_with_a_new_list_and_does_not_change_the_sound() {
    let (project, [compressor, glue, _]) = project();
    let (points, wanted) = Playing::new(&project).play(1.4);
    assert!(points.is_empty());
    let mut playing = Playing::new(&project);
    playing.handle.send(trace(&[compressor, glue])).unwrap();
    let (_, mut sound) = playing.play(1.1);
    playing.handle.send(trace(&[glue])).unwrap();
    let (points, more) = playing.play(0.15);
    sound.extend(more);
    assert!(of(&points, compressor).is_empty() && !of(&points, glue).is_empty());
    playing.handle.send(trace(&[])).unwrap();
    let (points, more) = playing.play(0.14);
    sound.extend(more);
    assert!(points.is_empty());
    assert!(sound == wanted[..sound.len()]);
}

/// A graph swap keeps the history, also for a device that starts new because
/// its latency changes, and for one with an external side-chain.
#[test]
fn the_trace_goes_on_after_a_graph_swap() {
    let (mut project, [compressor, glue, _]) = project();
    let mut playing = Playing::new(&project);
    playing.handle.send(trace(&[compressor, glue])).unwrap();
    playing.play(1.2);
    project.device_mut(compressor).unwrap().params[compressor::LOOKAHEAD] = 0.005;
    project.device_mut(glue).unwrap().params[glue::LOW_CUT] = 200.0;
    let track = project.tracks()[0].id;
    let other = project.add_track("Other");
    let params = defaults(device_params(DeviceKind::Compressor));
    let target = ChannelTarget::Track(other);
    let external = (project.add_device(target, DeviceKind::Compressor, params)).unwrap();
    let source = Sidechain {
        track,
        tap: Tap::PreFx,
    };
    project.set_sidechain(external, Some(source)).unwrap();
    playing.swap(&project);
    playing
        .handle
        .send(trace(&[compressor, glue, external]))
        .unwrap();
    let (points, _) = playing.play(0.4);
    for id in [compressor, glue, external] {
        let points = of(&points, id);
        let seconds: f32 = points.iter().map(|point| point.seconds).sum();
        assert!((seconds - 0.4).abs() < 0.05, "{id}: {seconds} s");
    }
    // The other track is silent: its level comes from the side-chain.
    let last = *of(&points, external).last().unwrap();
    assert!((last.level + 6.0).abs() < 0.2, "{last:?}");
    assert!(last.reduction < -5.0, "{last:?}");
}

/// The multiband compressor gives the level and the gain change of each band. A
/// device without bands leaves them silent.
#[test]
fn the_points_of_a_multiband_compressor_have_its_bands() {
    let (mut project, [compressor, glue, _]) = project();
    let kind = DeviceKind::Multiband;
    let mut params = defaults(device_params(kind));
    // The sound is a constant: only the low band has it. The compressor before
    // the device gives -15 dB, and the glue compressor -22.5 dB.
    let low = multiband::BAND[0];
    params[low.ratio] = 1.0;
    params[low.up_threshold] = -12.5;
    params[low.threshold] = -12.5;
    params[low.up_ratio] = 2.0;
    let target = ChannelTarget::Track(project.tracks()[0].id);
    let id = project.add_device(target, kind, params).unwrap();
    let mut playing = Playing::new(&project);
    let (untraced, _) = playing.play(0.1);
    assert!(untraced.is_empty());
    playing.handle.send(trace(&[compressor, glue, id])).unwrap();
    let (points, _) = playing.play(1.6);
    let last = *of(&points, id).last().unwrap();
    let [low, mid, high] = last.bands;
    assert!((low.level + 22.5).abs() < 0.3, "{low:?}");
    assert!((low.change - 5.0).abs() < 0.3, "{low:?}");
    assert!(mid.level < -60.0 && high.level < -60.0, "{last:?}");
    assert_eq!(last.level, low.level);
    // The start of the sound left a small rest in the other bands.
    assert!(last.reduction <= 0.0 && last.reduction > -0.05, "{last:?}");
    let other = *of(&points, glue).last().unwrap();
    assert_eq!(other.bands, TracePoint::SILENCE.bands);
}

/// The limiter and the clipper give the level before the cut and the output, the
/// gate its state.
#[test]
fn the_points_have_the_cut_peaks_and_the_state_of_the_gate() {
    let (mut project, _) = project();
    let track = project.tracks()[0].id;
    for device in project
        .devices(ChannelTarget::Track(track))
        .unwrap()
        .to_vec()
    {
        project.device_mut(device.id).unwrap().bypass = true;
    }
    let mut add = |kind, changes: &[(usize, f32)]| {
        let mut params = defaults(device_params(kind));
        for (index, value) in changes {
            params[*index] = *value;
        }
        let target = ChannelTarget::Track(track);
        project.add_device(target, kind, params).unwrap()
    };
    let gate = add(DeviceKind::Gate, &[(gate::THRESHOLD, -20.0)]);
    let limit = [(limiter::GAIN, 6.0), (limiter::CEILING, -4.0)];
    let limiter = add(DeviceKind::Limiter, &limit);
    let clip = [
        (clipper::GAIN, 2.0),
        (clipper::CEILING, -8.0),
        (clipper::KNEE, 0.0),
    ];
    let clipper = add(DeviceKind::Clipper, &clip);
    let mut playing = Playing::new(&project);
    playing
        .handle
        .send(trace(&[gate, limiter, clipper]))
        .unwrap();
    let (points, _) = playing.play(1.5);
    // The sound of -6 dB starts after one second.
    let points_of_gate = of(&points, gate);
    assert_eq!(points_of_gate[0].gate, GateState::Closed);
    assert_eq!(points_of_gate.last().unwrap().gate, GateState::Open);
    for (id, level, output) in [(limiter, 0.0, -4.0), (clipper, -2.0, -8.0)] {
        let points = of(&points, id);
        assert_eq!((points[0].level, points[0].output), (-120.0, -120.0));
        let last = points.last().unwrap();
        assert!((last.level - level).abs() < 0.1, "{last:?}");
        assert!((last.output - output).abs() < 0.1, "{last:?}");
        assert!((last.reduction - output + level).abs() < 0.1, "{last:?}");
        assert_eq!(last.gate, GateState::Closed);
    }
}

/// A limiter measures the loudness only while the window shows it, also in a
/// rack. A reset clears the values and does not change the sound.
#[test]
fn the_loudness_of_a_limiter_comes_only_with_its_picture() {
    let (mut project, _) = project();
    let target = ChannelTarget::Track(project.tracks()[0].id);
    let params = defaults(device_params(DeviceKind::Limiter));
    let id = (project.add_device(target, DeviceKind::Limiter, params)).unwrap();
    let rack = defaults(device_params(DeviceKind::AudioRack));
    (project.group_device(id, DeviceKind::AudioRack, rack)).unwrap();
    // Play a time. Give the last loudness that the engine reported, and the sound.
    let play = |playing: &mut Playing, seconds: f32| {
        let (mut last, mut sound): (Option<Loudness>, _) = (None, Vec::new());
        for _ in 0..(seconds * RATE as f32) as usize / BLOCK {
            assert_no_alloc(|| playing.engine.process(&mut playing.block, 2));
            sound.extend_from_slice(&playing.block);
            while let Some(status) = playing.handle.pop_status() {
                if let Status::Device(device, status) = status
                    && device == id
                {
                    last = status.loudness;
                }
            }
        }
        (last, sound)
    };
    let mut plain = Playing::new(&project);
    let (none, mut wanted) = play(&mut plain, 1.1);
    assert_eq!(none, None);
    wanted.extend(play(&mut plain, 0.7).1);

    let mut playing = Playing::new(&project);
    playing.handle.send(trace(&[id])).unwrap();
    let (values, mut sound) = play(&mut playing, 1.1);
    let peak = values.unwrap().true_peak;
    assert!(peak > -30.0, "{peak}");
    playing
        .handle
        .send(Command::ResetLoudness(Some(id)))
        .unwrap();
    let (values, more) = play(&mut playing, 0.5);
    sound.extend(more);
    let values = values.unwrap();
    assert!(values.momentary.is_finite() && values.short_term == f32::NEG_INFINITY);
    playing.handle.send(trace(&[])).unwrap();
    let (none, more) = play(&mut playing, 0.2);
    sound.extend(more);
    assert_eq!(none, None);
    assert!(sound[..] == wanted[..sound.len()]);
}
