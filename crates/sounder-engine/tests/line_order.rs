//! The order mode (phase 141): the lines of the grid play one after the other,
//! and the arrangement that they make sounds the same.
//!
//! The arrangement comes from [`SlotModel::timeline_clips`] and
//! [`sounder_model::SongModel::set_range`], as the program makes it.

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
    ChannelTarget, ClipParams, ClipSource, Command, DeviceKind, Engine, EngineHandle,
    EngineSettings, InstrumentKind, LaunchMode, OrderStatus, SceneStatus, Source, Status, TrackId,
    compile,
};
use sounder_model::{
    AudioTimelineClip, AutomationLane, AutomationPoint, AutomationTarget, ClipModel, ClipRepeat,
    ClipTempo, Envelope, FollowAction, FollowKind, InstrumentModel, MidiClip, Note, Project,
    SlotClip, SlotModel, Stretched,
};

/// Each block of these tests runs without an allocation (in debug builds).
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;
/// One bar of 4/4 in ticks, and in frames at 120 BPM.
const TICKS: f64 = 3_840.0;
const BAR: usize = 96_000;
const BLOCK: usize = 256;
const FOUR: (f64, u8) = (120.0, 4);

/// Give an audio clip with a sine of `hz` over `frames` frames.
fn sine(hz: f32, frames: usize, looped: bool) -> AudioTimelineClip {
    let samples: Vec<f32> = (0..frames)
        .map(|n| (std::f32::consts::TAU * hz * n as f32 / RATE as f32).sin() * 0.2)
        .collect();
    AudioTimelineClip::new(ClipModel {
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(RATE, vec![samples]))),
        sample_rate: RATE,
        params: ClipParams {
            looped,
            ..ClipParams::full(frames as u64, 0.0, RATE as f32)
        },
    })
}

fn slot(clip: SlotClip) -> SlotModel {
    SlotModel {
        mode: LaunchMode::Toggle,
        ..SlotModel::new("slot", None, clip)
    }
}

fn audio(hz: f32, bars: f64, looped: bool) -> SlotModel {
    let frames = (bars * BAR as f64) as usize;
    slot(SlotClip::Audio(sine(hz, frames, looped)))
}

/// A MIDI clip with a note on each beat, also over the end of the clip.
fn midi(pitch: u8, beats: u32, looped: bool) -> SlotModel {
    let notes = (0..beats)
        .map(|n| Note::new(f64::from(n) * 960.0, 1_200.0, pitch + n as u8 % 5, 100))
        .collect();
    let clip = MidiClip::new(notes, f64::from(beats) * 960.0, looped);
    slot(SlotClip::Midi(Arc::new(clip)))
}

/// An audio track, a synth track and lines with the tempo and the beats of a bar.
fn project(lines: &[(Option<(f64, u8)>, u32)], lookahead: usize) -> (Project, [TrackId; 2]) {
    let mut project = Project::new();
    for (index, &(time, repeats)) in lines.iter().enumerate() {
        project.add_scene(format!("Line {index}"));
        let line = project.scene_mut(index).unwrap();
        line.repeats = repeats;
        line.tempo = time.map(|t| t.0);
        line.signature = time.map(|t| (t.1, 4));
    }
    let a = project.add_track("A");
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
    if lookahead > 0 {
        let mut params = defaults(&compressor::PARAMS);
        params[compressor::THRESHOLD] = 0.0;
        params[compressor::LOOKAHEAD] = lookahead as f32 / RATE as f32;
        project
            .add_device(ChannelTarget::Track(a), DeviceKind::Compressor, params)
            .unwrap();
    }
    (project, [a, m])
}

/// Make the arrangement of the lines. Give it and the end of each clip in ticks.
fn made(project: &Project) -> (Project, Vec<f64>) {
    let mut song = project.clone();
    let four = TimeSignature::default();
    let mut at = 0.0;
    let mut ends = Vec::new();
    for scene in (0..project.scenes().len()).filter(|&s| project.line_plays(s)) {
        let place = project.line_place(scene, at, 120.0, four);
        let time = project.line_time(scene, 120.0, four);
        let song_time = (120.0, four);
        (song.song_mut()).set_range((at, place.end()), time, song_time, false);
        for track in project.tracks() {
            let Some(slot) = project.slot(track.id, scene) else {
                continue;
            };
            for mut clip in slot.timeline_clips(&place, &|_| false) {
                ends.push(clip.end(place.tempo));
                clip.id = song.new_clip_id();
                assert!(song.insert_clip(track.id, clip));
            }
        }
        at = place.end();
    }
    (song, ends)
}

