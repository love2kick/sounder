//! The mix at the output, the meters and the scopes.

use sounder_dsp::loudness::Loudness;
use sounder_model::ChannelTarget;

use super::*;
use crate::engine::process::write_frame;
use crate::mixer::{ChannelParam, MeterLevels};

#[test]
fn graph_tracks_mix_in_stereo() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    let graph = crate::graph::compile(&constant_project(&[0.25, 0.125]), 48_000);
    handle.send(Command::SwapGraph(graph)).unwrap();
    handle.send(Command::Play).unwrap();
    assert_eq!(last_stereo_frame(&mut engine, 10), (0.375, -0.375));
}

#[test]
fn resample_writes_track_and_master_while_playing() {
    use crate::resample::{ResampleSet, ResampleSource};

    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_limiter_enabled(false);
    engine.set_graph(crate::graph::compile(
        &constant_project(&[0.25, 0.125]),
        48_000,
    ));
    let mut queue = handle.take_resample().unwrap();
    assert!(handle.take_resample().is_none());
    let set = ResampleSet::new(&[
        ResampleSource::Track(TrackId(2), sounder_model::Tap::PostMixer),
        ResampleSource::Master,
    ])
    .unwrap();
    handle.send(Command::Resample(set)).unwrap();
    last_stereo_frame(&mut engine, 2);
    assert_eq!(queue.slots(), 0, "nothing while the transport stops");
    handle.send(Command::Play).unwrap();
    assert_no_alloc::assert_no_alloc(|| last_stereo_frame(&mut engine, 10));
    assert_eq!(queue.slots(), 10 * BLOCK_FRAMES * 4);
    let started = std::iter::from_fn(|| handle.pop_status())
        .filter(|s| matches!(s, Status::ResampleStarted(_)))
        .count();
    assert_eq!(started, 1);
    // Skip the start of the play: the clips start with a short ramp.
    let frame: Vec<f32> = (0..4 * BLOCK_FRAMES * 4)
        .map(|_| queue.pop().unwrap())
        .collect();
    assert_eq!(&frame[frame.len() - 4..], &[0.125, -0.125, 0.375, -0.375]);
    handle
        .send(Command::Resample(ResampleSet::default()))
        .unwrap();
    last_stereo_frame(&mut engine, 2);
    assert_eq!(
        queue.slots(),
        6 * BLOCK_FRAMES * 4,
        "no new frames after the stop"
    );
    handle.put_resample(queue);
}

#[test]
fn mono_device_gets_mean_of_both_sides() {
    let mut frame = [0.0];
    write_frame(&mut frame, 0.5, 0.25);
    assert_eq!(frame, [0.375]);
    let mut frame = [9.0; 4];
    write_frame(&mut frame, 0.5, 0.25);
    assert_eq!(frame, [0.5, 0.25, 0.0, 0.0]);
}

#[test]
fn channel_command_changes_level() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&constant_project(&[0.5]), 48_000));
    handle.send(Command::Play).unwrap();
    let target = ChannelTarget::Track(TrackId(1));
    handle
        .send(Command::SetChannel(target, ChannelParam::Volume(0.5)))
        .unwrap();
    assert_eq!(last_stereo_frame(&mut engine, 20), (0.25, -0.25));
}

#[test]
fn old_graph_comes_back_to_ui_thread() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    let graph = crate::graph::compile(&constant_project(&[0.5, 0.5]), 48_000);
    handle.send(Command::SwapGraph(graph)).unwrap();
    engine.process(&mut [0.0; 4], 2);
    assert_eq!(engine.graph().track_count(), 2);
    assert_eq!(handle.pop_returned().map(|g| g.track_count()), Some(0));
}

#[test]
fn limiter_protects_output() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(
        &constant_project(&[0.9, 0.9, 0.9]),
        48_000,
    ));
    handle.send(Command::Play).unwrap();
    let (left, right) = last_stereo_frame(&mut engine, 20);
    assert!(left <= DEFAULT_CEILING && right >= -DEFAULT_CEILING);
    let limited = statuses(&mut handle).pop().unwrap();
    assert!(limited.limiter_gain < 0.5);
}

