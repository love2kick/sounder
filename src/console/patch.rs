//! The patch of a Sounder Patch.

use std::path::PathBuf;
use std::time::Duration;

use super::ConsoleCommand;
use super::args::{parse_clip, parse_device, parse_number, parse_track, quoted_words};
use crate::console;
use crate::controller::{self, Controller};
use crate::views;

/// A module of a patch: the path of its graph (the sub-patch modules from
/// the top) and its ID in that graph.
pub type ModulePath = (Vec<sounder_patch::ModuleId>, sounder_patch::ModuleId);

/// A change of the patch of a Sounder Patch (console `patch`).
#[derive(Debug, Clone, PartialEq)]
pub enum PatchCommand {
    /// Show the patch: modules, ports, cables, errors.
    Show,
    /// Show the module kinds.
    Kinds,
    /// Add a module of a kind into the graph at the path, with a name.
    Add(
        sounder_patch::ModuleKind,
        Vec<sounder_patch::ModuleId>,
        Option<String>,
    ),
    /// Remove a module and its cables.
    Remove(ModulePath),
    /// Connect an output port to an input port (names or numbers).
    Connect(ModulePath, String, ModulePath, String),
    /// Remove the cables into an input port, or only the one from an output port.
    Disconnect(ModulePath, String, Option<(ModulePath, String)>),
    /// Set a parameter (name or number) of a module to a number or a step name.
    Set(ModulePath, String, String),
    /// Set the code of a Core module.
    Code(ModulePath, String),
    /// Set the name of a module.
    Name(ModulePath, String),
    /// Set how a module runs for the voices.
    Voicing(ModulePath, sounder_patch::Voicing),
    /// Set the number of voices of an instrument.
    Voices(u8),
    /// Set the name of a panel knob (from 0).
    Knob(usize, String),
    /// Load a patch file or a factory patch (`factory:<NAME>`).
    Load(String),
    /// Save the patch into a file.
    Save(PathBuf),
    /// Put an empty patch.
    Clear,
    /// Put the modules of the top graph in columns in the order of the signal.
    Arrange,
    /// Show the items of the panel.
    PanelShow,
    /// Add a panel item, at a cell (column, row) or at the first free place.
    PanelAdd(sounder_patch::panel::PanelItem, Option<(u8, u8)>),
    /// Move panel item N (from 0) to a cell, with a new size or the same.
    PanelMove(usize, (u8, u8), Option<(u8, u8)>),
    /// Remove panel item N (from 0).
    PanelRemove(usize),
    /// Remove all panel items: the panel shows a knob for each knob module.
    PanelClear,
    /// Load an audio file into sample N (from 0) of an instrument.
    Sample(usize, PathBuf),
    /// Load the audio file of a clip into sample N (from 0) of an instrument.
    SampleClip(usize, sounder_model::ClipId),
    /// Remove sample N (from 0) of an instrument.
    SampleClear(usize),
}

