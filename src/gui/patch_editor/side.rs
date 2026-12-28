//! The side panel of the graph: the patch, one module or one cable.

use std::time::Duration;

use eframe::egui::{self, ComboBox, Key, Modifiers, RichText, Sense, TextEdit, Ui, Vec2, vec2};
use sounder_dsp::param::ParamInfo;
use sounder_patch::library::Rate;
use sounder_patch::model::Graph;
use sounder_patch::{ModuleId, ModuleKind, Patch, PatchKind, Voicing};
use sounder_ui::knob::{self, KnobText};

use super::cache::{Cache, path_prefix};
use super::graph::{ERROR_COLOR, paint_line};
use super::layout::{signal_stroke, signal_text};
use super::menus::add_menu;
use super::{SIDE_WIDTH, State, edit_graph, owner_key, state_id, zoom};
use crate::controller::PatchOwner;
use crate::gui::actions::{Action, SynthAction};
use crate::gui::info::Hint;

/// The longest time between two patch changes of a knob drag.
const DRAG_COMMIT: Duration = Duration::from_millis(120);

/// Show the side panel: the selected module, the selected cable, or the patch.
pub(super) fn side(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    cache: &Cache,
    state: &mut State,
    actions: &mut Vec<Action>,
) {
    let Some(graph) = patch.graph.graph_at(&state.path) else {
        return;
    };
    ui.horizontal(|ui| {
        let center = zoom::new_module_place(state.camera);
        ui.menu_button("+ Module", |ui| {
            add_menu(ui, owner, patch, state, center, actions);
        })
        .response
        .hint("Add a module from the library: search or pick a group");
        if ui
            .small_button("Arrange")
            .hint("Put the modules in columns in the order of the signal")
            .clicked()
        {
            let path = state.path.clone();
            actions.extend(edit_graph(
                patch,
                owner,
                &path,
                "Arrange modules",
                Graph::arrange,
            ));
            state.camera.pan = Vec2::ZERO;
        }
    });
    ui.separator();
    match (state.selected.as_slice(), state.cable) {
        ([id], _) => {
            if let Some(module) = graph.module(*id) {
                module_side(ui, owner, patch, cache, state, module.clone(), actions);
            }
        }
        ([], Some(index)) => cable_side(ui, owner, patch, cache, graph, state, index, actions),
        ([], None) => patch_side(ui, owner, patch, cache, actions),
        (many, _) => {
            ui.label(format!("{} modules", many.len()));
            ui.weak("Delete removes them. Ctrl+C copies them, Ctrl+D duplicates them.");
        }
    }
}

/// Show the selected cable: its ends, its signal and a remove button.
#[expect(
    clippy::too_many_arguments,
    reason = "the side panel needs the patch, its open level, the state and the cable"
)]
fn cable_side(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    cache: &Cache,
    graph: &Graph,
    state: &mut State,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let Some(cable) = graph.cables.get(index) else {
        state.cable = None;
        return;
    };
    let title = |id: ModuleId| graph.module(id).map(|m| m.title()).unwrap_or_default();
    ui.label(RichText::new("Cable").strong());
    ui.label(format!("{} → {}", title(cable.from), title(cable.to)));
    ui.weak(signal_text(cache.signal(graph, cable.from, cable.output)));
    if let Some(error) = cache.bad_cables.get(&index) {
        ui.colored_label(ERROR_COLOR, error);
    }
    if ui.button("Remove cable").clicked() {
        let path = state.path.clone();
        actions.extend(edit_graph(patch, owner, &path, "Remove cable", |g| {
            if index < g.cables.len() {
                g.cables.remove(index);
            }
        }));
        state.cable = None;
    }
}

/// Show the settings of the patch: the voices, the knob names, the errors
/// and the legend of the cables.
fn patch_side(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    cache: &Cache,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(&patch.name).strong());
    ui.weak(format!(
        "{} · {} modules",
        match patch.kind {
            PatchKind::Instrument => "Instrument",
            PatchKind::Effect => "Effect",
        },
        patch.graph.module_count()
    ));
    if patch.kind == PatchKind::Instrument {
        let mut voices = patch.voices;
        ui.horizontal(|ui| {
            ui.label("Voices");
            let response = ui.add(egui::DragValue::new(&mut voices).range(1..=32));
            if response.changed() {
                let mut new = patch.clone();
                new.voices = voices;
                let merge = format!("patch voices {:?}", owner_key(owner));
                actions.push(Action::Synth(SynthAction::SetPatch(
                    owner,
                    Box::new(new),
                    "Voices".into(),
                    Some(merge),
                )));
            }
        });
    }
    for problem in &cache.analysis.problems {
        ui.colored_label(ERROR_COLOR, RichText::new(&problem.text).small());
    }
    ui.separator();
    ui.label(RichText::new("Cables").small().strong());
    for (rate, poly, text) in [
        (Rate::Audio, true, "Audio, each voice"),
        (Rate::Audio, false, "Audio, one for all"),
        (Rate::Control, true, "Control, each voice"),
        (Rate::Control, false, "Control, one for all"),
    ] {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(36.0, 10.0), Sense::hover());
            let (stroke, solid) = signal_stroke(Some((rate, poly)));
            let points = vec![rect.left_center(), rect.right_center()];
            paint_line(ui.painter(), points, stroke, solid);
            ui.label(RichText::new(text).small());
        });
    }
    ui.label(
        RichText::new("≡ on a box: the module runs for each voice.")
            .small()
            .weak(),
    );
}

