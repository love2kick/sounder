//! Offline render: the engine without an audio device, faster than real time.
//!
//! The render uses its own engine and its own render graph from the project.
//! It plays the arrangement from the range start, stops the transport at the
//! range end and then renders the tail: the release of notes and the end of
//! reverb and delay. The metronome and the test tone are off. Clip slots do
//! not play.
//!
//! A range inside the song sounds like this part of the song: the play starts
//! before the range (see [`PreRoll`]), and only the range goes to the output. A
//! sound that still plays at the end of the tail fades out (see [`TailEnd`]).
//!
//! The project must have all audio in memory: a streamed clip reads only the
//! chunks that the disk thread loaded, and an offline render does not wait
//! for the disk.

use sounder_core::time::{TempoMap, TempoTimeline};
use sounder_model::Project;

use crate::engine::{Command, Engine, EngineSettings, ToneParams};
use crate::graph::compile_with;
use crate::plugins::{NoPlugins, PluginProvider};
use crate::workers::WorkerPool;

mod pre_roll;
mod tail;

use pre_roll::PreRoll;
use tail::TailEnd;

/// The number of frames for each engine call.
const BLOCK_FRAMES: usize = 1024;

/// The number of output channels: stereo.
const CHANNELS: usize = 2;

/// The settings of an offline render.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderSettings {
    /// The sample rate in Hz. It must be the sample rate of the clips.
    pub sample_rate: u32,
    /// The range start in ticks.
    pub start: f64,
    /// The range end in ticks.
    pub end: f64,
    /// The length of the tail after the range end, in seconds.
    pub tail_seconds: f64,
    /// Tells if the output limiter is on. Turn it off for stems.
    pub limiter: bool,
    /// The number of worker threads for the tracks, without the calling
    /// thread. 0 renders on the calling thread only. The output is the same:
    /// the workers do not change the mix order.
    pub workers: usize,
}

impl RenderSettings {
    /// Give the number of frames of the range at the tempo `tempo` (BPM).
    fn range_frames(&self, tempo: f64) -> u64 {
        let map = TempoMap::new(f64::from(self.sample_rate), tempo);
        map.ticks_to_samples((self.end - self.start).max(0.0))
            .round() as u64
    }

    /// Give the number of frames of the range with the tempo map `timeline`.
    /// The sample rate of `timeline` must be the render sample rate.
    pub fn range_frames_in(&self, timeline: &TempoTimeline) -> u64 {
        if timeline.is_constant() {
            return self.range_frames(timeline.start().tempo);
        }
        let start = timeline.ticks_to_samples(self.start.max(0.0));
        let end = timeline.ticks_to_samples(self.end.max(self.start).max(0.0));
        (end - start).round() as u64
    }

    /// Give the number of frames of the tail.
    pub fn tail_frames(&self) -> u64 {
        (self.tail_seconds.max(0.0) * f64::from(self.sample_rate)).round() as u64
    }
}

/// Render the arrangement of `project` into stereo frames.
///
/// `settings` gives the tempo, the time signature and the launch grid; the
/// other transport values come from `render`. `sink` gets interleaved stereo
/// blocks. `progress` gets the part of the work that is done, from 0 to 1.
/// Gives the number of frames.
///
/// # Errors
///
/// Gives the first error of `sink`.
pub fn render<E>(
    project: &Project,
    settings: &EngineSettings,
    render: &RenderSettings,
    sink: impl FnMut(&[f32]) -> Result<(), E>,
    progress: impl FnMut(f32),
) -> Result<u64, E> {
    render_with(project, settings, render, &mut NoPlugins, sink, progress)
}