/// Read the words after `patch`.
pub(super) fn parse_patch(rest: &str) -> Result<ConsoleCommand, String> {
    use crate::controller::PatchOwner;
    use sounder_patch::{ModuleKind, Voicing};
    let message = "Type `patch <TRACK>|<DEVICE>` and a command: show, kinds, add, remove, \
                   connect, disconnect, set, code, name, voicing, voices, knob, load, save, \
                   clear, arrange, panel or sample. `help` shows them.";
    let words = quoted_words(rest)?;
    let Some((owner, words)) = words.split_first() else {
        return Err(message.into());
    };
    let owner = if owner.starts_with('d') {
        PatchOwner::Device(parse_device(owner)?)
    } else {
        PatchOwner::Track(parse_track(owner)?)
    };
    let kind = |word: &str| {
        ModuleKind::parse(word).ok_or_else(|| {
            format!("`{word}` is not a module kind. `patch <TRACK> kinds` shows them.")
        })
    };
    let command = match words {
        [] => PatchCommand::Show,
        [show] if show == "show" => PatchCommand::Show,
        [kinds] if kinds == "kinds" => PatchCommand::Kinds,
        [add, kind_word, more @ ..] if add == "add" && more.len() <= 3 => {
            let mut graph = Vec::new();
            let mut name = None;
            let mut rest = more;
            while let Some((word, tail)) = rest.split_first() {
                match (word.as_str(), tail) {
                    ("in", [path, tail @ ..]) => {
                        graph =
                            sounder_patch::model::parse_path(path).map_err(|e| e.to_string())?;
                        rest = tail;
                    }
                    (word, tail) if word.starts_with("name=") => {
                        name = Some(word["name=".len()..].to_owned());
                        rest = tail;
                    }
                    _ => return Err(message.into()),
                }
            }
            PatchCommand::Add(kind(kind_word)?, graph, name)
        }
        [remove, module] if remove == "remove" => PatchCommand::Remove(parse_module_path(module)?),
        [connect, from, to] if connect == "connect" => {
            let (from, output) = parse_patch_port(from)?;
            let (to, input) = parse_patch_port(to)?;
            PatchCommand::Connect(from, output, to, input)
        }
        [disconnect, to, from @ ..] if disconnect == "disconnect" && from.len() <= 1 => {
            let (to, input) = parse_patch_port(to)?;
            let from = from.first().map(|f| parse_patch_port(f)).transpose()?;
            PatchCommand::Disconnect(to, input, from)
        }
        [set, module, param, value] if set == "set" => {
            PatchCommand::Set(parse_module_path(module)?, param.clone(), value.clone())
        }
        [code, module, text] if code == "code" => {
            PatchCommand::Code(parse_module_path(module)?, text.clone())
        }
        [name, module, text] if name == "name" => {
            PatchCommand::Name(parse_module_path(module)?, text.clone())
        }
        [voicing, module, mode] if voicing == "voicing" => {
            let mode = match mode.as_str() {
                "auto" => Voicing::Auto,
                "mono" => Voicing::Mono,
                "poly" => Voicing::Poly,
                _ => {
                    return Err(format!(
                        "`{mode}` is not a voicing. Type auto, mono or poly."
                    ));
                }
            };
            PatchCommand::Voicing(parse_module_path(module)?, mode)
        }
        [voices, count] if voices == "voices" => PatchCommand::Voices(parse_number(count)?),
        [knob, number, name] if knob == "knob" => {
            let number: usize = parse_number(number)?;
            if !(1..=sounder_patch::library::KNOBS).contains(&number) {
                return Err(format!("Knobs are 1 to {}.", sounder_patch::library::KNOBS));
            }
            PatchCommand::Knob(number - 1, name.clone())
        }
        // A file or a factory name can have spaces: take the rest of the line (D112).
        [load, source @ ..] if load == "load" && !source.is_empty() => {
            PatchCommand::Load(source.join(" "))
        }
        [save, path @ ..] if save == "save" && !path.is_empty() => {
            PatchCommand::Save(PathBuf::from(path.join(" ")))
        }
        [clear] if clear == "clear" => PatchCommand::Clear,
        [arrange] if arrange == "arrange" => PatchCommand::Arrange,
        [panel, rest @ ..] if panel == "panel" => parse_panel(rest)?,
        [sample, number, rest @ ..] if sample == "sample" => {
            let number: usize = parse_number(number)?;
            let index = number
                .checked_sub(1)
                .filter(|i| *i < sounder_patch::library::SAMPLES)
                .ok_or_else(|| format!("Samples are 1 to {}.", sounder_patch::library::SAMPLES))?;
            match rest {
                [clear] if clear == "clear" => PatchCommand::SampleClear(index),
                [clip, id] if clip == "clip" => PatchCommand::SampleClip(index, parse_clip(id)?),
                [_, ..] => PatchCommand::Sample(index, PathBuf::from(rest.join(" "))),
                _ => return Err(message.into()),
            }
        }
        _ => return Err(message.into()),
    };
    Ok(ConsoleCommand::Patch(owner, command))
}

