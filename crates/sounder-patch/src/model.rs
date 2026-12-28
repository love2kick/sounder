//! The patch as data: modules, cables and sub-patches, and their edits.
//!
//! A patch is plain data: it is the saved state (in the project and in a
//! `.sounderpatch` file). The compiler ([`crate::compile`]) makes the program
//! that plays from it. The edit methods check the ports and the values, so
//! the console, the agents and the window make only valid cables. The
//! compiler checks the rates and the voices.

use serde::{Deserialize, Serialize};
use sounder_dsp::param::ParamInfo;

use self::graph::normalize_graph;
pub use self::graph::{Cable, Graph};
use crate::core::CoreProgram;
use crate::library::{
    InPort, KNOB_SLOT, KNOBS, MAX_SUB_PORTS, ModuleKind, OutPort, OutRate, Rate, SUB_PORT,
};

mod graph;

/// The version of the patch format that this build writes.
///
/// 1. The first version.
/// 2. The panel ([`Patch::panel`]).
pub const FORMAT_VERSION: u32 = 2;

/// The largest number of voices of an instrument patch.
pub const MAX_VOICES: u8 = 32;

/// The largest number of modules in one graph.
pub const MAX_MODULES: usize = 4_096;

/// The width of a module box in the graph editor in points.
pub const BOX_WIDTH: f32 = 136.0;

/// The height of the title row of a module box in points.
pub const BOX_TITLE: f32 = 18.0;

/// The height of one port row of a module box in points.
pub const PORT_ROW: f32 = 14.0;

/// The ID of a module. IDs start at 1 and are unique in their graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModuleId(pub u32);

impl std::fmt::Display for ModuleId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// What a patch is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PatchKind {
    /// An instrument: notes play voices.
    Instrument,
    /// An effect: the audio input goes through it.
    Effect,
}

impl PatchKind {
    /// The lower-case name: `instrument` or `effect`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Instrument => "instrument",
            Self::Effect => "effect",
        }
    }
}

/// How a module runs for the voices, set by the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Voicing {
    /// The compiler decides from the cables (see [`crate::library::VoiceMode`]).
    #[default]
    Auto,
    /// One for all voices: the per-voice signals into it add up.
    Mono,
    /// Once for each voice, also without a per-voice input (a free LFO with a
    /// phase for each voice).
    Poly,
}

impl Voicing {
    /// Tell if the value is [`Voicing::Auto`].
    pub fn is_auto(&self) -> bool {
        *self == Self::Auto
    }
}

/// One module of a graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Module {
    /// The ID in its graph.
    pub id: ModuleId,
    /// The kind.
    pub kind: ModuleKind,
    /// The name for people. Empty: the name of the kind.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The parameter values in the order of [`ModuleKind::params`] (or of
    /// the params of the code of a Core module).
    #[serde(default)]
    pub params: Vec<f32>,
    /// How the module runs for the voices.
    #[serde(default, skip_serializing_if = "Voicing::is_auto")]
    pub voicing: Voicing,
    /// The code of a Core module.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// The graph of a sub-patch module.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<Box<Graph>>,
    /// The place in the graph editor in points.
    #[serde(default)]
    pub position: (f32, f32),
}

/// An input port of a module.
#[derive(Debug, Clone, PartialEq)]
pub struct InputInfo {
    /// The name for people.
    pub name: String,
    /// The rate (see [`InPort::rate`]).
    pub rate: Rate,
    /// The value without a cable.
    pub default: f32,
}

/// An output port of a module.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputInfo {
    /// The name for people.
    pub name: String,
    /// The rate.
    pub rate: OutRate,
}

impl From<&InPort> for InputInfo {
    fn from(port: &InPort) -> Self {
        Self {
            name: port.name.to_owned(),
            rate: port.rate,
            default: port.default,
        }
    }
}

impl From<&OutPort> for OutputInfo {
    fn from(port: &OutPort) -> Self {
        Self {
            name: port.name.to_owned(),
            rate: port.rate,
        }
    }
}

/// A parameter of a module: the static info of its kind or a param of Core code.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamSpec {
    /// The name for people.
    pub name: String,
    /// The lowest value.
    pub min: f32,
    /// The highest value.
    pub max: f32,
    /// The start value.
    pub default: f32,
    /// The names of the steps of a stepped parameter, or empty.
    pub steps: &'static [&'static str],
}

