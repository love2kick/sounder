//! Fingerprints of the engine: one hash for each step of a long script with the Session, the
//! recordings, the MIDI, the routing and nearly all commands.
//!
//! They show that a change of the code keeps each sample, each status and each MIDI message.
//! Compare the output of two builds on the same computer with the same Rust version (see
//! "Fingerprints" in `docs/development.md`). No hash is in the repository: another Rust
//! version or another processor gives other last bits.

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::input::InputLink;
use sounder_core::time::TimeSignature;
use sounder_dsp::effects::{compressor, limiter};
use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelParam, ChannelTarget, ClipParams, ClipSource, ClockSettings, Command, DeviceId,
    DeviceKind, Engine, EngineHandle, EngineSettings, InstrumentKind, KeysInput, LaunchMode,
    LoopRange, MidiMessage, Quantization, Reference, ResampleSet, ResampleSource, ReturnId, Status,
    TimedMidi, TrackId, compile, device_params, instrument_params,
};
use sounder_model::{
    AudioInput, AutomationLane, AutomationOwner, AutomationPoint, AutomationTarget,
    ChainInstrument, ClipLaunch, ClipModel, Crossfade, Envelope, FollowAction, FollowKind,
    InstrumentModel, MidiArrangementClip, MidiClip, MidiOutputRoute, ModulationTarget, Monitor,
    Note, Project, RackChain, RackModel, SamplerSample, Sidechain, SlotClip, SlotModel, Tap,
    TempoPoint, TimelineContent,
};

const RATE: u32 = 48_000;
/// The frames of one engine call: not a multiple of the graph block.
const BLOCK: usize = 480;
/// One bar of 4/4 in ticks, and in engine calls at 120 BPM.
const BAR: f64 = 3_840.0;
const BAR_CALLS: usize = 200;

/// Give noise and a sine of `hz` that dies away.
fn sound(hz: f32, frames: usize) -> Arc<AudioBuffer> {
    let mut state = 0x9E37_79B9_u32;
    let side = |phase: f32| -> Vec<f32> {
        (0..frames)
            .map(|n| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let noise = state as f32 / u32::MAX as f32 - 0.5;
                let time = n as f32 / RATE as f32;
                let sine = (std::f32::consts::TAU * hz * time + phase).sin();
                (0.25 * sine + 0.05 * noise) * (-2.0 * (time % 0.5)).exp()
            })
            .collect()
    };
    Arc::new(AudioBuffer::new(RATE, [0.0, 0.7].map(side).to_vec()))
}

fn clip(hz: f32, bars: f64, looped: bool) -> ClipModel {
    let frames = (bars * 96_000.0) as usize;
    ClipModel {
        source: ClipSource::Memory(sound(hz, frames)),
        sample_rate: RATE,
        params: ClipParams {
            looped,
            loop_length: if looped { BAR * 32.0 } else { 0.0 },
            ..ClipParams::full(frames as u64, 0.0, RATE as f32)
        },
    }
}

fn midi_clip(pitch: u8, looped: bool) -> Arc<MidiClip> {
    let note = |n: u8| Note::new(f64::from(n) * 480.0, 700.0, pitch + n * 5 % 12, 60 + n * 8);
    Arc::new(MidiClip::new((0..8).map(note).collect(), BAR, looped))
}

fn slot(clip: SlotClip, mode: LaunchMode, launch: ClipLaunch) -> SlotModel {
    SlotModel {
        mode,
        launch,
        ..SlotModel::new("slot", None, clip)
    }
}

fn instrument(kind: InstrumentKind) -> InstrumentModel {
    InstrumentModel {
        kind,
        params: defaults(instrument_params(kind)),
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
    }
}

fn lane(target: AutomationTarget, points: &[(f64, f32)]) -> AutomationLane {
    let points = points.iter().map(|&(t, v)| AutomationPoint::new(t, v));
    AutomationLane {
        target,
        envelope: Envelope::new(points.collect()),
        overridden: false,
    }
}

