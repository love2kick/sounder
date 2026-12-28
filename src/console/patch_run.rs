//! What the console commands of `patch` do.

use std::path::Path;
use std::time::Duration;

use sounder_patch::model::EditError;
use sounder_patch::panel::PanelItem;
use sounder_patch::{Graph, Module, ModuleId, ModuleKind, Patch};

use super::patch::{ModulePath, PatchCommand};
use crate::controller::{Controller, PatchOwner};
use crate::views;

/// The longest wait for the import of a patch sample.
const SAMPLE_WAIT: Duration = Duration::from_secs(60);

/// A port of a module: the module and the name or the number of the port.
type Port = (ModulePath, String);

/// Run a `patch` command, then show the patch (for `show`) or its compile state.
pub(super) fn run_patch(
    controller: &mut Controller,
    owner: PatchOwner,
    command: PatchCommand,
) -> Result<(), String> {
    match command {
        PatchCommand::Show => say_lines(views::describe_patch(&controller.patch(owner)?)),
        PatchCommand::Kinds => {
            say_lines(views::describe_module_kinds());
            return Ok(());
        }
        PatchCommand::Add(kind, path, name) => add_module(controller, owner, kind, &path, name)?,
        PatchCommand::Remove((path, id)) => {
            controller.edit_patch(owner, "Remove module", |patch| {
                graph(patch, &path)?.remove(id)
            })?;
        }
        PatchCommand::Connect(from, output, to, input) => {
            connect(controller, owner, (from, output), (to, input))?;
        }
        PatchCommand::Disconnect(to, input, from) => {
            disconnect(controller, owner, (to, input), from)?;
        }
        PatchCommand::Set(place, param, value) => {
            let value = controller.edit_patch(owner, "Module value", |patch| {
                let path = place.1.to_string();
                module(patch, &place)?.set_param_text(&path, &param, &value)
            })?;
            say!("{param} = {value}");
        }
        PatchCommand::Code(place, code) => {
            controller.edit_patch(owner, "Core code", |patch| {
                module(patch, &place)?.set_code(&code)
            })?;
        }
        PatchCommand::Name(place, name) => {
            controller.edit_patch(owner, "Module name", |patch| {
                module(patch, &place)?.name = name;
                Ok(())
            })?;
        }
        PatchCommand::Voicing(place, voicing) => {
            controller.edit_patch(owner, "Module voices", |patch| {
                module(patch, &place)?.voicing = voicing;
                Ok(())
            })?;
        }
        PatchCommand::Voices(count) => set_voices(controller, owner, count)?,
        PatchCommand::Knob(index, name) => name_knob(controller, owner, index, name)?,
        PatchCommand::Load(source) => {
            let name = controller.load_patch(owner, &source.text())?;
            say!("Patch \"{name}\" loaded.");
        }
        PatchCommand::Save(path) => return save(controller, owner, &path),
        PatchCommand::Clear => {
            let kind = controller.patch(owner)?.kind;
            controller.set_patch(owner, Patch::new(kind, "Empty"), "Clear patch")?;
        }
        PatchCommand::Arrange => {
            return controller.edit_patch(owner, "Arrange modules", |patch| {
                patch.graph.arrange();
                Ok(())
            });
        }
        PatchCommand::PanelShow => {
            say_lines(views::describe_panel(&controller.patch(owner)?));
            return Ok(());
        }
        PatchCommand::PanelAdd(item, cell) => {
            return add_panel_item(controller, owner, item, cell);
        }
        PatchCommand::PanelMove(index, cell, size) => {
            return move_panel_item(controller, owner, index, cell, size);
        }
        PatchCommand::PanelRemove(index) => {
            return controller
                .edit_patch(owner, "Remove panel item", |patch| {
                    patch.remove_panel_item(index)
                })
                .map(|_| ());
        }
        PatchCommand::PanelClear => {
            return controller.edit_patch(owner, "Clear panel", |patch| {
                patch.panel.clear();
                Ok(())
            });
        }
        PatchCommand::Sample(index, path) => {
            controller.load_patch_sample(owner, index, path)?;
            return sample_ready(controller, owner, index);
        }
        PatchCommand::SampleClip(index, clip) => {
            controller.load_sample_from_clip(owner, index, clip)?;
            return sample_ready(controller, owner, index);
        }
        PatchCommand::SampleClear(index) => {
            return controller.clear_patch_sample(owner, index).map(|_| ());
        }
    }
    show_state(controller, owner)
}

/// Print lines of text.
fn say_lines(lines: Vec<String>) {
    for line in lines {
        say!("{line}");
    }
}

/// Tell if the patch compiles.
fn show_state(controller: &Controller, owner: PatchOwner) -> Result<(), String> {
    let errors = controller.patch_errors(owner)?;
    if errors.is_empty() {
        let patch = controller.patch(owner)?;
        let program = sounder_patch::compile(&patch).map_err(|e| e.to_string())?;
        say!(
            "The patch compiles: {} modules, {} voice(s), {} cable(s) with one block of delay.",
            program.nodes.len(),
            program.voices,
            program.delayed
        );
    } else {
        say!("The patch does not compile. The device is silent until it does:");
        for line in errors {
            say!("  {line}");
        }
    }
    Ok(())
}

/// Give the graph at `path`, or an error.
fn graph<'a>(patch: &'a mut Patch, path: &[ModuleId]) -> Result<&'a mut Graph, EditError> {
    patch
        .graph
        .graph_at_mut(path)
        .ok_or_else(|| EditError::NoModule(path_text(path)))
}

