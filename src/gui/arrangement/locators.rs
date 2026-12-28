//! The locators in the ruler.

use eframe::egui::{Align2, Id, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use sounder_core::time::TimeSignature;
use sounder_model::Locator;

use super::ArrangementUi;
use crate::controller::Controller;
use crate::gui::actions::{Action, SongAction};
use crate::gui::edge_scroll::shown_part;
use crate::gui::info::Hint;
use crate::gui::label_font;
use crate::gui::theme::{Palette, on_color};

/// The longest name of a locator in the ruler, in characters.
const NAME_CHARS: usize = 14;

/// Draw the locators in the ruler at `rect`. A click on a locator goes to it, a drag
/// moves it, and the context menu renames or removes it.
pub(super) fn locators(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let signature = controller.settings().time_signature;
    for (index, locator) in controller.project().song().locators.iter().enumerate() {
        let drag = state.drags.locator.filter(|(dragged, _)| *dragged == index);
        let x = state.view.x_of(drag.map_or(locator.tick, |(_, tick)| tick));
        // A dragged locator stays while the drag scrolls it out of the view.
        if drag.is_none() && (x < rect.left() - 100.0 || x > rect.right()) {
            continue;
        }
        let flag = paint_flag(ui, rect, x, &locator.name);
        let response = ui
            .interact(
                shown_part(flag, rect),
                Id::unique(("locator", index)),
                Sense::click_and_drag(),
            )
            .hint_with(|| {
                format!(
                    "{}: click to go there, drag to move, right-click to rename or remove",
                    locator.name
                )
            });
        if response.clicked() {
            actions.push(SongAction::GoToLocator(index).into());
        }
        move_locator(state, signature, (index, locator), &response, actions);
        if response.secondary_clicked() {
            state.menus.locator_name = locator.name.clone();
        }
        response.context_menu(|ui| locator_menu(ui, &mut state.menus.locator_name, index, actions));
    }
}

/// Paint the flag of a locator at `x` with its name and its line. Give the place of the flag.
fn paint_flag(ui: &Ui, rect: Rect, x: f32, name: &str) -> Rect {
    let name: String = name.chars().take(NAME_CHARS).collect();
    let flag = Rect::from_min_size(
        Pos2::new(x, rect.top() + 1.0),
        Vec2::new(8.0 + 6.0 * name.chars().count() as f32, 12.0),
    );
    let color = Palette::of_ui(ui).locator;
    let painter = ui.painter_at(rect);
    painter.rect_filled(flag, 2.0, color);
    painter.vline(x, rect.y_range(), Stroke::new(1.5, color));
    painter.text(
        flag.left_center() + Vec2::new(3.0, 0.0),
        Align2::LEFT_CENTER,
        name,
        label_font(ui.style()),
        on_color(color),
    );
    flag
}

/// Move a locator with a drag.
fn move_locator(
    state: &mut ArrangementUi,
    signature: TimeSignature,
    (index, locator): (usize, &Locator),
    response: &Response,
    actions: &mut Vec<Action>,
) {
    if response.drag_started() {
        state.drags.locator = Some((index, locator.tick));
    }
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let tick = state.grid.snapped(state.view.drag_tick(pointer), signature);
        state.drags.locator = Some((index, tick));
    }
    if response.drag_stopped()
        && let Some((dragged, tick)) = state.drags.locator.take()
    {
        actions.push(SongAction::MoveLocator(dragged, tick).into());
    }
}

/// The menu of a locator with its `name` field.
fn locator_menu(ui: &mut Ui, name: &mut String, index: usize, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.text_edit_singleline(name);
        if ui.button("Rename").clicked() {
            actions.push(SongAction::RenameLocator(index, name.clone()).into());
            ui.close();
        }
    });
    if ui.button("Remove locator").clicked() {
        actions.push(SongAction::RemoveLocator(index).into());
        ui.close();
    }
}