/// The tracks and the devices of the project.
#[derive(Clone, Copy)]
struct Ids {
    /// An audio track in a group with a compressor, lanes and slots.
    audio: TrackId,
    /// A synth with an arpeggiator, an LFO, lanes and slots.
    synth: TrackId,
    /// A drum machine with separate outputs.
    drums: TrackId,
    /// An instrument rack that plays the MIDI of the synth.
    rack: TrackId,
    /// An audio track on the input device.
    input: TrackId,
    reverb: ReturnId,
    compressor: DeviceId,
    arp: DeviceId,
    lfo: DeviceId,
    limiter: DeviceId,
}

fn add(project: &mut Project, target: ChannelTarget, kind: DeviceKind) -> DeviceId {
    let params = defaults(device_params(kind));
    project.add_device(target, kind, params).unwrap()
}

/// Make the scenes and the slots: tempo, time signature, repeats, follow actions, legato.
fn add_grid(project: &mut Project, audio: TrackId, synth: TrackId, drums: TrackId) {
    for name in ["Intro", "Verse", "Break", "Empty", "End"] {
        project.add_scene(name);
    }
    let scene = project.scene_mut(1).unwrap();
    (scene.tempo, scene.repeats) = (Some(140.0), 2);
    let scene = project.scene_mut(2).unwrap();
    scene.signature = Some((3, 4));
    scene.follow = Some(FollowAction {
        b: FollowKind::Any,
        chance_a: 0.5,
        linked: true,
        ..FollowAction::default()
    });
    let modes = [
        LaunchMode::Trigger,
        LaunchMode::Toggle,
        LaunchMode::Gate,
        LaunchMode::Repeat,
    ];
    let follows = [
        None,
        Some(FollowKind::Next),
        Some(FollowKind::Other),
        Some(FollowKind::Again),
    ];
    for (scene, (mode, follow)) in modes.into_iter().zip(follows).enumerate() {
        let launch = ClipLaunch {
            quantization: (scene == 2).then_some(Quantization::Quarter),
            legato: scene == 1,
            velocity: 0.5,
            follow: follow.map(|a| FollowAction {
                a,
                time: BAR / 2.0,
                ..FollowAction::default()
            }),
        };
        let bars = [1.0, 0.75, 0.5, 1.0][scene];
        let content = clip(200.0 + 90.0 * scene as f32, bars, scene != 2);
        let audio_slot = slot(SlotClip::Audio(content.into()), mode, launch);
        project.set_slot(audio, scene, Some(audio_slot));
        if scene != 3 {
            let content = SlotClip::Midi(midi_clip(48 + 3 * scene as u8, scene != 1));
            let mut midi_slot = slot(content, mode, launch);
            let target = AutomationTarget::Volume;
            midi_slot.envelopes = vec![lane(target, &[(0.0, 0.4), (BAR, 0.9)])];
            project.set_slot(synth, scene, Some(midi_slot));
        }
    }
    let beat = slot(
        SlotClip::Midi(midi_clip(36, true)),
        LaunchMode::Trigger,
        ClipLaunch::default(),
    );
    project.set_slot(drums, 4, Some(beat));
}

