//! Tests of the compiler.

use super::*;
use crate::factory;
use crate::model::ModuleId;

/// Give the node of the module at `path`.
fn node<'a>(program: &'a Program, path: &str) -> &'a NodeSpec {
    program
        .nodes
        .iter()
        .find(|n| n.path == path)
        .unwrap_or_else(|| panic!("no node {path}"))
}

/// Give the node of the first module named `name` in the top graph of `patch`.
fn named<'a>(program: &'a Program, patch: &Patch, name: &str) -> &'a NodeSpec {
    let id = patch
        .graph
        .modules
        .iter()
        .find(|m| m.name == name)
        .unwrap_or_else(|| panic!("no module {name}"))
        .id;
    node(program, &id.to_string())
}

#[test]
fn the_factory_synth_finds_voices_and_rates() {
    let patch = factory::subtractive();
    let program = compile(&patch).unwrap();
    assert_eq!(program.voices, 8);
    assert_eq!(program.nodes.len(), patch.graph.modules.len());
    assert_eq!(program.delayed, 0);
    assert!(program.free_running, "the vibrato LFO runs free");
    let osc = named(&program, &patch, "Saw A");
    assert!(osc.poly);
    assert_eq!(osc.out_rates, [Rate::Audio]);
    // The pitch input adds the voice pitch and the vibrato for all voices.
    assert_eq!(osc.inputs[0].sources.len(), 2);
    assert!(!osc.inputs[0].audio);
    let lfo = named(&program, &patch, "Vibrato LFO");
    assert!(!lfo.poly && lfo.control());
    let vibrato = named(&program, &patch, "Vibrato depth");
    assert!(!vibrato.poly && vibrato.control());
    let volume = named(&program, &patch, "Volume");
    assert!(volume.poly && !volume.control());
    let out = named(&program, &patch, "Out");
    assert!(!out.poly);
    assert!(out.inputs[0].sources[0].sum_voices);
    // Each node runs after its sources.
    for (position, node) in program.nodes.iter().enumerate() {
        for source in node.inputs.iter().flat_map(|i| &i.sources) {
            assert!(source.node < position, "{} reads a later node", node.path);
        }
    }
}

#[test]
fn a_loop_gets_one_block_of_delay() {
    let patch = factory::dub_delay();
    let program = compile(&patch).unwrap();
    assert_eq!(program.voices, 1);
    assert_eq!(program.delayed, 1);
    let line = named(&program, &patch, "Left line");
    let delayed: Vec<&Source> = line.inputs[0]
        .sources
        .iter()
        .filter(|s| s.delayed)
        .collect();
    assert_eq!(delayed.len(), 1);
    assert_eq!(program.nodes[delayed[0].node].kind, ModuleKind::Core);
}

/// Make an instrument patch with an output and the modules `kinds`.
fn patch_with(kinds: &[ModuleKind]) -> (Patch, Vec<ModuleId>) {
    let mut patch = Patch::new(PatchKind::Instrument, "Test");
    let ids = kinds
        .iter()
        .map(|kind| patch.graph.add(*kind).unwrap())
        .collect();
    (patch, ids)
}

#[test]
fn an_audio_signal_into_a_control_input_is_an_error() {
    let (mut patch, ids) = patch_with(&[ModuleKind::Osc, ModuleKind::Lfo, ModuleKind::AudioOut]);
    patch
        .graph
        .connect_named(ids[0], "Out", ids[1], "Rate")
        .unwrap();
    patch
        .graph
        .connect_named(ids[1], "Out", ids[2], "L")
        .unwrap();
    let error = compile(&patch).unwrap_err();
    assert_eq!(error.lines.len(), 1);
    assert!(error.lines[0].contains("control input"), "{error}");
    assert!(error.lines[0].contains("tocontrol"), "{error}");
    // A `tocontrol` module between them makes it right.
    let to_control = patch.graph.add(ModuleKind::ToControl).unwrap();
    patch.graph.disconnect(ids[1], 0, None);
    patch
        .graph
        .connect_named(ids[0], "Out", to_control, "In")
        .unwrap();
    patch
        .graph
        .connect_named(to_control, "Out", ids[1], "Rate")
        .unwrap();
    let program = compile(&patch).unwrap();
    assert!(node(&program, &ids[1].to_string()).control());
}