impl From<&ParamInfo> for ParamSpec {
    fn from(info: &ParamInfo) -> Self {
        Self {
            name: info.name.to_owned(),
            min: info.min,
            max: info.max,
            default: info.default,
            steps: info.steps,
        }
    }
}

impl ParamSpec {
    /// Give `value` in the range. A stepped value goes to the nearest step, a
    /// value that is not a number gives the default.
    pub fn clamp(&self, value: f32) -> f32 {
        if value.is_nan() {
            return self.default;
        }
        let value = value.clamp(self.min, self.max);
        if self.steps.is_empty() {
            value
        } else {
            value.round()
        }
    }
}

/// An error of an edit.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum EditError {
    /// No module has the ID.
    #[error("The graph has no module {0}.")]
    NoModule(String),
    /// The module has no such port or parameter.
    #[error("Module {module} has no {what} `{name}`.")]
    NoPort {
        /// The module path.
        module: String,
        /// `input`, `output` or `parameter`.
        what: &'static str,
        /// The name or number that the edit gave.
        name: String,
    },
    /// The edit is not valid, with the reason.
    #[error("{0}")]
    Invalid(String),
}

impl Module {
    /// Make a module of `kind` with the default parameter values.
    pub fn new(id: ModuleId, kind: ModuleKind) -> Self {
        Self {
            id,
            kind,
            name: String::new(),
            params: kind.params().iter().map(|p| p.default).collect(),
            voicing: Voicing::Auto,
            code: String::new(),
            sub: (kind == ModuleKind::SubPatch).then(Box::default),
            position: (0.0, 0.0),
        }
    }

    /// The name for people: the given name or the kind name with the ID.
    pub fn title(&self) -> String {
        if self.name.is_empty() {
            format!("{} {}", self.kind.name(), self.id)
        } else {
            self.name.clone()
        }
    }

    /// Compile the code of a Core module, or give `None` for other kinds.
    ///
    /// # Errors
    ///
    /// Gives the error of the code.
    pub fn core(&self) -> Result<Option<CoreProgram>, crate::core::CoreError> {
        if self.kind != ModuleKind::Core {
            return Ok(None);
        }
        CoreProgram::compile(&self.code).map(Some)
    }

    /// The parameters. A Core module with bad code has none.
    pub fn param_specs(&self) -> Vec<ParamSpec> {
        match self.core() {
            Ok(Some(program)) => program
                .params()
                .iter()
                .map(|p| ParamSpec {
                    name: p.name.clone(),
                    min: p.min,
                    max: p.max,
                    default: p.default,
                    steps: &[],
                })
                .collect(),
            _ => self.kind.params().iter().map(ParamSpec::from).collect(),
        }
    }

    /// The input ports. A Core module with bad code has none.
    pub fn inputs(&self) -> Vec<InputInfo> {
        match self.kind {
            ModuleKind::Core => self.core().ok().flatten().map_or_else(Vec::new, |p| {
                p.inputs()
                    .iter()
                    .map(|name| InputInfo {
                        name: name.clone(),
                        rate: Rate::Audio,
                        default: 0.0,
                    })
                    .collect()
            }),
            ModuleKind::SubPatch => self.sub_ports(ModuleKind::SubIn, "In"),
            kind => kind.inputs().iter().map(InputInfo::from).collect(),
        }
    }

    /// The output ports. A Core module with bad code has none.
    pub fn outputs(&self) -> Vec<OutputInfo> {
        match self.kind {
            ModuleKind::Core => self.core().ok().flatten().map_or_else(Vec::new, |p| {
                p.outputs()
                    .iter()
                    .map(|name| OutputInfo {
                        name: name.clone(),
                        rate: OutRate::Audio,
                    })
                    .collect()
            }),
            ModuleKind::SubPatch => self
                .sub_ports(ModuleKind::SubOut, "Out")
                .into_iter()
                .map(|port| OutputInfo {
                    name: port.name,
                    rate: OutRate::Same,
                })
                .collect(),
            kind => kind.outputs().iter().map(OutputInfo::from).collect(),
        }
    }