/// Make the timeline: clips, lanes of the tracks, the return and the master, a tempo map.
fn add_song(project: &mut Project, ids: Ids) {
    let content = TimelineContent::Audio(clip(330.0, 1.5, true).into());
    project.add_clip(ids.audio, "song", None, content).unwrap();
    for (track, pitch) in [(ids.synth, 60), (ids.drums, 36)] {
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip: midi_clip(pitch, true),
            start: BAR / 4.0,
            length: BAR * 6.0,
            offset: 240.0,
        });
        project.add_clip(track, "song", None, content).unwrap();
    }
    let points = [(0.0, 0.2), (BAR, 0.8), (BAR * 2.0, 0.3)];
    let ramp = |target| lane(target, &points);
    let lanes = [
        (
            AutomationOwner::Track(ids.audio),
            vec![
                ramp(AutomationTarget::Volume),
                ramp(AutomationTarget::Send(ids.reverb)),
                ramp(AutomationTarget::Device(ids.compressor, compressor::MIX)),
                lane(AutomationTarget::Mute, &[(BAR, 1.0), (BAR * 1.25, 0.0)]),
            ],
        ),
        (
            AutomationOwner::Track(ids.synth),
            vec![ramp(AutomationTarget::Instrument(3))],
        ),
        (
            AutomationOwner::Return(ids.reverb),
            vec![ramp(AutomationTarget::Pan)],
        ),
        (
            AutomationOwner::Master,
            vec![ramp(AutomationTarget::Crossfader)],
        ),
    ];
    for (owner, mut list) in lanes {
        project.lanes_mut(owner).unwrap().append(&mut list);
    }
    let clip = &mut project.track_mut(ids.synth).unwrap().clips[0];
    clip.envelopes = vec![ramp(AutomationTarget::Pan)];
    project.song_mut().tempo.push(TempoPoint {
        tick: BAR * 3.0,
        tempo: 100.0,
        ramp: false,
    });
}

/// Give the drum machine and the instrument rack.
fn instruments() -> [InstrumentModel; 2] {
    let mut drums = instrument(InstrumentKind::Drums);
    drums.samples = (0..16_u8)
        .map(|pad| {
            let buffer = sound(80.0 + 40.0 * f32::from(pad), 12_000);
            Some(SamplerSample::new(buffer, None))
        })
        .collect();
    let mut rack = instrument(InstrumentKind::Rack);
    let chain = |name: &str, kind: DeviceKind| {
        let mut project = Project::new();
        let id = add(&mut project, ChannelTarget::Master, kind);
        let mut chain = RackChain::new(name);
        chain.devices = vec![project.device(id).unwrap().clone()];
        chain.devices[0].id = DeviceId(900 + kind as u32);
        chain.instrument = Some(ChainInstrument {
            kind: InstrumentKind::Synth,
            params: defaults(instrument_params(InstrumentKind::Synth)),
            plugin: None,
            id: None,
            sample: None,
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            patch_samples: Vec::new(),
            compare: None,
        });
        chain
    };
    rack.rack = Some(Box::new(RackModel {
        chains: vec![
            chain("a", DeviceKind::Chorus),
            chain("b", DeviceKind::Delay),
        ],
        ..RackModel::default()
    }));
    [drums, rack]
}

/// Connect the tracks: a group, an audio input, MIDI from a track, sends, side-chains.
fn connect(project: &mut Project, ids: Ids, delay: ReturnId, parallel: TrackId) {
    project.add_group("Group", 0, &[ids.audio, ids.drums]);
    let input = AudioInput {
        track: ids.audio,
        tap: Tap::PostFx,
    };
    project.set_audio_input(parallel, Some(input)).unwrap();
    project.track_mut(parallel).unwrap().monitor = Monitor::In;
    project
        .set_midi_input_track(ids.rack, Some(ids.synth))
        .unwrap();
    project.set_send(ids.audio, ids.reverb, 0.4, false).unwrap();
    project.set_send(ids.synth, ids.reverb, 0.3, true).unwrap();
    project.set_send(ids.synth, delay, 0.2, false).unwrap();
    let sidechain = |track| Sidechain {
        track,
        tap: Tap::PreFx,
    };
    let (audio, drums) = (sidechain(ids.synth), sidechain(ids.drums));
    project.set_sidechain(ids.compressor, Some(audio)).unwrap();
    let ducker = add(
        project,
        ChannelTarget::Return(ids.reverb),
        DeviceKind::Compressor,
    );
    project.set_sidechain(ducker, Some(drums)).unwrap();
    project.track_mut(ids.synth).unwrap().routing.crossfade = Crossfade::A;
    project.track_mut(parallel).unwrap().routing.crossfade = Crossfade::B;
    project.track_mut(ids.rack).unwrap().routing.delay_ms = 5.0;
    for (track, mpe) in [(ids.synth, false), (ids.rack, true)] {
        project.track_mut(track).unwrap().midi_output = Some(MidiOutputRoute {
            port: None,
            channel: 2,
            mpe,
        });
    }
}