/// Show the selected module: its name, its voicing, its parameters as
/// knobs, its code (Core) and its errors.
fn module_side(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    cache: &Cache,
    state: &mut State,
    module: sounder_patch::Module,
    actions: &mut Vec<Action>,
) {
    let path = state.path.clone();
    let id = module.id;
    ui.label(RichText::new(module.title()).strong());
    ui.weak(format!(
        "{} · {}",
        module.kind.name(),
        module.kind.category().name()
    ));
    let name_id = state_id(owner).with(("name", id));
    let mut name: String = ui
        .data(|d| d.get_temp(name_id))
        .unwrap_or_else(|| module.name.clone());
    let response = ui.add(
        TextEdit::singleline(&mut name)
            .hint_text(module.kind.name())
            .desired_width(SIDE_WIDTH - 10.0),
    );
    if response.changed() {
        ui.data_mut(|d| d.insert_temp(name_id, name.clone()));
    }
    if response.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(name_id));
        if name != module.name {
            actions.extend(edit_graph(patch, owner, &path, "Name module", |g| {
                if let Some(m) = g.module_mut(id) {
                    m.name = name.trim().to_owned();
                }
            }));
        }
    }
    if module.kind != ModuleKind::SubPatch {
        ui.horizontal(|ui| {
            ui.label("Voices");
            let mut voicing = module.voicing;
            ComboBox::from_id_salt(state_id(owner).with(("voicing", id)))
                .selected_text(match voicing {
                    Voicing::Auto => "Auto",
                    Voicing::Mono => "One for all",
                    Voicing::Poly => "Each voice",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut voicing, Voicing::Auto, "Auto");
                    ui.selectable_value(&mut voicing, Voicing::Mono, "One for all");
                    ui.selectable_value(&mut voicing, Voicing::Poly, "Each voice");
                });
            if voicing != module.voicing {
                actions.extend(edit_graph(patch, owner, &path, "Voicing", |g| {
                    if let Some(m) = g.module_mut(id) {
                        m.voicing = voicing;
                    }
                }));
            }
        });
    }
    if let Some(problems) = cache.problems.get(&id) {
        for problem in problems {
            ui.colored_label(ERROR_COLOR, RichText::new(problem).small());
        }
    }
    if module.sub.is_some() && ui.button("Open the sub-patch").clicked() {
        state.path.push(id);
        state.selected.clear();
        state.camera.pan = Vec2::ZERO;
        return;
    }
    if module.kind == ModuleKind::Core {
        code_editor(ui, owner, patch, state, &module, actions);
    }
    params(ui, owner, patch, state, &module, actions);
}

/// Show the code of a Core module in a text box. "Apply" (or Ctrl+Enter)
/// sets it; the error of the text shows below while the user types.
fn code_editor(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    state: &mut State,
    module: &sounder_patch::Module,
    actions: &mut Vec<Action>,
) {
    let key = format!("{}{}", path_prefix(&state.path), module.id);
    if state.code.as_ref().is_none_or(|(k, _)| *k != key) {
        state.code = Some((key.clone(), module.code.clone()));
    }
    let Some((_, text)) = &mut state.code else {
        return;
    };
    ui.label(RichText::new("Code").small().strong());
    let response = ui.add(
        TextEdit::multiline(text)
            .code_editor()
            .desired_rows(8)
            .desired_width(SIDE_WIDTH - 10.0),
    );
    let error = sounder_patch::core::CoreProgram::compile(text).err();
    match &error {
        Some(error) => {
            ui.colored_label(ERROR_COLOR, RichText::new(error.to_string()).small());
        }
        None if *text != module.code => {
            ui.weak("Not applied yet.");
        }
        None => {}
    }
    let submit =
        response.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
    let changed = *text != module.code;
    let apply = ui
        .add_enabled(changed && error.is_none(), egui::Button::new("Apply code"))
        .hint("Set the code: the ports and the parameters follow it (Ctrl+Enter)")
        .clicked();
    if (apply || submit) && changed && error.is_none() {
        let code = text.clone();
        let path = state.path.clone();
        let id = module.id;
        actions.extend(edit_graph(patch, owner, &path, "Core code", |g| {
            if let Some(m) = g.module_mut(id) {
                // The code compiled above: the set does not fail.
                let _ = m.set_code(&code);
            }
        }));
    }
}