#[test]
fn meters_arrive_in_status_queue() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&constant_project(&[0.5]), 48_000));
    handle.send(Command::Play).unwrap();
    last_stereo_frame(&mut engine, 20); // more than 30 ms
    let meters: Vec<(ChannelTarget, MeterLevels)> = std::iter::from_fn(|| handle.pop_status())
        .filter_map(|status| match status {
            Status::Meter(target, levels) => Some((target, levels)),
            _ => None,
        })
        .collect();
    assert!(
        meters
            .iter()
            .any(|(t, l)| *t == ChannelTarget::Track(TrackId(1)) && l.peak[0] > 0.49)
    );
    assert!(meters.iter().any(|(t, _)| *t == ChannelTarget::Master));
}

/// Give the last master loudness and the last loudness of a device in the status queue.
fn loudness_reports(
    handle: &mut EngineHandle,
    device: DeviceId,
) -> (Option<Loudness>, Option<Loudness>) {
    let mut master = None;
    let mut meter = None;
    while let Some(status) = handle.pop_status() {
        match status {
            Status::MasterLoudness(values) => master = Some(values),
            Status::Device(id, status) if id == device => meter = status.loudness,
            _ => {}
        }
    }
    (master, meter)
}

#[test]
fn master_and_device_loudness_arrive_and_start_again_at_play() {
    use sounder_model::DeviceKind;

    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    let mut project = constant_project(&[0.5]);
    // A step from silence to 0.5 has a true peak over 0.5: a fade in of
    // 10 ms keeps the true peak at the level.
    let clip = project.tracks()[0].clips[0].id;
    project.change_clip(clip, |clip| {
        if let sounder_model::TimelineContent::Audio(audio) = &mut clip.content {
            audio.clip.params.fade_in = 480;
        }
    });
    let params = sounder_dsp::param::defaults(&sounder_dsp::effects::tools::LOUDNESS_PARAMS);
    let meter = project
        .add_device(
            ChannelTarget::Track(TrackId(1)),
            DeviceKind::Loudness,
            params,
        )
        .unwrap();
    engine.set_graph(crate::graph::compile(&project, 48_000));
    // No master loudness while the transport stops.
    last_stereo_frame(&mut engine, 20);
    assert_eq!(loudness_reports(&mut handle, meter).0, None);
    handle.send(Command::Play).unwrap();
    last_stereo_frame(&mut engine, 20);
    let (master, device) = loudness_reports(&mut handle, meter);
    // 0.5 is -6 dB: the true peak of a constant level is the level.
    let master = master.unwrap();
    assert!((master.true_peak + 6.02).abs() < 0.1, "{master:?}");
    assert!((device.unwrap().true_peak + 6.02).abs() < 0.1, "{device:?}");
    // A reset in the silence after the stop clears the device.
    handle.send(Command::Stop).unwrap();
    last_stereo_frame(&mut engine, 20);
    handle.send(Command::ResetLoudness(Some(meter))).unwrap();
    last_stereo_frame(&mut engine, 20);
    let (master, device) = loudness_reports(&mut handle, meter);
    assert_eq!(master, None);
    assert_eq!(device, Some(Loudness::default()));
    // A new play start clears the master.
    engine.set_graph(crate::graph::compile(&constant_project(&[0.1]), 48_000));
    handle.send(Command::Play).unwrap();
    last_stereo_frame(&mut engine, 20);
    let master = loudness_reports(&mut handle, meter).0.unwrap();
    assert!((master.true_peak + 20.0).abs() < 0.1, "{master:?}");
}

