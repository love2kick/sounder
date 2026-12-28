//! The route list of the Mod kit: one row for each route.

use eframe::egui::{self, ComboBox, DragValue, RichText, Ui};
use sounder_dsp::ParamInfo;
use sounder_modkit::{Route, Source, Target};
use sounder_ui::cell;
use sounder_ui::format::{SIGNED_PERCENT_CHARS, signed_percent};

use crate::gui::actions::{Action, SynthAction};
use crate::gui::info::Hint;
use crate::gui::mod_kit::KitView;

/// Show the route list: one row for each route with its source, target,
/// amount, polarity, curve, aux source and on switch.
pub(super) fn route_list(ui: &mut Ui, view: &KitView<'_>, actions: &mut Vec<Action>) {
    let routes = &view.mods().routes;
    if routes.is_empty() {
        ui.weak("No routes. Drag a source onto a knob, or add a route here.");
    }
    egui::ScrollArea::vertical()
        .id_salt(("kit routes", view.owner))
        .max_height(170.0)
        .show(ui, |ui| {
            egui::Grid::new(("kit route grid", view.owner))
                .num_columns(7)
                .striped(true)
                .show(ui, |ui| {
                    for header in ["Source", "Target", "Amount", "±", "Curve", "Aux", ""] {
                        ui.label(RichText::new(header).small().strong());
                    }
                    ui.end_row();
                    for (index, route) in routes.iter().enumerate() {
                        route_row(ui, view, index, *route, actions);
                        ui.end_row();
                    }
                });
        });
    let first_target = (0..view.place.infos.len()).find(|i| view.place.kit.is_target(*i));
    if let Some(target) = first_target
        && ui
            .button("+ Route")
            .hint("Add a route from LFO 1. Change its source and target in the list.")
            .clicked()
    {
        actions.push(Action::Synth(SynthAction::AddModRoute(
            view.owner,
            Route::new(Source::Lfo(0), target as u16, 0.25),
        )));
    }
}

/// Show one row of the route list.
fn route_row(
    ui: &mut Ui,
    view: &KitView<'_>,
    index: usize,
    route: Route,
    actions: &mut Vec<Action>,
) {
    source_menu(ui, view, ("source", index), route.source, false, |source| {
        view.edit(actions, |m| {
            m.routes[index].source = source;
            view.place.kit.add_modulators(m, source);
        });
    });
    target_menu(ui, view, index, route.target, actions);
    ui.horizontal(|ui| {
        let mut amount = route.amount;
        let text = signed_percent(route.amount);
        let slider = cell::slider_cell(ui, &mut amount, -1.0..=1.0, &text, SIGNED_PERCENT_CHARS);
        if slider.changed() {
            view.edit(actions, |m| m.routes[index].amount = amount);
        }
        if slider.double_clicked() {
            view.edit(actions, |m| m.routes[index].amount = 0.0);
        }
    });
    let mut bipolar = route.bipolar;
    if ui.checkbox(&mut bipolar, "").changed() {
        view.edit(actions, |m| m.routes[index].bipolar = bipolar);
    }
    let mut curve = route.curve;
    let drag = DragValue::new(&mut curve)
        .range(-1.0..=1.0)
        .speed(0.01)
        .fixed_decimals(2);
    // `-1.00`.
    if cell::drag_box(ui, drag, 5)
        .hint("The curve of the source: up from 0 moves fast at the start")
        .changed()
    {
        view.edit(actions, |m| m.routes[index].curve = curve);
    }
    source_menu(ui, view, ("aux", index), route.aux, true, |aux| {
        view.edit(actions, |m| {
            m.routes[index].aux = aux;
            view.place.kit.add_modulators(m, aux);
        });
    });
    ui.horizontal(|ui| route_switches(ui, view, index, route, actions));
}

/// Show the on switch and the remove button of route `index`.
fn route_switches(
    ui: &mut Ui,
    view: &KitView<'_>,
    index: usize,
    route: Route,
    actions: &mut Vec<Action>,
) {
    let mut on = route.on;
    if ui.checkbox(&mut on, "On").changed() {
        view.edit(actions, |m| m.routes[index].on = on);
    }
    if ui.small_button("🗑").hint("Remove the route").clicked() {
        view.edit(actions, |m| m.remove_route(index));
    }
}

/// Show a menu of the sources of the synth. `off` adds the item "None".
fn source_menu(
    ui: &mut Ui,
    view: &KitView<'_>,
    salt: (&str, usize),
    current: Source,
    off: bool,
    mut pick: impl FnMut(Source),
) {
    let text = if current == Source::Off {
        "None"
    } else {
        view.name(current)
    };
    ComboBox::from_id_salt(("kit source", view.owner, salt))
        .width(96.0)
        .selected_text(text)
        .show_ui(ui, |ui| {
            if off
                && ui
                    .selectable_label(current == Source::Off, "None")
                    .clicked()
            {
                pick(Source::Off);
            }
            for source in view.place.kit.sources() {
                if ui
                    .selectable_label(current == source, view.name(source))
                    .clicked()
                {
                    pick(source);
                }
            }
        });
}

/// Show the menu of the targets of route `index`: the parameters that the
/// synth modulates and the amounts of the other routes.
fn target_menu(
    ui: &mut Ui,
    view: &KitView<'_>,
    index: usize,
    current: Target,
    actions: &mut Vec<Action>,
) {
    let infos: &[ParamInfo] = view.place.infos;
    let text = match current {
        Target::Param(param) => infos
            .get(usize::from(param))
            .map_or("?".to_owned(), |i| i.name.to_owned()),
        Target::Route(other) => format!("Route {} amount", other + 1),
    };
    ComboBox::from_id_salt(("kit target", view.owner, index))
        .width(140.0)
        .selected_text(text)
        .show_ui(ui, |ui| {
            for (param, info) in infos.iter().enumerate() {
                if view.place.kit.is_target(param) {
                    let target = Target::Param(param as u16);
                    if ui.selectable_label(current == target, info.name).clicked() {
                        view.edit(actions, |m| m.routes[index].target = target);
                    }
                }
            }
            ui.separator();
            for other in (0..view.mods().routes.len()).filter(|o| *o != index) {
                let target = Target::Route(other as u16);
                let name = format!("Route {} amount", other + 1);
                if ui.selectable_label(current == target, name).clicked() {
                    view.edit(actions, |m| m.routes[index].target = target);
                }
            }
        });
}