/// Read the words after `patch <OWNER> panel`.
fn parse_panel(words: &[String]) -> Result<PatchCommand, String> {
    use sounder_patch::panel::{Control, PanelItem, Source};
    let message = "Type `panel`, `panel add <CONTROL> <KNOB>|<PATH>.<OUT>|\"<TEXT>\" [at C,R]`, \
                   `panel move <N> <C>,<R> [<W>x<H>]`, `panel remove <N>` or `panel clear`.";
    let item_number = |word: &str| -> Result<usize, String> {
        let number: usize = parse_number(word)?;
        number
            .checked_sub(1)
            .ok_or_else(|| "Panel items start at 1.".to_owned())
    };
    Ok(match words {
        [] => PatchCommand::PanelShow,
        [add, control, what, rest @ ..] if add == "add" => {
            let control = Control::parse(control).ok_or_else(|| {
                format!("`{control}` is not a control. Type knob, slider, button, value, scope or label.")
            })?;
            let mut item = PanelItem::new(control);
            if control.is_parameter() {
                let knob: usize = parse_number(what)?;
                if !(1..=sounder_patch::library::KNOBS).contains(&knob) {
                    return Err(format!("Knobs are 1 to {}.", sounder_patch::library::KNOBS));
                }
                item.knob = (knob - 1) as u8;
            } else if control.is_display() {
                let (module, output) = what.rsplit_once('.').ok_or_else(|| {
                    format!("`{what}` is not a module output. Type for example `3.1`.")
                })?;
                let output: u8 = parse_number(output)?;
                item.source = Some(Source {
                    module: module.to_owned(),
                    output: output.checked_sub(1).ok_or("Outputs start at 1.")?,
                });
            } else {
                item.text.clone_from(what);
            }
            let cell = match rest {
                [] => None,
                [at, cell] if at == "at" => Some(parse_pair(cell, ',')?),
                _ => return Err(message.into()),
            };
            PatchCommand::PanelAdd(item, cell)
        }
        [move_, number, cell, size @ ..] if move_ == "move" && size.len() <= 1 => {
            let size = size.first().map(|s| parse_pair(s, 'x')).transpose()?;
            PatchCommand::PanelMove(item_number(number)?, parse_pair(cell, ',')?, size)
        }
        [remove, number] if remove == "remove" => PatchCommand::PanelRemove(item_number(number)?),
        [clear] if clear == "clear" => PatchCommand::PanelClear,
        _ => return Err(message.into()),
    })
}

/// Read two numbers with a separator, for example `3,1` or `6x3`.
fn parse_pair(word: &str, separator: char) -> Result<(u8, u8), String> {
    let (a, b) = word
        .split_once(separator)
        .ok_or_else(|| format!("`{word}` is not two numbers with `{separator}` between them."))?;
    Ok((parse_number(a)?, parse_number(b)?))
}

/// Read a module path: `5` or `5/2` (module 2 in the sub-patch module 5).
fn parse_module_path(word: &str) -> Result<ModulePath, String> {
    let mut path = sounder_patch::model::parse_path(word).map_err(|e| e.to_string())?;
    let id = path
        .pop()
        .ok_or_else(|| format!("`{word}` is not a module."))?;
    Ok((path, id))
}

/// Read a port: `<MODULE>.<PORT>`, for example `5.Out` or `5/2.1`.
fn parse_patch_port(word: &str) -> Result<(ModulePath, String), String> {
    let (module, port) = word.split_once('.').ok_or_else(|| {
        format!("`{word}` is not a port. Type a module and a port, for example `3.Out`.")
    })?;
    Ok((parse_module_path(module)?, port.to_owned()))
}

/// The longest wait for the import of a patch sample.
const SAMPLE_WAIT: Duration = Duration::from_secs(60);