    /// The ports of a sub-patch: one for each port number up to the highest
    /// [`ModuleKind::SubIn`] or [`ModuleKind::SubOut`] inside. A port takes
    /// the name of its module inside, or `<prefix> N`.
    fn sub_ports(&self, kind: ModuleKind, prefix: &str) -> Vec<InputInfo> {
        let Some(graph) = &self.sub else {
            return Vec::new();
        };
        let ports: Vec<(usize, &Module)> = graph
            .modules
            .iter()
            .filter(|m| m.kind == kind)
            .map(|m| (m.sub_port(), m))
            .collect();
        let count = ports.iter().map(|(port, _)| port + 1).max().unwrap_or(0);
        (0..count)
            .map(|index| {
                let named = ports
                    .iter()
                    .find(|(port, m)| *port == index && !m.name.is_empty());
                InputInfo {
                    name: named.map_or_else(
                        || format!("{prefix} {}", index + 1),
                        |(_, m)| m.name.clone(),
                    ),
                    rate: Rate::Audio,
                    default: 0.0,
                }
            })
            .collect()
    }

    /// The port index (from 0) of a [`ModuleKind::SubIn`] or [`ModuleKind::SubOut`].
    pub fn sub_port(&self) -> usize {
        let value = self.params.get(SUB_PORT).copied().unwrap_or(1.0);
        (value.round().max(1.0) as usize - 1).min(MAX_SUB_PORTS - 1)
    }

    /// The knob index (from 0) of a [`ModuleKind::Knob`].
    pub fn knob(&self) -> usize {
        let value = self.params.get(KNOB_SLOT).copied().unwrap_or(1.0);
        (value.round().max(1.0) as usize - 1).min(KNOBS - 1)
    }

    /// The height of the box of the module in the graph editor in points:
    /// the title and one row for each port of the longer side.
    pub fn box_height(&self) -> f32 {
        let ports = self.inputs().len().max(self.outputs().len()).max(1);
        BOX_TITLE + PORT_ROW * ports as f32 + 4.0
    }

    /// Give the index of a parameter by its name (any case) or number (from 1).
    pub fn param_index(&self, name: &str) -> Option<usize> {
        let specs = self.param_specs();
        find_name(specs.iter().map(|p| p.name.as_str()), name)
    }

    /// Set a parameter by its name or number. The value goes into the range.
    ///
    /// # Errors
    ///
    /// Gives an error if the module has no such parameter.
    pub fn set_param(&mut self, path: &str, name: &str, value: f32) -> Result<f32, EditError> {
        let specs = self.param_specs();
        let index = self.param_index(name).ok_or_else(|| EditError::NoPort {
            module: path.to_owned(),
            what: "parameter",
            name: name.to_owned(),
        })?;
        self.pad_params(&specs);
        let value = specs[index].clamp(value);
        self.params[index] = value;
        Ok(value)
    }

    /// Set a parameter by its name or number to a number, or to a step by
    /// its name (any case) for a stepped parameter, for example `Wave` to `square`.
    ///
    /// # Errors
    ///
    /// Gives an error if the module has no such parameter, or the text is
    /// not a number or a step of the parameter.
    pub fn set_param_text(&mut self, path: &str, name: &str, text: &str) -> Result<f32, EditError> {
        let text = text.trim();
        let value = match text.parse::<f32>() {
            Ok(value) => value,
            Err(_) => {
                let specs = self.param_specs();
                let spec = self
                    .param_index(name)
                    .and_then(|index| specs.get(index))
                    .ok_or_else(|| EditError::NoPort {
                        module: path.to_owned(),
                        what: "parameter",
                        name: name.to_owned(),
                    })?;
                let step = spec.steps.iter().position(|s| s.eq_ignore_ascii_case(text));
                step.ok_or_else(|| {
                    let steps = if spec.steps.is_empty() {
                        "a number".to_owned()
                    } else {
                        format!("a number or one of: {}", spec.steps.join(", "))
                    };
                    EditError::Invalid(format!(
                        "`{text}` is not a value of {}. Type {steps}.",
                        spec.name
                    ))
                })? as f32
            }
        };
        self.set_param(path, name, value)
    }

    /// Give the parameter list the length of `specs`: missing values get their defaults.
    fn pad_params(&mut self, specs: &[ParamSpec]) {
        for spec in specs.iter().skip(self.params.len()) {
            self.params.push(spec.default);
        }
        self.params.truncate(specs.len());
    }

