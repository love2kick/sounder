//! The Session view plays only the grid (phase 139): one source for all
//! tracks, its change at the launch tick, and what each event does to it.
//!
//! The song of the tests has clips, automation, a tempo change and a loop on
//! the timeline, and one line in the grid.

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::sync::Arc;

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TimeSignature;
use sounder_dsp::effects::compressor;
use sounder_dsp::param::defaults;
use sounder_engine::{
    BlockStatus, ChannelTarget, ClipParams, ClipSource, Command, DeviceKind, Engine, EngineHandle,
    EngineSettings, FinishedRecording, InstrumentKind, LaneStatus, LaunchMode, LoopRange,
    Quantization, Queued, SceneStatus, Source, Status, TrackId, WorkerPool, compile, device_params,
};
use sounder_model::{
    AutomationLane, AutomationOwner, AutomationPoint, AutomationTarget, ClipLaunch, ClipModel,
    Envelope, FollowAction, FollowKind, InstrumentModel, MidiArrangementClip, MidiClip, Note,
    Project, RecordedEvent, SlotClip, SlotModel, TimelineContent,
};

/// Each block of these tests runs without an allocation (in debug builds).
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;
/// One bar of 4/4 at 120 BPM in frames and in ticks.
const BAR: usize = 96_000;
const TICKS: f64 = 3_840.0;
/// The block of the tests: a bar has 375 of them.
const BLOCK: usize = 256;
const BLOCKS: usize = BAR / BLOCK;

/// Give a clip with a sine of `hz` in whole periods, so that its loop has no step.
fn sine(hz: f32, level: f32, frames: usize, looped: bool) -> ClipModel {
    let samples: Vec<f32> = (0..frames)
        .map(|n| (std::f32::consts::TAU * hz * n as f32 / RATE as f32).sin() * level)
        .collect();
    ClipModel {
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(
            RATE,
            vec![samples.clone(), samples],
        ))),
        sample_rate: RATE,
        params: ClipParams {
            looped,
            loop_length: if looped { TICKS * 16.0 } else { 0.0 },
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(frames as u64, 0.0, RATE as f32)
        },
    }
}

fn slot(clip: SlotClip) -> SlotModel {
    SlotModel {
        line: None,
        color: None,
        name: "slot".into(),
        file: None,
        clip,
        mode: LaunchMode::Trigger,
        envelopes: Vec::new(),
        launch: ClipLaunch::default(),
    }
}

fn audio_slot(hz: f32, frames: usize, looped: bool) -> SlotModel {
    slot(SlotClip::Audio(sine(hz, 0.2, frames, looped).into()))
}

fn notes(pitch: u8) -> Vec<Note> {
    (0..4)
        .map(|n| Note::new(f64::from(n) * 960.0, 480.0, pitch, 100))
        .collect()
}

fn lane(target: AutomationTarget, points: &[(f64, f32)]) -> AutomationLane {
    let points = points.iter().map(|&(t, v)| AutomationPoint::new(t, v));
    AutomationLane {
        target,
        envelope: Envelope::new(points.collect()),
        overridden: false,
    }
}

/// The tracks of the song.
#[derive(Clone, Copy)]
struct Song {
    /// An audio track in a group: clips in the lines 1 and 2.
    a: TrackId,
    /// A synth track: a clip in line 1.
    m: TrackId,
    /// An audio track with an empty cell in each line.
    b: TrackId,
}

/// Make the song. Without `arrangement`, the timeline has no clip.
/// `lookahead` (frames) gives track A and the master a latency.
fn song(arrangement: bool, lookahead: usize) -> (Project, Song) {
    let mut project = Project::new();
    for name in ["Intro", "Verse", "Empty"] {
        project.add_scene(name);
    }
    let a = project.add_track("A");
    let b = project.add_track("B");
    let synth = InstrumentModel {
        kind: InstrumentKind::Synth,
        params: defaults(&sounder_dsp::synth::PARAMS),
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
    };
    let m = project.add_midi_track("M", Some(synth));
    project.add_group("Group", 0, &[a]);
    if arrangement {
        for (track, hz) in [(a, 1_000.0), (b, 1_500.0)] {
            let clip = TimelineContent::Audio(sine(hz, 0.3, BAR / 2, true).into());
            project.add_clip(track, "song", None, clip).unwrap();
        }
        let clip = MidiArrangementClip {
            clip: Arc::new(MidiClip::new(notes(72), TICKS, true)),
            start: 0.0,
            length: TICKS * 16.0,
            offset: 0.0,
        };
        let content = TimelineContent::Midi(clip);
        project.add_clip(m, "song", None, content).unwrap();
    }
    if lookahead > 0 {
        for target in [ChannelTarget::Track(a), ChannelTarget::Master] {
            let mut params = defaults(&compressor::PARAMS);
            params[compressor::THRESHOLD] = 0.0;
            params[compressor::LOOKAHEAD] = lookahead as f32 / RATE as f32;
            project
                .add_device(target, DeviceKind::Compressor, params)
                .unwrap();
        }
    }
    project.set_slot(a, 0, Some(audio_slot(500.0, BAR, true)));
    project.set_slot(a, 1, Some(audio_slot(250.0, BAR, true)));
    let clip = MidiClip::new(notes(60), TICKS, true);
    project.set_slot(m, 0, Some(slot(SlotClip::Midi(Arc::new(clip)))));
    (project, Song { a, m, b })
}

fn mute(project: &mut Project, track: TrackId) {
    let target = ChannelTarget::Track(track);
    project.channel_mut(target).unwrap().mute = true;
}

