//! One control: the knob or the menu of a parameter with its modulations, its map modes and its
//! menu.

use std::borrow::Cow;

use eframe::egui::{Id, Popup, Rect, Response, Sense, Ui, Vec2, WidgetInfo};
use sounder_dsp::ParamInfo;
use sounder_ui::snap;

use super::continuous::continuous;
use super::control_menu::{Subject, card_item, control_menu, macro_menu};
use super::effect::{ceiling_is_true_peak, inactive};
use super::sections::short_name;
use super::stepped::stepped;
use super::switches::{switches, switches_fit};
use super::{Knobs, Look};
use crate::controller::LearnTarget;
use crate::gui::actions::{Action, PluginAction};
use crate::gui::info::Hint;
use crate::gui::knob_routes::CardRoute;
use crate::gui::{knob_link, knob_routes, learn, mod_card, mod_connect, mod_steps};

/// The opacity of a control that has no effect now but still works.
const DIM: f32 = 0.45;

/// One control in one frame: the parameter, its texts and its modulations.
pub(super) struct Control<'a> {
    pub index: usize,
    pub id: Id,
    pub info: &'a ParamInfo,
    pub value: f32,
    /// The MIDI learn target, or `None` for a parameter that cannot be learned.
    pub learn: Option<LearnTarget>,
    pub name: Cow<'a, str>,
    /// The marks of the MIDI and key connections, or an empty text.
    pub mark: String,
    pub size: Vec2,
    pub look: Look,
    pub routes: Vec<CardRoute>,
}

impl Control<'_> {
    /// Tell if the control is a list of steps, not a knob.
    fn is_list(&self) -> bool {
        !self.info.steps.is_empty()
    }
}