/// An engine with the last state that it sent.
struct Rig {
    engine: Engine,
    handle: EngineHandle,
    scene: SceneStatus,
    playing: bool,
    source: Source,
    position: f64,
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
        Self {
            engine,
            handle,
            scene: SceneStatus::default(),
            playing: false,
            source: Source::Arrangement,
            position: 0.0,
        }
    }

    /// Send a command and run `frames` frames. Give the left samples.
    fn act(&mut self, command: Command, frames: usize) -> Vec<f32> {
        self.handle.send(command).unwrap();
        self.run(frames)
    }

    fn run(&mut self, frames: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(frames);
        let mut block = [0.0; BLOCK * 2];
        while out.len() < frames {
            assert_no_alloc(|| self.engine.process(&mut block, 2));
            out.extend(block.iter().step_by(2));
            while let Some(status) = self.handle.pop_status() {
                match status {
                    Status::Block(block) => {
                        self.playing = block.playing;
                        self.source = block.source;
                        self.position = block.position;
                    }
                    Status::Scene(scene) => self.scene = scene,
                    _ => {}
                }
            }
        }
        out
    }
}

fn graph(project: &Project) -> Box<sounder_engine::RenderGraph> {
    let four = TimeSignature::default();
    let mut graph = compile(project, RATE);
    graph.set_tempo_timeline(&project.song().timeline(f64::from(RATE), 120.0, four));
    graph.set_line_times(project, 120.0, four);
    graph
}

/// Compare the lines in order with the arrangement that they make. The samples
/// must be the same but for the ends of the audio clips: the grid fades a clip
/// out in 4 ms after its end, the arrangement in 4 ms before it.
fn same_sound(project: &Project, frames: usize, what: &str) {
    let (song, ends) = made(project);
    let lines = Rig::new(project).act(Command::PlayLines(Some(0)), frames);
    let arrangement = Rig::new(&song).act(Command::Play, frames);
    let map = (song.song()).timeline(f64::from(RATE), 120.0, TimeSignature::default());
    let ends: Vec<f64> = ends.iter().map(|&end| map.ticks_to_samples(end)).collect();
    let near_end = |n: usize| ends.iter().any(|end| (n as f64 - end).abs() <= 200.0);
    assert!(
        lines.iter().any(|s| s.abs() > 0.1),
        "{what}: the lines sound"
    );
    let first = (0..frames).find(|&n| !near_end(n) && (lines[n] - arrangement[n]).abs() > 1e-6);
    assert_eq!(first, None, "{what}: a different sample, ends {ends:?}");
}

/// L-7: loops, repeats, a loop that does not divide its line, a clip that plays
/// one time, a pause and a skipped line, with and without latency.
#[test]
fn the_arrangement_of_the_lines_sounds_like_the_lines_in_order() {
    for lookahead in [0, 480] {
        let (mut p, [a, m]) = project(&[(None, 2), (None, 2), (None, 1), (None, 1)], lookahead);
        p.set_slot(a, 0, Some(audio(500.0, 1.0, true))).unwrap();
        p.set_slot(m, 0, Some(midi(60, 8, true))).unwrap();
        // 3 beats in a line of 1 bar, and a one-shot of half a bar.
        p.set_slot(m, 1, Some(midi(48, 3, true))).unwrap();
        p.set_slot(a, 1, Some(audio(250.0, 0.5, false))).unwrap();
        p.scene_mut(1).unwrap().bars = Some(1);
        // Line 3 has nothing: the order skips it. Line 4 is an audio loop of 3/4 bar.
        p.set_slot(a, 3, Some(audio(1_000.0, 0.75, true))).unwrap();
        p.scene_mut(3).unwrap().bars = Some(1);
        same_sound(&p, BAR * 8, &format!("latency {lookahead}"));
    }
}