    /// Set the code of a Core module. The params keep the values of the
    /// params with the same name, the others get their defaults.
    ///
    /// # Errors
    ///
    /// Gives the error of the code. Then nothing changes.
    pub fn set_code(&mut self, code: &str) -> Result<(), EditError> {
        if self.kind != ModuleKind::Core {
            return Err(EditError::Invalid(format!(
                "Module {} is not a Core module.",
                self.id
            )));
        }
        let program =
            CoreProgram::compile(code).map_err(|e| EditError::Invalid(format!("Core: {e}")))?;
        let old = self.param_specs();
        let values: Vec<f32> = program
            .params()
            .iter()
            .map(|p| {
                old.iter()
                    .position(|o| o.name == p.name)
                    .and_then(|i| self.params.get(i))
                    .map_or(p.default, |v| v.clamp(p.min, p.max))
            })
            .collect();
        self.code = code.to_owned();
        self.params = values;
        Ok(())
    }
}

/// Find an item by its name (any case) or by its number from 1.
fn find_name<'a>(names: impl Iterator<Item = &'a str>, wanted: &str) -> Option<usize> {
    let names: Vec<&str> = names.collect();
    if let Some(index) = names.iter().position(|n| n.eq_ignore_ascii_case(wanted)) {
        return Some(index);
    }
    let number: usize = wanted.parse().ok()?;
    (1..=names.len()).contains(&number).then(|| number - 1)
}

/// A patch: an instrument or an effect made of modules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    /// The format version (see [`FORMAT_VERSION`]).
    pub version: u32,
    /// The name for people.
    pub name: String,
    /// Words for the browser search.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// What the patch is.
    pub kind: PatchKind,
    /// The number of voices of an instrument: 1 to [`MAX_VOICES`]. An effect has 1.
    #[serde(default = "default_voices")]
    pub voices: u8,
    /// The names of the panel knobs: one for each device parameter that the
    /// patch uses. Empty names show "Knob N".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub knobs: Vec<String>,
    /// The modules and the cables.
    pub graph: Graph,
    /// The items of the panel (version 2 and later). Empty: the window
    /// shows a knob for each knob module (see [`crate::panel::auto_panel`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panel: Vec<crate::panel::PanelItem>,
}

fn default_voices() -> u8 {
    8
}

impl Patch {
    /// Make an empty patch of `kind`: 8 voices for an instrument, 1 for an effect.
    pub fn new(kind: PatchKind, name: &str) -> Self {
        Self {
            version: FORMAT_VERSION,
            name: name.to_owned(),
            tags: Vec::new(),
            kind,
            voices: match kind {
                PatchKind::Instrument => default_voices(),
                PatchKind::Effect => 1,
            },
            knobs: Vec::new(),
            graph: Graph::default(),
            panel: Vec::new(),
        }
    }

    /// Give the patch with values in their ranges: the voices from 1 to
    /// [`MAX_VOICES`] (1 for an effect), the parameter lists of the length of
    /// their kinds.
    pub fn normalized(mut self) -> Self {
        self.voices = match self.kind {
            PatchKind::Instrument => self.voices.clamp(1, MAX_VOICES),
            PatchKind::Effect => 1,
        };
        normalize_graph(&mut self.graph);
        self
    }

    /// Give the name of knob `index` (from 0) for people.
    pub fn knob_name(&self, index: usize) -> String {
        self.knobs
            .get(index)
            .filter(|n| !n.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("Knob {}", index + 1))
    }
}

