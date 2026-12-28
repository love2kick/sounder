//! A graph of modules and cables, and its edits.

use serde::{Deserialize, Serialize};

use super::{BOX_WIDTH, EditError, MAX_MODULES, Module, ModuleId, find_name};
use crate::library::ModuleKind;

/// The space between two columns of [`Graph::arrange`] in points.
const COLUMN_GAP: f32 = 56.0;

/// The space between two boxes in a column of [`Graph::arrange`] in points.
const ROW_GAP: f32 = 14.0;

/// A cable from an output port to an input port of the same graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cable {
    /// The source module.
    pub from: ModuleId,
    /// The output port of the source, from 0.
    pub output: u8,
    /// The target module.
    pub to: ModuleId,
    /// The input port of the target, from 0.
    pub input: u8,
}

/// Give the column of module `index` for [`Graph::arrange`]: one after its
/// furthest source. A source on the path of the search (a loop) does not count.
fn longest_path(
    index: usize,
    sources: &[Vec<usize>],
    depth: &mut [Option<usize>],
    visiting: &mut [bool],
) -> usize {
    if let Some(known) = depth[index] {
        return known;
    }
    visiting[index] = true;
    let mut column = 0;
    for &source in &sources[index] {
        if !visiting[source] {
            column = column.max(longest_path(source, sources, depth, visiting) + 1);
        }
    }
    visiting[index] = false;
    depth[index] = Some(column);
    column
}

/// A graph of modules and cables: the top level of a patch or the inside of a sub-patch.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    /// The modules in the order of their creation.
    #[serde(default)]
    pub modules: Vec<Module>,
    /// The cables.
    #[serde(default)]
    pub cables: Vec<Cable>,
}

impl Graph {
    /// Give the module with this ID.
    pub fn module(&self, id: ModuleId) -> Option<&Module> {
        self.modules.iter().find(|m| m.id == id)
    }

    /// Give the module with this ID, for a change.
    pub fn module_mut(&mut self, id: ModuleId) -> Option<&mut Module> {
        self.modules.iter_mut().find(|m| m.id == id)
    }

    /// Give the next free module ID.
    fn next_id(&self) -> ModuleId {
        ModuleId(self.modules.iter().map(|m| m.id.0).max().unwrap_or(0) + 1)
    }

    /// Add a module of `kind` and give its ID. The module goes to the right
    /// of the others in the editor.
    ///
    /// # Errors
    ///
    /// Gives an error if the graph has [`MAX_MODULES`] modules.
    pub fn add(&mut self, kind: ModuleKind) -> Result<ModuleId, EditError> {
        if self.modules.len() >= MAX_MODULES {
            return Err(EditError::Invalid(format!(
                "A graph has at most {MAX_MODULES} modules."
            )));
        }
        let id = self.next_id();
        let mut module = Module::new(id, kind);
        let column = self.modules.len() as f32;
        module.position = (
            40.0 + 140.0 * (column % 8.0),
            40.0 + 90.0 * (column / 8.0).floor(),
        );
        self.modules.push(module);
        Ok(id)
    }

    /// Remove a module and its cables.
    ///
    /// # Errors
    ///
    /// Gives an error if the module does not exist.
    pub fn remove(&mut self, id: ModuleId) -> Result<(), EditError> {
        let before = self.modules.len();
        self.modules.retain(|m| m.id != id);
        if self.modules.len() == before {
            return Err(EditError::NoModule(id.to_string()));
        }
        self.cables.retain(|c| c.from != id && c.to != id);
        Ok(())
    }

    /// Give the output port index of `id` by its name or number.
    ///
    /// # Errors
    ///
    /// Gives an error if the module or the port does not exist.
    pub fn output_index(&self, id: ModuleId, port: &str) -> Result<u8, EditError> {
        let module = self
            .module(id)
            .ok_or_else(|| EditError::NoModule(id.to_string()))?;
        let outputs = module.outputs();
        find_name(outputs.iter().map(|p| p.name.as_str()), port)
            .map(|i| i as u8)
            .ok_or_else(|| EditError::NoPort {
                module: id.to_string(),
                what: "output",
                name: port.to_owned(),
            })
    }