#[test]
fn the_rate_follows_the_inputs_of_math_modules() {
    let (mut patch, ids) = patch_with(&[
        ModuleKind::Constant,
        ModuleKind::Add,
        ModuleKind::Noise,
        ModuleKind::Multiply,
        ModuleKind::AudioOut,
    ]);
    let [constant, add, noise, multiply, out] = ids[..] else {
        unreachable!()
    };
    patch
        .graph
        .connect_named(constant, "Out", add, "A")
        .unwrap();
    patch
        .graph
        .connect_named(add, "Out", multiply, "A")
        .unwrap();
    patch
        .graph
        .connect_named(noise, "Out", multiply, "B")
        .unwrap();
    patch
        .graph
        .connect_named(multiply, "Out", out, "L")
        .unwrap();
    let program = compile(&patch).unwrap();
    assert_eq!(node(&program, "2").out_rates, [Rate::Control]);
    assert_eq!(node(&program, "4").out_rates, [Rate::Audio]);
    assert!(!node(&program, "4").poly);
}

#[test]
fn kinds_that_do_not_fit_the_patch_are_errors() {
    let mut effect = Patch::new(PatchKind::Effect, "Fx");
    effect.graph.add(ModuleKind::VoiceIn).unwrap();
    let error = compile(&effect).unwrap_err();
    assert_eq!(error.lines.len(), 2, "{error}");
    assert!(error.to_string().contains("no audio output"));
    assert!(error.to_string().contains("an effect patch has no voices"));

    let (mut patch, ids) = patch_with(&[ModuleKind::Knob, ModuleKind::AudioOut]);
    patch.graph.module_mut(ids[0]).unwrap().voicing = crate::model::Voicing::Poly;
    assert!(
        compile(&patch)
            .unwrap_err()
            .to_string()
            .contains("once for all")
    );
}

#[test]
fn a_core_error_names_the_module_and_the_place() {
    let (mut patch, ids) = patch_with(&[ModuleKind::Core, ModuleKind::AudioOut]);
    patch.graph.module_mut(ids[0]).unwrap().code = "out y;\ny = x;".into();
    let error = compile(&patch).unwrap_err();
    assert!(
        error.lines[0].starts_with("Module 1 (Core code 1): line 2, column 5"),
        "{error}"
    );
}

#[test]
fn sub_patches_flatten_into_direct_cables() {
    let (mut patch, ids) = patch_with(&[
        ModuleKind::VoiceIn,
        ModuleKind::SubPatch,
        ModuleKind::AudioOut,
    ]);
    let [voice, sub, out] = ids[..] else {
        unreachable!()
    };
    let inner = patch.graph.graph_at_mut(&[sub]).unwrap();
    let input = inner.add(ModuleKind::SubIn).unwrap();
    let osc = inner.add(ModuleKind::Osc).unwrap();
    let output = inner.add(ModuleKind::SubOut).unwrap();
    inner.connect_named(input, "Out", osc, "Pitch").unwrap();
    inner.connect_named(osc, "Out", output, "In").unwrap();
    patch
        .graph
        .connect_named(voice, "Pitch", sub, "In 1")
        .unwrap();
    patch.graph.connect_named(sub, "Out 1", out, "L").unwrap();
    let program = compile(&patch).unwrap();
    let paths: Vec<&str> = program.nodes.iter().map(|n| n.path.as_str()).collect();
    assert_eq!(paths, ["1", "2/2", "3"]);
    let osc = node(&program, "2/2");
    assert!(osc.poly);
    assert_eq!(osc.inputs[0].sources[0].node, 0);
    assert_eq!(node(&program, "3").inputs[0].sources[0].node, 1);
}

#[test]
fn the_key_changes_with_the_structure_only() {
    let patch = factory::subtractive();
    let key = compile(&patch).unwrap().key;
    let mut values = patch.clone();
    values.graph.modules[5].params[1] = 12.0;
    assert_eq!(compile(&values).unwrap().key, key);
    let mut cables = patch.clone();
    cables.graph.cables.pop();
    assert_ne!(compile(&cables).unwrap().key, key);
    let mut voices = patch.clone();
    voices.voices = 4;
    assert_ne!(compile(&voices).unwrap().key, key);
    let (mut table, ids) = patch_with(&[ModuleKind::Wavetable, ModuleKind::AudioOut]);
    let first = compile(&table).unwrap().key;
    table.graph.module_mut(ids[0]).unwrap().params[0] = 3.0;
    assert_ne!(compile(&table).unwrap().key, first);
}