/// An engine with the messages that it sent.
struct Rig {
    engine: Engine,
    handle: EngineHandle,
    block: Option<BlockStatus>,
    lanes: std::collections::HashMap<TrackId, LaneStatus>,
    finished: Vec<(TrackId, FinishedRecording)>,
    recorded: Vec<RecordedEvent>,
    scene: SceneStatus,
    tempo: Option<(f64, TimeSignature)>,
    out: Vec<f32>,
}

impl Rig {
    fn new(project: &Project, settings: &EngineSettings) -> Self {
        let settings = EngineSettings {
            metronome: false,
            ..*settings
        };
        let (mut engine, handle) = Engine::new(RATE as f32, &settings);
        engine.set_limiter_enabled(false);
        let mut graph = compile(project, RATE);
        graph.set_tempo_timeline(&project.song().timeline(
            f64::from(RATE),
            settings.tempo,
            settings.time_signature,
        ));
        engine.set_graph(graph);
        Self {
            engine,
            handle,
            block: None,
            lanes: std::collections::HashMap::new(),
            finished: Vec::new(),
            recorded: Vec::new(),
            scene: SceneStatus::default(),
            tempo: None,
            out: Vec::new(),
        }
    }

    fn of(project: &Project) -> Self {
        Self::new(project, &EngineSettings::default())
    }

    fn send(&mut self, command: Command) {
        self.handle.send(command).unwrap();
    }

    /// Run blocks. Give the left samples.
    fn run(&mut self, blocks: usize) -> Vec<f32> {
        self.out.clear();
        let mut block = [0.0; BLOCK * 2];
        for _ in 0..blocks {
            assert_no_alloc(|| self.engine.process(&mut block, 2));
            self.out.extend(block.iter().step_by(2));
            while let Some(status) = self.handle.pop_status() {
                match status {
                    Status::Block(block) => self.block = Some(block),
                    Status::Session(track, lane) => {
                        self.lanes.insert(track, lane);
                    }
                    Status::RecordingFinished(track, f) => self.finished.push((track, f)),
                    Status::Recorded(_, event) => self.recorded.push(event),
                    Status::Scene(scene) => self.scene = scene,
                    Status::Transport(tempo, signature) => self.tempo = Some((tempo, signature)),
                    _ => {}
                }
            }
        }
        self.out.clone()
    }

    fn act(&mut self, command: Command, blocks: usize) -> Vec<f32> {
        self.send(command);
        self.run(blocks)
    }

    fn source(&self) -> Source {
        self.block.unwrap().source
    }

    fn playing(&self) -> bool {
        self.block.unwrap().playing
    }

    fn position(&self) -> f64 {
        self.block.unwrap().position
    }

    fn song_position(&self) -> f64 {
        self.block.unwrap().song_position
    }
}

/// Give the level of a sine of `hz` in `samples` (a Goertzel sum).
fn level(samples: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, &sample) in samples.iter().enumerate() {
        let phase = std::f64::consts::TAU * hz * n as f64 / f64::from(RATE);
        re += f64::from(sample) * phase.cos();
        im += f64::from(sample) * phase.sin();
    }
    2.0 * (re * re + im * im).sqrt() / samples.len() as f64
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, s| peak.max(s.abs()))
}

/// Run the same script on the song and on the song without its timeline
/// clips. The samples must be the same.
fn same_without_arrangement(lookahead: usize, script: impl Fn(&mut Rig, Song) -> Vec<f32>) {
    let (with, tracks) = song(true, lookahead);
    let (without, _) = song(false, lookahead);
    let a = script(&mut Rig::of(&with), tracks);
    let b = script(&mut Rig::of(&without), tracks);
    assert!(peak(&b) > 0.01, "the script makes sound");
    let first = a.iter().zip(&b).position(|(a, b)| a != b);
    assert_eq!(first, None, "a different sample, latency {lookahead}");
}

/// S-8, S-1, S-2: a launch from stop gives the samples of a project without
/// an arrangement: one clip, a line with an empty cell, a stop, a jump, a
/// slot recording.
#[test]
fn a_launch_sounds_as_without_an_arrangement() {
    for lookahead in [0, 480] {
        same_without_arrangement(lookahead, |rig, song| {
            rig.act(Command::PressSlot(song.a, 0), BLOCKS * 2)
        });
        same_without_arrangement(lookahead, |rig, _| {
            rig.act(Command::LaunchScene(0, 127), BLOCKS * 3)
        });
        same_without_arrangement(lookahead, |rig, song| {
            let mut out = rig.act(Command::LaunchScene(0, 127), BLOCKS + 40);
            out.extend(rig.act(Command::StopClips(Some(song.a)), BLOCKS));
            out.extend(rig.act(Command::Locate(TICKS * 7.3), BLOCKS));
            out.extend(rig.act(Command::LaunchScene(1, 127), BLOCKS * 2));
            out.extend(rig.act(Command::Stop, BLOCKS));
            out.extend(rig.act(Command::PressSlot(song.m, 0), BLOCKS));
            out
        });
        same_without_arrangement(lookahead, |rig, song| {
            let mut out = rig.act(Command::PressSlot(song.a, 0), 10);
            out.extend(rig.act(Command::RecordSlot(song.m, 1), BLOCKS * 2));
            out
        });
    }
}