/// Give the module at `path`, or an error.
fn module<'a>(patch: &'a mut Patch, (path, id): &ModulePath) -> Result<&'a mut Module, EditError> {
    graph(patch, path)?
        .module_mut(*id)
        .ok_or_else(|| EditError::NoModule(id.to_string()))
}

/// Give the text of a graph path, for example `5/2`.
fn path_text(path: &[ModuleId]) -> String {
    let ids: Vec<String> = path.iter().map(ToString::to_string).collect();
    ids.join("/")
}

/// Add a module of a kind into the graph at `path` and tell its number.
fn add_module(
    controller: &mut Controller,
    owner: PatchOwner,
    kind: ModuleKind,
    path: &[ModuleId],
    name: Option<String>,
) -> Result<(), String> {
    let id = controller.edit_patch(owner, "Add module", |patch| {
        let graph = graph(patch, path)?;
        let id = graph.add(kind)?;
        if let (Some(name), Some(module)) = (name, graph.module_mut(id)) {
            module.name = name;
        }
        Ok(id)
    })?;
    let full = [path, &[id]].concat();
    say!("Module {} ({}).", path_text(&full), kind.label());
    Ok(())
}

/// Connect an output port to an input port of the same graph.
fn connect(
    controller: &mut Controller,
    owner: PatchOwner,
    ((from_path, from), output): Port,
    ((to_path, to), input): Port,
) -> Result<(), String> {
    if from_path != to_path {
        return Err(
            "A cable connects two modules of the same graph. A sub-patch \
             has input and output modules (subin, subout)."
                .into(),
        );
    }
    controller
        .edit_patch(owner, "Connect", |patch| {
            graph(patch, &from_path)?.connect_named(from, &output, to, &input)
        })
        .map(|_| ())
}

/// Remove the cables into an input port, or only the one from an output port.
fn disconnect(
    controller: &mut Controller,
    owner: PatchOwner,
    ((path, to), input): Port,
    from: Option<Port>,
) -> Result<(), String> {
    let removed = controller.edit_patch(owner, "Disconnect", |patch| {
        let graph = graph(patch, &path)?;
        let input = graph.input_index(to, &input)?;
        let from = match from {
            Some(((_, id), output)) => Some((id, graph.output_index(id, &output)?)),
            None => None,
        };
        Ok(graph.disconnect(to, input, from))
    })?;
    say!("{removed} cable(s) removed.");
    Ok(())
}

/// Set the number of voices of an instrument.
fn set_voices(controller: &mut Controller, owner: PatchOwner, count: u8) -> Result<(), String> {
    controller.edit_patch(owner, "Patch voices", |patch| {
        if patch.kind == sounder_patch::PatchKind::Effect {
            return Err(EditError::Invalid("An effect patch has no voices.".into()));
        }
        patch.voices = count.clamp(1, sounder_patch::model::MAX_VOICES);
        Ok(())
    })
}

/// Set the name of panel knob `index` (from 0).
fn name_knob(
    controller: &mut Controller,
    owner: PatchOwner,
    index: usize,
    name: String,
) -> Result<(), String> {
    controller.edit_patch(owner, "Knob name", |patch| {
        if patch.knobs.len() <= index {
            patch.knobs.resize(index + 1, String::new());
        }
        patch.knobs[index] = name;
        Ok(())
    })
}

/// Save the patch into a file.
fn save(controller: &mut Controller, owner: PatchOwner, path: &Path) -> Result<(), String> {
    controller.save_patch(owner, path)?;
    say!("Saved {}.", path.display());
    Ok(())
}

/// Add a panel item at a cell or at the first free place. The first item keeps the
/// panel that the patch showed before.
fn add_panel_item(
    controller: &mut Controller,
    owner: PatchOwner,
    item: PanelItem,
    cell: Option<(u8, u8)>,
) -> Result<(), String> {
    let index = controller.edit_patch(owner, "Add panel item", |patch| {
        if patch.panel.is_empty() {
            patch.panel = sounder_patch::panel::auto_panel(patch);
        }
        patch.add_panel_item(item, cell)
    })?;
    say!("Panel item {}.", index + 1);
    Ok(())
}

/// Move panel item `index` (from 0) to a cell, with a new size or the same.
fn move_panel_item(
    controller: &mut Controller,
    owner: PatchOwner,
    index: usize,
    cell: (u8, u8),
    size: Option<(u8, u8)>,
) -> Result<(), String> {
    controller
        .edit_patch(owner, "Move panel item", |patch| {
            let size = match size {
                Some(size) => size,
                None => patch.panel.get(index).map_or((1, 1), |item| item.size),
            };
            patch.place_panel_item(index, cell, size)
        })
        .map(|_| ())
}

/// Wait for the import of sample `index` of a track and tell when it is
/// ready: a render right after the command must play the sample (D122).
fn sample_ready(
    controller: &mut Controller,
    owner: PatchOwner,
    index: usize,
) -> Result<(), String> {
    if !controller.wait_for_imports(SAMPLE_WAIT) {
        say!(
            "The import of sample {} takes long. It continues in the background.",
            index + 1
        );
        return Ok(());
    }
    let sample = controller.patch_sample(owner, index);
    match sample.and_then(|s| s.file.as_deref()) {
        Some(file) => {
            say!(
                "Sample {} is ready: {}.",
                index + 1,
                file.file_name().unwrap_or(file.as_os_str()).display()
            );
            for warning in controller.patch_grain_warnings(owner) {
                say!("Warning: {warning}");
            }
            Ok(())
        }
        None => Err(format!("Sample {} did not load.", index + 1)),
    }
}
