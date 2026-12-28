//! The tabs of a device with many parameters: they show one section at a time.

use eframe::egui::{ComboBox, Id, Ui};

use super::sections::Section;
use super::{Knobs, MAX_COLUMNS};
use crate::controller::LearnTarget;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::knob_link;

/// The section count above which a menu replaces the tabs.
const TAB_LIMIT_SECTIONS: usize = 6;

/// The knob rows of the section that a tab shows.
const TAB_ROWS: usize = 2;

/// Show the tabs and the section of the selected tab. The egui memory keeps the tab at `tab_id`.
pub(super) fn show<L, A>(
    ui: &mut Ui,
    knobs: &Knobs<'_, L, A>,
    tab_id: Id,
    sections: &[Section],
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let mut tab = ui.data(|d| d.get_temp::<usize>(tab_id)).unwrap_or(0);
    tab = tab.min(sections.len() - 1);
    // A link to a knob opens its section.
    let wanted = knob_link::wanted_index(ui.ctx(), knobs.infos.len(), &knobs.target.learn);
    if let Some(index) = wanted
        && let Some(wanted) = sections.iter().position(|s| s.params.contains(&index))
    {
        tab = wanted;
    }
    ui.horizontal(|ui| select(ui, tab_id, sections, &mut tab));
    ui.data_mut(|d| d.insert_temp(tab_id, tab));
    // The tab names the section: no header. Two rows keep the box low.
    let section = &sections[tab];
    let columns = section.params.len().div_ceil(TAB_ROWS).max(MAX_COLUMNS);
    ui.horizontal_top(|ui| knobs.section(ui, section, columns, false, actions));
}

/// Show the tabs, or a menu with two arrows for many sections.
fn select(ui: &mut Ui, tab_id: Id, sections: &[Section], tab: &mut usize) {
    let name = |n: usize| {
        let name = sections[n].name;
        if name.is_empty() { "Other" } else { name }
    };
    if sections.len() <= TAB_LIMIT_SECTIONS {
        for n in 0..sections.len() {
            ui.selectable_value(tab, n, name(n));
        }
        return;
    }
    // Many sections: a menu keeps the box narrow.
    ui.label("Section");
    ComboBox::from_id_salt(tab_id)
        .selected_text(name(*tab))
        .show_ui(ui, |ui| {
            for n in 0..sections.len() {
                ui.selectable_value(tab, n, name(n));
            }
        });
    if ui.small_button("◀").hint("Previous section").clicked() {
        *tab = tab.checked_sub(1).unwrap_or(sections.len() - 1);
    }
    if ui.small_button("▶").hint("Next section").clicked() {
        *tab = (*tab + 1) % sections.len();
    }
}