/// S-1: the change of the source is on the launch tick for all tracks, also
/// for a clip with its own launch grid, with latency, with worker threads and
/// with a group. The arrangement fades out in 4 ms, without a step.
#[test]
fn all_tracks_leave_the_arrangement_at_the_launch_tick() {
    for (lookahead, workers, beat) in [
        (0, false, false),
        (480, false, false),
        (480, true, true),
        (0, false, true),
    ] {
        let (mut project, song) = song(true, lookahead);
        // B plays 1500 Hz on the timeline only: its end shows the change.
        mute(&mut project, song.a);
        mute(&mut project, song.m);
        if beat {
            let slot = project.slot_mut(song.a, 0).unwrap();
            slot.launch.quantization = Some(Quantization::Quarter);
        }
        let mut rig = Rig::of(&project);
        if workers {
            let pool = WorkerPool::new(2).unwrap();
            rig.engine.set_worker_pool(Some(Arc::new(pool)));
        }
        rig.act(Command::Play, 40);
        rig.send(Command::PressSlot(song.a, 0));
        let mut out = rig.run(10);
        assert_eq!(rig.source(), Source::Arrangement, "the launch waits");
        assert!(rig.lanes[&song.b].arrangement);
        out.extend(rig.run(BLOCKS));
        let from = 40 * BLOCK;
        let end = if beat { BAR / 4 } else { BAR } - from;
        let last = out.iter().rposition(|s| s.abs() > 1e-6).unwrap() + 1;
        // The fade is 192 frames.
        assert!(
            (end..end + 194).contains(&last),
            "the arrangement ends at {last}, the launch is at {end}"
        );
        assert!((level(&out[..end - 100], 1_500.0) - 0.3).abs() < 0.03);
        let step = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(step < 0.07, "a click of {step}");
        assert_eq!(rig.source(), Source::Grid);
        assert!(rig.lanes.values().all(|lane| !lane.arrangement));
    }
}

/// F9: a cancelled launch cancels the change of the source: a second press
/// on a clip in toggle mode, a cancelled recording, and a stop in the count-in.
#[test]
fn a_cancelled_launch_leaves_the_arrangement() {
    let (mut project, song) = song(true, 0);
    project.slot_mut(song.a, 0).unwrap().mode = LaunchMode::Toggle;
    let mut rig = Rig::of(&project);
    rig.act(Command::Play, 40);
    rig.act(Command::PressSlot(song.a, 0), 10);
    assert_eq!(rig.lanes[&song.a].queued, Some(Queued::Launch(0)));
    rig.act(Command::PressSlot(song.a, 0), 10);
    rig.act(Command::RecordSlot(song.m, 1), 10);
    rig.act(Command::CancelRecord(song.m), BLOCKS * 2);
    assert_eq!(rig.source(), Source::Arrangement);
    assert!(rig.playing());

    // The count-in of a slot recording: a stop, or a cancel, plays nothing.
    for cancel in [Command::Stop, Command::CancelRecord(song.m)] {
        let mut rig = Rig::of(&project);
        rig.send(Command::CountIn(1));
        rig.act(Command::RecordSlot(song.m, 1), 40);
        assert!(rig.block.unwrap().count_in > 0);
        rig.act(cancel, BLOCKS * 2);
        assert!(!rig.playing());
        assert_eq!(rig.block.unwrap().count_in, 0);
        assert_eq!(rig.source(), Source::Arrangement);
        assert_eq!(rig.position(), 0.0);
    }
}

/// A slot recording after a count-in starts in the grid: no sample of the
/// arrangement plays.
#[test]
fn a_recording_after_a_count_in_plays_no_arrangement() {
    let (project, song) = song(true, 480);
    let mut rig = Rig::of(&project);
    rig.send(Command::CountIn(1));
    let out = rig.act(Command::RecordSlot(song.m, 1), BLOCKS * 2);
    assert!(rig.playing());
    assert_eq!(rig.lanes[&song.m].recording, Some(1));
    assert_eq!(rig.source(), Source::Grid);
    assert!(level(&out[BAR..], 1_500.0) < 1e-4);
    assert_eq!(peak(&out[BAR + 4_800..]), 0.0);
}

/// S-2: "Stop all clips" and ■ of a track silence the arrangement too, and do
/// not give the track back to it.
#[test]
fn a_stop_silences_the_arrangement() {
    let (project, song) = song(true, 0);
    let mut rig = Rig::of(&project);
    rig.act(Command::Play, 40);
    rig.act(Command::StopClips(Some(song.b)), BLOCKS);
    let out = rig.run(BLOCKS);
    assert!(level(&out, 1_500.0) < 1e-3, "B is silent");
    assert!(level(&out, 1_000.0) > 0.2, "the other tracks play");
    assert_eq!(rig.source(), Source::Arrangement);
    assert!(!rig.lanes[&song.b].arrangement);

    rig.act(Command::StopClips(None), BLOCKS * 2);
    assert_eq!(rig.source(), Source::Grid);
    assert!(!rig.playing(), "nothing plays: the transport stops");
    // A play gives all tracks back (F1), without a silent track.
    let out = rig.act(Command::Play, BLOCKS);
    assert_eq!(rig.source(), Source::Arrangement);
    assert!(level(&out, 1_500.0) > 0.2);
    assert!(rig.lanes.values().all(|lane| lane.arrangement));
}