/// Make the project of the script.
fn project() -> (Project, Ids) {
    let mut project = Project::new();
    let [reverb, delay] = ["Reverb", "Delay"].map(|name| project.add_return(name));
    add(
        &mut project,
        ChannelTarget::Return(reverb),
        DeviceKind::Reverb,
    );
    add(
        &mut project,
        ChannelTarget::Return(delay),
        DeviceKind::Delay,
    );
    let audio = project.add_track("Audio");
    let synth = project.add_midi_track("Synth", Some(instrument(InstrumentKind::Synth2)));
    let [drum_model, rack_model] = instruments();
    let drums = project.add_midi_track("Drums", Some(drum_model));
    let rack = project.add_midi_track("Rack", Some(rack_model));
    let input = project.add_track("Input");
    let parallel = project.add_track("Parallel");
    let compressor = add(
        &mut project,
        ChannelTarget::Track(audio),
        DeviceKind::Compressor,
    );
    project.device_mut(compressor).unwrap().params[compressor::LOOKAHEAD] = 0.01;
    let on_synth = ChannelTarget::Track(synth);
    let arp = add(&mut project, on_synth, DeviceKind::Arpeggiator);
    let lfo = add(&mut project, on_synth, DeviceKind::Lfo);
    for target in [AutomationTarget::Volume, AutomationTarget::Instrument(5)] {
        project.set_modulation(lfo, target, Some(0.4)).unwrap();
    }
    let master_lfo = add(&mut project, ChannelTarget::Master, DeviceKind::Lfo);
    project
        .set_modulation(master_lfo, AutomationTarget::Volume, Some(0.2))
        .unwrap();
    let limiter = add(&mut project, ChannelTarget::Master, DeviceKind::Limiter);
    project.device_mut(limiter).unwrap().params[limiter::LOOKAHEAD] = 0.002;
    let ids = Ids {
        audio,
        synth,
        drums,
        rack,
        input,
        reverb,
        compressor,
        arp,
        lfo,
        limiter,
    };
    add_grid(&mut project, audio, synth, drums);
    add_song(&mut project, ids);
    connect(&mut project, ids, delay, parallel);
    (project, ids)
}

/// The engine with all that it gives.
struct Rig {
    engine: Engine,
    handle: EngineHandle,
    link: Arc<InputLink>,
    midi_in: rtrb::Producer<TimedMidi>,
    midi_out: rtrb::Consumer<TimedMidi>,
    resample: rtrb::Consumer<f32>,
    /// The engine calls until now.
    calls: usize,
    /// The hash of each step and its highest sample.
    lines: Vec<String>,
}

impl Rig {
    fn new(project: &Project) -> Self {
        let settings = EngineSettings::default();
        let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
        engine.set_graph(graph(project));
        let link = handle.input_link();
        link.set_format(2, RATE);
        Self {
            midi_in: handle.take_midi_input().unwrap(),
            midi_out: handle.take_midi_output().unwrap(),
            resample: handle.take_resample().unwrap(),
            engine,
            handle,
            link,
            calls: 0,
            lines: Vec::new(),
        }
    }

    /// Play `messages` with the next engine call.
    fn midi(&mut self, messages: &[MidiMessage]) {
        for &message in messages {
            let message = TimedMidi {
                time: self.now(),
                message,
                port: 0,
            };
            self.midi_in.push(message).unwrap();
        }
    }

