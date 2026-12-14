//! Real-time safety tests: the engine must not allocate or free memory in `process`.
//!
//! The global allocator of this test binary stops the process if code inside
//! `assert_no_alloc` allocates.

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_engine::{Command, Engine, ToneParams};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn process_does_not_allocate() {
    let (mut engine, mut handle) = Engine::new(48_000.0, ToneParams::default());
    let mut block = vec![0.0_f32; 512 * 2];

    for i in 0..100 {
        handle
            .send(Command::SetFrequency(200.0 + i as f32))
            .unwrap();
        handle.send(Command::SetVolume(0.5)).unwrap();
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
    }
}
