//! The hits of the drum machine for the pad lights (phase 148): the engine
//! tells which pads sound, on which track and when, without an allocation.

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::sync::Arc;

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use sounder_dsp::drums::{self, FIRST_NOTE, mute_param, solo_param};
use sounder_dsp::effects::compressor;
use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelTarget, Command, DeviceKind, Engine, EngineHandle, EngineSettings, InstrumentKind,
    LaunchMode, Quantization, Status, TrackId, compile,
};
use sounder_model::{
    ClipLaunch, InstrumentModel, MidiArrangementClip, MidiClip, Note, Project, SlotClip, SlotModel,
    TimelineContent,
};

/// Each block of these tests runs without an allocation (in debug builds).
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;
/// One bar of 4/4 in ticks.
const BAR: f64 = 3_840.0;
/// The frames of a block of the tests: one graph block.
const BLOCK: usize = 256;
/// The blocks of a bar at 120 BPM.
const BLOCKS: usize = 375;

/// Give a clip of one bar with a hit of each pad on its beat.
fn clip(pads: &[(u8, u8)]) -> Arc<MidiClip> {
    let note = |&(pad, beat): &(u8, u8)| Note::new(f64::from(beat) * 960.0, 240.0, pad, 127);
    let notes = pads.iter().map(note).map(|note| Note {
        pitch: FIRST_NOTE + note.pitch,
        ..note
    });
    Arc::new(MidiClip::new(notes.collect(), BAR, true))
}