/// Phase 233: the repeats on the grid of the line sound the same in the grid, in order and in the
/// arrangement: audio without whole beats, a long fade, a warped loop that does not fit, a cut at
/// the line end, a clip that is longer than its line, and MIDI. The line alone gives the same too.
#[test]
fn the_repeats_in_a_line_sound_the_same_in_the_arrangement() {
    let repeated = |mut slot: SlotModel, repeat: ClipRepeat| {
        slot.set_repeat(repeat);
        slot
    };
    let mut faded = audio(300.0, 1.0, false);
    if let SlotClip::Audio(clip) = &mut faded.clip {
        clip.clip.params.fade_out = 24_000;
    }
    let mut reverse = audio(700.0, 1.01, false);
    if let SlotClip::Audio(clip) = &mut reverse.clip {
        clip.clip.params.reverse = true;
    }
    let mut warped = sine(440.0, 72_000, false);
    warped.warp = Some(120.0);
    let warped = slot(SlotClip::Audio(warped));
    let (fill, times) = (ClipRepeat::Fill, ClipRepeat::Times);
    let cases = [
        ("a one-shot", audio(500.0, 0.07, false), fill),
        ("an odd length", audio(500.0, 1.3, false), fill),
        ("an odd length, 2 times", audio(500.0, 0.3, false), times(2)),
        ("a long fade", faded, fill),
        ("too long, backwards", reverse, fill),
        ("a warped loop of 3 beats", warped.clone(), fill),
        ("a warped loop of 3 beats, 2 times", warped, times(2)),
        ("longer than its line", audio(500.0, 4.6, false), fill),
        ("MIDI", midi(60, 3, true), fill),
        ("MIDI, 2 times", midi(60, 3, true), times(2)),
    ];
    for lookahead in [0, 480] {
        for (what, clip, repeat) in cases.clone() {
            let (mut p, [a, m]) = project(&[(None, 2), (None, 1)], lookahead);
            let track = if clip.clip.midi().is_some() { m } else { a };
            p.set_slot(track, 0, Some(repeated(clip, repeat))).unwrap();
            p.set_slot(a, 1, Some(audio(900.0, 1.0, true))).unwrap();
            p.scene_mut(0).unwrap().bars = Some(4);
            let what = format!("{what}, latency {lookahead}");
            same_sound(&p, BAR * 10, &what);
            if what.starts_with("longer") {
                // Alone, the clip keeps its length.
                continue;
            }
            let [alone, order] = [Command::LaunchScene(0, 127), Command::PlayLines(Some(0))]
                .map(|command| Rig::new(&p).act(command, BAR * 8 - BLOCK * 4));
            assert!(alone == order, "{what}: the line alone");
        }
    }
}

/// L-4, L-7: a line with its own tempo and time signature starts at its sample,
/// and the line after it has the time of the song again. With latency the
/// clips of the new tempo are at their place from the first sample.
#[test]
fn a_line_with_its_own_time_is_exact_with_latency() {
    // 150 BPM has whole frames in a tick step, 93 BPM has not.
    for (tempo, lookahead) in [(150.0, 0), (150.0, 480), (93.0, 0), (93.0, 480)] {
        let lines = [(None, 1), (Some((tempo, 3)), 2), (None, 1)];
        let (mut p, [a, m]) = project(&lines, lookahead);
        p.set_slot(m, 0, Some(midi(60, 4, true))).unwrap();
        p.set_slot(a, 0, Some(audio(500.0, 1.0, true))).unwrap();
        p.set_slot(m, 1, Some(midi(64, 3, true))).unwrap();
        p.set_slot(m, 2, Some(midi(67, 4, true))).unwrap();
        // A warped loop of 3 beats with its render for the tempo of the line.
        let frames = (3.0 * 60.0 / tempo * f64::from(RATE)).round() as usize;
        let mut warped = sine(440.0, 72_000, true);
        warped.warp = Some(120.0);
        let time = ClipTempo::constant(tempo);
        warped.stretched = Some(Stretched {
            key: warped.render_key_for(&time),
            tempo: time,
            source: sine(440.0, frames, true).clip.source,
        });
        let slot = slot(SlotClip::Audio(warped));
        p.set_slot(a, 1, Some(slot)).unwrap();
        same_sound(&p, BAR * 5, &format!("{tempo} BPM, latency {lookahead}"));
    }
}

/// L-7: the clip envelopes go along.
#[test]
fn clip_envelopes_sound_the_same_in_the_arrangement() {
    let (mut p, [a, _]) = project(&[(None, 2)], 0);
    let mut slot = audio(500.0, 1.0, true);
    let mut lane = AutomationLane::new(AutomationTarget::Volume);
    lane.envelope = Envelope::new(vec![
        AutomationPoint::new(0.0, 0.2),
        AutomationPoint::new(TICKS / 2.0, 1.0),
        AutomationPoint::new(TICKS - 1.0, 0.2),
    ]);
    slot.envelopes = vec![lane];
    p.set_slot(a, 0, Some(slot)).unwrap();
    same_sound(&p, BAR * 3, "a volume envelope");
}