    /// Give the input port index of `id` by its name or number.
    ///
    /// # Errors
    ///
    /// Gives an error if the module or the port does not exist.
    pub fn input_index(&self, id: ModuleId, port: &str) -> Result<u8, EditError> {
        let module = self
            .module(id)
            .ok_or_else(|| EditError::NoModule(id.to_string()))?;
        let inputs = module.inputs();
        find_name(inputs.iter().map(|p| p.name.as_str()), port)
            .map(|i| i as u8)
            .ok_or_else(|| EditError::NoPort {
                module: id.to_string(),
                what: "input",
                name: port.to_owned(),
            })
    }

    /// Connect output `output` of `from` to input `input` of `to`. More than
    /// one cable into an input add up.
    ///
    /// # Errors
    ///
    /// Gives an error if a module or a port does not exist, or the cable exists.
    pub fn connect(
        &mut self,
        from: ModuleId,
        output: u8,
        to: ModuleId,
        input: u8,
    ) -> Result<(), EditError> {
        let source = self
            .module(from)
            .ok_or_else(|| EditError::NoModule(from.to_string()))?;
        if usize::from(output) >= source.outputs().len() {
            return Err(EditError::NoPort {
                module: from.to_string(),
                what: "output",
                name: (output + 1).to_string(),
            });
        }
        let target = self
            .module(to)
            .ok_or_else(|| EditError::NoModule(to.to_string()))?;
        if usize::from(input) >= target.inputs().len() {
            return Err(EditError::NoPort {
                module: to.to_string(),
                what: "input",
                name: (input + 1).to_string(),
            });
        }
        let cable = Cable {
            from,
            output,
            to,
            input,
        };
        if self.cables.contains(&cable) {
            return Err(EditError::Invalid("The cable exists.".into()));
        }
        self.cables.push(cable);
        Ok(())
    }

    /// Connect two ports by their names (see [`Self::output_index`] and [`Self::input_index`]).
    ///
    /// # Errors
    ///
    /// Gives an error if a module or a port does not exist, or the cable exists.
    pub fn connect_named(
        &mut self,
        from: ModuleId,
        output: &str,
        to: ModuleId,
        input: &str,
    ) -> Result<(), EditError> {
        let output = self.output_index(from, output)?;
        let input = self.input_index(to, input)?;
        self.connect(from, output, to, input)
    }

    /// Remove the cables into input `input` of `to`, only the one from
    /// `from` if it is given. Give the number of removed cables.
    pub fn disconnect(&mut self, to: ModuleId, input: u8, from: Option<(ModuleId, u8)>) -> usize {
        let before = self.cables.len();
        self.cables.retain(|c| {
            !(c.to == to && c.input == input && from.is_none_or(|f| (c.from, c.output) == f))
        });
        before - self.cables.len()
    }

    /// Give the graph at `path` (the IDs of sub-patch modules from this
    /// graph down). An empty path gives this graph.
    pub fn graph_at(&self, path: &[ModuleId]) -> Option<&Graph> {
        match path.split_first() {
            None => Some(self),
            Some((id, rest)) => self.module(*id)?.sub.as_deref()?.graph_at(rest),
        }
    }

    /// Give the graph at `path` for a change (see [`Self::graph_at`]).
    pub fn graph_at_mut(&mut self, path: &[ModuleId]) -> Option<&mut Graph> {
        match path.split_first() {
            None => Some(self),
            Some((id, rest)) => self.module_mut(*id)?.sub.as_deref_mut()?.graph_at_mut(rest),
        }
    }

    /// Give a graph with the modules `ids` and the cables between them: a
    /// copy for the clipboard.
    pub fn extract(&self, ids: &[ModuleId]) -> Graph {
        Graph {
            modules: self
                .modules
                .iter()
                .filter(|m| ids.contains(&m.id))
                .cloned()
                .collect(),
            cables: self
                .cables
                .iter()
                .filter(|c| ids.contains(&c.from) && ids.contains(&c.to))
                .copied()
                .collect(),
        }
    }