/// A line launch stops the tracks with an empty cell at the same tick.
#[test]
fn a_line_stops_the_tracks_with_an_empty_cell() {
    let (project, song) = song(true, 480);
    let mut rig = Rig::of(&project);
    rig.act(Command::LaunchScene(0, 127), BLOCKS);
    assert_eq!(rig.lanes[&song.m].playing, Some(0));
    rig.act(Command::LaunchScene(1, 127), BLOCKS * 2);
    assert_eq!(rig.lanes[&song.a].playing, Some(1));
    assert_eq!(rig.lanes[&song.m].playing, None);
    assert_eq!(rig.scene.playing, Some(1));
}

/// A stop of one track after a line launch cancels only this track, also when
/// the line starts.
#[test]
fn a_stop_after_a_queued_line_keeps_the_track_silent() {
    let (project, song) = song(true, 0);
    let mut rig = Rig::of(&project);
    rig.act(Command::Play, 40);
    rig.act(Command::LaunchScene(0, 127), 40);
    rig.act(Command::StopClips(Some(song.m)), BLOCKS * 2);
    assert_eq!(rig.lanes[&song.a].playing, Some(0));
    assert_eq!(rig.lanes[&song.m].playing, None);
}

/// A line with latency starts each MIDI clip one time: the notes of the
/// first beat play once.
#[test]
fn a_queued_line_launches_each_clip_once_with_latency() {
    let (mut project, song) = song(false, 960);
    mute(&mut project, song.a);
    let mut queued = Rig::of(&project);
    queued.act(Command::Play, 40);
    queued.act(Command::LaunchScene(0, 127), BLOCKS - 40);
    let line = queued.run(BLOCKS);
    let mut pressed = Rig::of(&project);
    pressed.act(Command::Play, 40);
    pressed.act(Command::PressSlot(song.m, 0), BLOCKS - 40);
    let clip = pressed.run(BLOCKS);
    assert!(peak(&clip) > 0.01);
    assert!(line == clip, "the line and the clip give the same samples");
}

/// F4: the grid does not read the lanes of the tracks, the returns and the
/// master and not the tempo map. Each pass of the loop is the same. The way back gives
/// the tempo of the song back.
#[test]
fn each_pass_of_a_loop_is_the_same_in_a_song_with_automation_and_tempo_changes() {
    let (mut project, song) = song(true, 0);
    let filter = project
        .add_device(
            ChannelTarget::Master,
            DeviceKind::Filter,
            defaults(device_params(DeviceKind::Filter)),
        )
        .unwrap();
    let ret = project.add_return("FX");
    project.set_send(song.a, ret, 0.5, false);
    let sweep = [(0.0, 0.1), (TICKS * 8.0, 0.9)];
    project.track_mut(song.a).unwrap().automation = vec![
        lane(AutomationTarget::Volume, &sweep),
        lane(AutomationTarget::Send(ret), &sweep),
    ];
    let lanes = project.lanes_mut(AutomationOwner::Return(ret)).unwrap();
    lanes.push(lane(AutomationTarget::Volume, &sweep));
    let master = project.lanes_mut(AutomationOwner::Master).unwrap();
    master.push(lane(
        AutomationTarget::Device(filter, 0),
        &[(0.0, 200.0), (TICKS * 8.0, 8_000.0)],
    ));
    master.push(lane(AutomationTarget::Volume, &sweep));
    master.push(lane(
        AutomationTarget::Crossfader,
        &[(0.0, -1.0), (TICKS * 8.0, 1.0)],
    ));
    project.song_mut().tempo = [(TICKS, 90.0), (TICKS * 2.0, 180.0)]
        .map(|(tick, tempo)| sounder_model::TempoPoint {
            tick,
            tempo,
            ramp: false,
        })
        .to_vec();
    project.set_slot(song.m, 0, None);

    let mut rig = Rig::of(&project);
    let first = rig.act(Command::PressSlot(song.a, 0), BLOCKS);
    let passes: Vec<Vec<f32>> = (0..4).map(|_| rig.run(BLOCKS)).collect();
    assert!(peak(&passes[0]) > 0.05);
    for pass in &passes[1..] {
        let error = (pass.iter().zip(&passes[0]))
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(error < 1e-5, "a pass differs by {error}");
    }
    let late = BAR / 2..;
    let first = level(&first[late.clone()], 500.0);
    assert!((first - level(&passes[0][late], 500.0)).abs() < 1e-3);
    assert_eq!(rig.tempo.unwrap().0, 120.0, "the tempo at the launch");

    // Back to the arrangement: the tempo map works again.
    rig.send(Command::Locate(TICKS));
    rig.act(Command::BackToArrangement, 1);
    assert_eq!(rig.source(), Source::Arrangement);
    let before = rig.position();
    rig.run(10);
    let ticks_per_second = (rig.position() - before) * f64::from(RATE) / (10 * BLOCK) as f64;
    assert!((ticks_per_second - 90.0 * 16.0).abs() < 1.0, "90 BPM");

    // A launch in the part of 90 BPM keeps this tempo.
    rig.act(Command::PressSlot(song.a, 0), BLOCKS * 2);
    assert_eq!(rig.tempo.unwrap().0, 90.0);
}

