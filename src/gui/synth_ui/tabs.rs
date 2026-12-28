//! The first row of a synth panel: the page tabs, the button of a one-page synth and the signal path.

use eframe::egui::{self, RichText, Sense, Ui, pos2, vec2};

use super::MOD_PAGE_NAME;
use crate::gui::info::Hint;
use crate::gui::label_font;

/// Show the page tabs: one tab for each (page, name) of `pages` in their
/// order. A click selects the page in `page`.
pub fn tabs(ui: &mut Ui, page: &mut usize, pages: &[(usize, &str)]) {
    tabs_in(ui, page, pages, false);
}

/// Show the page tabs (see [`tabs`]), with `capitals` in bold capitals. The
/// names for screen readers and the window tools stay as in `pages`.
pub fn tabs_in(ui: &mut Ui, page: &mut usize, pages: &[(usize, &str)], capitals: bool) {
    for &(index, name) in pages {
        let text = if capitals {
            RichText::new(name.to_uppercase())
                .strong()
                .extra_letter_spacing(0.6)
        } else {
            RichText::new(name).strong()
        };
        let selected = *page == index;
        let response = ui.selectable_label(selected, text);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::accesskit::Role::Tab, true, selected, name)
        });
        if response
            .hint_with(|| format!("Show the page {name}"))
            .clicked()
        {
            *page = index;
        }
    }
}

/// Show the page tabs in module groups (see [`tabs`]) with a separator
/// between two groups.
pub fn module_tabs(ui: &mut Ui, page: &mut usize, groups: &[Vec<(usize, &str)>]) {
    for (n, group) in groups.iter().enumerate() {
        if n > 0 {
            ui.separator();
        }
        tabs(ui, page, group);
    }
}

/// Show the signal path of a synth: the `modules` from the left with a line
/// between them. Module `lit` (the module of the open page) has the accent
/// color. The path shows only if the row has the room for it, and `room`
/// points more for a control at the end of the row.
pub fn signal_path(ui: &mut Ui, modules: &[&str], lit: Option<usize>, room: f32) {
    let font = label_font(ui.style());
    let visuals = ui.visuals();
    let (accent, weak) = (visuals.selection.stroke.color, visuals.weak_text_color());
    let galleys: Vec<_> = modules
        .iter()
        .enumerate()
        .map(|(n, name)| {
            let color = if lit == Some(n) { accent } else { weak };
            ui.painter()
                .layout_no_wrap((*name).to_owned(), font.clone(), color)
        })
        .collect();
    const DASH: f32 = 10.0;
    let width: f32 = galleys.iter().map(|g| g.size().x + 2.0 * DASH).sum::<f32>() - DASH;
    if ui.available_width() < width + 8.0 + room {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(width, 14.0), Sense::hover());
    let painter = ui.painter();
    let mut x = rect.left();
    let y = rect.center().y;
    for (n, galley) in galleys.into_iter().enumerate() {
        if n > 0 {
            painter.hline(x..=x + DASH * 1.5, y, egui::Stroke::new(1.0, weak));
            x += 2.0 * DASH;
        }
        let size = galley.size();
        if lit == Some(n) {
            painter.circle_filled(pos2(x + size.x / 2.0, rect.bottom()), 1.5, accent);
        }
        painter.galley(pos2(x, y - size.y / 2.0), galley, accent);
        x += size.x;
    }
}

/// Show the button of a one-page synth that opens its Mod page (`Mod ▸`)
/// or goes back to the panel (`◂ Panel`).
pub(super) fn one_page_button(ui: &mut Ui, page: &mut usize, mod_page: Option<usize>) {
    let Some(mod_page) = mod_page else { return };
    let on_mod = *page == mod_page;
    let (text, to, hint) = if on_mod {
        ("◂ Panel", 0, "Go back to the panel")
    } else {
        (
            "Mod ▸",
            mod_page,
            "Show the Mod page: the routes and the modulators",
        )
    };
    let response = ui.selectable_label(on_mod, RichText::new(text).strong());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Tab, true, on_mod, MOD_PAGE_NAME)
    });
    if response.hint(hint).clicked() {
        *page = to;
    }
}
