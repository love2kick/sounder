//! The repeats of a slot clip in its line: where each pass starts when the line plays alone and
//! when the lines play in order, no click between them, and a change while the clip plays. The
//! comparison with the arrangement is in `line_order.rs`.

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::sync::Arc;

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TimeSignature;
use sounder_engine::{
    ClipParams, ClipSource, Command, Engine, EngineHandle, EngineSettings, RenderGraph, TrackId,
    compile,
};
use sounder_model::{
    AudioTimelineClip, ClipModel, ClipRepeat, ClipTempo, Project, SlotClip, SlotModel, Stretched,
};

/// Each block of these tests runs without an allocation (in debug builds).
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;
/// One beat at 120 BPM in frames.
const BEAT: usize = 24_000;

/// A clip of `beats` whose level goes from 0.9 to 0.2: each pass starts with a jump up.
fn falling(beats: f64, repeat: ClipRepeat) -> SlotModel {
    let frames = (beats * BEAT as f64).round() as usize;
    let samples = (0..frames).map(|n| 0.9 - 0.7 * n as f32 / frames as f32);
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(RATE, vec![samples.collect()]))),
        sample_rate: RATE,
        params: ClipParams::full(frames as u64, 0.0, RATE as f32),
    };
    let mut slot = SlotModel::new("s", None, SlotClip::Audio(AudioTimelineClip::new(clip)));
    slot.set_repeat(repeat);
    slot
}

/// A line of 4 bars that plays two times in the song, with `slot`.
fn line_with(slot: SlotModel) -> (Project, TrackId) {
    let mut project = Project::new();
    project.add_scene("Line");
    let line = project.scene_mut(0).unwrap();
    (line.bars, line.repeats) = (Some(4), 2);
    let track = project.add_track("A");
    project.set_slot(track, 0, Some(slot)).unwrap();
    (project, track)
}

fn graph(project: &Project) -> Box<RenderGraph> {
    let four = TimeSignature::default();
    let mut graph = compile(project, RATE);
    graph.set_tempo_timeline(&project.song().timeline(f64::from(RATE), 120.0, four));
    graph.set_line_times(project, 120.0, four);
    graph
}

struct Rig {
    engine: Engine,
    handle: EngineHandle,
    out: Vec<f32>,
}

impl Rig {
    fn new(project: &Project) -> Self {
        let settings = EngineSettings {
            metronome: false,
            ..EngineSettings::default()
        };
        let (mut engine, handle) = Engine::new(RATE as f32, &settings);
        engine.set_limiter_enabled(false);
        engine.set_graph(graph(project));
        let out = Vec::new();
        Self {
            engine,
            handle,
            out,
        }
    }

    /// Send a command and play `beats` beats.
    fn act(&mut self, command: Command, beats: f64) {
        self.handle.send(command).unwrap();
        let mut block = [0.0; 480];
        for _ in 0..(beats * BEAT as f64 / 240.0).round() as usize {
            assert_no_alloc(|| self.engine.process(&mut block, 2));
            self.out.extend(block.iter().step_by(2));
            while self.handle.pop_status().is_some() {}
        }
    }

    /// The beats where the level jumps up.
    fn starts(&self) -> Vec<f64> {
        let mut starts = Vec::new();
        let mut n = 0;
        while n + 200 < self.out.len() {
            if self.out[n + 200] - self.out[n] > 0.4 {
                let beat = (n + 200) as f64 / BEAT as f64;
                starts.push((beat * 10.0).round() / 10.0);
                n += 1_000;
            }
            n += 20;
        }
        starts
    }
}

/// Give the starts of a clip of `beats`: the line alone in 34 beats, and the lines in order.
fn starts(beats: f64, repeat: ClipRepeat) -> [Vec<f64>; 2] {
    let (project, _) = line_with(falling(beats, repeat));
    let play = |command, beats| {
        let mut rig = Rig::new(&project);
        rig.act(command, beats);
        rig.starts()
    };
    [
        play(Command::LaunchScene(0, 127), 34.0),
        play(Command::PlayLines(Some(0)), 32.0),
    ]
}

/// Give each multiple of `step` below `end`.
fn each(step: f64, end: f64) -> Vec<f64> {
    (0..)
        .map(|n| f64::from(n) * step)
        .take_while(|t| *t < end)
        .collect()
}

/// A clip that fills its line starts on the beats or the bars of the line in each of its passes,
/// also when the line plays alone.
#[test]
fn a_clip_that_fills_its_line_stays_on_the_grid() {
    for (beats, step) in [
        (0.3, 1.0),
        (1.3, 2.0),
        (4.0, 4.0),
        (5.3, 8.0),
        (8.05, 8.0),
        (16.0, 16.0),
    ] {
        let [alone, order] = starts(beats, ClipRepeat::Fill);
        assert_eq!(alone, each(step, 34.0), "{beats} beats, the line alone");
        assert_eq!(order, each(step, 32.0), "{beats} beats, in order");
    }
    // 3 beats in 16: the line end cuts the last pass.
    let [alone, order] = starts(3.0, ClipRepeat::Fill);
    let line = each(3.0, 16.0);
    let two: Vec<f64> = [0.0, 16.0]
        .iter()
        .flat_map(|l| line.iter().map(move |t| l + t))
        .collect();
    assert_eq!(order, two);
    assert_eq!(alone[..12], two);
}