/// F4: the tempo and the time signature of a line. The song keeps its values.
#[test]
fn a_line_sets_the_tempo_and_the_song_keeps_its_own() {
    let (mut project, song) = song(true, 0);
    let line = project.scene_mut(0).unwrap();
    line.tempo = Some(90.0);
    line.signature = Some((3, 4));
    let mut rig = Rig::of(&project);
    rig.act(Command::LaunchScene(0, 127), 100);
    let three = TimeSignature::new(3, 4).unwrap();
    assert_eq!(rig.tempo, Some((90.0, three)));
    // A stop keeps the tempo of the line, so the same cells play again as before.
    rig.act(Command::Stop, 10);
    let before = rig.position();
    rig.act(Command::PressSlot(song.a, 1), 100);
    let ticks = rig.position() - before;
    assert!((ticks - 100.0 * BLOCK as f64 * 90.0 * 16.0 / 48_000.0).abs() < 0.01);
    // A nudge changes only the grid.
    rig.act(Command::NudgeTempo(91.0), 1);
    rig.act(Command::BackToArrangement, 1);
    assert_eq!(rig.tempo, Some((120.0, TimeSignature::default())));
    // A tempo of the user is for the song too.
    rig.act(Command::LaunchScene(0, 127), BLOCKS * 2);
    rig.act(Command::SetTempo(100.0), 1);
    rig.act(Command::BackToArrangement, 1);
    assert_eq!(rig.tempo, Some((100.0, TimeSignature::default())));
}

/// Clip envelopes work in the grid.
#[test]
fn clip_envelopes_play_in_the_grid() {
    let (mut project, song) = song(true, 0);
    project.slot_mut(song.a, 0).unwrap().envelopes = vec![lane(
        AutomationTarget::Volume,
        &[(0.0, 1.0), (TICKS / 2.0, 1.0), (TICKS / 2.0 + 1.0, 0.0)],
    )];
    let mut rig = Rig::of(&project);
    rig.act(Command::PressSlot(song.a, 0), BLOCKS);
    let out = rig.run(BLOCKS);
    assert!(level(&out[4_800..BAR / 2], 500.0) > 0.1);
    assert!(peak(&out[BAR / 2 + 4_800..]) < 1e-3);
}

/// F5: a launch from stop keeps the song position, and the stop goes back to
/// it. The loop of the timeline and a jump do not change the clips.
#[test]
fn the_song_position_waits_while_the_grid_plays() {
    let (project, song) = song(true, 0);
    let settings = EngineSettings {
        // A loop that is not on the grid of the clips.
        loop_range: LoopRange::new(0.0, TICKS * 2.7).unwrap(),
        loop_enabled: true,
        ..EngineSettings::default()
    };
    let mut rig = Rig::new(&project, &settings);
    rig.act(Command::Locate(TICKS * 2.0), 1);
    let first = rig.act(Command::PressSlot(song.a, 0), BLOCKS);
    for _ in 0..3 {
        assert!(rig.run(BLOCKS) == first, "the loop bar changes nothing");
    }
    assert_eq!(rig.song_position(), TICKS * 2.0);
    assert!((rig.position() - TICKS * 6.0).abs() < 1.0);
    // The change of the loop and a click on the ruler change no sample.
    rig.send(Command::SetLoopRange(LoopRange::new(0.0, 960.0).unwrap()));
    rig.send(Command::SetLoopEnabled(true));
    rig.send(Command::Scrub(TICKS));
    assert!(rig.act(Command::Locate(TICKS * 5.0), BLOCKS) == first);
    assert_eq!(rig.song_position(), TICKS * 5.0);
    rig.act(Command::Stop, 1);
    assert!(!rig.playing());
    assert_eq!(rig.position(), TICKS * 5.0);
    // The second stop goes to the start, as before.
    rig.act(Command::Stop, 1);
    assert_eq!(rig.position(), 0.0);

    // A launch while the arrangement plays: the song waits at the launch tick.
    rig.send(Command::SetLoopEnabled(false));
    rig.act(Command::Play, 40);
    rig.act(Command::PressSlot(song.a, 0), BLOCKS * 2);
    assert_eq!(rig.song_position(), TICKS);
    rig.act(Command::BackToArrangement, 0);
    rig.run(1);
    assert!((rig.position() - TICKS - BLOCK as f64 / 25.0).abs() < 0.1);
}

/// F6: the transport stops by itself after the last clip. The tail goes on,
/// and the next click starts at once.
#[test]
fn the_transport_stops_after_the_last_clip() {
    let (mut project, song) = song(true, 0);
    project.set_slot(song.a, 0, Some(audio_slot(500.0, BAR / 2, false)));
    let ret = project.add_return("Reverb");
    let reverb = defaults(device_params(DeviceKind::Reverb));
    project.add_device(ChannelTarget::Return(ret), DeviceKind::Reverb, reverb);
    project.set_send(song.a, ret, 1.0, false);
    let mut rig = Rig::of(&project);
    rig.act(Command::PressSlot(song.a, 0), BLOCKS / 2 - 2);
    assert!(rig.playing());
    let tail = rig.run(20);
    assert!(!rig.playing());
    assert_eq!(rig.position(), 0.0);
    assert!(peak(&tail[10 * BLOCK..]) > 1e-4, "the reverb rings");
    let out = rig.act(Command::PressSlot(song.a, 0), 4);
    assert!(rig.playing());
    assert!(peak(&out[..200]) > 0.05, "the click starts at once");

    // The user plays the arrangement: nothing stops it.
    rig.act(Command::Play, BLOCKS * 2);
    assert!(rig.playing());
    // A new clip after the end of a recording: the transport waits for it.
    rig.act(Command::Stop, 1);
    rig.act(Command::RecordSlot(song.m, 1), BLOCKS + 10);
    rig.act(Command::PressSlot(song.m, 1), BLOCKS + 40);
    let (track, finished) = rig.finished[0];
    assert_eq!((track, finished.slot), (song.m, 1));
    assert!(rig.playing(), "the clip of the recording comes soon");
    rig.act(Command::RecordingTaken(song.m), 2);
    assert!(!rig.playing(), "no clip came of it");
}