/// Show the parameters of a module: a knob for each continuous parameter,
/// a menu for each stepped parameter, three knobs in a row.
pub(super) fn params(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    state: &mut State,
    module: &sounder_patch::Module,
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
            .map(|s| ParamInfo::linear("", s.min, s.max, s.default, sounder_dsp::param::Unit::None))
            .collect(),
        kind => kind.params().to_vec(),
    };
    ui.label(RichText::new("Parameters").small().strong());
    let key = format!("{}{}", path_prefix(&state.path), module.id);
    let (stepped, continuous): (Vec<usize>, Vec<usize>) =
        (0..specs.len()).partition(|i| !specs[*i].steps.is_empty());
    for index in stepped {
        let spec = &specs[index];
        let value = module.params.get(index).copied().unwrap_or(spec.default);
        let mut step = value.round().max(0.0) as usize;
        ui.horizontal(|ui| {
            ui.label(&spec.name);
            ComboBox::from_id_salt(state_id(owner).with((&key, index)))
                .selected_text(spec.steps.get(step).copied().unwrap_or("?"))
                .show_ui(ui, |ui| {
                    for (n, name) in spec.steps.iter().enumerate() {
                        ui.selectable_value(&mut step, n, *name);
                    }
                });
        });
        if step as f32 != value {
            actions.extend(set_param(
                patch,
                owner,
                &state.path,
                module.id,
                index,
                step as f32,
            ));
        }
    }
    let rows: Vec<&[usize]> = continuous.chunks(3).collect();
    for row in rows {
        ui.horizontal_top(|ui| {
            for &index in row {
                param_knob(
                    ui,
                    owner,
                    patch,
                    state,
                    module,
                    &specs[index],
                    &infos[index],
                    index,
                    actions,
                );
            }
        });
    }
}

/// Give the action that sets parameter `index` of module `id` at `path`.
fn set_param(
    patch: &Patch,
    owner: PatchOwner,
    path: &[ModuleId],
    id: ModuleId,
    index: usize,
    value: f32,
) -> Option<Action> {
    edit_graph(patch, owner, path, "Module parameter", |g| {
        if let Some(m) = g.module_mut(id) {
            // The index comes from the parameter list of the module.
            let _ = m.set_param(&id.to_string(), &(index + 1).to_string(), value);
        }
    })
}

/// Show the knob of one module parameter. A drag gives the new value at
/// most each [`DRAG_COMMIT`] and at the release, in one undo step; a
/// double-click gives the default.
#[expect(
    clippy::too_many_arguments,
    reason = "a knob needs the module, its parameter and the state of the drag"
)]
fn param_knob(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    state: &mut State,
    module: &sounder_patch::Module,
    spec: &sounder_patch::model::ParamSpec,
    info: &ParamInfo,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let key = format!("{}{}", path_prefix(&state.path), module.id);
    let stored = module.params.get(index).copied().unwrap_or(spec.default);
    let value = match &state.knob {
        Some((k, i, v, _)) if *k == key && *i == index => *v,
        _ => stored,
    };
    let text = if module.kind == ModuleKind::Core {
        format!("{value:.3}")
    } else {
        info.format(value)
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
    )
    .hint(format!(
        "{}: {text}. Drag up or down{}, Shift for fine steps. Double-click: the default.",
        spec.name,
        crate::gui::params::wheel_hint(ui.ctx())
    ));
    let now = ui.input(|i| i.time);
    let merge = format!("patch param {:?} {key} {index}", owner_key(owner));
    let commit = |value: f32| {
        let mut action = set_param(patch, owner, &state.path, module.id, index, value);
        if let Some(Action::Synth(SynthAction::SetPatch(_, _, _, slot))) = &mut action {
            *slot = Some(merge.clone());
        }
        action
    };
    let turned = crate::gui::params::turned(ui, &response, response.id, info, value);
    if response.double_clicked() {
        actions.extend(commit(spec.default));
    } else if let Some(new) = turned {
        actions.extend(commit(spec.clamp(new)));
    } else if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let new = spec.clamp(info.from_normalized(position + knob::drag_delta(&response, fine)));
        let last = match &state.knob {
            Some((k, i, _, time)) if *k == key && *i == index => *time,
            _ => now,
        };
        let mut time = last;
        if now - last >= DRAG_COMMIT.as_secs_f64() {
            actions.extend(commit(new));
            time = now;
        }
        state.knob = Some((key, index, new, time));
    } else if response.drag_stopped()
        && let Some((_, _, new, _)) = state.knob.take()
    {
        actions.extend(commit(new));
    }
}
