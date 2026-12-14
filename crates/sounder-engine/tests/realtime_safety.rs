//! Real-time safety tests: the engine must not allocate or free memory in `process`.
//!
//! The global allocator of this test binary stops the process if code inside
//! `assert_no_alloc` allocates.

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_core::time::TimeSignature;
use sounder_engine::{Command, Engine, EngineSettings, LoopRange};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn process_does_not_allocate() {
    let (mut engine, mut handle) = Engine::new(48_000.0, &EngineSettings::default());
    let mut block = vec![0.0_f32; 512 * 2];
    let signature = TimeSignature::new(7, 8).unwrap();
    let loop_range = LoopRange::new(0.0, 1_920.0).unwrap();

    handle.send(Command::Play).unwrap();
    for i in 0..200 {
        handle
            .send(Command::SetFrequency(200.0 + i as f32))
            .unwrap();
        handle.send(Command::SetVolume(0.5)).unwrap();
        if i == 50 {
            handle.send(Command::SetTempo(171.0)).unwrap();
            handle.send(Command::SetTimeSignature(signature)).unwrap();
            handle.send(Command::SetLoopRange(loop_range)).unwrap();
            handle.send(Command::SetLoopEnabled(true)).unwrap();
        }
        if i == 150 {
            handle.send(Command::Stop).unwrap();
            handle.send(Command::Locate(960.0)).unwrap();
            handle.send(Command::Play).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
    }
}