#[test]
fn a_clip_plays_a_number_of_times_in_each_pass_of_the_line() {
    for (beats, times, starts_in_line) in [
        (1.3, 1, vec![0.0]),
        (1.3, 3, vec![0.0, 2.0, 4.0]),
        (4.0, 2, vec![0.0, 4.0]),
        (5.3, 9, vec![0.0, 8.0]),
    ] {
        let [alone, order] = starts(beats, ClipRepeat::Times(times));
        let line = |from: f64| starts_in_line.iter().map(move |t| from + t);
        let two: Vec<f64> = line(0.0).chain(line(16.0)).collect();
        assert_eq!(order, two, "{beats} beats ×{times}, in order");
        assert_eq!(alone[..two.len()], two, "{beats} beats ×{times}, alone");
        assert_eq!(alone[two.len()], 32.0, "the third pass of the line");
    }
}

/// The clips of older projects: one time after a launch, and a loop with its own length.
#[test]
fn a_clip_without_repeats_in_the_line_plays_as_before() {
    let [alone, order] = starts(1.3, ClipRepeat::Once);
    assert_eq!((alone, order), (vec![0.0], vec![0.0, 16.0]));
    let [alone, _] = starts(5.3, ClipRepeat::Loop);
    assert_eq!(alone, [0.0, 5.3, 10.6, 15.9, 21.2, 26.5, 31.8]);
}

/// The next pass, the cut of a pass that is too long and the line end make no click.
#[test]
fn the_passes_have_no_click_between_them() {
    for (beats, repeat) in [
        (1.3, ClipRepeat::Fill),
        (8.05, ClipRepeat::Fill),
        (5.3, ClipRepeat::Times(2)),
        (17.3, ClipRepeat::Fill),
    ] {
        let (project, _) = line_with(falling(beats, repeat));
        let mut rig = Rig::new(&project);
        rig.act(Command::LaunchScene(0, 127), 40.0);
        let steps = rig.out.windows(2).map(|w| (w[1] - w[0]).abs());
        let most = steps.fold(0.0, f32::max);
        assert!(most < 0.02, "{beats} beats {repeat:?}: a step of {most}");
    }
}

/// A change while the clip plays: the clip goes on, and only the later passes follow the change.
#[test]
fn a_change_while_the_clip_plays_acts_on_the_next_pass() {
    let changed = |beats: f64, from: ClipRepeat, to: ClipRepeat, at: f64| {
        let (mut project, track) = line_with(falling(beats, from));
        let mut rig = Rig::new(&project);
        rig.act(Command::LaunchScene(0, 127), at);
        project.slot_mut(track, 0).unwrap().set_repeat(to);
        rig.act(Command::SwapGraph(graph(&project)), 34.0 - at);
        let steps = rig.out.windows(2).map(|w| (w[1] - w[0]).abs());
        (rig.starts(), steps.fold(0.0, f32::max))
    };
    let (once, fill) = (ClipRepeat::Once, ClipRepeat::Fill);
    // A loop of 4 beats ends with its third pass, and a clip that plays one time goes on.
    assert_eq!(changed(4.0, fill, once, 9.0).0, each(4.0, 12.0));
    assert_eq!(changed(4.0, ClipRepeat::Loop, once, 9.0).0, each(4.0, 12.0));
    assert_eq!(changed(4.0, once, fill, 1.0).0, each(4.0, 34.0));
    let (starts, step) = changed(5.3, once, fill, 1.0);
    assert_eq!(starts, each(8.0, 34.0));
    assert!(step < 0.02, "no jump at the change: {step}");
    assert_eq!(changed(5.3, fill, once, 9.0).0, [0.0, 8.0]);
    assert_eq!(
        changed(4.0, fill, ClipRepeat::Times(2), 1.0).0,
        [0.0, 4.0, 16.0, 20.0, 32.0]
    );
}

/// The render of a warped clip comes while the clip plays: the passes stay at their places.
#[test]
fn a_new_render_keeps_the_passes() {
    let mut slot = falling(5.3, ClipRepeat::Fill);
    let SlotClip::Audio(audio) = &mut slot.clip else {
        panic!("an audio clip");
    };
    audio.warp = Some(120.0);
    let (mut project, track) = line_with(slot.clone());
    let mut rig = Rig::new(&project);
    rig.act(Command::LaunchScene(0, 127), 9.0);
    if let SlotClip::Audio(audio) = &mut slot.clip {
        let render = match falling(5.3, ClipRepeat::Fill).clip {
            SlotClip::Audio(audio) => audio.clip.source,
            SlotClip::Midi(_) => unreachable!(),
        };
        let tempo = ClipTempo::constant(120.0);
        audio.stretched = Some(Stretched {
            key: audio.render_key_for(&tempo),
            tempo,
            source: render,
        });
    }
    project.set_slot(track, 0, Some(slot)).unwrap();
    rig.act(Command::SwapGraph(graph(&project)), 25.0);
    assert_eq!(rig.starts(), each(8.0, 34.0));
    let steps = rig.out.windows(2).map(|w| (w[1] - w[0]).abs());
    assert!(steps.fold(0.0, f32::max) < 0.02);
}

/// A new graph while the clip plays, for example after an edit of another track, changes nothing.
#[test]
fn a_new_graph_does_not_change_the_samples() {
    for repeat in [ClipRepeat::Fill, ClipRepeat::Times(2)] {
        let (project, _) = line_with(falling(5.3, repeat));
        let mut plain = Rig::new(&project);
        plain.act(Command::LaunchScene(0, 127), 20.0);
        let mut swapped = Rig::new(&project);
        swapped.act(Command::LaunchScene(0, 127), 0.5);
        for _ in 0..39 {
            swapped.act(Command::SwapGraph(graph(&project)), 0.5);
        }
        assert!(plain.out == swapped.out, "{repeat:?}");
    }
}