/// Make an instrument with `count` modules: chains of oscillators, filters,
/// envelopes and math, all into one output.
pub(crate) fn large_patch(count: usize) -> Patch {
    let mut patch = Patch::new(PatchKind::Instrument, "Large");
    let graph = &mut patch.graph;
    let voice = graph.add(ModuleKind::VoiceIn).unwrap();
    let out = graph.add(ModuleKind::AudioOut).unwrap();
    while graph.modules.len() + 5 <= count {
        let osc = graph.add(ModuleKind::Osc).unwrap();
        let filter = graph.add(ModuleKind::Filter).unwrap();
        let env = graph.add(ModuleKind::Adsr).unwrap();
        let vca = graph.add(ModuleKind::Multiply).unwrap();
        let gain = graph.add(ModuleKind::Scale).unwrap();
        graph.connect_named(voice, "Pitch", osc, "Pitch").unwrap();
        graph.connect_named(voice, "Gate", env, "Gate").unwrap();
        graph.connect_named(osc, "Out", filter, "In").unwrap();
        graph.connect_named(env, "Out", vca, "B").unwrap();
        graph.connect_named(filter, "Out", vca, "A").unwrap();
        graph.connect_named(vca, "Out", gain, "In").unwrap();
        graph.connect_named(gain, "Out", out, "L").unwrap();
    }
    while graph.modules.len() < count {
        graph.add(ModuleKind::Constant).unwrap();
    }
    patch
}

#[test]
fn a_patch_of_500_modules_compiles_fast() {
    let patch = large_patch(500);
    assert_eq!(patch.graph.modules.len(), 500);
    let start = std::time::Instant::now();
    let program = compile(&patch).unwrap();
    let elapsed = start.elapsed();
    assert_eq!(program.nodes.len(), 500);
    // The limit holds for the release build. A debug build is about ten times slower.
    let limit = if cfg!(debug_assertions) { 500 } else { 50 };
    assert!(elapsed.as_millis() < limit, "the compile took {elapsed:?}");
}

#[test]
fn the_analysis_gives_rates_voices_and_problems_on_cables() {
    let (mut patch, ids) = patch_with(&[ModuleKind::Osc, ModuleKind::Lfo, ModuleKind::AudioOut]);
    patch
        .graph
        .connect_named(ids[0], "Out", ids[1], "Rate")
        .unwrap();
    let analysis = analyze(&patch);
    assert_eq!(analysis.problems.len(), 1);
    let problem = &analysis.problems[0];
    assert_eq!(problem.module.as_deref(), Some("2"));
    assert_eq!(
        problem.cable,
        Some(CablePath {
            from: "1".into(),
            output: 0,
            to: "2".into(),
            input: 0,
        })
    );
    assert_eq!(analysis.signals["1"].rates, [Rate::Audio]);
    assert_eq!(analysis.signals["2"].rates, [Rate::Control]);
    // The sub-patch ports have the signals that pass through them.
    let patch = factory::subtractive();
    let analysis = analyze(&patch);
    assert!(analysis.problems.is_empty());
    let osc = patch
        .graph
        .modules
        .iter()
        .find(|m| m.name == "Saw A")
        .unwrap();
    assert!(analysis.signals[&osc.id.to_string()].poly);
    let (mut patch, ids) = patch_with(&[ModuleKind::VoiceIn, ModuleKind::SubPatch]);
    let inner = patch.graph.graph_at_mut(&[ids[1]]).unwrap();
    let input = inner.add(ModuleKind::SubIn).unwrap();
    patch
        .graph
        .connect_named(ids[0], "Pitch", ids[1], "In 1")
        .unwrap();
    let analysis = analyze(&patch);
    let port = &analysis.signals[&format!("{}/{input}", ids[1])];
    assert!(port.poly);
    assert_eq!(port.rates, [Rate::Control]);
}

#[test]
fn arrange_puts_each_module_right_of_its_sources() {
    let mut patch = factory::subtractive();
    patch.graph.arrange();
    let x = |id: ModuleId| patch.graph.module(id).unwrap().position.0;
    for cable in &patch.graph.cables {
        assert!(x(cable.from) < x(cable.to), "{cable:?}");
    }
    let mut boxes: Vec<(f32, f32, f32)> = patch
        .graph
        .modules
        .iter()
        .map(|m| (m.position.0, m.position.1, m.box_height()))
        .collect();
    boxes.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    for pair in boxes.windows(2) {
        if pair[0].0 == pair[1].0 {
            assert!(pair[0].1 + pair[0].2 <= pair[1].1, "{pair:?}");
        }
    }
}
