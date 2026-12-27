//! Files and browser items that the user drops on the window.

use eframe::egui::{self, Color32, LayerId, Order};

use crate::controller::Controller;
use crate::gui::{browser, devices};

/// The label of a drag over no target: what moves and where it can go, or
/// `None` if no browser item or device moves.
pub(super) fn drag_name(ctx: &egui::Context, controller: &Controller) -> Option<String> {
    let name = if let Some(drag) = egui::DragAndDrop::payload::<browser::BrowserDrag>(ctx) {
        controller.item_name(&drag.0)
    } else {
        let drag = egui::DragAndDrop::payload::<devices::DeviceDrag>(ctx)?;
        controller.project().device(drag.0)?.name().into_owned()
    };
    Some(format!(
        "{name} · drop it on a track, a device chain, a slot or a pad"
    ))
}

/// Show a hint over the window while the user drags files over it.
pub(super) fn drop_overlay(ctx: &egui::Context) {
    let hovering = ctx.input(|input| !input.raw.hovered_files.is_empty());
    if !hovering {
        return;
    }
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, egui::Id::unique("drop")));
    let rect = ctx.content_rect();
    painter.rect_filled(rect, 0.0, Color32::from_black_alpha(180));
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "Drop audio files: on a clip slot, or anywhere for new tracks",
        egui::FontId::proportional(24.0),
        Color32::WHITE,
    );
}