/// Render a project like [`render`], with plugins from `plugins`.
///
/// Use a provider with its own plugin instances: the instances of the live
/// engine stay in the live engine.
///
/// # Errors
///
/// Gives the first error of `sink`.
pub fn render_with<E>(
    project: &Project,
    settings: &EngineSettings,
    render: &RenderSettings,
    plugins: &mut dyn PluginProvider,
    mut sink: impl FnMut(&[f32]) -> Result<(), E>,
    mut progress: impl FnMut(f32),
) -> Result<u64, E> {
    let timeline = project.song().timeline(
        f64::from(render.sample_rate),
        settings.tempo,
        settings.time_signature,
    );
    let before = PreRoll::new(project, &timeline, render.start);
    let engine_settings = EngineSettings {
        tone: ToneParams {
            volume: 0.0,
            ..settings.tone
        },
        metronome: false,
        loop_enabled: false,
        position: before.position,
        playing: true,
        ..*settings
    };
    let (mut engine, mut handle) = Engine::new(render.sample_rate as f32, &engine_settings);
    engine.set_limiter_enabled(render.limiter);
    add_workers(&mut engine, render.workers);
    let mut graph = compile_with(project, render.sample_rate, plugins);
    graph.set_tempo_timeline(&timeline);
    graph.set_line_times(project, settings.tempo, settings.time_signature);
    engine.set_graph(graph);

    let range = render.range_frames_in(&timeline);
    // The frames count from the start of the play.
    let range_end = before.frames + range;
    let total = range_end + render.tail_frames();
    let mut end = TailEnd::new(render, range);
    let mut buffer = vec![0.0_f32; BLOCK_FRAMES * CHANNELS];
    let mut done = 0_u64;
    while done < total {
        if done == range_end {
            // The clips stop with a short fade. The tails of notes and effects go on.
            let _ = handle.send(Command::Stop);
        }
        // A block never crosses the range start and the range end: the output starts and the
        // stop comes on the exact frame.
        let limit = if done < before.frames {
            before.frames
        } else if done < range_end {
            range_end
        } else {
            total
        };
        let frames = (limit - done).min(BLOCK_FRAMES as u64) as usize;
        let block = &mut buffer[..frames * CHANNELS];
        engine.process_at(block, CHANNELS, 0);
        // Nobody reads the status here. Empty the queues so that they never get full.
        while handle.pop_status().is_some() {}
        while handle.pop_returned().is_some() {}
        if done >= before.frames {
            end.push(block, done - before.frames, &mut sink)?;
        }
        done += frames as u64;
        progress(done as f32 / total as f32);
    }
    end.finish(&mut sink)?;
    Ok(total - before.frames)
}