    fn now(&self) -> u64 {
        (self.calls * BLOCK * 1_000_000 / 48) as u64 + 1_000_000
    }

    /// Send `commands`, run `calls` engine calls and keep the hash of all output.
    fn step(&mut self, name: &str, commands: Vec<Command>, calls: usize) {
        for command in commands {
            self.handle.send(command).unwrap();
        }
        let mut hash = DefaultHasher::new();
        let mut peak = 0.0_f32;
        let mut block = [0.0_f32; BLOCK * 4];
        let (mut scope, mut instrument) = (Vec::new(), Vec::new());
        for _ in 0..calls {
            let start = self.calls * BLOCK;
            let input = |n: usize| ((start + n / 2) as f32 * 0.03).sin() * 0.1;
            self.link.push(BLOCK * 2, input);
            self.engine.process_at(&mut block, 4, self.now());
            self.calls += 1;
            for sample in block {
                peak = peak.max(sample.abs());
                sample.to_bits().hash(&mut hash);
            }
            while let Some(status) = self.handle.pop_status() {
                format!("{:?}", without_times(status)).hash(&mut hash);
            }
            while let Ok(message) = self.midi_out.pop() {
                (message.time, message.port).hash(&mut hash);
                message.message.to_bytes().as_slice().hash(&mut hash);
            }
            while let Ok(sample) = self.resample.pop() {
                sample.to_bits().hash(&mut hash);
            }
            self.handle.read_scope(&mut scope);
            self.handle.read_instrument_scope(&mut instrument);
            while self.handle.pop_returned().is_some() {}
        }
        let scopes = scope.iter().flatten().chain(&instrument);
        scopes.for_each(|sample| sample.to_bits().hash(&mut hash));
        let hash = hash.finish();
        self.lines
            .push(format!("{hash:016x} {peak:.3} engine/{name}"));
    }
}

/// Give a status without the processing times: they are different in each run.
fn without_times(mut status: Status) -> Status {
    match &mut status {
        Status::Block(block) => (block.load, block.worker_load) = (0.0, 0.0),
        Status::TrackLoad(_, load) => *load = 0.0,
        Status::Device(_, device) => device.load = 0.0,
        Status::Instrument(_, instrument) => instrument.load = 0.0,
        _ => {}
    }
    status
}

fn graph(project: &Project) -> Box<sounder_engine::RenderGraph> {
    let signature = TimeSignature::default();
    let mut graph = compile(project, RATE);
    let rate = f64::from(RATE);
    graph.set_tempo_timeline(&project.song().timeline(rate, 120.0, signature));
    graph.set_line_times(project, 120.0, signature);
    graph
}

fn note(pitch: u8, velocity: u8) -> MidiMessage {
    MidiMessage::NoteOn {
        channel: 0,
        pitch,
        velocity,
    }
}

/// The song: play, jumps, loop, scrub, tempo, clock, scopes.
fn play_song(rig: &mut Rig, ids: Ids) {
    let traced = std::array::from_fn(|n| [ids.compressor, ids.arp].get(n).copied());
    rig.step(
        "song",
        vec![
            Command::SetScope(Some(ids.limiter)),
            Command::SetInstrumentScope(Some(ids.synth)),
            Command::SetTraced(traced),
            Command::SetClock(ClockSettings { ports: 1 }),
            Command::Play,
        ],
        BAR_CALLS * 4,
    );
    let range = LoopRange::new(BAR, BAR * 1.5).unwrap();
    rig.step(
        "loop",
        vec![
            Command::SetLoopRange(range),
            Command::SetLoopEnabled(true),
            Command::Locate(BAR),
        ],
        BAR_CALLS,
    );
    rig.step(
        "tempo",
        vec![
            Command::SetLoopEnabled(false),
            Command::SetTempo(133.0),
            Command::SetTimeSignature(TimeSignature::new(3, 4).unwrap()),
        ],
        BAR_CALLS,
    );
    let nudge = vec![Command::NudgeTempo(125.0), Command::SetMetronome(false)];
    rig.step("nudge", nudge, 60);
    let four = Command::SetTimeSignature(TimeSignature::default());
    rig.step("stop", vec![Command::Stop, four], BAR_CALLS * 2);
    rig.step("scrub", vec![Command::Scrub(BAR * 0.6)], 5);
    let near = vec![Command::Scrub(BAR * 0.61)];
    rig.step("scrub near", near, 30);
    let ends = vec![Command::Scrub(BAR * 2.0), Command::ScrubEnd];
    rig.step("scrub end", ends, 20);
    let tone = vec![Command::SetFrequency(300.0), Command::SetVolume(0.2)];
    rig.step("tone", tone, 20);
}

