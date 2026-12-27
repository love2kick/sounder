//! The patch panel and its graph.

use super::*;

/// W-040: the patch graph makes a cable with a drag from an output to an
/// input, moves a box, adds a module from the searchable menu, copies and
/// pastes, and removes the selection with Delete. Each change is one undo step.
#[test]
fn the_patch_graph_edits_with_the_mouse_and_undoes() {
    use sounder_patch::{Cable, ModuleId, ModuleKind};
    let mut harness = window();
    let patch = small_patch();
    let owner = patch_window(&mut harness, patch.clone(), patch_editor::View::Graph);
    let graph = rects_of(&harness, patch_editor::GRAPH_LABEL)[0];
    assert!(graph.bottom() < SIZE.y - 40.0, "{graph:?}");
    let now = |h: &Harness<'static, SounderApp>| controller(h).patch(owner).unwrap();
    let undo_label =
        |h: &Harness<'static, SounderApp>| controller(h).undo_label().map(str::to_owned);
    // A drag from the pitch output of the voice to the pitch input of the oscillator.
    let (from, to) = patch_editor::test_ports(&patch, (ModuleId(1), 0), (ModuleId(2), 0));
    drag(&mut harness, graph.min + from, graph.min + to);
    frames(&mut harness, 2);
    let cable = Cable {
        from: ModuleId(1),
        output: 0,
        to: ModuleId(2),
        input: 0,
    };
    assert_eq!(now(&harness).graph.cables, [cable]);
    assert_eq!(undo_label(&harness).as_deref(), Some("Connect"));
    // A drag on the title of the oscillator moves it.
    let title = graph.min + egui::vec2(20.0 + 190.0 + 40.0, 30.0 + 8.0);
    drag(&mut harness, title, title + egui::vec2(30.0, 60.0));
    frames(&mut harness, 2);
    let position = now(&harness).graph.module(ModuleId(2)).unwrap().position;
    assert!(
        (position.0 - 240.0).abs() < 2.0 && (position.1 - 90.0).abs() < 2.0,
        "{position:?}"
    );
    assert_eq!(undo_label(&harness).as_deref(), Some("Move modules"));
    // The menu of the empty graph adds a module by a search.
    let empty = graph.min + egui::vec2(60.0, graph.height() - 30.0);
    play(
        &mut harness,
        ui_driver::click_events(empty, PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(&mut harness, 2);
    type_text(&mut harness, "noise");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Noise · Sources");
    frames(&mut harness, 2);
    let modules = now(&harness).graph.modules;
    assert_eq!(modules.last().unwrap().kind, ModuleKind::Noise);
    assert_eq!(undo_label(&harness).as_deref(), Some("Add module"));
    // The new module is selected: Ctrl+C and Ctrl+V give a copy, Delete removes it.
    let selected = patch_editor::selected(&harness.ctx, owner);
    assert_eq!(selected, [modules.last().unwrap().id]);
    harness.hover_at(empty);
    frames(&mut harness, 2);
    press_key(&mut harness, egui::Key::C, Modifiers::COMMAND);
    press_key(&mut harness, egui::Key::V, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(now(&harness).graph.modules.len(), 5);
    assert_eq!(undo_label(&harness).as_deref(), Some("Paste modules"));
    press_key(&mut harness, egui::Key::Delete, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(now(&harness).graph.modules.len(), 4);
    assert_eq!(undo_label(&harness).as_deref(), Some("Remove modules"));
    // The device chain keeps its instrument: the keys went to the graph.
    assert!(controller(&harness).patch(owner).is_ok());
    for _ in 0..4 {
        controller_mut(&mut harness).undo().unwrap();
    }
    assert_eq!(now(&harness).graph.cables, [cable]);
    assert_eq!(now(&harness).graph.modules.len(), 3);
}

/// W-041: the panel editor adds a knob and a scope, the panel view shows
/// them as the face of the device, and a patch saved with tags shows in the
/// Patches category of the browser.
#[test]
fn the_patch_panel_and_the_browser_category_work() {
    use crate::browser::{Category, ScanInput};
    use sounder_patch::panel::Control;
    let mut harness = window();
    let owner = patch_window(
        &mut harness,
        sounder_patch::factory::init_instrument(),
        patch_editor::View::EditPanel,
    );
    let now = |h: &Harness<'static, SounderApp>| controller(h).patch(owner).unwrap();
    // The Init patch has no items: the panel shows a knob for its knob module.
    assert!(now(&harness).panel.is_empty());
    click_exact(&mut harness, "+ Knob");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Knob 2: Knob 2");
    frames(&mut harness, 2);
    let panel = now(&harness).panel;
    assert_eq!(panel.len(), 2);
    assert_eq!((panel[1].control, panel[1].knob), (Control::Knob, 1));
    assert_eq!(controller(&harness).undo_label(), Some("Add panel item"));
    click_exact(&mut harness, "+ Scope");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Saw.Out");
    frames(&mut harness, 2);
    assert_eq!(now(&harness).display_sources().len(), 1);
    // The panel view shows the knobs with their names and the scope.
    patch_editor::set_view(&harness.ctx, owner, patch_editor::View::Panel);
    frames(&mut harness, 3);
    assert_eq!(rects_of(&harness, "Cutoff").len(), 1);
    assert_eq!(rects_of(&harness, "Knob 2").len(), 1);
    assert_eq!(rects_of(&harness, patch_panel::PANEL_LABEL).len(), 1);
    // Save with tags: the name and the tags go into the patch and the preset.
    let crate::controller::PatchOwner::Track(track) = owner else {
        unreachable!()
    };
    let device = sounder_plugin::Owner::Instrument(track);
    let path = controller_mut(&mut harness)
        .save_preset(device, "Test window patch", vec!["bass".into()])
        .unwrap();
    assert_eq!(now(&harness).tags, ["bass"]);
    let catalog = crate::browser::scan(&ScanInput::new(controller(&harness), Vec::new()));
    let entry = catalog
        .category(Category::Patches)
        .find(|e| e.name == "Test window patch")
        .expect("the saved patch is in the Patches category");
    assert!(entry.matches("instrument bass"), "{entry:?}");
    assert_eq!(entry.group, "Instruments · Bass");
    std::fs::remove_file(path).unwrap();
}
