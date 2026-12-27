//! The edit keys of the graph of a Sounder Patch.
//!
//! The keys belong to the graph while the pointer is on it. A graph can be in a
//! window over another view, and the window shows after the views. So the
//! main window holds the keys for the graph at the start of the frame
//! ([`hold`]): Delete then does not remove the selected clip or track too.

use eframe::egui::{Context, Id, Key, Modifiers};

use super::has_keys;

/// The edit keys that the user pressed in one frame.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Keys {
    /// Delete or Backspace.
    pub delete: bool,
    /// Ctrl+A.
    pub all: bool,
    /// Ctrl+C.
    pub copy: bool,
    /// Ctrl+X.
    pub cut: bool,
    /// Ctrl+V.
    pub paste: bool,
    /// Ctrl+D.
    pub duplicate: bool,
}

/// The ID of the held keys in the egui memory.
fn held_id() -> Id {
    Id::unique("patch graph keys")
}

/// Hold the edit keys of this frame for the graph under the pointer. Call this before
/// the views and the shortcuts read the keys.
pub fn hold(ctx: &Context) {
    if !has_keys(ctx) {
        return;
    }
    let keys = ctx.input_mut(|input| Keys {
        delete: input.consume_key(Modifiers::NONE, Key::Delete)
            | input.consume_key(Modifiers::NONE, Key::Backspace),
        all: input.consume_key(Modifiers::COMMAND, Key::A),
        copy: input.consume_key(Modifiers::COMMAND, Key::C),
        cut: input.consume_key(Modifiers::COMMAND, Key::X),
        paste: input.consume_key(Modifiers::COMMAND, Key::V),
        duplicate: input.consume_key(Modifiers::COMMAND, Key::D),
    });
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(held_id(), (pass, keys)));
}

/// Take the keys that [`hold`] keeps for this frame. The graph under the pointer
/// calls this.
pub(super) fn take(ctx: &Context) -> Keys {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let held = d.get_temp::<(u64, Keys)>(held_id());
        d.remove::<(u64, Keys)>(held_id());
        held.filter(|(held, _)| *held == pass)
    })
    .map_or_else(Keys::default, |(_, keys)| keys)
}