/// Run a `patch` command, then show the patch (for `show`) or its compile state.
pub(crate) fn run_patch(
    controller: &mut Controller,
    owner: controller::PatchOwner,
    command: console::PatchCommand,
) -> Result<(), String> {
    use console::PatchCommand;
    use sounder_patch::model::EditError;

    /// Give the graph at `path`, or an error.
    fn graph<'a>(
        patch: &'a mut sounder_patch::Patch,
        path: &[sounder_patch::ModuleId],
    ) -> Result<&'a mut sounder_patch::Graph, EditError> {
        patch.graph.graph_at_mut(path).ok_or_else(|| {
            EditError::NoModule(
                path.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("/"),
            )
        })
    }
    /// Give the module at `path`, or an error.
    fn module<'a>(
        patch: &'a mut sounder_patch::Patch,
        (path, id): &console::ModulePath,
    ) -> Result<&'a mut sounder_patch::Module, EditError> {
        graph(patch, path)?
            .module_mut(*id)
            .ok_or_else(|| EditError::NoModule(id.to_string()))
    }

    match command {
        PatchCommand::Show => {
            for line in views::describe_patch(&controller.patch(owner)?) {
                say!("{line}");
            }
        }
        PatchCommand::Kinds => {
            for line in views::describe_module_kinds() {
                say!("{line}");
            }
            return Ok(());
        }
        PatchCommand::Add(kind, path, name) => {
            let id = controller.edit_patch(owner, "Add module", |patch| {
                let graph = graph(patch, &path)?;
                let id = graph.add(kind)?;
                if let (Some(name), Some(module)) = (name, graph.module_mut(id)) {
                    module.name = name;
                }
                Ok(id)
            })?;
            let mut full: Vec<String> = path.iter().map(ToString::to_string).collect();
            full.push(id.to_string());
            say!("Module {} ({}).", full.join("/"), kind.label());
        }
        PatchCommand::Remove((path, id)) => {
            controller.edit_patch(owner, "Remove module", |patch| {
                graph(patch, &path)?.remove(id)
            })?;
        }
        PatchCommand::Connect((from_path, from), output, (to_path, to), input) => {
            if from_path != to_path {
                return Err(
                    "A cable connects two modules of the same graph. A sub-patch \
                            has input and output modules (subin, subout)."
                        .into(),
                );
            }
            controller.edit_patch(owner, "Connect", |patch| {
                graph(patch, &from_path)?.connect_named(from, &output, to, &input)
            })?;
        }
        PatchCommand::Disconnect((path, to), input, from) => {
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
        PatchCommand::Voices(count) => {
            controller.edit_patch(owner, "Patch voices", |patch| {
                if patch.kind == sounder_patch::PatchKind::Effect {
                    return Err(EditError::Invalid("An effect patch has no voices.".into()));
                }
                patch.voices = count.clamp(1, sounder_patch::model::MAX_VOICES);
                Ok(())
            })?;
        }
        PatchCommand::Knob(index, name) => {
            controller.edit_patch(owner, "Knob name", |patch| {
                if patch.knobs.len() <= index {
                    patch.knobs.resize(index + 1, String::new());
                }
                patch.knobs[index] = name;
                Ok(())
            })?;
        }
        PatchCommand::Load(source) => {
            let name = controller.load_patch(owner, &source)?;
            say!("Patch \"{name}\" loaded.");
        }
        PatchCommand::Save(path) => {
            controller.save_patch(owner, &path)?;
            say!("Saved {}.", path.display());
            return Ok(());
        }
        PatchCommand::Clear => {
            let kind = controller.patch(owner)?.kind;
            controller.set_patch(
                owner,
                sounder_patch::Patch::new(kind, "Empty"),
                "Clear patch",
            )?;
        }
        PatchCommand::Arrange => {
            controller.edit_patch(owner, "Arrange modules", |patch| {
                patch.graph.arrange();
                Ok(())
            })?;
            return Ok(());
        }
        PatchCommand::PanelShow => {
            for line in views::describe_panel(&controller.patch(owner)?) {
                say!("{line}");
            }
            return Ok(());
        }
        PatchCommand::PanelAdd(item, cell) => {
            let index = controller.edit_patch(owner, "Add panel item", |patch| {
                if patch.panel.is_empty() {
                    patch.panel = sounder_patch::panel::auto_panel(patch);
                }
                patch.add_panel_item(item, cell)
            })?;
            say!("Panel item {}.", index + 1);
            return Ok(());
        }
        PatchCommand::PanelMove(index, cell, size) => {
            controller.edit_patch(owner, "Move panel item", |patch| {
                let size = match size {
                    Some(size) => size,
                    None => patch.panel.get(index).map_or((1, 1), |item| item.size),
                };
                patch.place_panel_item(index, cell, size)
            })?;
            return Ok(());
        }
        PatchCommand::PanelRemove(index) => {
            controller.edit_patch(owner, "Remove panel item", |patch| {
                patch.remove_panel_item(index)
            })?;
            return Ok(());
        }
        PatchCommand::PanelClear => {
            controller.edit_patch(owner, "Clear panel", |patch| {
                patch.panel.clear();
                Ok(())
            })?;
            return Ok(());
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
            controller.clear_patch_sample(owner, index)?;
            return Ok(());
        }
    }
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

/// Wait for the import of sample `index` of a track and tell when it is
/// ready: a render right after the command must play the sample (D122).
fn sample_ready(
    controller: &mut Controller,
    owner: controller::PatchOwner,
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
