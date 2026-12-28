//! One control: the knob or the menu of a parameter with its modulations, its map modes and its menu.

use eframe::egui::{self, Id, Response, Ui};
use sounder_dsp::ParamInfo;

use super::Knobs;
use super::continuous::{continuous, turned};
use super::control_menu::{card_item, control_menu, macro_menu};
use super::effect::{ceiling_is_true_peak, inactive};
use super::learn::learn_mark;
use super::sections::short_name;
use super::stepped::{stepped, switches, switches_fit};
use crate::controller::LearnTarget;
use crate::gui::actions::{Action, MidiAction, ModulationAction, PluginAction};
use crate::gui::info::Hint;
use crate::gui::{knob_link, mod_card, mod_colors, mod_steps};

/// The opacity of a control that has no effect now but still works.
const DIM: f32 = 0.45;

impl<'a, L, A> Knobs<'a, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the control of parameter `index`: a knob, or a menu for steps.
    /// `section` is the name that the label leaves out. Give the response of
    /// the control, or `None` if the parameter does not exist.
    pub fn control(
        &self,
        ui: &mut Ui,
        index: usize,
        section: &str,
        actions: &mut Vec<Action>,
    ) -> Option<Response> {
        self.control_as(ui, index, section, None, actions)
    }

    /// Show the control of parameter `index` with the knob label `label`
    /// (see [`Self::control`]).
    pub fn control_labeled(
        &self,
        ui: &mut Ui,
        index: usize,
        label: &str,
        actions: &mut Vec<Action>,
    ) -> Option<Response> {
        self.control_as(ui, index, "", Some(label), actions)
    }

    /// Show the control of parameter `index` with the label `label`, or
    /// its name without `section`.
    fn control_as(
        &self,
        ui: &mut Ui,
        index: usize,
        section: &str,
        label: Option<&str>,
        actions: &mut Vec<Action>,
    ) -> Option<Response> {
        let info = self.infos.get(index)?;
        let value = self.values[index];
        let id = self.id_salt.with(index);
        // A knob out of view takes its place and its name for the window
        // tools, and skips the texts, the rules and the paint.
        let size = self.size(ui, index);
        let cell = egui::Rect::from_min_size(ui.cursor().min, size);
        let learn = (self.target.learn)(index);
        if !ui.is_rect_visible(cell) && ui.data(|d| d.get_temp::<String>(id.with("text")).is_none())
        {
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
            if let Some(learn) = learn {
                knob_link::mark(ui, rect, learn);
            }
            response.widget_info(|| {
                egui::WidgetInfo::slider(true, f64::from(info.to_normalized(value)), info.name)
            });
            return Some(response);
        }
        let action = |value| (self.target.action)(index, value);
        let enabled = !inactive(self.infos, self.values, index);
        let reason = self.reasons.and_then(|reasons| reasons(index));
        let routes = mod_card::routes(ui, self.controller, self.kit, index, learn);
        let is_list = !info.steps.is_empty();
        let name = match (label, self.names.and_then(|names| names.get(index))) {
            (Some(label), _) => std::borrow::Cow::Borrowed(label),
            (None, Some(name)) => std::borrow::Cow::Borrowed(name.as_str()),
            (None, None) => short_name(info.name, section),
        };
        let mut mark = learn.map_or_else(String::new, |learn| learn_mark(self.controller, learn));
        if ceiling_is_true_peak(self.infos, self.values, index) {
            // The limiter in the true-peak mode: the ceiling is a true peak.
            mark = if mark.is_empty() {
                "dBTP".to_owned()
            } else {
                format!("dBTP {mark}")
            };
        }
        let mut response = ui
            .add_enabled_ui(enabled, |ui| {
                // A disabled control is dim already.
                if reason.is_some() && enabled {
                    ui.multiply_opacity(DIM);
                }
                if info.steps.is_empty() {
                    continuous(
                        ui,
                        id,
                        info,
                        (&name, &mark),
                        self.look,
                        value,
                        &routes,
                        &action,
                        actions,
                    )
                } else if self.look.switches && switches_fit(ui, info, size) {
                    switches(ui, info, &name, size, value, &action, actions)
                } else {
                    let name = if self.look.bare { "" } else { &name };
                    stepped(ui, id, info, name, &mark, size, value, &action, actions)
                }
            })
            .inner;
        if !info.steps.is_empty()
            && let Some(step) = turned(ui, &response, id, info, value)
        {
            actions.push(action(step));
        }
        if let Some(reason) = reason {
            // Only under the pointer: the first hover text is the name of a menu.
            response = response.hint_with(|| reason);
            if !enabled {
                response = response.why(reason);
            }
        }
        let favorite = self
            .target
            .favorites_of
            .map(|owner| (owner, self.target.favorites.contains(&index)));
        let bars = is_list.then(|| {
            if !routes.is_empty() {
                response = response
                    .clone()
                    .hint_with(|| mod_steps::hint(info, value, &routes));
            }
            let counts = (routes.len(), info.steps.len());
            mod_steps::Bars::of_list(ui, id, &response, cell.bottom(), counts)
        });
        if is_list {
            if mod_card::takes_drag(ui, id, &routes) || self.is_mapped(learn) {
                response = mod_steps::cover(ui, response, id);
            }
            if let Some(kit) = self.kit {
                mod_steps::refuse_source(ui, kit, &response);
            }
        }
        let spot = mod_card::Spot {
            id,
            info,
            response: &response,
            bars: bars.as_ref(),
            position: info.to_normalized(value),
            style: self.look.style,
        };
        let ring = mod_card::knob(ui, &spot, &routes, self.kit, actions);
        if !is_list {
            let connected = self.kit.is_some_and(|kit| {
                crate::gui::mod_kit::take_source(ui, kit, &response, (id, index), actions)
            });
            if ring || connected {
                // The click opened the card: no text field after it.
                ui.data_mut(|d| d.remove::<f64>(id.with("pending click")));
            }
        }
        if let Some(learn) = learn {
            knob_link::mark(ui, response.rect, learn);
        }
        if self.map_modulator(ui, &response, (id, info), learn, actions) {
            return Some(response);
        }
        if let Some(learn) = learn {
            self.map_mode(ui, &response, learn, actions);
        }
        let mapping = self.target.mapping;
        // The menu has its own popup id: the context menu of a response closes
        // `response.id.with("popup")` on a left click, the id of the list of a
        // step menu, so the list would close in the frame that opens it.
        egui::Popup::context_menu(&response)
            .id(id.with("control menu"))
            .show(|ui| {
                control_menu(ui, self.controller, id, info, learn, &action, actions);
                if let Some(menu) = self.extra_menu {
                    menu(ui, index, actions);
                }
                card_item(ui, id, info, &routes);
                if let Some((owner, source)) = mapping {
                    macro_menu(ui, self.controller, owner, source.target(index), actions);
                }
                if let Some((owner, on)) = favorite {
                    let text = if on {
                        "Remove from favorites"
                    } else {
                        "Add to favorites"
                    };
                    if ui.button(text).clicked() {
                        actions.push(PluginAction::ToggleFavorite(owner, index).into());
                        ui.close();
                    }
                }
            });
        Some(response)
    }

    /// Tell if a click on the control with the MIDI target `learn` makes it a target of
    /// the modulator in the map mode.
    fn is_mapped(&self, learn: Option<LearnTarget>) -> bool {
        learn.is_some_and(|learn| self.controller.mapping_target(learn).is_some())
    }

    /// The map mode of a modulator: a frame in its color, and a click makes the target. Give
    /// `false` if no modulator waits for this control. `place` is the ID of the control.
    fn map_modulator(
        &self,
        ui: &Ui,
        response: &Response,
        (place, info): (Id, &ParamInfo),
        learn: Option<LearnTarget>,
        actions: &mut Vec<Action>,
    ) -> bool {
        let found = learn.and_then(|learn| Some((learn, self.controller.mapping_target(learn)?)));
        let Some((learn, (modulator, target))) = found else {
            return false;
        };
        let color = mod_colors::chain(ui.visuals(), self.controller, modulator);
        knob_link::halo(ui, response.rect, color, response.contains_pointer());
        if response.contains_pointer() {
            let source = self.controller.device_label(modulator);
            let text = format!("{source} → {}", info.name);
            mod_card::target_tag(ui.ctx(), response.rect, text, color);
        }
        if response.clicked() {
            // The click maps: no text field after it.
            ui.data_mut(|d| d.remove::<f64>(place.with("pending click")));
            actions.push(ModulationAction::MapControl(learn).into());
            let route = mod_card::RouteId::Chain(modulator, target);
            mod_card::open(ui.ctx(), place, route, true);
        }
        true
    }

    /// Map mode: a control with a MIDI target has a frame, and a click starts
    /// its learn. Give `true` in this mode.
    fn map_mode(
        &self,
        ui: &Ui,
        response: &Response,
        learn: LearnTarget,
        actions: &mut Vec<Action>,
    ) -> bool {
        if !self.controller.map_mode() {
            return false;
        }
        let waiting = self.controller.learn_waiting() == Some(learn);
        let color = if waiting {
            crate::gui::theme::Palette::of_ui(ui).warning
        } else {
            egui::Color32::from_rgb(90, 150, 255)
        };
        ui.painter().rect_stroke(
            response.rect.expand(1.0),
            3.0,
            egui::Stroke::new(1.5, color),
            egui::StrokeKind::Outside,
        );
        if response.clicked() {
            actions.push(MidiAction::Learn(learn).into());
        }
        true
    }

    /// Give a button of a panel the parts that the control of the parameter
    /// `index` has: the menu with the modulators, the learn and the automation, the
    /// lines and the card of its modulations, the frames of the map modes, and the mark of
    /// an automation lane. Give `true` if a click on the button does its own work.
    pub fn attach(
        &self,
        ui: &Ui,
        response: &Response,
        index: usize,
        actions: &mut Vec<Action>,
    ) -> bool {
        let info = &self.infos[index];
        let id = self.id_salt.with((index, "button", response.id));
        let learn = (self.target.learn)(index);
        let action = |value| (self.target.action)(index, value);
        let value = self.values[index];
        let routes = mod_card::routes(ui, self.controller, None, index, learn);
        let is_covered = mod_card::takes_drag(ui, id, &routes) || self.is_mapped(learn);
        let covered = is_covered.then(|| mod_steps::cover(ui, response.clone(), id));
        let response = covered.as_ref().unwrap_or(response);
        if !routes.is_empty() {
            let _ = response
                .clone()
                .hint_with(|| mod_steps::hint(info, value, &routes));
        }
        let bars = mod_steps::Bars::of_button(response.rect, routes.len());
        let spot = mod_card::Spot {
            id,
            info,
            response,
            bars: Some(&bars),
            position: info.to_normalized(value),
            style: self.look.style,
        };
        mod_card::knob(ui, &spot, &routes, None, actions);
        egui::Popup::context_menu(response).id(id).show(|ui| {
            control_menu(ui, self.controller, id, info, learn, &action, actions);
            card_item(ui, id, info, &routes);
        });
        let Some(learn) = learn else {
            return true;
        };
        knob_link::mark(ui, response.rect, learn);
        !self.map_modulator(ui, response, (id, info), Some(learn), actions)
            && !self.map_mode(ui, response, learn, actions)
            && !is_covered
    }
}