#[test]
fn device_and_instrument_meters_arrive_in_status_queue() {
    use sounder_dsp::effects::compressor;
    use sounder_model::{DeviceKind, InstrumentKind, InstrumentModel};

    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    let mut project = constant_project(&[0.5]);
    let mut params = sounder_dsp::param::defaults(&compressor::PARAMS);
    params[compressor::THRESHOLD] = -30.0;
    let comp = project
        .add_device(
            ChannelTarget::Track(TrackId(1)),
            DeviceKind::Compressor,
            params,
        )
        .unwrap();
    let synth = project.add_midi_track(
        "synth",
        Some(InstrumentModel {
            kind: InstrumentKind::Synth,
            params: sounder_dsp::param::defaults(&sounder_dsp::synth::PARAMS),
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
        }),
    );
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle.send(Command::Play).unwrap();
    handle.send(Command::TrackNote(synth, 60, 100)).unwrap();
    handle.send(Command::TrackNote(synth, 64, 100)).unwrap();
    last_stereo_frame(&mut engine, 20); // more than 30 ms
    let all: Vec<Status> = std::iter::from_fn(|| handle.pop_status()).collect();
    let device = all
        .iter()
        .find_map(|s| match s {
            Status::Device(id, status) if *id == comp => Some(*status),
            _ => None,
        })
        .unwrap();
    // 0.5 is -6 dB: 24 dB over the threshold at ratio 4 gives 18 dB of reduction.
    assert!(device.reduction < -12.0, "{device:?}");
    assert!(device.peak > 0.0 && device.peak < 0.5);
    assert!(device.load > 0.0);
    let instrument = all
        .iter()
        .find_map(|s| match s {
            Status::Instrument(id, status) if *id == synth => Some(*status),
            _ => None,
        })
        .unwrap();
    assert_eq!(instrument.voices, 2);
    assert!(instrument.notes && instrument.peak > 0.0 && instrument.load > 0.0);
}

#[test]
fn scope_sends_device_output_and_follows_swaps() {
    use sounder_model::DeviceKind;

    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    let mut project = constant_project(&[0.5]);
    let params = sounder_dsp::param::defaults(&sounder_dsp::effects::utility::PARAMS);
    let utility = project
        .add_device(
            ChannelTarget::Track(TrackId(1)),
            DeviceKind::Utility,
            params,
        )
        .unwrap();
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle.send(Command::SetScope(Some(utility))).unwrap();
    handle.send(Command::Play).unwrap();
    last_stereo_frame(&mut engine, 4);
    let mut samples = Vec::new();
    handle.read_scope(&mut samples);
    assert_eq!(samples.len(), 4 * BLOCK_FRAMES);
    // The clip has +0.5 left and -0.5 right.
    assert!(samples.iter().all(|s| *s == [0.5, -0.5]));

    handle
        .send(Command::SwapGraph(crate::graph::compile(&project, 48_000)))
        .unwrap();
    last_stereo_frame(&mut engine, 2);
    samples.clear();
    handle.read_scope(&mut samples);
    assert_eq!(samples.len(), 2 * BLOCK_FRAMES);

    handle.send(Command::SetScope(None)).unwrap();
    last_stereo_frame(&mut engine, 2);
    samples.clear();
    handle.read_scope(&mut samples);
    assert!(samples.is_empty());
}

#[test]
fn instrument_scope_sends_instrument_output_and_follows_swaps() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    let project = synth_project();
    let track = project.tracks()[0].id;
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle
        .send(Command::SetInstrumentScope(Some(track)))
        .unwrap();
    handle.send(Command::TrackNote(track, 60, 100)).unwrap();
    last_stereo_frame(&mut engine, 4);
    let mut samples = Vec::new();
    handle.read_instrument_scope(&mut samples);
    assert_eq!(samples.len(), 4 * BLOCK_FRAMES);
    assert!(samples.iter().any(|s| s.abs() > 1e-3));

    handle
        .send(Command::SwapGraph(crate::graph::compile(&project, 48_000)))
        .unwrap();
    last_stereo_frame(&mut engine, 2);
    samples.clear();
    handle.read_instrument_scope(&mut samples);
    assert_eq!(samples.len(), 2 * BLOCK_FRAMES);

    handle.send(Command::SetInstrumentScope(None)).unwrap();
    last_stereo_frame(&mut engine, 2);
    samples.clear();
    handle.read_instrument_scope(&mut samples);
    assert!(samples.is_empty());
}

#[test]
fn graph_swap_moves_clip() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    let mut project = constant_project(&[0.5]);
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let id = project.tracks()[0].clips[0].id;
    project.change_clip(id, |clip| clip.set_start(3_840.0)); // bar 2
    handle
        .send(Command::SwapGraph(crate::graph::compile(&project, 48_000)))
        .unwrap();
    handle.send(Command::Play).unwrap();
    assert_eq!(last_stereo_frame(&mut engine, 10), (0.0, 0.0));
}
