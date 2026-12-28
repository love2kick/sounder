use sounder_core::time::TimeSignature;
use sounder_model::SlotState;

use super::session::{SESSION_COLUMN, cell, slot_mark};

use super::*;

#[test]
fn voice_text_has_singular_and_plural() {
    assert_eq!(super::voices_text(1), "1 voice");
    assert_eq!(super::voices_text(0), "0 voices");
    assert_eq!(super::voices_text(4), "4 voices");
}

#[test]
fn cell_has_fixed_width() {
    assert_eq!(cell("ab").chars().count(), SESSION_COLUMN);
    assert_eq!(cell(&"x".repeat(40)).chars().count(), SESSION_COLUMN);
    assert!(cell(&"x".repeat(40)).ends_with(' '));
}

#[test]
fn each_slot_state_has_its_own_mark() {
    let states = [
        SlotState::Empty,
        SlotState::Stopped,
        SlotState::Queued,
        SlotState::Playing,
        SlotState::Stopping,
        SlotState::Recording,
    ];
    let marks: std::collections::HashSet<_> = states.into_iter().map(slot_mark).collect();
    assert_eq!(marks.len(), states.len());
}

#[test]
fn follow_text_uses_bars_beats_or_ticks() {
    use sounder_model::{FollowAction, FollowKind};

    let four = TimeSignature::default();
    let three = TimeSignature::new(3, 4).unwrap();
    let follow = |time, chance_a| FollowAction {
        a: FollowKind::Next,
        b: FollowKind::Stop,
        chance_a,
        time,
        linked: false,
    };
    assert_eq!(
        follow_text(&follow(7_680.0, 1.0), four),
        "next after 2 bars"
    );
    assert_eq!(
        follow_text(&follow(3_840.0, 1.0), three),
        "next after 4 beats"
    );
    assert_eq!(
        follow_text(&follow(100.0, 0.75), four),
        "next 75 % / stop after 100 ticks"
    );
}
