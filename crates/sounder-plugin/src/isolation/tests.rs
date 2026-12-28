use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;

use sounder_core::midi::ControlKind;

use super::child::{CHILD_IDLE_POLL, CHILD_POLL, CHILD_SHORT_SLEEPS, CHILD_SPINS, child_pause};
use super::remote::wait_reply;
use super::shared_block::{IDLE, SharedBlock, control_code, control_kind};
use super::{Reply, Request, SLOTS, lag_blocks};

#[test]
fn child_sleeps_longer_when_no_block_comes() {
    assert_eq!(child_pause(1), None);
    assert_eq!(child_pause(CHILD_SPINS), Some(CHILD_POLL));
    assert_eq!(
        child_pause(CHILD_SPINS + CHILD_SHORT_SLEEPS),
        Some(CHILD_IDLE_POLL)
    );
    assert_eq!(child_pause(u32::MAX), Some(CHILD_IDLE_POLL));
}

#[test]
fn lag_covers_one_callback_and_one_block() {
    assert_eq!(lag_blocks(64), 2);
    assert_eq!(lag_blocks(512), 9);
    assert_eq!(lag_blocks(500), 9);
    assert_eq!(lag_blocks(1), 2);
    assert_eq!(lag_blocks(1 << 20), SLOTS as u32 - 1);
}

#[test]
fn control_codes_round_trip() {
    for kind in [
        ControlKind::PitchBend,
        ControlKind::Cc(74),
        ControlKind::ChannelPressure,
        ControlKind::PolyPressure(60),
        ControlKind::NoteBend(61),
        ControlKind::NoteSlide(62),
    ] {
        assert_eq!(control_kind(control_code(kind)), kind);
    }
}

#[test]
fn a_late_reply_is_skipped() {
    // The answer to request 1 comes after its timeout. Request 2 must get
    // its own answer, not the late one.
    let (tx, rx) = mpsc::channel();
    tx.send((1, Reply::State(Some(vec![1])))).unwrap();
    tx.send((2, Reply::Done)).unwrap();
    let mut late = Vec::new();
    let mut other = |id, _| late.push(id);
    let reply = wait_reply(&rx, 2, Duration::from_millis(100), &mut other).unwrap();
    assert!(matches!(reply, Reply::Done), "{reply:?}");
    assert!(wait_reply(&rx, 3, Duration::from_millis(10), &mut other).is_err());
    // The late answer is not lost: a state copy can use it.
    assert_eq!(late, [1]);
}

#[test]
fn requests_are_one_line_of_text() {
    let line = ron::to_string(&(7_u64, Request::LoadState(vec![1, 2, 3]))).unwrap();
    assert!(!line.contains('\n'));
    assert!(matches!(
        ron::from_str::<(u64, Request)>(&line).unwrap(),
        (7, Request::LoadState(bytes)) if bytes == [1, 2, 3]
    ));
}

#[test]
fn shared_block_starts_idle_and_removes_its_file() {
    let dir = sounder_test_dir::TestDir::new("block");
    let path = dir.join("block.shm");
    let shared = SharedBlock::create(&path).unwrap();
    let other = SharedBlock::open(&path).unwrap();
    assert_eq!(shared.get().slots[0].state.load(Ordering::Acquire), IDLE);
    shared.get().done.store(7, Ordering::Release);
    assert_eq!(other.get().done.load(Ordering::Acquire), 7);
    drop(other);
    drop(shared);
    assert!(!path.exists());
}
