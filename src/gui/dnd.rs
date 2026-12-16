//! Drop targets that take only their own payload type.
//!
//! `egui::Response::dnd_release_payload` (egui 0.38) takes the payload out of
//! the context before it checks the type. A target that asks for another type
//! first loses the payload, and the drop does nothing. [`take`] checks the type
//! first, so a payload of another type stays for the next target.

use std::any::Any;
use std::sync::Arc;

use eframe::egui::{Context, DragAndDrop, Response};

/// Take the payload of type `T` that the user releases over `response`.
///
/// Gives `None` and keeps the payload if it has another type.
pub fn take<T: Any + Send + Sync>(response: &Response) -> Option<Arc<T>> {
    let released = response.contains_pointer() && response.ctx.input(|i| i.pointer.any_released());
    take_if(&response.ctx, released)
}

/// Take the payload of type `T` if `released` is true and the payload has that type.
fn take_if<T: Any + Send + Sync>(ctx: &Context, released: bool) -> Option<Arc<T>> {
    if released && DragAndDrop::has_payload_of_type::<T>(ctx) {
        DragAndDrop::take_payload::<T>(ctx)
    } else {
        None
    }
}

/// Tell if the user released a payload of type `A` or `B` that no target took in this frame.
///
/// Call it after all panels: egui clears the payload at the end of the frame.
pub fn dropped_nowhere<A: Any + Send + Sync, B: Any + Send + Sync>(ctx: &Context) -> bool {
    ctx.input(|i| i.pointer.any_released())
        && (DragAndDrop::has_payload_of_type::<A>(ctx)
            || DragAndDrop::has_payload_of_type::<B>(ctx))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Device;
    struct Item;

    #[test]
    fn another_type_stays_for_the_next_target() {
        let ctx = Context::default();
        DragAndDrop::set_payload(&ctx, Item);
        assert!(take_if::<Device>(&ctx, true).is_none());
        assert!(DragAndDrop::has_payload_of_type::<Item>(&ctx));
        assert!(take_if::<Item>(&ctx, true).is_some());
        assert!(!DragAndDrop::has_any_payload(&ctx));
    }

    #[test]
    fn no_take_without_a_release() {
        let ctx = Context::default();
        DragAndDrop::set_payload(&ctx, Item);
        assert!(take_if::<Item>(&ctx, false).is_none());
        assert!(DragAndDrop::has_payload_of_type::<Item>(&ctx));
    }

    #[test]
    fn egui_release_takes_any_type() {
        // The cause of the defect D1: the egui call empties the payload on a
        // type mismatch. If egui changes this, `take` can go back to it.
        let ctx = Context::default();
        DragAndDrop::set_payload(&ctx, Item);
        assert!(DragAndDrop::take_payload::<Device>(&ctx).is_none());
        assert!(!DragAndDrop::has_any_payload(&ctx));
    }
}
