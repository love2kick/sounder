//! The slots and the scenes of the Session view.

use sounder_core::time::TimeSignature;

use super::*;
use crate::scenes::SceneStatus;

#[test]
fn slot_press_with_transport_stopped_starts_transport_and_clip_at_once() {
    use sounder_model::{LaunchMode, SlotModel};

    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    let mut project = constant_project(&[0.5]);
    project.add_scene("one");
    let clip = match &project.tracks()[0].clips[0].content {
        sounder_model::TimelineContent::Audio(audio) => audio.clip.clone(),
        sounder_model::TimelineContent::Midi(_) => unreachable!("an audio track"),
    };
    project
        .set_slot(
            TrackId(1),
            0,
            Some(SlotModel {
                color: None,
                name: "loop".into(),
                file: None,
                clip: sounder_model::SlotClip::Audio(
                    sounder_model::ClipModel {
                        params: ClipParams {
                            looped: true,
                            ..clip.params
                        },
                        ..clip
                    }
                    .into(),
                ),
                mode: LaunchMode::Trigger,
                envelopes: Vec::new(),
                launch: sounder_model::ClipLaunch::default(),
                line: None,
            }),
        )
        .unwrap();
    // Move the arrangement clip far away: only the session clip can sound.
    let id = project.tracks()[0].clips[0].id;
    project.change_clip(id, |clip| clip.set_start(1.0e6));
    engine.set_graph(crate::graph::compile(&project, 48_000));

    handle.send(Command::PressSlot(TrackId(1), 0)).unwrap();
    assert_eq!(last_stereo_frame(&mut engine, 2), (0.5, -0.5));
    let sessions: Vec<_> = std::iter::from_fn(|| handle.pop_status())
        .filter_map(|status| match status {
            Status::Session(track, lane) => Some((track, lane)),
            _ => None,
        })
        .collect();
    let (track, lane) = sessions.last().copied().unwrap();
    assert_eq!(track, TrackId(1));
    assert_eq!(lane.playing, Some(0));
    assert!(!lane.arrangement);
}

#[test]
fn edited_slot_clip_continues_after_swap() {
    let note = |pitch: u8| sounder_model::Note {
        start: 0.0,
        length: 100.0,
        pitch,
        velocity: 100,
        chance: sounder_model::FULL_CHANCE,
        ..Default::default()
    };
    let with_notes = |notes: Vec<sounder_model::Note>| {
        let mut project = synth_project();
        let clip = sounder_model::MidiClip::new(notes, 960.0, true);
        let slot = sounder_model::SlotModel::new(
            "loop",
            None,
            sounder_model::SlotClip::Midi(Arc::new(clip)),
        );
        project.set_slot(TrackId(1), 0, Some(slot)).unwrap();
        project
    };
    let settings = EngineSettings {
        launch_quantization: Quantization::None,
        ..silent_settings()
    };
    let playing = |handle: &mut EngineHandle| {
        std::iter::from_fn(|| handle.pop_status())
            .filter_map(|s| match s {
                Status::Session(_, lane) => Some(lane.playing),
                _ => None,
            })
            .last()
            .flatten()
    };
    for edited in [false, true] {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
        engine.set_graph(crate::graph::compile(&with_notes(vec![note(60)]), 48_000));
        handle.send(Command::PressSlot(TrackId(1), 0)).unwrap();
        block_at(&mut engine, 10 * MS);
        assert_eq!(playing(&mut handle), Some(0));
        let mut graph = crate::graph::compile(&with_notes(vec![note(64)]), 48_000);
        if edited {
            graph.set_edited_slot(TrackId(1), 0);
        }
        handle.send(Command::SwapGraph(graph)).unwrap();
        block_at(&mut engine, 20 * MS);
        let expected = if edited { Some(0) } else { None };
        assert_eq!(playing(&mut handle), expected, "edited: {edited}");
    }
}
/// A project with one audio track and a looped slot clip of 0.5 in each scene.
fn scene_project(scenes: Vec<sounder_model::SceneModel>) -> sounder_model::Project {
    let mut project = constant_project(&[0.5]);
    let clip = match &project.tracks()[0].clips[0].content {
        sounder_model::TimelineContent::Audio(audio) => audio.clip.clone(),
        sounder_model::TimelineContent::Midi(_) => unreachable!("an audio track"),
    };
    let id = project.tracks()[0].clips[0].id;
    project.change_clip(id, |clip| clip.set_start(1.0e9));
    for (index, scene) in scenes.into_iter().enumerate() {
        project.add_scene(scene.name.clone());
        *project.scene_mut(index).unwrap() = scene;
        let mut model = clip.clone();
        model.params.looped = true;
        let slot = sounder_model::SlotModel::new(
            "loop",
            None,
            sounder_model::SlotClip::Audio(model.into()),
        );
        project.set_slot(TrackId(1), index, Some(slot)).unwrap();
    }
    project
}