    /// Add the modules and the cables of `part` with new IDs, moved by
    /// `offset` points in the editor, and give the new IDs.
    ///
    /// # Errors
    ///
    /// Gives an error if the graph has no room for the modules. Then nothing changes.
    pub fn paste(&mut self, part: &Graph, offset: (f32, f32)) -> Result<Vec<ModuleId>, EditError> {
        if self.modules.len() + part.modules.len() > MAX_MODULES {
            return Err(EditError::Invalid(format!(
                "A graph has at most {MAX_MODULES} modules."
            )));
        }
        let first = self.next_id().0;
        let new_id = |old: ModuleId| {
            part.modules
                .iter()
                .position(|m| m.id == old)
                .map(|index| ModuleId(first + index as u32))
        };
        let mut ids = Vec::with_capacity(part.modules.len());
        for (index, module) in part.modules.iter().enumerate() {
            let id = ModuleId(first + index as u32);
            let mut module = module.clone();
            module.id = id;
            module.position = (module.position.0 + offset.0, module.position.1 + offset.1);
            self.modules.push(module);
            ids.push(id);
        }
        for cable in &part.cables {
            if let (Some(from), Some(to)) = (new_id(cable.from), new_id(cable.to)) {
                self.cables.push(Cable { from, to, ..*cable });
            }
        }
        Ok(ids)
    }

    /// Place the modules in columns from left to right in the order of the
    /// signal: each module goes one column after its furthest source (a
    /// loop does not count), a module without sources one column before its
    /// first target. In a column, a module goes near the middle of its sources.
    pub fn arrange(&mut self) {
        let count = self.modules.len();
        let index_of = |id: ModuleId| self.modules.iter().position(|m| m.id == id);
        let mut sources: Vec<Vec<usize>> = vec![Vec::new(); count];
        let mut targets: Vec<Vec<usize>> = vec![Vec::new(); count];
        for cable in &self.cables {
            if let (Some(from), Some(to)) = (index_of(cable.from), index_of(cable.to))
                && from != to
            {
                sources[to].push(from);
                targets[from].push(to);
            }
        }
        let mut depth: Vec<Option<usize>> = vec![None; count];
        let mut visiting = vec![false; count];
        for index in 0..count {
            longest_path(index, &sources, &mut depth, &mut visiting);
        }
        let mut depth: Vec<usize> = depth.into_iter().map(Option::unwrap_or_default).collect();
        for index in 0..count {
            if sources[index].is_empty()
                && let Some(first) = targets[index].iter().map(|t| depth[*t]).min()
            {
                depth[index] = first.saturating_sub(1);
            }
        }
        let columns = depth.iter().max().map_or(0, |d| d + 1);
        let mut rows: Vec<f32> = vec![0.0; count];
        for column in 0..columns {
            let mut members: Vec<usize> = (0..count).filter(|i| depth[*i] == column).collect();
            let center = |index: &usize| {
                let placed: Vec<f32> = sources[*index]
                    .iter()
                    .filter(|s| depth[**s] < column)
                    .map(|s| rows[*s])
                    .collect();
                if placed.is_empty() {
                    f32::MAX
                } else {
                    placed.iter().sum::<f32>() / placed.len() as f32
                }
            };
            members.sort_by(|a, b| center(a).total_cmp(&center(b)).then(a.cmp(b)));
            let mut y = 40.0;
            for index in members {
                let module = &mut self.modules[index];
                let x = 40.0 + column as f32 * (BOX_WIDTH + COLUMN_GAP);
                module.position = (x, y);
                rows[index] = y;
                y += module.box_height() + ROW_GAP;
            }
        }
    }

    /// The number of modules in the graph and in all sub-patches.
    pub fn module_count(&self) -> usize {
        self.modules
            .iter()
            .map(|m| 1 + m.sub.as_ref().map_or(0, |g| g.module_count()))
            .sum()
    }
}

/// Give each module of `graph` and its sub-patches a parameter list of the
/// right length with values in range.
pub(super) fn normalize_graph(graph: &mut Graph) {
    for module in &mut graph.modules {
        let specs = module.param_specs();
        module.pad_params(&specs);
        for (value, spec) in module.params.iter_mut().zip(&specs) {
            *value = spec.clamp(*value);
        }
        if let Some(sub) = &mut module.sub {
            normalize_graph(sub);
        }
    }
}