/// F6: a follow action and an arrangement recording keep the transport on.
#[test]
fn a_follow_action_and_a_recording_keep_the_transport_on() {
    let (mut project, song) = song(true, 0);
    project.set_slot(song.a, 0, Some(audio_slot(500.0, BAR / 2, false)));
    let slot = project.slot_mut(song.a, 0).unwrap();
    slot.launch.follow = Some(FollowAction {
        a: FollowKind::Next,
        time: TICKS * 2.0,
        ..FollowAction::default()
    });
    let mut rig = Rig::of(&project);
    rig.act(Command::PressSlot(song.a, 0), BLOCKS + 10);
    assert!(rig.playing(), "the clip ended, its follow action waits");
    rig.run(BLOCKS + 10);
    assert!(rig.playing());
    assert_eq!(rig.lanes[&song.a].playing, Some(1));

    let slot = project.slot_mut(song.a, 0).unwrap();
    slot.launch.follow = None;
    let mut rig = Rig::of(&project);
    rig.act(Command::PressSlot(song.a, 0), 10);
    rig.act(Command::SetArrangementRecord(true), BLOCKS * 3);
    assert!(rig.playing(), "the recording runs");
    assert!(
        rig.song_position() > TICKS * 2.0,
        "the song position is the place of the recording"
    );
    rig.act(Command::SetArrangementRecord(false), 2);
    assert!(!rig.playing());
}

/// F7: during an arrangement recording a launch takes only its own track.
/// The end of the recording changes no sound.
#[test]
fn a_launch_during_a_recording_takes_only_its_track() {
    let (mut project, song) = song(true, 0);
    project.scene_mut(1).unwrap().tempo = Some(200.0);
    let mut rig = Rig::of(&project);
    rig.send(Command::SetArrangementRecord(true));
    rig.act(Command::Play, 40);
    rig.act(Command::PressSlot(song.a, 1), BLOCKS);
    let out = rig.run(BLOCKS);
    assert_eq!(rig.source(), Source::Arrangement);
    assert!(level(&out, 250.0) > 0.1, "the clip of A plays");
    assert!(level(&out, 1_000.0) < 1e-3, "its timeline clip does not");
    assert!(level(&out, 1_500.0) > 0.2, "B plays the timeline");
    // A line keeps the tempo of the song, because the recording writes none.
    rig.act(Command::LaunchScene(1, 127), BLOCKS * 2);
    assert_eq!(rig.tempo, None);
    rig.act(Command::SetArrangementRecord(false), 1);
    assert_eq!(rig.source(), Source::Arrangement);
    assert_eq!(rig.lanes[&song.a].playing, Some(1));
    // The next launch is for the grid again.
    rig.act(Command::PressSlot(song.a, 0), BLOCKS * 2);
    assert_eq!(rig.source(), Source::Grid);

    // A recording from stop plays the arrangement, also after a play of the grid.
    rig.act(Command::Stop, 1);
    rig.send(Command::SetArrangementRecord(true));
    let out = rig.act(Command::CountIn(0), BLOCKS);
    assert_eq!(rig.source(), Source::Arrangement);
    assert!(level(&out, 1_500.0) > 0.2);
}

/// F1: a graph swap keeps the source, and a new track follows it.
#[test]
fn a_graph_swap_keeps_the_source_and_a_new_track_follows_it() {
    let (mut project, song) = song(true, 0);
    let mut rig = Rig::of(&project);
    rig.act(Command::PressSlot(song.a, 0), BLOCKS);
    let new = project.add_track("New");
    let clip = TimelineContent::Audio(sine(2_000.0, 0.3, BAR / 2, true).into());
    project.add_clip(new, "song", None, clip).unwrap();
    let out = rig.act(Command::SwapGraph(compile(&project, RATE)), BLOCKS);
    assert!(level(&out, 2_000.0) < 1e-3);
    assert!(level(&out, 500.0) > 0.1);
    assert!(!rig.lanes[&new].arrangement);
    // A waiting launch of the arrangement survives a swap with its change.
    rig.act(Command::Play, 40);
    rig.act(Command::PressSlot(song.a, 0), 10);
    rig.act(Command::SwapGraph(compile(&project, RATE)), BLOCKS);
    assert_eq!(rig.source(), Source::Grid);
}

/// A press on an empty cell, an empty line and an empty start do not start
/// the transport. Prepared cells start at the same sample.
#[test]
fn only_cells_with_clips_start_the_transport() {
    let (project, song) = song(true, 0);
    let mut rig = Rig::of(&project);
    rig.send(Command::PressSlot(song.b, 0));
    rig.send(Command::LaunchScene(2, 127));
    rig.act(Command::StopClips(None), 1);
    rig.act(Command::StartGrid, 10);
    assert!(!rig.playing());
    rig.send(Command::PrepareSlot(song.b, 0));
    rig.send(Command::PrepareSlot(song.a, 1));
    rig.send(Command::PrepareSlot(song.m, 0));
    rig.act(Command::StartGrid, 10);
    assert!(rig.playing());
    let since = |track| (rig.lanes[&track].playing, rig.lanes[&track].since);
    assert_eq!(since(song.a), (Some(1), 0.0));
    assert_eq!(since(song.m), (Some(0), 0.0));
    // A stop while stopped leaves nothing for the next play.
    rig.act(Command::Stop, 1);
    rig.act(Command::StopClips(Some(song.b)), 1);
    let out = rig.act(Command::Play, BLOCKS);
    assert!(level(&out, 1_500.0) > 0.2);
}

