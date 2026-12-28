//! The walk over the controls of a panel: a right-click on each one.

use egui::Order;

use super::*;
use crate::controller::LearnTarget;

/// A window that shows all controls of a panel without a scroll.
pub(super) fn large_window() -> Window {
    let mut harness = window_with(|s| s.show_browser = false);
    harness.set_size(Vec2::new(3600.0, 1900.0));
    let ctx = harness.ctx.clone();
    harness.state_mut().show_detail(DetailTab::Devices);
    harness.state_mut().set_panel_height(&ctx, 1400.0);
    frames(&mut harness, 4);
    harness
}

/// One control that a person clicks or drags.
#[derive(Debug, Clone)]
pub(super) struct Spot {
    pub name: String,
    pub rect: Rect,
}

/// Give the controls in `area` that take a click or a drag, in their order of paint.
pub(super) fn spots(harness: &Window, area: Rect) -> Vec<Spot> {
    let nodes: Vec<(Rect, egui::Role, String)> = harness
        .query_all_by(|node| node.raw_bounds().is_some())
        .map(|node| {
            let inner = node.accesskit_node();
            let label = inner.label().or_else(|| inner.value()).unwrap_or_default();
            (node.rect(), inner.role(), label)
        })
        .collect();
    let same = |a: Rect, b: Rect| (a.min - b.min).length() < 0.6 && (a.max - b.max).length() < 0.6;
    harness.ctx.viewport(|view| {
        let widgets = &view.prev_pass.widgets;
        let layers = widgets
            .layers()
            .filter(|(layer, _)| layer.order < Order::Tooltip);
        let all = layers.flat_map(|(_, list)| list);
        all.filter(|w| w.enabled && (w.sense.senses_click() || w.sense.senses_drag()))
            .filter(|w| area.contains_rect(w.interact_rect) && w.interact_rect.is_positive())
            .filter_map(|w| {
                let mut node = nodes.iter().filter(|(rect, ..)| same(*rect, w.rect));
                let found = node
                    .clone()
                    .find(|(_, role, _)| {
                        *role != egui::Role::GenericContainer && *role != egui::Role::Unknown
                    })
                    .or_else(|| node.next());
                let name = match found {
                    Some((_, egui::Role::Label, _)) => return None,
                    Some((_, role, label)) => format!("{role:?} {label}"),
                    None => "?".to_owned(),
                };
                Some(Spot {
                    name,
                    rect: w.interact_rect,
                })
            })
            .collect()
    })
}

/// The smallest size of the free area of a panel: it is not a control.
const FREE_AREA: Vec2 = Vec2::new(200.0, 100.0);

/// The start of the name of the menu item.
const ITEM: &str = "MIDI learn";

/// Right-click each control of the device panel and click its item for MIDI learn. Give the names
/// of the controls without the item that are not in the list of the exceptions, and the targets of
/// the controls with it.
pub(super) fn walk(harness: &mut Window, panel: &str) -> (Vec<String>, Vec<LearnTarget>) {
    let area = harness.state().layout_rects.1;
    walk_area(harness, panel, area)
}

/// Do a [`walk`] over the controls in `area`.
pub(super) fn walk_area(
    harness: &mut Window,
    panel: &str,
    area: Rect,
) -> (Vec<String>, Vec<LearnTarget>) {
    let (mut missing, mut found) = (Vec::new(), Vec::new());
    for spot in spots(harness, area) {
        let size = spot.rect.size();
        let is_free = spot.name == "?" && size.x >= FREE_AREA.x && size.y >= FREE_AREA.y;
        if is_free || exceptions::reason(panel, &spot.name).is_some() {
            continue;
        }
        let at = spot.rect.center();
        play(
            harness,
            ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1),
        );
        frames(harness, 1);
        let items = labels_with(harness, ITEM);
        let item = items.iter().find(|label| label.starts_with(ITEM));
        if let Some(item) = item {
            click_exact(harness, item);
            frames(harness, 1);
        }
        if let Some(target) = controller(harness).learn_waiting() {
            found.push(target);
            controller_mut(harness).cancel_learn();
        } else {
            missing.push(format!("{panel}: {} {:.0?}", spot.name, spot.rect));
            press_key(harness, Key::Escape, Modifiers::NONE);
        }
        frames(harness, 1);
    }
    (missing, found)
}
