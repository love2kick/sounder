//! The patch of a Sounder Patch.

use std::path::PathBuf;

use super::Access;
use super::args::{parse_clip, parse_device, parse_number, parse_track, quoted_words};
use super::synth::SynthCommand;

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  patch <TRACK>|<DEVICE>  Show the patch of a Sounder Patch instrument (track) or effect
                      (device, for example d4): the modules with their ports and values,
                      the cables and the compile errors. `miditrack patch` and
                      `addfx <CHANNEL> patchfx` add a Sounder Patch.
  patch <OWNER> kinds  Show the module kinds with their ports and parameters.
  patch <OWNER> add <KIND> [in <PATH>] [name=NAME]  Add a module (into the sub-patch at
                      PATH, for example `in 5`). A module path is an ID, or IDs with /
                      for a module in a sub-patch (`5/2`).
  patch <OWNER> remove <PATH>  Remove a module and its cables.
  patch <OWNER> connect <PATH>.<OUT> <PATH>.<IN>  Connect two ports (names or numbers),
                      for example `patch 2 connect 1.Pitch 3.Pitch`. More cables into one
                      input add up. A cable loop gets one block of delay.
  patch <OWNER> disconnect <PATH>.<IN> [<PATH>.<OUT>]  Remove the cables into an input.
  patch <OWNER> set <PATH> <PARAM> <VALUE>  Set a parameter (name or number) to a number
                      or a step name, for example `patch 2 set 3 Wave square`.
  patch <OWNER> code <PATH> \"<CODE>\"  Set the code of a Core module, for example
                      \"in x; out y; state s; s = s + (x - s) * 0.1; y = s;\".
  patch <OWNER> name <PATH> <NAME>  Name a module (a sub-patch port takes the name).
  patch <OWNER> voicing <PATH> auto|mono|poly  Run a module once for all voices or once
                      for each voice. Auto: for each voice if a voice signal comes in.
  patch <OWNER> voices <N>  Set the number of voices of an instrument (1 to 32).
  patch <OWNER> knob <N> <NAME>  Name panel knob N (1 to 16, the device parameters).
  patch <OWNER> load <FILE>|factory:<NAME>  Load a .sounderpatch file or a factory patch
                      (factory:Classic subtractive, factory:Dub delay). Quotes are optional.
  patch <OWNER> save <FILE>  Save the patch as a .sounderpatch file.
  patch <OWNER> clear  Put an empty patch.
  patch <OWNER> arrange  Put the modules in columns in the order of the signal.
  patch <OWNER> panel  Show the items of the panel (the face of the device).
  patch <OWNER> panel add knob|slider|button <KNOB> [at C,R]  Add a control of panel
                      knob KNOB (1 to 16) at column C and row R, or at the first free place.
  patch <OWNER> panel add value|scope <PATH>.<OUT> [at C,R]  Add a display of a module
                      output, for example `panel add scope 5.1`.
  patch <OWNER> panel add label \"<TEXT>\" [at C,R]  Add a text.
  patch <OWNER> panel move <N> <C>,<R> [<W>x<H>]  Move panel item N, and size it.
  patch <OWNER> panel remove <N>|clear  Remove panel item N, or all items.
  patch <TRACK> sample <N> <FILE>|clip <CLIP>|clear  Load an audio file or the file of
                      an audio clip into sample N (1 to 8) for the granular modules.
";

/// A module of a patch: the path of its graph (the sub-patch modules from
/// the top) and its ID in that graph.
pub type ModulePath = (Vec<sounder_patch::ModuleId>, sounder_patch::ModuleId);

/// Where `patch <OWNER> load` reads a patch.
#[derive(Debug, Clone, PartialEq)]
pub enum PatchSource {
    /// A factory patch by its name.
    Factory(String),
    /// A patch file.
    File(PathBuf),
}

impl PatchSource {
    /// Read the text after `load`: `factory:<NAME>` or a file.
    fn read(text: &str) -> Self {
        match text.strip_prefix("factory:") {
            Some(name) => Self::Factory(name.to_owned()),
            None => Self::File(PathBuf::from(text)),
        }
    }

    /// Give the text for `Controller::load_patch`.
    pub(super) fn text(&self) -> String {
        match self {
            Self::Factory(name) => format!("factory:{name}"),
            Self::File(path) => path.to_string_lossy().into_owned(),
        }
    }
}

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
    /// Load a patch file or a factory patch.
    Load(PatchSource),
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

impl PatchCommand {
    /// Tell what the command needs from an agent.
    pub(super) fn access(&mut self) -> Access<'_> {
        match self {
            Self::Load(PatchSource::File(path)) | Self::Save(path) | Self::Sample(_, path) => {
                Access::Paths(vec![path])
            }
            Self::Load(PatchSource::Factory(_)) => Access::Free,
            Self::Show
            | Self::Kinds
            | Self::Add(..)
            | Self::Remove(_)
            | Self::Connect(..)
            | Self::Disconnect(..)
            | Self::Set(..)
            | Self::Code(..)
            | Self::Name(..)
            | Self::Voicing(..)
            | Self::Voices(_)
            | Self::Knob(..)
            | Self::Clear
            | Self::Arrange
            | Self::PanelShow
            | Self::PanelAdd(..)
            | Self::PanelMove(..)
            | Self::PanelRemove(_)
            | Self::PanelClear
            | Self::SampleClip(..)
            | Self::SampleClear(_) => Access::Free,
        }
    }
}

/// Read the words after `patch`.
pub(super) fn parse_patch(rest: &str) -> Result<SynthCommand, String> {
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
            PatchCommand::Load(PatchSource::read(&source.join(" ")))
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
    Ok(SynthCommand::Patch(owner, command))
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