/// A line that is launched in the count-in of a recording starts with the play.
#[test]
fn a_line_in_the_count_in_starts_with_the_play() {
    let (project, song) = song(true, 0);
    let mut rig = Rig::of(&project);
    rig.send(Command::SetArrangementRecord(true));
    rig.act(Command::CountIn(1), 40);
    rig.act(Command::LaunchScene(1, 127), 40);
    assert!(!rig.playing());
    rig.run(BLOCKS);
    assert!(rig.playing());
    assert_eq!(rig.lanes[&song.a].playing, Some(1));
    assert!(rig.lanes[&song.a].since < 0.1);
    assert_eq!(rig.scene.playing, Some(1));
}

/// A stop and a play in the same block give the arrangement, and a scrub of
/// the ruler from stop plays the arrangement.
#[test]
fn a_play_and_a_scrub_after_the_grid_play_the_arrangement() {
    let (project, song) = song(true, 0);
    let mut rig = Rig::of(&project);
    rig.act(Command::PressSlot(song.a, 0), 40);
    rig.send(Command::Stop);
    let out = rig.act(Command::Play, 40);
    assert!(level(&out[960..], 1_500.0) > 0.2);
    assert_eq!(rig.lanes[&song.a].playing, None);
    rig.act(Command::Stop, 1);
    rig.act(Command::PressSlot(song.a, 0), 40);
    rig.act(Command::Stop, 1);
    let out = rig.act(Command::Scrub(TICKS), 10);
    assert!(level(&out[960..], 1_500.0) > 0.2);
}

/// Give the start of the line after a count-in: the play starts one frame after
/// the last click, for all clips.
fn line_start(rig: &Rig, song: Song) -> f64 {
    let since = rig.lanes[&song.a].since;
    assert!((0.0..0.1).contains(&since), "{since}");
    since
}

/// Record the cell of the synth track in line 1 for `bars` bars of `bar` ticks.
fn record_line_of(song: Song, bars: f64, line_bars: f64, bar: f64) -> Command {
    Command::RecordLine {
        track: song.m,
        scene: 1,
        length: bars * bar,
        line: line_bars * bar,
        bar,
        count_in: 1,
    }
}

fn record_line(song: Song, bars: u32) -> Command {
    record_line_of(song, f64::from(bars), 1.0, TICKS)
}

/// Swap to the graph of the project with a clip of `bars` bars and one note
/// at its start in the cell of the synth track.
fn prepare(rig: &mut Rig, project: &mut Project, song: Song, bars: f64) {
    let clip = MidiClip::new(vec![Note::new(0.0, 960.0, 60, 100)], bars * TICKS, true);
    project.set_slot(song.m, 1, Some(slot(SlotClip::Midi(Arc::new(clip)))));
    rig.send(Command::SwapGraph(compile(project, RATE)));
}

/// C-3: a recording from stop counts in, starts with its line and ends by itself
/// at the exact tick. The clip plays from there with its first note, also with
/// latency and with worker threads.
#[test]
fn a_recording_with_a_length_ends_by_itself_and_loops_without_a_gap() {
    for (lookahead, workers) in [(0, false), (480, false), (480, true)] {
        let (mut project, song) = song(true, lookahead);
        let mut rig = Rig::of(&project);
        if workers {
            let pool = WorkerPool::new(2).unwrap();
            rig.engine.set_worker_pool(Some(Arc::new(pool)));
        }
        // The count-in: no sound of the grid, and an early note has a tick before the start.
        rig.act(record_line(song, 2), BLOCKS - 10);
        assert!(!rig.playing());
        rig.act(Command::PadNote(song.m, 60, 100), 1);
        let early = rig.recorded[0];
        assert!(
            early.slot && early.tick < 0.0 && early.tick > -110.0,
            "{early:?}"
        );
        let out = rig.run(BLOCKS);
        assert!(rig.playing());
        assert!(level(&out[BAR / 2..], 250.0) > 0.1, "the line plays");
        let lane = rig.lanes[&song.m];
        assert_eq!(lane.recording, Some(1));
        let start = line_start(&rig, song);
        let end = start + 2.0 * TICKS;
        assert_eq!(
            (lane.record_start, lane.record_length),
            (start, Some(2.0 * TICKS))
        );
        assert!(rig.recorded.iter().all(|e| e.slot));

        prepare(&mut rig, &mut project, song, 2.0);
        // Notes until the heard end belong to the take, not only until the lane end.
        rig.act(Command::PadNote(song.m, 60, 0), BLOCKS + 10 - 3);
        assert!(
            rig.finished.is_empty(),
            "the heard position is before the end"
        );
        rig.recorded.clear();
        rig.act(Command::PadNote(song.m, 62, 100), 1);
        rig.act(Command::PadNote(song.m, 62, 0), 1);
        assert_eq!(rig.recorded.len(), 2);
        assert!(rig.recorded.iter().all(|e| e.slot && e.tick < 2.0 * TICKS));
        rig.run(10);
        let done = FinishedRecording {
            slot: 1,
            start,
            end,
            length: 2.0 * TICKS,
        };
        assert_eq!(rig.finished, [(song.m, done)]);
        let lane = rig.lanes[&song.m];
        assert_eq!((lane.playing, lane.since), (Some(1), end));

        // The final clip: the command changes nothing, the loop goes on.
        rig.act(Command::PlaySlotFrom(song.m, 1, end), 4);
        assert_eq!(rig.lanes[&song.m].since, end);
        assert!(rig.lanes[&song.a].playing == Some(1));
    }
}

