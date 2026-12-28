//! The MIDI and key connections of a control.

use crate::controller::{Controller, LearnTarget};

/// Give the controller number of the MIDI learn connection of `target`, if one exists.
pub(super) fn learned_cc(controller: &Controller, target: LearnTarget) -> Option<u8> {
    controller
        .learned()
        .iter()
        .find(|(_, t)| *t == target)
        .map(|((_, cc), _)| *cc)
}

/// Give the mapping mark of a control: `CC 74` for a MIDI connection,
/// `Key Q` for a key mapping, `…` while learn waits, else empty.
pub(super) fn learn_mark(controller: &Controller, target: LearnTarget) -> String {
    if controller.learn_waiting() == Some(target) || controller.key_learn_waiting() == Some(target)
    {
        return "…".to_owned();
    }
    let cc = learned_cc(controller, target).map(|cc| format!("CC {cc}"));
    let key = controller
        .mapped_key(target)
        .map(|key| format!("Key {key}"));
    match (cc, key) {
        (Some(cc), Some(key)) => format!("{cc} · {key}"),
        (cc, key) => cc.or(key).unwrap_or_default(),
    }
}