/// Read a module path: IDs with `/` between them, for example `5/2` (module
/// 2 in the sub-patch module 5).
///
/// # Errors
///
/// Gives an error if a part is not a number.
pub fn parse_path(text: &str) -> Result<Vec<ModuleId>, EditError> {
    text.split('/')
        .map(|part| {
            part.trim()
                .parse()
                .map(ModuleId)
                .map_err(|_| EditError::Invalid(format!("`{text}` is not a module path.")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_check_ports_and_clamp_values() {
        let mut graph = Graph::default();
        let osc = graph.add(ModuleKind::Osc).unwrap();
        let out = graph.add(ModuleKind::AudioOut).unwrap();
        assert_eq!(osc, ModuleId(1));
        graph.connect_named(osc, "out", out, "L").unwrap();
        assert!(graph.connect_named(osc, "out", out, "L").is_err());
        assert!(graph.connect_named(osc, "nope", out, "R").is_err());
        graph.connect_named(osc, "1", out, "2").unwrap();
        assert_eq!(graph.cables.len(), 2);
        let module = graph.module_mut(osc).unwrap();
        assert_eq!(module.set_param("1", "tune", 99.0), Ok(48.0));
        assert_eq!(module.set_param("1", "Wave", 2.4), Ok(2.0));
        assert_eq!(module.set_param_text("1", "wave", "SINE"), Ok(3.0));
        assert_eq!(module.set_param_text("1", "Tune", " -3 "), Ok(-3.0));
        assert!(module.set_param_text("1", "Wave", "noise").is_err());
        assert!(module.set_param_text("1", "Tune", "high").is_err());
        assert!(module.set_param("1", "Cutoff", 1.0).is_err());
        assert_eq!(graph.disconnect(out, 0, None), 1);
        graph.remove(osc).unwrap();
        assert!(graph.cables.is_empty());
        assert!(graph.remove(osc).is_err());
    }

    #[test]
    fn sub_patch_ports_come_from_its_inside() {
        let mut graph = Graph::default();
        let sub = graph.add(ModuleKind::SubPatch).unwrap();
        let inner = graph.graph_at_mut(&[sub]).unwrap();
        let input = inner.add(ModuleKind::SubIn).unwrap();
        let output = inner.add(ModuleKind::SubOut).unwrap();
        inner
            .module_mut(output)
            .unwrap()
            .set_param("x", "Port", 2.0)
            .unwrap();
        inner.module_mut(input).unwrap().name = "Signal".into();
        let module = graph.module(sub).unwrap();
        let inputs: Vec<String> = module.inputs().into_iter().map(|p| p.name).collect();
        let outputs: Vec<String> = module.outputs().into_iter().map(|p| p.name).collect();
        assert_eq!(inputs, ["Signal"]);
        assert_eq!(outputs, ["Out 1", "Out 2"]);
        assert_eq!(graph.module_count(), 3);
        assert_eq!(parse_path("1/2").unwrap(), [ModuleId(1), ModuleId(2)]);
        assert!(parse_path("x").is_err());
    }

    #[test]
    fn a_copy_pastes_with_new_ids_and_its_inner_cables() {
        let mut graph = Graph::default();
        let osc = graph.add(ModuleKind::Osc).unwrap();
        let filter = graph.add(ModuleKind::Filter).unwrap();
        let out = graph.add(ModuleKind::AudioOut).unwrap();
        graph.connect_named(osc, "Out", filter, "In").unwrap();
        graph.connect_named(filter, "Out", out, "L").unwrap();
        let part = graph.extract(&[osc, filter]);
        assert_eq!((part.modules.len(), part.cables.len()), (2, 1));
        let ids = graph.paste(&part, (10.0, 20.0)).unwrap();
        assert_eq!(ids, [ModuleId(4), ModuleId(5)]);
        assert_eq!(graph.cables.len(), 3);
        assert!(graph.cables.contains(&Cable {
            from: ids[0],
            output: 0,
            to: ids[1],
            input: 0,
        }));
        let moved = graph.module(ids[0]).unwrap().position;
        let original = graph.module(osc).unwrap().position;
        assert_eq!(moved, (original.0 + 10.0, original.1 + 20.0));
    }

    #[test]
    fn core_code_gives_ports_and_keeps_param_values() {
        let mut graph = Graph::default();
        let id = graph.add(ModuleKind::Core).unwrap();
        let module = graph.module_mut(id).unwrap();
        module
            .set_code("in x; out y; param g = 0.5 [0, 1]; y = x * g;")
            .unwrap();
        module.set_param("1", "g", 0.25).unwrap();
        module
            .set_code("in x, z; out y; param h = 1; param g = 0.5 [0, 1]; y = x * g * h + z;")
            .unwrap();
        assert_eq!(module.params, [1.0, 0.25]);
        assert_eq!(module.inputs().len(), 2);
        assert!(module.set_code("y = ;").is_err());
        assert_eq!(module.inputs().len(), 2);
    }
}
