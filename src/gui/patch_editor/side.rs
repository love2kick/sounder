//! The side panel of the graph: the patch, one module or one cable.

use eframe::egui::{self, ComboBox, Key, Modifiers, RichText, Sense, TextEdit, Ui, Vec2, vec2};
use sounder_patch::library::Rate;
use sounder_patch::model::Graph;
use sounder_patch::{Module, ModuleId, ModuleKind, PatchKind, Voicing};

use super::cache::path_prefix;
use super::graph::{ERROR_COLOR, paint_line};
use super::layout::{signal_stroke, signal_text};
use super::menus::add_menu;
use super::params::params;
use super::{OpenGraph, SIDE_WIDTH, State, owner_key, state_id, zoom};
use crate::gui::actions::{Action, SynthAction};
use crate::gui::info::Hint;

/// Show the side panel: the selected module, the selected cable, or the patch.
pub(super) fn side(ui: &mut Ui, open: OpenGraph<'_>, state: &mut State, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        let center = zoom::new_module_place(state.camera);
        ui.menu_button("+ Module", |ui| {
            add_menu(ui, open, state, center, actions);
        })
        .response
        .hint("Add a module from the library: search or pick a group");
        if ui
            .small_button("Arrange")
            .hint("Put the modules in columns in the order of the signal")
            .clicked()
        {
            let path = state.path.clone();
            actions.extend(open.edit(&path, "Arrange modules", Graph::arrange));
            state.camera.pan = Vec2::ZERO;
        }
    });
    ui.separator();
    match (state.selected.as_slice(), state.cable) {
        ([id], _) => {
            if let Some(module) = open.graph.module(*id) {
                module_side(ui, open, state, module, actions);
            }
        }
        ([], Some(index)) => cable_side(ui, open, state, index, actions),
        ([], None) => patch_side(ui, open, actions),
        (many, _) => {
            ui.label(format!("{} modules", many.len()));
            ui.weak("Delete removes them. Ctrl+C copies them, Ctrl+D duplicates them.");
        }
    }
}

/// Show the selected cable: its ends, its signal and a remove button.
fn cable_side(
    ui: &mut Ui,
    open: OpenGraph<'_>,
    state: &mut State,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let (graph, cache) = (open.graph, open.cache);
    let Some(cable) = graph.cables.get(index) else {
        state.cable = None;
        return;
    };
    ui.label(RichText::new("Cable").strong());
    let (from, to) = (open.title(cable.from), open.title(cable.to));
    ui.label(format!("{from} → {to}"));
    ui.weak(signal_text(cache.signal(graph, cable.from, cable.output)));
    if let Some(error) = cache.bad_cables.get(&index) {
        ui.colored_label(ERROR_COLOR, error);
    }
    if ui.button("Remove cable").clicked() {
        actions.extend(open.remove_cable(&state.path, index));
        state.cable = None;
    }
}

/// Show the settings of the patch: the voices, the knob names, the errors
/// and the legend of the cables.
fn patch_side(ui: &mut Ui, open: OpenGraph<'_>, actions: &mut Vec<Action>) {
    let patch = open.patch;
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
        voices(ui, open, actions);
    }
    for problem in &open.cache.analysis.problems {
        ui.colored_label(ERROR_COLOR, RichText::new(&problem.text).small());
    }
    ui.separator();
    legend(ui);
}

/// Show the number of voices of an instrument patch.
fn voices(ui: &mut Ui, open: OpenGraph<'_>, actions: &mut Vec<Action>) {
    let mut voices = open.patch.voices;
    ui.horizontal(|ui| {
        ui.label("Voices");
        let response = ui.add(egui::DragValue::new(&mut voices).range(1..=32));
        if response.changed() {
            let mut new = open.patch.clone();
            new.voices = voices;
            let merge = format!("patch voices {:?}", owner_key(open.owner));
            actions.push(Action::Synth(SynthAction::SetPatch(
                open.owner,
                Box::new(new),
                "Voices".into(),
                Some(merge),
            )));
        }
    });
}

/// Show what the lines of the cables mean.
fn legend(ui: &mut Ui) {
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
    open: OpenGraph<'_>,
    state: &mut State,
    module: &Module,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(module.title()).strong());
    ui.weak(format!(
        "{} · {}",
        module.kind.name(),
        module.kind.category().name()
    ));
    module_name(ui, open, &state.path, module, actions);
    if module.kind != ModuleKind::SubPatch {
        module_voicing(ui, open, &state.path, module, actions);
    }
    if let Some(problems) = open.cache.problems.get(&module.id) {
        for problem in problems {
            ui.colored_label(ERROR_COLOR, RichText::new(problem).small());
        }
    }
    if module.sub.is_some() && ui.button("Open the sub-patch").clicked() {
        state.open_sub_patch(module.id);
        return;
    }
    if module.kind == ModuleKind::Core {
        code_editor(ui, open, state, module, actions);
    }
    params(ui, open, state, module, actions);
}

/// Show the field with the name of `module`. The module gets the text when the field loses the focus.
fn module_name(
    ui: &mut Ui,
    open: OpenGraph<'_>,
    path: &[ModuleId],
    module: &Module,
    actions: &mut Vec<Action>,
) {
    let name_id = state_id(open.owner).with(("name", module.id));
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
            actions.extend(open.edit(path, "Name module", |g| {
                if let Some(m) = g.module_mut(module.id) {
                    m.name = name.trim().to_owned();
                }
            }));
        }
    }
}

/// Show the menu that tells if `module` runs for each voice.
fn module_voicing(
    ui: &mut Ui,
    open: OpenGraph<'_>,
    path: &[ModuleId],
    module: &Module,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.label("Voices");
        let mut voicing = module.voicing;
        ComboBox::from_id_salt(state_id(open.owner).with(("voicing", module.id)))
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
            actions.extend(open.edit(path, "Voicing", |g| {
                if let Some(m) = g.module_mut(module.id) {
                    m.voicing = voicing;
                }
            }));
        }
    });
}

/// Show the code of a Core module in a text box. "Apply" (or Ctrl+Enter)
/// sets it; the error of the text shows below while the user types.
fn code_editor(
    ui: &mut Ui,
    open: OpenGraph<'_>,
    state: &mut State,
    module: &Module,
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
        actions.extend(open.edit(&state.path, "Core code", |g| {
            if let Some(m) = g.module_mut(module.id) {
                // The code compiled above: the set does not fail.
                let _ = m.set_code(&code);
            }
        }));
    }
}