/// The mixer and the devices, while the song plays.
fn mix(rig: &mut Rig, ids: Ids) {
    let track = ChannelTarget::Track(ids.audio);
    rig.step(
        "mixer",
        vec![
            Command::SetVolume(0.0),
            Command::SetTempo(120.0),
            Command::Locate(0.0),
            Command::Play,
            Command::SetChannel(track, ChannelParam::Solo(true)),
            Command::SetChannel(ChannelTarget::Master, ChannelParam::Volume(0.7)),
            Command::SetCrossfader(-0.5),
            Command::SetSend {
                track: ids.drums,
                target: ids.reverb,
                level: 0.6,
                pre_fader: true,
            },
        ],
        BAR_CALLS,
    );
    let route = ModulationTarget::new(AutomationTarget::Volume, -0.7);
    rig.step(
        "devices",
        vec![
            Command::SetChannel(track, ChannelParam::Solo(false)),
            Command::SetChannel(track, ChannelParam::Pan(0.4)),
            Command::SetDeviceParam(ids.compressor, compressor::THRESHOLD, -30.0),
            Command::NoteDeviceParam(ids.limiter, 0, 1.0),
            Command::SetDeviceBypass(ids.arp, true),
            Command::SetModulation(ids.lfo, route),
            Command::SetInstrumentParam(ids.synth, 2, 0.3),
            Command::NoteInstrumentParam(ids.synth, 4, 0.2),
            Command::EditInstrumentMods(ids.synth, sounder_modkit::ModEdit::LfoCount(2)),
            Command::ResetLoudness(None),
            Command::ResetLoudness(Some(ids.limiter)),
        ],
        BAR_CALLS,
    );
    let buffer = sound(500.0, 20_000);
    rig.step(
        "listen",
        vec![
            Command::SetDeviceBypass(ids.lfo, true),
            Command::SetDeviceBypass(ids.arp, false),
            Command::SetCue(Some(0.5)),
            Command::Preview(Some((Arc::clone(&buffer), 0.8))),
            Command::SetOutput {
                gain: 0.5,
                mono: true,
            },
            Command::Resample(
                ResampleSet::new(&[
                    ResampleSource::Master,
                    ResampleSource::Track(ids.audio, Tap::PostFx),
                ])
                .unwrap(),
            ),
        ],
        BAR_CALLS / 2,
    );
    let reference = Reference {
        buffer,
        frame: 100,
        gain: 0.9,
    };
    rig.step(
        "reference",
        vec![
            Command::SetReference(reference),
            Command::SeekReference(400),
            Command::HearReference(Some(0.7)),
        ],
        30,
    );
    rig.step(
        "mix again",
        vec![
            Command::HearReference(None),
            Command::SetCue(None),
            Command::Preview(None),
            Command::Resample(ResampleSet::default()),
            Command::SetDeviceBypass(ids.lfo, false),
            Command::SetScope(Some(ids.compressor)),
            Command::SetInstrumentScope(Some(ids.drums)),
        ],
        60,
    );
}

