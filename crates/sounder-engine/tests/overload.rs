//! An overloaded engine still takes the transport commands.
//!
//! A device that needs three times the audio time stands for a song that is
//! too heavy. The driver thread calls the engine like a sound card that is
//! late: the next block starts as soon as the last one ends.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use sounder_dsp::{Device, Instrument};
use sounder_engine::{
    BlockStatus, ChannelTarget, Command, Engine, EngineHandle, EngineSettings, PluginProvider,
    Status, TrackId, compile_with,
};
use sounder_model::{
    ChainInstrument, DeviceId, DeviceKind, DeviceModel, InstrumentModel, PluginFormat, PluginRef,
    Project,
};

const SAMPLE_RATE: f32 = 48_000.0;

/// The frames of one block: 21 ms.
const BLOCK: usize = 1_024;

/// The processing time of the slow device as a part of the audio time.
const LOAD: f64 = 3.0;

/// A device that spins for [`LOAD`] times the audio time.
struct Slow;

impl Device for Slow {
    fn set_param(&mut self, _index: usize, _value: f32) {}

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.process_frames(&mut [(left, right)]);
        (left, right)
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        let time = Duration::from_secs_f64(frames.len() as f64 / f64::from(SAMPLE_RATE) * LOAD);
        let start = Instant::now();
        while start.elapsed() < time {
            std::hint::spin_loop();
        }
    }
}

/// Gives [`Slow`] for each plugin effect.
struct SlowPlugins;

impl PluginProvider for SlowPlugins {
    fn effect(&mut self, _device: &DeviceModel, _sample_rate: u32) -> Box<dyn Device> {
        Box::new(Slow)
    }

    fn instrument(
        &mut self,
        _track: TrackId,
        _instrument: &InstrumentModel,
        _sample_rate: u32,
    ) -> Box<dyn Instrument> {
        unreachable!("the project has no plugin instrument")
    }

    fn chain_instrument(
        &mut self,
        _id: DeviceId,
        _instrument: &ChainInstrument,
        _sample_rate: u32,
    ) -> Box<dyn Instrument> {
        unreachable!("the project has no rack")
    }
}

/// Send `command` and give the first block status that `done` accepts. The
/// engine must take the command with the block after the one that runs now.
fn confirm(
    handle: &mut EngineHandle,
    blocks: &AtomicU64,
    command: Command,
    done: impl Fn(&BlockStatus) -> bool,
) -> BlockStatus {
    // Without the old messages the first match is the answer.
    while handle.pop_status().is_some() {}
    let text = format!("{command:?}");
    let sent = Instant::now();
    let before = blocks.load(Ordering::SeqCst);
    handle.send(command).expect("the queue has room");
    loop {
        let finished = blocks.load(Ordering::SeqCst);
        while let Some(status) = handle.pop_status() {
            if let Status::Block(block) = status
                && done(&block)
            {
                println!("{text}: {:.0} ms", sent.elapsed().as_secs_f64() * 1000.0);
                return block;
            }
        }
        // The block that ran at the send, and the block with the command.
        assert!(finished < before + 3, "{text} waits too long");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn an_overloaded_engine_takes_a_transport_command_with_the_next_block() {
    let mut project = Project::new();
    let track = project.add_track("heavy");
    let device = project
        .add_device(ChannelTarget::Track(track), DeviceKind::Plugin, Vec::new())
        .expect("the track takes the device");
    project.device_mut(device).expect("the new device").plugin = Some(PluginRef {
        id: "test.slow".into(),
        name: "Slow".into(),
        vendor: String::new(),
        version: String::new(),
        params: Vec::new(),
        state: None,
        favorites: Vec::new(),
        isolated: false,
        format: PluginFormat::default(),
    });
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    engine.set_graph(compile_with(&project, 48_000, &mut SlowPlugins));

    let blocks = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let driver = thread::spawn({
        let (blocks, stop) = (Arc::clone(&blocks), Arc::clone(&stop));
        move || {
            let period = Duration::from_secs_f64(BLOCK as f64 / f64::from(SAMPLE_RATE));
            let mut output = vec![0.0; BLOCK * 2];
            let mut due = Instant::now();
            while !stop.load(Ordering::SeqCst) {
                engine.process(&mut output, 2);
                blocks.fetch_add(1, Ordering::SeqCst);
                due += period;
                thread::sleep(due.saturating_duration_since(Instant::now()));
            }
        }
    });

    for round in 0..3 {
        let play = confirm(&mut handle, &blocks, Command::Play, |b| b.playing);
        assert!(play.load > 0.0);
        let heavy = confirm(&mut handle, &blocks, Command::Locate(96_000.0), |b| {
            b.start_position >= 96_000.0 || b.position >= 96_000.0
        });
        assert!(
            f64::from(heavy.load) >= LOAD * 0.99,
            "round {round}: the load tells the overload: {}",
            heavy.load
        );
        confirm(&mut handle, &blocks, Command::Stop, |b| !b.playing);
        confirm(&mut handle, &blocks, Command::Locate(0.0), |b| {
            b.position == 0.0
        });
    }
    stop.store(true, Ordering::SeqCst);
    driver.join().expect("the driver thread ends");
}
