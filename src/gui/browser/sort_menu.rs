//! The line over the browser list: the number of results and the menu "Sort".

use eframe::egui::{Align, ComboBox, Label, Layout, TextStyle, Ui, vec2};

use super::super::{SounderApp, Toast, ToastUndo};
use crate::browser::BrowserItem;
use crate::browser::sort::SortOrder;
use crate::browser::uses::Uses;
use crate::controller::NoticeKind;
use crate::gui::actions::{Action, BrowserAction, DeviceAction, RackAction};
use crate::gui::info::Hint;
use crate::settings::Settings;

/// Show the line. `results` is the number of results of a search, or `None` without a search.
///
/// The line has the same height with and without a search, and the menu has the width of its
/// longest text. Thus a search or another order moves no row.
pub fn line(ui: &mut Ui, settings: &Settings, results: Option<usize>, actions: &mut Vec<Action>) {
    let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
        menu(ui, settings, actions);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| match results {
            None => {
                ui.add(Label::new("Sort").truncate());
            }
            Some(count) => {
                let noun = if count == 1 { "result" } else { "results" };
                ui.add(Label::new(format!("{count} {noun}")).truncate())
                    .hint("Enter or Down in the search field goes to the list");
            }
        });
    });
}

/// Show the menu with the orders and "Reset the use counts".
fn menu(ui: &mut Ui, settings: &Settings, actions: &mut Vec<Action>) {
    let current = settings.browser_sort;
    let font = TextStyle::Button.resolve(ui.style());
    let widths = SortOrder::ALL.map(|order| {
        let text = order.label().to_owned();
        let color = ui.visuals().text_color();
        ui.painter()
            .layout_no_wrap(text, font.clone(), color)
            .size()
            .x
    });
    let spacing = ui.spacing();
    let width = widths.into_iter().fold(0.0, f32::max)
        + spacing.icon_width
        + spacing.icon_spacing
        + 2.0 * spacing.button_padding.x;
    let shown = ComboBox::from_id_salt("browser sort")
        .width(width.ceil())
        .selected_text(current.label())
        .show_ui(ui, |ui| {
            for order in SortOrder::ALL {
                let choice = ui.selectable_label(order == current, order.label());
                if choice.hint(order.hint()).clicked() {
                    actions.push(BrowserAction::Sort(order).into());
                }
            }
            ui.separator();
            let count = settings.browser_uses.as_ref().map_or(0, Uses::len);
            let reset =
                ui.add_enabled(count > 0, eframe::egui::Button::new("Reset the use counts"));
            let hint = "Forget what you used most and last. \"Recent\" and the favorites stay";
            if reset.hint(hint).clicked() {
                actions.push(BrowserAction::ResetUses.into());
            }
        });
    let hint = format!("Sort the lists of the browser. Now: {}", current.hint());
    shown.response.hint(hint);
}

/// Give the effect that `action` of a "+" menu adds to the song, for the use counts. The
/// menus and windows for instruments use the items of the browser.
///
/// A preset is not there: a click in the preset list of a synth only lets the user hear it.
pub fn added_item(action: &Action) -> Option<BrowserItem> {
    match action {
        Action::Device(DeviceAction::Insert(_, _, choice))
        | Action::Device(DeviceAction::Replace(_, choice))
        | Action::Rack(RackAction::InsertDevice(_, _, choice)) => {
            Some(BrowserItem::Effect(choice.clone()))
        }
        _ => None,
    }
}

impl SounderApp {
    /// Count an item that the user added to the song or kept after a try.
    pub(in crate::gui) fn item_added(&mut self, item: &BrowserItem) {
        let key = item.key();
        self.update_settings(move |s| s.add_recent(key.clone()));
    }

    /// Sort the lists of the browser.
    pub(in crate::gui) fn sort_browser(&mut self, order: SortOrder) {
        self.update_settings(move |s| s.browser_sort = order);
        // The same order again sorts with the counts of now.
        self.browser.renew_order();
    }

    /// Replace the use counts of the browser. Tell with an "Undo" if they go away.
    pub(in crate::gui) fn set_browser_uses(&mut self, uses: Uses) {
        let old = self.settings.saved().browser_uses.clone();
        let old = old.unwrap_or_default();
        self.update_settings(|s| s.browser_uses = Some(uses.clone()));
        self.browser.renew_order();
        if uses.len() == 0 && old.len() > 0 {
            self.toasts.put(Toast {
                text: "Use counts of the browser removed".to_owned(),
                kind: NoticeKind::Info,
                clip: None,
                undo: Some(ToastUndo::BrowserUses(old)),
                hold: false,
                until: None,
                near: None,
            });
        }
    }
}