/// The live MIDI, the monitoring and the recordings into the arrangement and the slots.
fn record(rig: &mut Rig, ids: Ids) {
    rig.midi(&[note(60, 100), note(67, 90)]);
    rig.step(
        "live",
        vec![
            Command::SetArmed(ids.synth, true),
            Command::SetMonitor(ids.input, Monitor::In),
            Command::SetKeys(KeysInput {
                track: Some(ids.drums),
                records: true,
                overdub_slot: Some(4),
            }),
            Command::SetRecordMidi(true),
            Command::SetArrangementRecord(true),
            Command::NoteRepeat(ids.drums, 240.0),
        ],
        BAR_CALLS / 2,
    );
    rig.midi(&[
        note(60, 0),
        MidiMessage::PitchBend {
            channel: 0,
            value: 9_000,
        },
        MidiMessage::ControlChange {
            channel: 0,
            controller: 64,
            value: 127,
        },
    ]);
    let commands = vec![
        Command::PadNote(ids.drums, 38, 110),
        Command::TrackNote(ids.rack, 55, 80),
    ];
    rig.step("notes", commands, 60);
    rig.step(
        "disarm",
        vec![
            Command::PadNote(ids.drums, 38, 0),
            Command::TrackNote(ids.rack, 55, 0),
            Command::SetMonitor(ids.synth, Monitor::Off),
            Command::SetRecordMidi(false),
            Command::SetArrangementRecord(false),
            Command::NoteRepeat(ids.drums, 0.0),
            Command::SetKeys(KeysInput::default()),
            Command::Stop,
        ],
        BAR_CALLS,
    );
    let monitor = Command::SetMonitor(ids.synth, Monitor::Auto);
    rig.midi(&[note(64, 100)]);
    let start = vec![
        monitor,
        Command::CountIn(1),
        Command::RecordSlot(ids.synth, 4),
    ];
    rig.step("record a slot", start, BAR_CALLS * 2);
    rig.midi(&[note(64, 0)]);
    let end = vec![Command::PressSlot(ids.synth, 4)];
    rig.step("end the slot", end, BAR_CALLS);
    let taken = vec![Command::RecordingTaken(ids.synth), Command::Stop];
    rig.step("taken", taken, 60);
    let line = |scene| Command::RecordLine {
        track: ids.drums,
        scene,
        length: BAR,
        line: BAR,
        bar: BAR,
        count_in: 1,
    };
    rig.step("record a line", vec![line(0)], BAR_CALLS * 2);
    let cancel = vec![line(1), Command::CancelRecord(ids.drums)];
    rig.step("cancel a line", cancel, 60);
    let overdub = vec![
        Command::SetOverdub(true),
        Command::PlaySlotFrom(ids.synth, 0, 0.0),
    ];
    rig.midi(&[note(50, 100)]);
    rig.step("overdub", overdub, BAR_CALLS / 2);
}

