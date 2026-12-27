//! Drop targets that take only their own payload type, and show what a drop does.
//!
//! `egui::Response::dnd_release_payload` (egui 0.38) takes the payload out of
//! the context before it checks the type. A target that asks for another type
//! first loses the payload, and the drop does nothing. [`take`] checks the type
//! first, so a payload of another type stays for the next target.
//!
//! While the user drags a browser item or a device, each target calls
//! [`target`] with the plan of the drop. All targets that take the item show a
//! light frame. The target under the pointer shows a strong frame, or a red
//! frame if it does not take the item. [`show_label`] shows the plan or the
//! reason next to the pointer.

use std::any::Any;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, DragAndDrop, Id, Order, Rect, Response, Stroke, StrokeKind, Ui,
};

use sounder_model::ChainRef;

use super::actions::{Action, DeviceAction, SoundAction};
use super::browser::BrowserDrag;
use super::devices::DeviceDrag;
use crate::controller::{Controller, DropPlan, Place};

/// The width of the light frame of a target that takes the dragged item.
const LIGHT_STROKE: f32 = 1.0;

/// The width of the frame of the target under the pointer.
const STRONG_STROKE: f32 = 2.5;

/// The color of a target that does not take the dragged item.
const REFUSE_COLOR: Color32 = Color32::from_rgb(220, 70, 60);

/// The text of the target under the pointer in this frame.
#[derive(Debug, Clone, Default)]
struct Hint {
    text: String,
    ok: bool,
}

/// The ID of the [`Hint`] in the egui memory.
fn hint_id() -> Id {
    Id::unique("sounder drop hint")
}

/// Show the drop frame of a target while the user drags a payload of type `T`.
///
/// `plan` gives what a drop does, or the reason why the target does not take
/// the item. It runs only during a drag. The first target under the pointer
/// in a frame keeps the label text: inner targets come before the boxes
/// around them.
pub fn target<T: Any + Send + Sync>(
    ui: &Ui,
    response: &Response,
    plan: impl FnOnce(&T) -> Result<DropPlan, String>,
) {
    let Some(payload) = DragAndDrop::payload::<T>(&response.ctx) else {
        return;
    };
    show_frame(
        ui,
        response.rect,
        response.contains_pointer(),
        plan(&payload),
    );
}

/// Show the frame of a target at `rect`, and keep the label text if the pointer is over it.
fn show_frame(ui: &Ui, rect: Rect, over: bool, plan: Result<DropPlan, String>) {
    let ctx = ui.ctx();
    let free = over && ctx.data(|d| d.get_temp::<Hint>(hint_id()).is_none());
    let color = ui.visuals().selection.stroke.color;
    let stroke = match (&plan, free) {
        (Ok(_), true) => Stroke::new(STRONG_STROKE, color),
        (Err(_), true) => Stroke::new(STRONG_STROKE, REFUSE_COLOR),
        (Ok(_), false) => Stroke::new(LIGHT_STROKE, color.gamma_multiply(0.6)),
        (Err(_), false) => return,
    };
    ui.painter()
        .rect_stroke(rect.shrink(1.0), 2.0, stroke, StrokeKind::Inside);
    if free {
        set_label(ctx, plan);
    }
}

/// Keep the label text of the target under the pointer for [`show_label`].
pub fn set_label(ctx: &Context, plan: Result<DropPlan, String>) {
    let hint = match plan {
        Ok(plan) => Hint {
            text: plan.doing,
            ok: true,
        },
        Err(reason) => Hint {
            text: reason,
            ok: false,
        },
    };
    ctx.data_mut(|d| d.insert_temp(hint_id(), hint));
}

/// Make `response` a target for browser items: a drop puts the item at `place`.
///
/// Give `true` if an item was dropped.
pub fn item_target(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    place: Place,
    actions: &mut Vec<Action>,
) -> bool {
    target::<BrowserDrag>(ui, response, |drag| {
        controller.plan_item_drop(&drag.0, place)
    });
    match take::<BrowserDrag>(response) {
        Some(drag) => {
            actions.push(SoundAction::Use(drag.0.clone(), place).into());
            true
        }
        None => false,
    }
}

/// Make `response` a target for devices: a drop moves the device to
/// `position` of `chain` (`None`: the end). Ctrl at the drop makes a copy.
///
/// Give `true` if a device was dropped.
pub fn device_target(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    chain: ChainRef,
    position: Option<usize>,
    actions: &mut Vec<Action>,
) -> bool {
    let copy = ui.input(|i| i.modifiers.command);
    target::<DeviceDrag>(ui, response, |drag| {
        controller.plan_device_drop(drag.0, chain, position, copy)
    });
    match take::<DeviceDrag>(response) {
        Some(drag) => {
            actions.push(
                DeviceAction::MoveToChain {
                    device: drag.0,
                    chain,
                    position,
                    copy,
                }
                .into(),
            );
            true
        }
        None => false,
    }
}

/// Show the label of the drag next to the pointer: the plan of the target
/// under the pointer, or `idle` when no target is there.
///
/// Call it once per frame after all panels. It clears the text of the frame.
/// It shows nothing when no drag runs, so it adds no repaints.
pub fn show_label(ctx: &Context, idle: impl FnOnce() -> Option<String>) {
    let hint = ctx.data_mut(|d| d.remove_temp::<Hint>(hint_id()));
    if !DragAndDrop::has_any_payload(ctx) {
        return;
    }
    let Some(pointer) = ctx.pointer_hover_pos() else {
        return;
    };
    let (text, ok) = match hint {
        Some(hint) => (hint.text, hint.ok),
        None => match idle() {
            Some(text) => (text, true),
            None => return,
        },
    };
    egui::Area::new(Id::unique("sounder drop label"))
        .order(Order::Tooltip)
        .fixed_pos(pointer + egui::vec2(16.0, 18.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(360.0);
                let text = egui::RichText::new(text);
                ui.label(if ok { text } else { text.color(REFUSE_COLOR) });
            });
        });
}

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
    fn first_target_under_the_pointer_keeps_the_label() {
        let ctx = Context::default();
        let plan = |text: &str| {
            Ok(DropPlan {
                doing: text.into(),
                done: text.into(),
            })
        };
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(10.0, 10.0));
            show_frame(ui, rect, false, plan("away"));
            show_frame(ui, rect, true, Err("no".into()));
            show_frame(ui, rect, true, plan("outer box"));
        });
        // The test draws nothing on a screen: drop the font texture.
        output.textures_delta.clear();
        let hint = ctx.data(|d| d.get_temp::<Hint>(hint_id())).unwrap();
        assert_eq!(hint.text, "no");
        assert!(!hint.ok);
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
