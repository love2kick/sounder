//! The parameters of the selected module: the menus and the knobs.

use std::time::Duration;

use eframe::egui::{ComboBox, Response, RichText, Ui};
use sounder_dsp::param::{ParamInfo, Unit};
use sounder_patch::model::ParamSpec;
use sounder_patch::{Module, ModuleId, ModuleKind};
use sounder_ui::knob::{self, KnobText};
use sounder_ui::snap;

use super::cache::path_prefix;
use super::{OpenGraph, State, owner_key, state_id};
use crate::gui::actions::{Action, SynthAction};
use crate::gui::info::Hint;

/// The longest time between two patch changes of a knob drag.
const DRAG_COMMIT: Duration = Duration::from_millis(120);

/// Show the parameters of a module: a knob for each continuous parameter,
/// a menu for each stepped parameter, three knobs in a row.
pub(super) fn params(
    ui: &mut Ui,
    open: OpenGraph<'_>,
    state: &mut State,
    module: &Module,
    actions: &mut Vec<Action>,
) {
    let specs = module.param_specs();
    if specs.is_empty() {
        return;
    }
    // A kind parameter has its scale (log or linear) and its unit.
    let infos: Vec<ParamInfo> = match module.kind {
        ModuleKind::Core => specs
            .iter()
            .map(|s| ParamInfo::linear("", s.min, s.max, s.default, Unit::None))
            .collect(),
        kind => kind.params().to_vec(),
    };
    ui.label(RichText::new("Parameters").small().strong());
    let key = format!("{}{}", path_prefix(&state.path), module.id);
    let params: Vec<Param<'_>> = specs
        .iter()
        .zip(&infos)
        .enumerate()
        .map(|(index, (spec, info))| Param {
            open,
            module,
            key: &key,
            index,
            spec,
            info,
        })
        .collect();
    let (stepped, continuous): (Vec<_>, Vec<_>) =
        params.iter().partition(|p| !p.spec.steps.is_empty());
    for param in stepped {
        param.menu(ui, &state.path, actions);
    }
    for row in continuous.chunks(3) {
        ui.horizontal_top(|ui| {
            for param in row {
                param.knob(ui, state, actions);
            }
        });
    }
}

/// One parameter of a module of the open graph.
struct Param<'a> {
    open: OpenGraph<'a>,
    module: &'a Module,
    /// The path of the module in the patch.
    key: &'a str,
    index: usize,
    spec: &'a ParamSpec,
    info: &'a ParamInfo,
}

impl Param<'_> {
    /// Give the value in the patch.
    fn stored(&self) -> f32 {
        let value = self.module.params.get(self.index);
        value.copied().unwrap_or(self.spec.default)
    }

    /// Give the action that sets the parameter of the module in the graph at `path`.
    fn set(&self, path: &[ModuleId], value: f32) -> Option<Action> {
        let id = self.module.id;
        self.open.edit(path, "Module parameter", |g| {
            if let Some(m) = g.module_mut(id) {
                // The index comes from the parameter list of the module.
                let _ = m.set_param(&id.to_string(), &(self.index + 1).to_string(), value);
            }
        })
    }

    /// Show the menu of a stepped parameter.
    fn menu(&self, ui: &mut Ui, path: &[ModuleId], actions: &mut Vec<Action>) {
        let (key, spec) = (self.key, self.spec);
        let value = self.stored();
        let mut step = value.round().max(0.0) as usize;
        ui.horizontal(|ui| {
            ui.label(&spec.name);
            ComboBox::from_id_salt(state_id(self.open.owner).with((key, self.index)))
                .selected_text(spec.steps.get(step).copied().unwrap_or("?"))
                .show_ui(ui, |ui| {
                    for (n, name) in spec.steps.iter().enumerate() {
                        ui.selectable_value(&mut step, n, *name);
                    }
                });
        });
        if step as f32 != value {
            actions.extend(self.set(path, step as f32));
        }
    }

    /// Show the knob of a continuous parameter. A double-click gives the default.
    fn knob(&self, ui: &mut Ui, state: &mut State, actions: &mut Vec<Action>) {
        let (spec, info) = (self.spec, self.info);
        let value = match &state.knob {
            Some((k, i, v, _)) if *k == self.key && *i == self.index => *v,
            _ => self.stored(),
        };
        let text = if self.module.kind == ModuleKind::Core {
            format!("{value:.3}")
        } else {
            info.short_text(value, false)
        };
        let position = info.to_normalized(value);
        let response = knob::knob(
            ui,
            position,
            &KnobText {
                name: &spec.name,
                value: &text,
                mark: "",
            },
            spec.min < 0.0 && (spec.min + spec.max).abs() < f32::EPSILON,
            &knob::KnobStyle::Ring,
        );
        knob::ticks(ui, response.rect, position, info, &knob::KnobStyle::Ring);
        let response = response.hint(format!(
            "{}: {text}. Drag up or down{}, Shift for fine steps. Double-click: the default.",
            spec.name,
            crate::gui::params::wheel_hint(ui.ctx())
        ));
        let turned = snap::turned(ui, &response, response.id, info, value);
        if response.double_clicked() {
            actions.extend(self.commit(state, spec.default));
        } else if let Some(new) = turned {
            actions.extend(self.commit(state, spec.clamp(new)));
        } else if response.dragged() {
            self.drag(ui, &response, value, state, actions);
        } else if response.drag_stopped()
            && let Some((_, _, new, _)) = state.knob.take()
        {
            actions.extend(self.commit(state, new));
        }
    }

    /// Move the knob from `value` with the pointer. The patch gets the new value at
    /// most each [`DRAG_COMMIT`] and at the release, in one undo step.
    fn drag(
        &self,
        ui: &Ui,
        response: &Response,
        value: f32,
        state: &mut State,
        actions: &mut Vec<Action>,
    ) {
        let now = ui.input(|i| i.time);
        let moved = snap::dragged(ui, response, response.id, self.info, value);
        let new = self.spec.clamp(moved.unwrap_or(value));
        let mut time = match &state.knob {
            Some((k, i, _, time)) if *k == self.key && *i == self.index => *time,
            _ => now,
        };
        if now - time >= DRAG_COMMIT.as_secs_f64() {
            actions.extend(self.commit(state, new));
            time = now;
        }
        state.knob = Some((self.key.to_owned(), self.index, new, time));
    }

    /// Give the action that sets the parameter in the undo step of the knob.
    fn commit(&self, state: &State, value: f32) -> Option<Action> {
        let owner = owner_key(self.open.owner);
        let merge = format!("patch param {owner:?} {} {}", self.key, self.index);
        let mut action = self.set(&state.path, value);
        if let Some(Action::Synth(SynthAction::SetPatch(_, _, _, slot))) = &mut action {
            *slot = Some(merge);
        }
        action
    }
}