/// Play scene 1 of a project with one warped slot loop at `tempo` BPM: a
/// pulse of 50 ms on each beat of one bar at 120 BPM, with its render for
/// 120 BPM. Give the frames of the pulse starts in the first 4 s after the
/// launch. The fade in of the launch hides the first pulse.
fn warped_scene_pulses(tempo: f64) -> Vec<usize> {
    let mut samples = vec![0.0; 96_000];
    for beat in 0..4 {
        samples[beat * 24_000..beat * 24_000 + 2_400].fill(1.0);
    }
    let left = play_warped_slot(samples, tempo);
    let peak = left.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    let mut pulses: Vec<usize> = Vec::new();
    for (frame, sample) in left.iter().enumerate() {
        if sample.abs() > peak * 0.5 && pulses.last().is_none_or(|last| frame - last > 6_000) {
            pulses.push(frame);
        }
    }
    pulses
}

/// Launch scene 1 with one warped slot loop of one bar at 120 BPM of
/// `samples`, with its render for 120 BPM, and play it at `tempo` BPM.
/// Give the left channel of the first 4 s.
fn play_warped_slot(samples: Vec<f32>, tempo: f64) -> Vec<f32> {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;
    use sounder_model::{ClipModel, ClipSource, ClipTempo, SlotClip, SlotModel, Stretched};

    let buffer = AudioBuffer::new(48_000, vec![samples.clone(), samples]);
    let model = ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: 48_000,
        params: ClipParams {
            looped: true,
            fade_in: 0,
            fade_out: 0,
            seam_fade: 0,
            ..ClipParams::full(96_000, 0.0, SAMPLE_RATE)
        },
    };
    let mut audio = sounder_model::AudioTimelineClip::new(model);
    audio.warp = Some(120.0);
    let render_tempo = ClipTempo::constant(120.0);
    audio.stretched = Some(Stretched {
        key: audio.render_key_for(&render_tempo),
        tempo: render_tempo,
        source: audio.clip.source.clone(),
    });
    let mut project = sounder_model::Project::new();
    let track = project.add_track("loop");
    project.add_scene("one");
    let slot = SlotModel::new("loop", None, SlotClip::Audio(audio));
    project.set_slot(track, 0, Some(slot)).unwrap();
    let settings = EngineSettings {
        tempo,
        ..silent_settings()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle.send(Command::LaunchScene(0, 127)).unwrap();
    handle.send(Command::Play).unwrap();
    let mut left: Vec<f32> = Vec::new();
    let mut block = vec![0.0; BLOCK_FRAMES * 2];
    for _ in 0..(192_000 / BLOCK_FRAMES) {
        engine.process(&mut block, 2);
        left.extend(block.iter().step_by(2));
    }
    left
}

#[test]
fn a_warped_slot_loop_keeps_its_pitch_before_the_render() {
    let sine: Vec<f32> = (0..96_000)
        .map(|n| (std::f32::consts::TAU * 440.0 * n as f32 / SAMPLE_RATE).sin() * 0.5)
        .collect();
    for tempo in [120.0, 140.0, 100.0] {
        let left = play_warped_slot(sine.clone(), tempo);
        let part = &left[48_000..];
        let rising: Vec<usize> = (1..part.len())
            .filter(|&i| part[i - 1] < 0.0 && part[i] >= 0.0)
            .collect();
        let hz = (rising.len() - 1) as f64 * f64::from(SAMPLE_RATE)
            / (rising[rising.len() - 1] - rising[0]) as f64;
        assert!((hz - 440.0).abs() < 4.4, "{tempo} BPM: {hz} Hz");
    }
}

#[test]
fn a_scene_of_warped_slot_loops_plays_on_the_grid_at_each_tempo() {
    // 120 BPM: a beat is 24000 frames. 140 BPM: 6/7 of it, before the new
    // render. The real-time stretch moves a grain at most 571 frames from
    // the grid at this tempo ratio, and the error does not add up.
    for (tempo, beat, error) in [(120.0, 24_000.0, 2.0), (140.0, 24_000.0 * 6.0 / 7.0, 600.0)] {
        // The launch starts inside the first pulse: count from the second pulse.
        let pulses = &warped_scene_pulses(tempo)[1..];
        assert!(pulses.len() >= 4, "{tempo} BPM: {pulses:?}");
        for (n, pulse) in pulses.iter().enumerate() {
            let grid = pulses[0] as f64 + n as f64 * beat;
            assert!(
                (*pulse as f64 - grid).abs() <= error,
                "{tempo} BPM: {pulses:?}"
            );
        }
    }
}

/// Run `blocks` blocks. Give the status messages.
fn run_statuses(engine: &mut Engine, handle: &mut EngineHandle, blocks: usize) -> Vec<Status> {
    let mut block = vec![0.0; BLOCK_FRAMES * 2];
    let mut statuses = Vec::new();
    for _ in 0..blocks {
        engine.process(&mut block, 2);
        statuses.extend(std::iter::from_fn(|| handle.pop_status()));
    }
    statuses
}