/// L-4: the state tells the line that plays, the next line and the pass. The
/// last line stops the clips and the transport.
#[test]
fn the_order_tells_the_next_line_and_stops_after_the_last_line() {
    let (mut p, [_, m]) = project(&[(None, 1), (None, 1), (None, 2)], 480);
    for (scene, pitch) in [(0, 60), (2, 64)] {
        p.set_slot(m, scene, Some(midi(pitch, 4, true))).unwrap();
    }
    // The follow action of line 1 rests: it would play line 1 again and again.
    p.scene_mut(0).unwrap().follow = Some(FollowAction {
        a: FollowKind::Again,
        time: 960.0,
        ..FollowAction::default()
    });
    let mut rig = Rig::new(&p);
    rig.act(Command::PlayLines(Some(0)), BAR / 2);
    let order = |next, pass| Some(OrderStatus { next, pass });
    assert_eq!(
        (rig.scene.playing, rig.scene.order),
        (Some(0), order(Some(2), 1))
    );
    rig.run(BAR);
    assert_eq!(
        (rig.scene.playing, rig.scene.order),
        (Some(2), order(None, 1))
    );
    rig.run(BAR);
    assert_eq!(
        (rig.scene.playing, rig.scene.order),
        (Some(2), order(None, 2))
    );
    assert!(rig.playing);
    rig.run(BAR);
    assert!(!rig.playing, "the transport stops");
    assert_eq!(rig.scene, SceneStatus::default());
}

/// L-4: "leave" keeps the music: the line goes on in a loop. "Go on in order"
/// ends the pass of the line that plays, and a launch goes on from its line.
#[test]
fn the_order_ends_without_a_stop_and_goes_on_from_a_line() {
    let (mut p, [_, m]) = project(&[(None, 1), (None, 1), (None, 1)], 0);
    for scene in 0..3 {
        p.set_slot(m, scene, Some(midi(60, 4, true))).unwrap();
    }
    let mut rig = Rig::new(&p);
    rig.act(Command::PlayLines(Some(0)), BAR / 2);
    rig.act(Command::LeaveOrder, BAR * 2);
    assert_eq!((rig.scene.playing, rig.scene.order), (Some(0), None));
    assert!(rig.playing);
    rig.act(Command::PlayLines(None), BAR);
    assert_eq!(rig.scene.playing, Some(1));
    // A launch of line 1 plays it again, then line 2.
    rig.act(Command::LaunchScene(0, 127), BAR);
    assert_eq!(rig.scene.playing, Some(0));
    assert_eq!(rig.scene.order.unwrap().next, Some(1));
    rig.run(BAR);
    assert_eq!(rig.scene.playing, Some(1));
    // A stop of all clips ends the order.
    rig.act(Command::StopClips(None), BAR);
    assert_eq!(rig.scene.order, None);
    assert!(!rig.playing);
}

/// L-4: a pause (an empty line with a length) starts the transport and plays its
/// time in silence. An edit of the lines during the order keeps it exact.
#[test]
fn a_pause_plays_and_a_graph_swap_keeps_the_order() {
    let (mut p, [_, m]) = project(&[(None, 1), (None, 2), (None, 1)], 480);
    p.scene_mut(0).unwrap().bars = Some(1);
    for scene in 1..3 {
        p.set_slot(m, scene, Some(midi(60, 4, true))).unwrap();
    }
    let run = |swap: bool| {
        let mut rig = Rig::new(&p);
        let mut out = rig.act(Command::PlayLines(Some(0)), BAR / 2);
        for _ in 0..10 {
            if swap {
                rig.handle.send(Command::SwapGraph(graph(&p))).unwrap();
            }
            out.extend(rig.run(BAR / 2));
        }
        assert!(!rig.playing);
        out
    };
    let out = run(false);
    assert!(out[..BAR].iter().all(|s| *s == 0.0), "the pause");
    assert!(out[BAR..BAR + 4_800].iter().any(|s| s.abs() > 0.01));
    let edited = run(true);
    let first = out.iter().zip(&edited).position(|(a, b)| a != b);
    assert_eq!(first, None, "a swap changes nothing");
}

/// The time of the song is only for the lines without their own.
#[test]
fn a_line_time_is_its_own_or_the_time_of_the_song() {
    let (p, _) = project(&[(Some(FOUR), 1), (None, 1)], 0);
    let three = TimeSignature::new(3, 4).unwrap();
    assert_eq!(
        p.line_time(0, 90.0, three),
        (120.0, TimeSignature::default())
    );
    assert_eq!(p.line_time(1, 90.0, three), (90.0, three));
}