/// C-3: the first note of the loop sounds at the sample where the recording ends.
#[test]
fn the_loop_of_a_recording_starts_at_the_exact_sample() {
    let first = |out: &[f32]| out.iter().position(|s| s.abs() > 1e-6).unwrap();
    let mut attack = None;
    // The lane reads ahead by the latency, so the sound has its place with latency too.
    for lookahead in [0, 480] {
        let (mut project, song) = song(false, lookahead);
        project.set_slot(song.a, 1, None);
        let mut rig = Rig::of(&project);
        rig.act(record_line(song, 1), BLOCKS + 4);
        prepare(&mut rig, &mut project, song, 1.0);
        let out = rig.run(BLOCKS * 2);
        let attack = *attack.get_or_insert_with(|| {
            // The clip from stop, without latency.
            first(&Rig::of(&project).act(Command::PressSlot(song.m, 1), BLOCKS))
        });
        let start = (rig.lanes[&song.m].since * 25.0).round() as usize;
        assert_eq!(first(&out) + 4 * BLOCK, start + attack, "{lookahead}");
    }
}

/// C-3: the line sets its tempo and its signature. The count-in has them too.
#[test]
fn a_recording_uses_the_tempo_and_the_signature_of_its_line() {
    let (mut project, song) = song(true, 480);
    let line = project.scene_mut(1).unwrap();
    line.tempo = Some(240.0);
    line.signature = Some((3, 4));
    let mut rig = Rig::of(&project);
    // A bar of 3/4 at 240 BPM has 36000 frames.
    let bar = 36_000;
    let command = record_line_of(song, 2.0, 2.0, 2_880.0);
    rig.act(command, bar / BLOCK - 1);
    assert!(!rig.playing());
    rig.run(4);
    assert!(rig.playing());
    assert_eq!(rig.lanes[&song.m].record_length, Some(2.0 * 2_880.0));
    rig.run(bar * 2 / BLOCK + 4);
    let (_, finished) = rig.finished[0];
    let start = line_start(&rig, song);
    assert_eq!(
        (finished.start, finished.end),
        (start, start + 2.0 * 2_880.0)
    );
}

/// C-3: a line that plays goes on, and the recording starts at its next pass.
#[test]
fn a_recording_in_a_line_that_plays_waits_for_its_next_pass() {
    let (project, song) = song(true, 0);
    let mut rig = Rig::of(&project);
    // The line starts at bar 0 and its length for this test is 2 bars.
    rig.act(Command::LaunchScene(1, 127), BLOCKS / 2);
    let since = rig.lanes[&song.a].since;
    let command = |line_bars| record_line_of(song, 1.0, line_bars, TICKS);
    rig.act(command(2.0), BLOCKS);
    let lane = rig.lanes[&song.m];
    assert_eq!(lane.queued, Some(Queued::Record(1)));
    assert_eq!(lane.fires_at, 2.0 * TICKS);
    rig.run(BLOCKS);
    assert_eq!(rig.lanes[&song.m].record_start, 2.0 * TICKS);
    assert_eq!(
        rig.lanes[&song.a].since, since,
        "the line did not start again"
    );
    rig.act(Command::CancelRecord(song.m), 1);
    assert_eq!(rig.lanes[&song.a].playing, Some(1), "the line plays on");

    // Another line plays: both change at the next bar.
    rig.act(Command::PressSlot(song.a, 0), BLOCKS);
    rig.act(command(2.0), BLOCKS);
    let lane = rig.lanes[&song.m];
    assert_eq!(lane.recording, Some(1));
    assert_eq!(rig.lanes[&song.a].playing, Some(1));
    assert_eq!(rig.lanes[&song.a].since, lane.record_start);
}

/// C-3: a press during the recording ends it at the next bar, and a stop of the
/// transport keeps the planned length. A cancel before the start cancels the line too.
#[test]
fn a_recording_with_a_length_ends_early_and_cancels() {
    let (project, song) = song(true, 480);
    let mut rig = Rig::of(&project);
    rig.act(record_line(song, 4), BLOCKS * 2 + BLOCKS / 2);
    rig.act(Command::PressSlot(song.m, 1), 1);
    let lane = rig.lanes[&song.m];
    assert_eq!(
        (lane.recording, lane.record_length),
        (Some(1), Some(2.0 * TICKS))
    );
    rig.run(BLOCKS);
    let (_, finished) = rig.finished[0];
    assert_eq!(
        (finished.end - line_start(&rig, song), finished.length),
        (2.0 * TICKS, 2.0 * TICKS)
    );
    // No clip came: the engine waits for the UI thread and nothing plays.
    assert_eq!(rig.lanes[&song.m].playing, None);

    let mut rig = Rig::of(&project);
    rig.act(record_line(song, 4), BLOCKS * 2 + BLOCKS / 2);
    rig.act(Command::Stop, 2);
    let (_, finished) = rig.finished[0];
    assert!(finished.end < 2.0 * TICKS && finished.end > TICKS);
    assert_eq!(finished.length, 4.0 * TICKS);

    for cancel in [Command::PressSlot(song.m, 1), Command::CancelRecord(song.m)] {
        let mut rig = Rig::of(&project);
        rig.act(record_line(song, 1), 20);
        rig.act(cancel, BLOCKS * 2);
        assert!(!rig.playing(), "the count-in ended without a play");
        assert_eq!(rig.lanes[&song.a].queued, None);
    }
}