#[test]
fn scene_launch_sets_tempo_and_signature_at_launch_tick() {
    let mut fast = sounder_model::SceneModel::new("fast");
    fast.tempo = Some(60.0);
    fast.signature = Some((3, 4));
    let project = scene_project(vec![sounder_model::SceneModel::new("one"), fast]);
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle.send(Command::Play).unwrap();
    run_statuses(&mut engine, &mut handle, 1);
    handle.send(Command::LaunchScene(1, 127)).unwrap();
    // One bar at 120 BPM is 96000 samples: 375 blocks of 256 frames.
    let before = run_statuses(&mut engine, &mut handle, 374);
    assert!(!before.iter().any(|s| matches!(s, Status::Transport(..))));
    let at = run_statuses(&mut engine, &mut handle, 1);
    let signature = TimeSignature::new(3, 4).unwrap();
    assert!(at.contains(&Status::Transport(60.0, signature)));
    assert_eq!(engine.transport.tempo(), 60.0);
    assert_eq!(engine.transport.signature(), signature);
    assert!(at.iter().any(|s| matches!(
        s,
        Status::Scene(SceneStatus {
            playing: Some(1),
            queued: None,
            order: None
        })
    )));
    // The tempo changed at the bar line (tick 3840) exactly: the block
    // after it moves 256 frames at 60 BPM, 0.02 ticks for each frame.
    let block = at
        .iter()
        .find_map(|s| match s {
            Status::Block(block) => Some(*block),
            _ => None,
        })
        .unwrap();
    assert_eq!(block.start_position, 3_840.0);
    assert!(
        (block.position - 3_845.12).abs() < 1e-6,
        "{}",
        block.position
    );
}

#[test]
fn scenes_keep_the_pending_tick_over_a_tempo_change() {
    let project = scene_project(vec![
        sounder_model::SceneModel::new("one"),
        sounder_model::SceneModel::new("two"),
    ]);
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle.send(Command::Play).unwrap();
    run_statuses(&mut engine, &mut handle, 1);
    handle.send(Command::LaunchScene(1, 127)).unwrap();
    run_statuses(&mut engine, &mut handle, 100);
    // A tempo drag while the launch waits for the bar line.
    for tempo in [130.0, 140.0, 150.0] {
        handle.send(Command::SetTempo(tempo)).unwrap();
        run_statuses(&mut engine, &mut handle, 10);
    }
    let statuses = run_statuses(&mut engine, &mut handle, 400);
    let since = statuses.iter().find_map(|s| match s {
        Status::Session(_, lane) if lane.playing == Some(1) => Some(lane.since),
        _ => None,
    });
    // The launch stays on the bar line.
    assert_eq!(since, Some(3_840.0));
}

#[test]
fn scene_follow_action_launches_next_scene() {
    use sounder_model::{FollowAction, FollowKind};

    let mut first = sounder_model::SceneModel::new("one");
    first.follow = Some(FollowAction {
        a: FollowKind::Next,
        time: 960.0,
        ..FollowAction::default()
    });
    let project = scene_project(vec![first, sounder_model::SceneModel::new("two")]);
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle.send(Command::LaunchScene(0, 127)).unwrap();
    // A quarter note at 120 BPM is 24000 samples: 93.75 blocks of 256 frames.
    let statuses = run_statuses(&mut engine, &mut handle, 100);
    let scenes: Vec<_> = statuses
        .iter()
        .filter_map(|s| match s {
            Status::Scene(scene) => scene.playing,
            _ => None,
        })
        .collect();
    assert_eq!(scenes, [0, 1]);
    let lanes: Vec<_> = statuses
        .iter()
        .filter_map(|s| match s {
            Status::Session(_, lane) => lane.playing.map(|p| (p, lane.since)),
            _ => None,
        })
        .collect();
    assert_eq!(lanes.last(), Some(&(1, 960.0)));
}

#[test]
fn transport_stop_clears_scene_follow_action() {
    use sounder_model::{FollowAction, FollowKind};

    let mut first = sounder_model::SceneModel::new("one");
    first.follow = Some(FollowAction {
        a: FollowKind::Next,
        time: 960.0,
        ..FollowAction::default()
    });
    let project = scene_project(vec![first, sounder_model::SceneModel::new("two")]);
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle.send(Command::LaunchScene(0, 127)).unwrap();
    run_statuses(&mut engine, &mut handle, 2);
    handle.send(Command::Stop).unwrap();
    handle.send(Command::Play).unwrap();
    let statuses = run_statuses(&mut engine, &mut handle, 120);
    assert!(!statuses.iter().any(|s| matches!(
        s,
        Status::Scene(SceneStatus {
            playing: Some(1),
            ..
        })
    )));
}