impl<L, A> Knobs<'_, L, A>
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
        let id = self.id_salt.with(index);
        let size = self.size(ui, index);
        let learn = (self.target.learn)(index);
        let cell = Rect::from_min_size(ui.cursor().min, size);
        if !ui.is_rect_visible(cell) && ui.data(|d| d.get_temp::<String>(id.with("text")).is_none())
        {
            return Some(self.out_of_view(ui, index, size, learn));
        }
        let control = Control {
            index,
            id,
            info,
            value: self.values[index],
            learn,
            name: self.label(index, section, label),
            mark: self.mark(index, learn),
            size,
            look: self.look,
            routes: knob_routes::routes(ui, self.controller, self.kit, index, learn),
        };
        let response = self.widget(ui, &control, actions);
        let response = self.modulations(ui, &control, response, cell.bottom(), actions);
        if let Some(learn) = learn {
            knob_link::mark(ui, response.rect, learn);
        }
        if self.map_modulator(ui, &response, (id, info), learn, actions) {
            return Some(response);
        }
        if let Some(learn) = learn {
            self.map_mode(ui, &response, learn, actions);
        }
        self.menu(&control, &response, actions);
        Some(response)
    }

    /// Take the place of a control out of view: it has its name for the window tools, and skips
    /// the texts, the rules and the paint.
    fn out_of_view(
        &self,
        ui: &mut Ui,
        index: usize,
        size: Vec2,
        learn: Option<LearnTarget>,
    ) -> Response {
        let info = &self.infos[index];
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        if let Some(learn) = learn {
            knob_link::mark(ui, rect, learn);
        }
        response.widget_info(|| {
            let position = info.to_normalized(self.values[index]);
            WidgetInfo::slider(true, f64::from(position), info.name)
        });
        response
    }

    /// Give the text above a control: `label`, or the own name of the device for it, or the
    /// parameter name without `section`.
    fn label<'b>(&'b self, index: usize, section: &str, label: Option<&'b str>) -> Cow<'b, str> {
        match (label, self.names.and_then(|names| names.get(index))) {
            (Some(label), _) => Cow::Borrowed(label),
            (None, Some(name)) => Cow::Borrowed(name.as_str()),
            (None, None) => short_name(self.infos[index].name, section),
        }
    }

    /// Give the marks of a control: its connections, and `dBTP` for a true-peak ceiling.
    fn mark(&self, index: usize, learn: Option<LearnTarget>) -> String {
        let mark = learn.map_or_else(String::new, |learn| {
            learn::mark_text(self.controller, learn)
        });
        if !ceiling_is_true_peak(self.infos, self.values, index) {
            return mark;
        }
        // The limiter in the true-peak mode: the ceiling is a true peak.
        if mark.is_empty() {
            "dBTP".to_owned()
        } else {
            format!("dBTP {mark}")
        }
    }

    /// Show the knob, the menu or the switches, dim if the parameter has no effect now.
    fn widget(&self, ui: &mut Ui, control: &Control<'_>, actions: &mut Vec<Action>) -> Response {
        let index = control.index;
        let action = |value| (self.target.action)(index, value);
        let enabled = !inactive(self.infos, self.values, index);
        let reason = self.reasons.and_then(|reasons| reasons(index));
        let as_switches =
            control.is_list() && self.look.switches && switches_fit(ui, control.info, control.size);
        let mut response = ui
            .add_enabled_ui(enabled, |ui| {
                // A disabled control is dim already.
                if reason.is_some() && enabled {
                    ui.multiply_opacity(DIM);
                }
                if !control.is_list() {
                    continuous(ui, control, &action, actions)
                } else if as_switches {
                    switches(ui, control, &action, actions)
                } else {
                    stepped(ui, control, &action, actions)
                }
            })
            .inner;
        if control.is_list()
            && let Some(step) = snap::turned(ui, &response, control.id, control.info, control.value)
        {
            actions.push(action(step));
        }
        // These two have no place for the text of the connection.
        if let Some(learn) = control.learn
            && (as_switches || control.is_list() && self.look.bare)
        {
            learn::mark(&response, self.controller, &[learn]);
        }
        if let Some(reason) = reason {
            // Only under the pointer: the first hover text is the name of a menu.
            response = response.hint_with(|| reason);
            if !enabled {
                response = response.why(reason);
            }
        }
        response
    }

    /// Show the rings or the bars of the modulations and take the drag of a depth and the drop
    /// of a source. `bottom` is the lower edge of the cell. Give the response on the top.
    fn modulations(
        &self,
        ui: &mut Ui,
        control: &Control<'_>,
        mut response: Response,
        bottom: f32,
        actions: &mut Vec<Action>,
    ) -> Response {
        let Control {
            id, info, routes, ..
        } = control;
        let (id, info) = (*id, *info);
        let bars = control.is_list().then(|| {
            if !routes.is_empty() {
                response = response
                    .clone()
                    .hint_with(|| mod_steps::hint(info, control.value, routes));
            }
            let counts = (routes.len(), info.steps.len());
            mod_steps::Bars::of_list(ui, id, &response, bottom, counts)
        });
        if control.is_list() {
            if mod_card::takes_drag(ui, id, routes) || self.is_mapped(control.learn) {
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
            position: info.to_normalized(control.value),
            style: self.look.style,
        };
        let ring = mod_card::knob(ui, &spot, routes, self.kit, actions);
        if !control.is_list() {
            let connected = self.kit.is_some_and(|kit| {
                mod_connect::take_source(ui, kit, &response, (id, control.index), actions)
            });
            if ring || connected {
                // The click opened the card: no text field after it.
                ui.data_mut(|d| d.remove::<f64>(id.with("pending click")));
            }
        }
        response
    }

    /// Show the right-click menu of a control while it is open.
    fn menu(&self, control: &Control<'_>, response: &Response, actions: &mut Vec<Action>) {
        let index = control.index;
        let action = |value| (self.target.action)(index, value);
        let subject = Subject {
            controller: self.controller,
            id: control.id,
            info: control.info,
            learn: control.learn,
            resets: !control.is_list(),
        };
        // The menu has its own popup id: the context menu of a response closes
        // `response.id.with("popup")` on a left click, the id of the list of a
        // step menu, so the list would close in the frame that opens it.
        Popup::context_menu(response)
            .id(control.id.with("control menu"))
            .show(|ui| {
                control_menu(ui, &subject, &action, actions);
                if let Some(menu) = self.extra_menu {
                    menu(ui, index, actions);
                }
                card_item(ui, control.id, control.info, &control.routes);
                if let Some((owner, source)) = self.target.mapping {
                    macro_menu(ui, self.controller, owner, source.target(index), actions);
                }
                self.favorite_item(ui, index, actions);
            });
    }

    /// Show the menu item that adds a parameter of a plugin to the favorites or removes it.
    fn favorite_item(&self, ui: &mut Ui, index: usize, actions: &mut Vec<Action>) {
        let Some(owner) = self.target.favorites_of else {
            return;
        };
        let text = if self.target.favorites.contains(&index) {
            "Remove from favorites"
        } else {
            "Add to favorites"
        };
        if ui.button(text).clicked() {
            actions.push(PluginAction::ToggleFavorite(owner, index).into());
            ui.close();
        }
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
        let routes = knob_routes::routes(ui, self.controller, None, index, learn);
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
        Popup::context_menu(response).id(id).show(|ui| {
            let subject = Subject {
                controller: self.controller,
                id,
                info,
                learn,
                resets: false,
            };
            control_menu(ui, &subject, &action, actions);
            card_item(ui, id, info, &routes);
        });
        let Some(learn) = learn else {
            return true;
        };
        knob_link::mark(ui, response.rect, learn);
        learn::mark(response, self.controller, &[learn]);
        !self.map_modulator(ui, response, (id, info), Some(learn), actions)
            && !self.map_mode(ui, response, learn, actions)
            && !is_covered
    }
}