/// Give the engine `count` worker threads for the tracks.
fn add_workers(engine: &mut Engine, count: usize) {
    if count == 0 {
        return;
    }
    // Without the threads the render is slower, not wrong: go on with one thread.
    if let Ok(pool) = WorkerPool::parked(count) {
        engine.set_worker_pool(Some(std::sync::Arc::new(pool)));
        engine.keep_pool_on();
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;
    use std::sync::Arc;
    use std::time::Instant;

    use sounder_core::buffer::AudioBuffer;
    use sounder_model::{ChannelTarget, ClipModel, ClipParams, ClipSource, DeviceKind};

    use super::*;

    const RATE: u32 = 48_000;

    /// Make a clip of a sine on both sides, without fades, at bar `bar` (from 0).
    fn sine_clip(hz: f32, level: f32, seconds: f32, bar: f64) -> ClipModel {
        let frames = (seconds * RATE as f32) as usize;
        let sine: Vec<f32> = (0..frames)
            .map(|n| (std::f32::consts::TAU * hz * n as f32 / RATE as f32).sin() * level)
            .collect();
        ClipModel {
            source: ClipSource::Memory(Arc::new(AudioBuffer::new(RATE, vec![sine.clone(), sine]))),
            sample_rate: RATE,
            params: ClipParams {
                fade_in: 0,
                fade_out: 0,
                ..ClipParams::full(frames as u64, bar * 3_840.0, RATE as f32)
            },
        }
    }

    fn render_all(project: &Project, settings: &RenderSettings) -> Vec<f32> {
        let mut out = Vec::new();
        render(
            project,
            &EngineSettings::default(),
            settings,
            |block| {
                out.extend_from_slice(block);
                Ok::<(), Infallible>(())
            },
            |_| {},
        )
        .unwrap();
        out
    }

    fn settings(end: f64, tail_seconds: f64, limiter: bool) -> RenderSettings {
        RenderSettings {
            sample_rate: RATE,
            start: 0.0,
            end,
            tail_seconds,
            limiter,
            workers: 0,
        }
    }

    #[test]
    fn render_has_range_and_tail_length() {
        let project = Project::new();
        // 1 bar at 120 BPM is 2 seconds.
        let out = render_all(&project, &settings(3_840.0, 0.5, true));
        assert_eq!(out.len(), (2.5 * RATE as f64) as usize * CHANNELS);
    }

    #[test]
    fn render_plays_clip_at_its_position() {
        let mut project = Project::new();
        project.add_audio_track("a", None, sine_clip(440.0, 0.5, 1.0, 1.0));
        let out = render_all(&project, &settings(7_680.0, 0.0, true));
        let left = |frame: usize| out[frame * CHANNELS];
        // The clip starts at bar 2: 2 seconds. Before it, silence.
        assert!(
            out[..2 * RATE as usize * CHANNELS]
                .iter()
                .all(|&s| s == 0.0)
        );
        let peak = (2 * RATE as usize..3 * RATE as usize)
            .map(left)
            .fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!((peak - 0.5).abs() < 0.01, "peak {peak}");
    }

    #[test]
    fn stems_add_up_to_mix_without_limiting() {
        let mut project = Project::new();
        let fx = project.add_return("FX");
        project.add_device(ChannelTarget::Return(fx), DeviceKind::Reverb, Vec::new());
        let a = project.add_audio_track("a", None, sine_clip(220.0, 0.2, 1.5, 0.0));
        let b = project.add_audio_track("b", None, sine_clip(330.0, 0.2, 1.5, 0.0));
        project.set_send(a, fx, 0.5, false);
        project.set_send(b, fx, 0.3, true);
        project.channel_mut(ChannelTarget::Track(b)).unwrap().pan = 0.6;

        let range = settings(3_840.0, 1.0, false);
        let mix = render_all(&project, &range);
        let mut sum = vec![0.0_f32; mix.len()];
        for keep in [a, b] {
            let mut stem = project.clone();
            for track in [a, b].into_iter().filter(|t| *t != keep) {
                stem.remove_track(track);
            }
            for (total, sample) in sum.iter_mut().zip(render_all(&stem, &range)) {
                *total += sample;
            }
        }
        let max_error = mix
            .iter()
            .zip(&sum)
            .map(|(m, s)| (m - s).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_error < 1e-5, "max error {max_error}");
        // The reverb tail is in the render: the last second is not silent.
        assert!(
            mix[2 * RATE as usize * CHANNELS..]
                .iter()
                .any(|s| s.abs() > 1e-4)
        );
    }

    #[test]
    fn workers_give_the_same_bytes() {
        let mut project = Project::new();
        let fx = project.add_return("FX");
        project.add_device(ChannelTarget::Return(fx), DeviceKind::Reverb, Vec::new());
        for (index, hz) in [110.0, 220.0, 330.0, 440.0, 550.0].into_iter().enumerate() {
            let track = project.add_audio_track("t", None, sine_clip(hz, 0.2, 1.0, 0.0));
            project.set_send(track, fx, 0.1 * index as f32, false);
        }
        let one = render_all(&project, &settings(3_840.0, 0.5, true));
        let pooled = render_all(
            &project,
            &RenderSettings {
                workers: 3,
                ..settings(3_840.0, 0.5, true)
            },
        );
        let bits = |out: &[f32]| out.iter().map(|s| s.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(&one), bits(&pooled));
    }

    #[test]
    fn tempo_map_moves_clips_and_length() {
        // 2 bars at 120 BPM (4 s), then 60 BPM: bar 3 starts at 4 s, bar 4 at 8 s.
        let mut project = Project::new();
        project.add_audio_track("a", None, sine_clip(440.0, 0.5, 0.5, 3.0));
        project.song_mut().tempo.push(sounder_model::TempoPoint {
            tick: 7_680.0,
            tempo: 60.0,
            ramp: false,
        });
        let range = settings(4.0 * 3_840.0, 0.0, true);
        let out = render_all(&project, &range);
        assert_eq!(out.len(), 12 * RATE as usize * CHANNELS);
        let first = out.iter().position(|s| s.abs() > 1e-3).unwrap() / CHANNELS;
        assert!(
            (8 * RATE as usize..8 * RATE as usize + 2).contains(&first),
            "first sound at {first}"
        );
    }

    #[test]
    fn master_automation_changes_the_volume() {
        let mut project = Project::new();
        project.add_audio_track("a", None, sine_clip(440.0, 0.5, 2.0, 0.0));
        let mut lane = sounder_model::AutomationLane::new(sounder_model::AutomationTarget::Volume);
        lane.envelope = sounder_model::Envelope::new(vec![
            sounder_model::AutomationPoint::new(0.0, 1.0),
            sounder_model::AutomationPoint::new(1_920.0, 1.0),
            sounder_model::AutomationPoint::new(1_921.0, 0.25),
        ]);
        project
            .lanes_mut(sounder_model::AutomationOwner::Master)
            .unwrap()
            .push(lane);
        let out = render_all(&project, &settings(3_840.0, 0.0, false));
        let peak = |from: f32, to: f32| {
            out[(from * RATE as f32) as usize * CHANNELS..(to * RATE as f32) as usize * CHANNELS]
                .iter()
                .fold(0.0_f32, |m, s| m.max(s.abs()))
        };
        let (before, after) = (peak(0.2, 0.9), peak(1.2, 1.9));
        assert!((after / before - 0.25).abs() < 0.01, "{before} {after}");
    }

    #[test]
    fn render_is_faster_than_real_time() {
        let mut project = Project::new();
        for hz in [110.0, 220.0, 330.0, 440.0] {
            project.add_audio_track("t", None, sine_clip(hz, 0.1, 4.0, 0.0));
        }
        let start = Instant::now();
        // 2 bars at 120 BPM: 4 seconds of audio.
        let out = render_all(&project, &settings(7_680.0, 0.0, true));
        let elapsed = start.elapsed().as_secs_f64();
        let seconds = out.len() as f64 / CHANNELS as f64 / f64::from(RATE);
        assert!(elapsed < seconds, "{elapsed} s for {seconds} s of audio");
    }
}
