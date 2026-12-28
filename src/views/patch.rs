//! Text views of a patch of Sounder Patch.

/// Give the lines of a patch for the console: the modules with their values
/// and ports, the cables, the modules of the sub-patches indented.
pub fn describe_patch(patch: &sounder_patch::Patch) -> Vec<String> {
    let knobs: Vec<String> = patch
        .knobs
        .iter()
        .enumerate()
        .filter(|(_, name)| !name.is_empty())
        .map(|(i, name)| format!("{} {name}", i + 1))
        .collect();
    let mut lines = vec![format!(
        "Sounder Patch \"{}\" ({}, {} voice(s)){}",
        patch.name,
        patch.kind.label(),
        patch.voices,
        if knobs.is_empty() {
            String::new()
        } else {
            format!(", knobs: {}", knobs.join(", "))
        }
    )];
    describe_graph(&patch.graph, "", &mut lines);
    lines.extend(describe_panel(patch));
    lines
}

/// Give one line for each item of the panel of a patch: its number (from
/// 1), its control, its parameter or source, its cell and its size.
pub fn describe_panel(patch: &sounder_patch::Patch) -> Vec<String> {
    if patch.panel.is_empty() {
        return vec!["Panel: a knob for each knob module (no items).".into()];
    }
    let mut lines = vec!["Panel:".to_owned()];
    for (index, item) in patch.panel.iter().enumerate() {
        let what = match (&item.source, item.control.is_parameter()) {
            (_, true) => format!(
                "knob {} \"{}\"",
                item.knob + 1,
                patch.knob_name(usize::from(item.knob))
            ),
            (Some(source), _) => format!("{}.{}", source.module, source.output + 1),
            (None, _) => format!("\"{}\"", item.text),
        };
        lines.push(format!(
            "  {} {} {what} at {},{} size {}x{}",
            index + 1,
            item.control.label(),
            item.cell.0,
            item.cell.1,
            item.size.0,
            item.size.1
        ));
    }
    lines
}

/// Add the lines of `graph` with the path prefix `prefix` (empty at the top).
fn describe_graph(graph: &sounder_patch::Graph, prefix: &str, lines: &mut Vec<String>) {
    let indent = "  ".repeat(prefix.matches('/').count() + 1);
    for module in &graph.modules {
        let path = format!("{prefix}{}", module.id);
        let specs = module.param_specs();
        let values: Vec<String> = specs
            .iter()
            .zip(&module.params)
            .map(
                |(spec, value)| match spec.steps.get(value.round().max(0.0) as usize) {
                    Some(step) if !spec.steps.is_empty() => format!("{}={step}", spec.name),
                    _ => format!("{}={value}", spec.name),
                },
            )
            .collect();
        let inputs: Vec<String> = module.inputs().into_iter().map(|p| p.name).collect();
        let outputs: Vec<String> = module.outputs().into_iter().map(|p| p.name).collect();
        let mut line = format!(
            "{indent}{path} {} \"{}\"",
            module.kind.label(),
            module.title()
        );
        if module.voicing != sounder_patch::Voicing::Auto {
            line.push_str(&format!(" [{:?}]", module.voicing).to_lowercase());
        }
        for (label, list) in [("", &values), ("in: ", &inputs), ("out: ", &outputs)] {
            if !list.is_empty() {
                line.push_str(&format!("  {label}{}", list.join(", ")));
            }
        }
        lines.push(line);
        if !module.code.is_empty() {
            lines.push(format!(
                "{indent}  code: {}",
                module.code.replace('\n', " ")
            ));
        }
        if let Some(sub) = &module.sub {
            describe_graph(sub, &format!("{path}/"), lines);
        }
    }
    for cable in &graph.cables {
        let port = |id: sounder_patch::ModuleId, index: u8, output: bool| {
            let names = graph.module(id).map(|m| {
                if output {
                    m.outputs().into_iter().map(|p| p.name).collect::<Vec<_>>()
                } else {
                    m.inputs().into_iter().map(|p| p.name).collect()
                }
            });
            let name = names
                .and_then(|n| n.get(usize::from(index)).cloned())
                .unwrap_or_else(|| (index + 1).to_string());
            format!("{prefix}{id}.{name}")
        };
        lines.push(format!(
            "{indent}{} -> {}",
            port(cable.from, cable.output, true),
            port(cable.to, cable.input, false)
        ));
    }
}

/// Give the lines of the module kinds for the console: the label, the name,
/// the ports with their rates and the parameters, by group.
pub fn describe_module_kinds() -> Vec<String> {
    let mut lines = Vec::new();
    let mut group = None;
    for kind in sounder_patch::ModuleKind::ALL {
        let category = kind.category();
        if group != Some(category) {
            lines.push(format!("{}:", category.name()));
            group = Some(category);
        }
        let inputs: Vec<String> = kind
            .inputs()
            .iter()
            .map(|p| format!("{} ({})", p.name, p.rate.name()))
            .collect();
        let outputs: Vec<&str> = kind.outputs().iter().map(|p| p.name).collect();
        let params: Vec<&str> = kind.params().iter().map(|p| p.name).collect();
        let mut line = format!("  {:<11} {}", kind.label(), kind.name());
        for (label, list) in [
            ("in", inputs.join(", ")),
            ("out", outputs.join(", ")),
            ("params", params.join(", ")),
        ] {
            if !list.is_empty() {
                line.push_str(&format!(". {label}: {list}"));
            }
        }
        lines.push(line);
    }
    lines.push(
        "  Core and subpatch modules take their ports from their code or from their \
         subin and subout modules."
            .into(),
    );
    lines
}