/// The grid: launches of slots and lines, follow actions, the order, the way back.
fn launch(rig: &mut Rig, ids: Ids) {
    rig.midi(&[note(50, 0)]);
    let commands = vec![
        Command::SetOverdub(false),
        Command::SetArmed(ids.synth, false),
        Command::Stop,
    ];
    rig.step("stop the grid", commands, BAR_CALLS / 2);
    let together = vec![
        Command::PrepareSlot(ids.audio, 0),
        Command::PrepareSlot(ids.synth, 1),
        Command::StartGrid,
    ];
    rig.step("start the grid", together, BAR_CALLS * 3);
    for (name, slot) in [("gate", 2), ("repeat", 3)] {
        let grid = Command::SetLaunchQuantization(Quantization::Eighth);
        let press = vec![grid, Command::PressSlot(ids.audio, slot)];
        rig.step(name, press, BAR_CALLS / 2);
        let release = vec![Command::ReleaseSlot(ids.audio, slot)];
        rig.step(&format!("{name} release"), release, BAR_CALLS / 2);
    }
    let toggle = vec![
        Command::SetSlotMode(ids.synth, 0, LaunchMode::Toggle),
        Command::PressSlot(ids.synth, 0),
        Command::PressSlot(ids.synth, 0),
        Command::StopClips(Some(ids.audio)),
    ];
    rig.step("toggle", toggle, BAR_CALLS / 2);
    let bar = Command::SetLaunchQuantization(Quantization::Bar);
    let scenes = vec![bar, Command::LaunchScene(1, 90)];
    rig.step("line with a tempo", scenes, BAR_CALLS * 2);
    let follow = vec![Command::LaunchScene(2, 127)];
    rig.step("line with a follow action", follow, BAR_CALLS * 8);
    let order = vec![Command::PlayLines(Some(0))];
    rig.step("lines in order", order, BAR_CALLS * 3);
    let on = vec![Command::PlayLines(None)];
    rig.step("order from the line", on, BAR_CALLS);
    rig.step("no order", vec![Command::LeaveOrder], BAR_CALLS * 2);
    rig.step("stop all", vec![Command::StopClips(None)], BAR_CALLS * 2);
    let back = vec![Command::LaunchScene(0, 127), Command::Locate(BAR * 2.0)];
    rig.step("locate the song", back, BAR_CALLS);
    rig.step(
        "arrangement",
        vec![Command::BackToArrangement],
        BAR_CALLS / 2,
    );
}

/// Changes of the graph while the song and the grid play.
fn swap(rig: &mut Rig, project: &mut Project, ids: Ids) {
    let swap = |rig: &mut Rig, name: &str, project: &Project, map: Option<Vec<_>>| {
        let mut graph = graph(project);
        graph.set_midi_ports(&["in".into()], &["out".into()]);
        if let Some(map) = map {
            graph.set_scene_map(map);
        }
        graph.set_edited_slot(ids.synth, 0);
        rig.step(name, vec![Command::SwapGraph(graph)], BAR_CALLS / 2);
    };
    swap(rig, "same graph", project, None);
    project.device_mut(ids.compressor).unwrap().params[compressor::THRESHOLD] = -12.0;
    project.lanes_mut(AutomationOwner::Master).unwrap().clear();
    project.track_mut(ids.synth).unwrap().clips.clear();
    swap(rig, "other values", project, None);
    rig.step(
        "launch after a swap",
        vec![Command::LaunchScene(0, 127)],
        250,
    );
    let mut edited = slot(
        SlotClip::Midi(midi_clip(50, true)),
        LaunchMode::Trigger,
        ClipLaunch::default(),
    );
    edited.name = "edited".into();
    project.set_slot(ids.synth, 0, Some(edited));
    swap(rig, "edited clip", project, None);
    project.move_scene(0, 1);
    let map = vec![Some(1), Some(0), Some(2), Some(3), Some(4)];
    swap(rig, "moved lines", project, Some(map));
    project.remove_track(ids.rack);
    project.remove_device(ids.limiter);
    swap(rig, "fewer tracks", project, None);
    // The tracks go to sleep.
    rig.step("silence", vec![Command::Stop], BAR_CALLS * 6);
    rig.step("play again", vec![Command::Play], BAR_CALLS * 4);
}

/// Run the script. Give one line for each step: the hash, the highest sample and the name.
fn run() -> Vec<String> {
    let (mut project, ids) = project();
    let mut rig = Rig::new(&project);
    play_song(&mut rig, ids);
    mix(&mut rig, ids);
    record(&mut rig, ids);
    launch(&mut rig, ids);
    swap(&mut rig, &mut project, ids);
    rig.lines
}

#[test]
#[ignore = "prints the fingerprints to compare two builds"]
fn print_fingerprints() {
    let lines = run();
    for line in &lines {
        println!("{line}");
    }
    assert_eq!(lines, run(), "a second run gives another output");
    let silent = lines.iter().filter(|line| line.contains(" 0.000 "));
    assert_eq!(silent.count(), 0, "a step is silent");
}
