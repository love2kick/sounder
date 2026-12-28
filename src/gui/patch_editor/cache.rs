//! The compiled facts of the shown graph: the ports, the paths and the signals of the cables.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::Ui;
use sounder_patch::compile::{Analysis, CablePath};
use sounder_patch::library::{OutRate, Rate};
use sounder_patch::model::Graph;
use sounder_patch::{ModuleId, ModuleKind, Patch};

use super::state_id;
use crate::controller::PatchOwner;

/// The ports of one module of the open graph.
#[derive(Debug, Clone)]
pub(super) struct Ports {
    pub(super) inputs: Vec<(String, Rate)>,
    pub(super) outputs: Vec<(String, OutRate)>,
}

/// What the editor knows of a patch. It changes only when the patch or the
/// open graph changes, so the frames reuse it.
pub(super) struct Cache {
    patch: Patch,
    path: Vec<ModuleId>,
    pub(super) analysis: Analysis,
    /// The ports of each module of the open graph.
    pub(super) ports: HashMap<ModuleId, Ports>,
    /// The problems of each module of the open graph.
    pub(super) problems: HashMap<ModuleId, Vec<String>>,
    /// The cables of the open graph with an error, by index.
    pub(super) bad_cables: HashMap<usize, String>,
}

impl Cache {
    pub(super) fn new(patch: &Patch, path: &[ModuleId]) -> Self {
        let analysis = sounder_patch::analyze(patch);
        let graph = patch.graph.graph_at(path).cloned().unwrap_or_default();
        let prefix = path_prefix(path);
        let ports = graph
            .modules
            .iter()
            .map(|m| {
                let ports = Ports {
                    inputs: m.inputs().into_iter().map(|p| (p.name, p.rate)).collect(),
                    outputs: m.outputs().into_iter().map(|p| (p.name, p.rate)).collect(),
                };
                (m.id, ports)
            })
            .collect();
        let mut problems: HashMap<ModuleId, Vec<String>> = HashMap::new();
        let mut bad_cables = HashMap::new();
        for problem in &analysis.problems {
            if let Some(id) = problem.module.as_deref().and_then(|p| local_id(p, &prefix)) {
                problems.entry(id).or_default().push(problem.text.clone());
            }
            if let Some(index) = problem
                .cable
                .as_ref()
                .and_then(|c| cable_index(&graph, c, &prefix))
            {
                bad_cables.insert(index, problem.text.clone());
            }
        }
        Self {
            patch: patch.clone(),
            path: path.to_vec(),
            analysis,
            ports,
            problems,
            bad_cables,
        }
    }

    /// Give the rate and the voicing (`true` for each voice) of output
    /// `output` of module `id` of the open graph. A sub-patch output has the
    /// signal of its output module inside.
    pub(super) fn signal(&self, graph: &Graph, id: ModuleId, output: u8) -> Option<(Rate, bool)> {
        let prefix = path_prefix(&self.path);
        let module = graph.module(id)?;
        let (path, port) = match &module.sub {
            Some(sub) => {
                let inner = sub.modules.iter().find(|m| {
                    m.kind == ModuleKind::SubOut && m.sub_port() == usize::from(output)
                })?;
                (format!("{prefix}{id}/{}", inner.id), 0)
            }
            None => (format!("{prefix}{id}"), usize::from(output)),
        };
        let signals = self.analysis.signals.get(&path)?;
        Some((*signals.rates.get(port)?, signals.poly))
    }
}

/// Give the path prefix of the modules of the graph at `path`: `""` or `"5/"`.
pub(super) fn path_prefix(path: &[ModuleId]) -> String {
    path.iter().map(|id| format!("{id}/")).collect()
}

/// Give the ID in the open graph of the module path `path`, or of the
/// sub-patch module in the open graph that holds it.
pub(super) fn local_id(path: &str, prefix: &str) -> Option<ModuleId> {
    let rest = path.strip_prefix(prefix)?;
    let first = rest.split('/').next()?;
    first.parse().ok().map(ModuleId)
}

/// Give the index of the cable of `graph` with the paths of `cable`.
fn cable_index(graph: &Graph, cable: &CablePath, prefix: &str) -> Option<usize> {
    let from = cable
        .from
        .strip_prefix(prefix)?
        .parse()
        .ok()
        .map(ModuleId)?;
    let to = cable.to.strip_prefix(prefix)?.parse().ok().map(ModuleId)?;
    graph.cables.iter().position(|c| {
        c.from == from && c.to == to && c.output == cable.output && c.input == cable.input
    })
}

/// Give the cache of the patch of `owner` at `path`: the one of the last
/// frame if nothing changed.
pub(super) fn cache(ui: &Ui, owner: PatchOwner, patch: &Patch, path: &[ModuleId]) -> Arc<Cache> {
    let id = state_id(owner).with("cache");
    if let Some(cache) = ui.data(|d| d.get_temp::<Arc<Cache>>(id))
        && cache.path == path
        && cache.patch == *patch
    {
        return cache;
    }
    let cache = Arc::new(Cache::new(patch, path));
    ui.data_mut(|d| d.insert_temp(id, Arc::clone(&cache)));
    cache
}