/// Add a drum track with a clip in the arrangement and clips in the first lines.
fn drum_track(project: &mut Project, song: Arc<MidiClip>, lines: &[Arc<MidiClip>]) -> TrackId {
    let instrument = InstrumentModel {
        kind: InstrumentKind::Drums,
        params: defaults(drums::params()),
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
    let track = project.add_midi_track("drums", Some(instrument));
    let content = TimelineContent::Midi(MidiArrangementClip {
        clip: song,
        start: 0.0,
        length: BAR * 8.0,
        offset: 0.0,
    });
    project.add_clip(track, "song", None, content).unwrap();
    for (line, clip) in lines.iter().enumerate() {
        let slot = SlotModel {
            color: None,
            name: "line".into(),
            file: None,
            clip: SlotClip::Midi(Arc::clone(clip)),
            mode: LaunchMode::Trigger,
            envelopes: Vec::new(),
            launch: ClipLaunch::default(),
            line: None,
        };
        project.set_slot(track, line, Some(slot)).unwrap();
    }
    track
}

/// An engine with a clock that counts its frames.
struct Rig {
    engine: Engine,
    handle: EngineHandle,
    frames: usize,
}

impl Rig {
    fn new(project: &Project) -> Self {
        let settings = EngineSettings {
            metronome: false,
            launch_quantization: Quantization::None,
            ..EngineSettings::default()
        };
        let (mut engine, handle) = Engine::new(RATE as f32, &settings);
        engine.set_limiter_enabled(false);
        engine.set_graph(compile(project, RATE));
        Self {
            engine,
            handle,
            frames: 0,
        }
    }

    fn send(&mut self, command: Command) {
        self.handle.send(command).unwrap();
    }

    /// Run blocks. Give the pads that hit on each track, as bits, and the
    /// time in frames of the first hit and of the first sound.
    fn run(&mut self, blocks: usize) -> Run {
        let mut result = Run::default();
        let mut block = [0.0; BLOCK * 2];
        for _ in 0..blocks {
            let now = (self.frames as f64 * 1e9 / f64::from(RATE)) as u64;
            assert_no_alloc(|| self.engine.process_at(&mut block, 2, now));
            if let Some(frame) = block.chunks(2).position(|f| f[0].abs() > 1e-4) {
                result.sound.get_or_insert(self.frames + frame);
            }
            self.frames += BLOCK;
            while let Some(status) = self.handle.pop_status() {
                if let Status::PadHits(track, hits) = status {
                    let frame = (hits.time as f64 * f64::from(RATE) / 1e9).round() as usize;
                    result.first.get_or_insert(frame);
                    result.hits.push((track, hits.pads));
                }
            }
        }
        result
    }
}

/// What the engine told in a run.
#[derive(Default)]
struct Run {
    hits: Vec<(TrackId, u16)>,
    first: Option<usize>,
    sound: Option<usize>,
}

impl Run {
    /// All pads of a track that hit.
    fn pads(&self, track: TrackId) -> u16 {
        let own = self.hits.iter().filter(|(id, _)| *id == track);
        own.fold(0, |all, (_, pads)| all | pads)
    }
}

/// D-1, D-2: the hits come from the clip that plays, in the grid and in the
/// arrangement, and a second drum machine tells only its own hits. A mute or
/// a solo of a pad acts on all clips of its track and on no other track.
#[test]
fn each_track_tells_the_hits_of_the_clip_that_plays() {
    let mut project = Project::new();
    project.add_scene("A");
    project.add_scene("B");
    let lines = [clip(&[(0, 0), (1, 1)]), clip(&[(0, 0), (2, 2)])];
    let track = drum_track(&mut project, clip(&[(0, 0), (3, 3)]), &lines);
    let other = drum_track(&mut project, clip(&[(0, 0), (4, 1)]), &[]);

    let check = |changes: &[(usize, f32)], expected: [u16; 3], song_of_other: u16| {
        let mut rig = Rig::new(&project);
        for &(param, value) in changes {
            rig.send(Command::SetInstrumentParam(track, param, value));
        }
        assert_eq!(rig.run(20).hits, [], "nothing plays");
        rig.send(Command::Play);
        // One block less than a bar: the first hit of the next bar stays out.
        let song = rig.run(BLOCKS - 1);
        assert_eq!(song.pads(track), expected[0], "{changes:?}");
        assert_eq!(song.pads(other), song_of_other, "{changes:?}");
        for line in 0..2 {
            let mut rig = Rig::new(&project);
            for &(param, value) in changes {
                rig.send(Command::SetInstrumentParam(track, param, value));
            }
            rig.send(Command::PressSlot(track, line));
            let grid = rig.run(BLOCKS - 1);
            assert_eq!(grid.pads(track), expected[line + 1], "{changes:?} {line}");
            assert_eq!(grid.pads(other), 0, "the other track does not play");
        }
    };
    check(&[], [0b1001, 0b0011, 0b0101], 0b1_0001);
    check(&[(mute_param(0), 1.0)], [0b1000, 0b0010, 0b0100], 0b1_0001);
    check(&[(solo_param(2), 1.0)], [0, 0, 0b0100], 0b1_0001);
}

/// D-2: a note that the chance drops gives no hit,
/// and a click plays a muted pad.
#[test]
fn the_hits_come_after_the_chance_and_the_mute() {
    let mut project = Project::new();
    let notes = (0..2).map(|pad| Note {
        chance: if pad == 0 { 0 } else { 100 },
        ..Note::new(0.0, 240.0, FIRST_NOTE + pad, 127)
    });
    let song = Arc::new(MidiClip::new(notes.collect(), BAR, true));
    let track = drum_track(&mut project, song, &[]);
    let mut rig = Rig::new(&project);
    rig.send(Command::Play);
    assert_eq!(rig.run(BLOCKS - 1).pads(track), 0b10);

    let mut rig = Rig::new(&project);
    rig.send(Command::SetInstrumentParam(track, mute_param(5), 1.0));
    rig.send(Command::TrackNote(track, FIRST_NOTE + 5, 100));
    assert_eq!(rig.run(4).pads(track), 0, "a key plays no muted pad");
    rig.send(Command::PadNote(track, FIRST_NOTE + 5, 100));
    assert_eq!(rig.run(4).pads(track), 1 << 5);
    rig.send(Command::PadNote(track, FIRST_NOTE + 5, 0));
    assert_eq!(rig.run(20).hits, [], "one press is one hit");
}

/// D-2: the time of a hit is the time of its sound to one graph block, also
/// with a latency in the graph.
#[test]
fn the_time_of_a_hit_is_the_time_of_its_sound() {
    for lookahead in [0.0, 0.05] {
        let mut project = Project::new();
        let track = drum_track(&mut project, clip(&[(0, 1)]), &[]);
        if lookahead > 0.0 {
            let mut params = defaults(&compressor::PARAMS);
            params[compressor::LOOKAHEAD] = lookahead;
            let target = ChannelTarget::Track(track);
            project
                .add_device(target, DeviceKind::Compressor, params)
                .unwrap();
        }
        let mut rig = Rig::new(&project);
        rig.send(Command::Play);
        let run = rig.run(BLOCKS / 2);
        let (hit, sound) = (run.first.unwrap(), run.sound.unwrap());
        assert!(hit.abs_diff(sound) <= BLOCK, "{lookahead}: {hit} {sound}");
        assert!(sound >= 24_000, "{sound}");
    }
}
