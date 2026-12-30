//! Window tests of the right-click menus of the patch graph and of the side panel of a cable
//! (phase 210).

use sounder_patch::{Cable, ModuleId, ModuleKind, Patch};

use super::*;
use crate::controller::PatchOwner;
use crate::gui::shortcuts::system_keys;

type Window = Harness<'static, SounderApp>;

const VOICE: ModuleId = ModuleId(1);
pub(super) const OSC: ModuleId = ModuleId(2);
const OUT: ModuleId = ModuleId(3);

/// The cable from the pitch of the voice to the pitch of the oscillator.
const PITCH: Cable = Cable {
    from: VOICE,
    output: 0,
    to: OSC,
    input: 0,
};

/// The cable from the oscillator to the output.
const SOUND: Cable = Cable {
    from: OSC,
    output: 0,
    to: OUT,
    input: 0,
};

/// Open the graph of a voice, an oscillator and an output with two cables.
pub(super) fn cable_window() -> (Window, PatchOwner) {
    let mut patch = small_patch();
    for cable in [PITCH, SOUND] {
        let ends = (cable.from, cable.output, cable.to, cable.input);
        patch.graph.connect(ends.0, ends.1, ends.2, ends.3).unwrap();
    }
    let mut harness = window();
    let owner = patch_window(&mut harness, patch, patch_editor::View::Graph);
    (harness, owner)
}

fn patch(harness: &Window, owner: PatchOwner) -> Patch {
    controller(harness).patch(owner).unwrap()
}

fn cables(harness: &Window, owner: PatchOwner) -> Vec<Cable> {
    patch(harness, owner).graph.cables
}

fn modules(harness: &Window, owner: PatchOwner) -> Vec<ModuleId> {
    let patch = patch(harness, owner);
    patch.graph.modules.iter().map(|m| m.id).collect()
}

fn undo_label(harness: &Window) -> String {
    controller(harness).undo_label().unwrap_or("").to_owned()
}

fn graph_rect(harness: &Window) -> Rect {
    rects_of(harness, patch_editor::GRAPH_LABEL)[0]
}

/// Give the places of the two ends of `cable` on the screen.
fn ends(harness: &Window, owner: PatchOwner, cable: Cable) -> (Pos2, Pos2) {
    let patch = patch(harness, owner);
    let (from, to) =
        patch_editor::test_ports(&patch, (cable.from, cable.output), (cable.to, cable.input));
    let corner = graph_rect(harness).min;
    (corner + from, corner + to)
}

/// Give the middle of `cable`: the curve goes through it.
fn middle(harness: &Window, owner: PatchOwner, cable: Cable) -> Pos2 {
    let (from, to) = ends(harness, owner, cable);
    from.lerp(to, 0.5)
}

/// Give the middle of the title of `module`, away from its ports.
pub(super) fn title(harness: &Window, owner: PatchOwner, module: ModuleId) -> Pos2 {
    let position = patch(harness, owner).graph.module(module).unwrap().position;
    graph_rect(harness).min + Vec2::new(position.0 + 60.0, position.1 + 8.0)
}

/// A place of the graph with no module and no cable.
fn free(harness: &Window) -> Pos2 {
    let graph = graph_rect(harness);
    Pos2::new(graph.left() + 60.0, graph.bottom() - 30.0)
}

fn right_click(harness: &mut Window, at: Pos2) {
    let events = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
    play(harness, events);
    frames(harness, 3);
}

/// Open the menu at `at` and click its item `label`.
fn menu(harness: &mut Window, at: Pos2, label: &str) {
    right_click(harness, at);
    let item = nearest_rect(harness, label, at).center();
    click_at(harness, item, Modifiers::NONE);
    frames(harness, 3);
}

fn close(harness: &mut Window) {
    press_key(harness, Key::Escape, Modifiers::NONE);
    frames(harness, 3);
}

/// The menu of a module duplicates it and removes it. With more modules selected, "Duplicate"
/// takes them all when the module is one of them. The menu of an output is the menu of its module.
#[test]
fn the_menu_of_a_module_duplicates_and_removes() {
    let (mut harness, owner) = cable_window();
    let at = title(&harness, owner, OSC);
    menu(&mut harness, at, &system_keys("Duplicate Ctrl+D"));
    assert_eq!(undo_label(&harness), "Paste modules");
    let now = patch(&harness, owner).graph;
    let copy = now.modules.last().unwrap();
    let old = now.module(OSC).unwrap();
    assert_eq!((now.modules.len(), copy.kind), (4, ModuleKind::Osc));
    assert_eq!(
        copy.position,
        (old.position.0 + 24.0, old.position.1 + 24.0)
    );
    assert_eq!(patch_editor::selected(&harness.ctx, owner), [copy.id]);
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);

    // Two selected modules: the menu of one of them copies both with their cable.
    let voice = title(&harness, owner, VOICE);
    click_at(&mut harness, voice, Modifiers::NONE);
    frames(&mut harness, 4);
    click_at(&mut harness, at, Modifiers::SHIFT);
    frames(&mut harness, 4);
    assert_eq!(patch_editor::selected(&harness.ctx, owner), [VOICE, OSC]);
    menu(&mut harness, at, &system_keys("Duplicate Ctrl+D"));
    let now = patch(&harness, owner).graph;
    assert_eq!((now.modules.len(), now.cables.len()), (5, 3));
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);

    // A module that is not selected: only this one.
    click_at(&mut harness, voice, Modifiers::NONE);
    frames(&mut harness, 4);
    menu(&mut harness, at, &system_keys("Duplicate Ctrl+D"));
    assert_eq!(modules(&harness, owner).len(), 4);
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);

    let output = ends(&harness, owner, SOUND).0;
    menu(&mut harness, output, "Remove Delete");
    assert_eq!(modules(&harness, owner), [VOICE, OUT]);
    assert_eq!(cables(&harness, owner), []);
    assert_eq!(undo_label(&harness), "Remove module");
    controller_mut(&mut harness).undo().unwrap();
    assert_eq!(cables(&harness, owner), [PITCH, SOUND]);
}

/// The menu of a cable removes this cable, the menu of an input removes all its cables.
#[test]
fn the_menus_of_a_cable_and_of_an_input_remove_cables() {
    let (mut harness, owner) = cable_window();
    let at = middle(&harness, owner, SOUND);
    menu(&mut harness, at, "Remove cable");
    assert_eq!(cables(&harness, owner), [PITCH]);
    assert_eq!(undo_label(&harness), "Remove cable");
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);

    let at = ends(&harness, owner, PITCH).1;
    menu(&mut harness, at, "Remove the cables of this input");
    assert_eq!(cables(&harness, owner), [SOUND]);
    assert_eq!(undo_label(&harness), "Disconnect");
}

/// The menu of the empty graph adds a module at the place of the click with the groups, and pastes
/// the copied modules there.
#[test]
fn the_menu_of_the_empty_graph_adds_and_pastes_at_the_click() {
    let (mut harness, owner) = cable_window();
    let at = free(&harness);
    right_click(&mut harness, at);
    assert!(rects_of(&harness, &system_keys("Paste Ctrl+V")).is_empty());
    let group = nearest_rect(&harness, "Filters", at).center();
    click_at(&mut harness, group, Modifiers::NONE);
    frames(&mut harness, 3);
    let kind = nearest_rect(&harness, "Filter", group).center();
    click_at(&mut harness, kind, Modifiers::NONE);
    frames(&mut harness, 3);
    let place = at - graph_rect(&harness).min;
    let now = patch(&harness, owner).graph;
    let new = now.modules.last().unwrap();
    assert_eq!((now.modules.len(), new.kind), (4, ModuleKind::Filter));
    assert!((Vec2::new(new.position.0, new.position.1) - place).length() < 1.0);
    assert_eq!(undo_label(&harness), "Add module");
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);

    let osc = title(&harness, owner, OSC);
    click_at(&mut harness, osc, Modifiers::NONE);
    press_key(&mut harness, Key::C, Modifiers::COMMAND);
    menu(&mut harness, at, &system_keys("Paste Ctrl+V"));
    let now = patch(&harness, owner).graph;
    let new = now.modules.last().unwrap();
    assert_eq!((now.modules.len(), new.kind), (4, ModuleKind::Osc));
    assert!((Vec2::new(new.position.0, new.position.1) - place).length() < 1.0);
}

/// The menu of a sub-patch opens it. Its modules are only allowed in a sub-patch.
#[test]
fn the_menu_of_a_sub_patch_opens_it() {
    let mut patch = small_patch();
    let sub = patch.graph.add(ModuleKind::SubPatch).unwrap();
    patch.graph.module_mut(sub).unwrap().position = (210.0, 100.0);
    let mut harness = window();
    let owner = patch_window(&mut harness, patch, patch_editor::View::Graph);
    let at = title(&harness, owner, OSC);
    right_click(&mut harness, at);
    assert!(rects_of(&harness, "Open the sub-patch").is_empty());
    close(&mut harness);
    let at = title(&harness, owner, sub);
    menu(&mut harness, at, "Open the sub-patch");
    // The path has the sub-patch, and the graph is empty.
    assert!(shows_text(&harness, "Right-click or \"+ Module\""));
    let at = free(&harness);
    right_click(&mut harness, at);
    type_text(&mut harness, "sub-patch in");
    frames(&mut harness, 2);
    let items = labels_with(&harness, ModuleKind::SubIn.name());
    click_exact(&mut harness, &items[0]);
    frames(&mut harness, 3);
    let now = self::patch(&harness, owner).graph;
    let inside = now.module(sub).unwrap().sub.as_ref().unwrap();
    assert_eq!(inside.modules.len(), 1);
    assert_eq!(now.modules.len(), 4);
}

/// An open menu is over the graph: a click on its item reaches no module under it, and Escape
/// closes it without a change.
#[test]
fn an_open_menu_takes_the_click_from_the_module_under_it() {
    let (mut harness, owner) = cable_window();
    let steps = controller(&harness).history_depth();
    // The menu opens over the oscillator.
    let at = title(&harness, owner, OSC) - Vec2::new(66.0, 0.0);
    right_click(&mut harness, at);
    let item = nearest_rect(&harness, "Filters", at);
    let osc = title(&harness, owner, OSC);
    assert!(item.right() > osc.x - 40.0, "the menu is over the module");
    click_at(&mut harness, item.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(patch_editor::selected(&harness.ctx, owner), []);
    close(&mut harness);
    close(&mut harness);
    assert_eq!(controller(&harness).history_depth(), steps);
}

/// A click on a cable shows it in the side panel: its ends, its signal and "Remove cable", one
/// undo step. A click on the empty graph shows the patch again.
#[test]
fn the_side_panel_of_a_cable_shows_and_removes_it() {
    let (mut harness, owner) = cable_window();
    let graph = graph_rect(&harness);
    let side = |h: &Window| -> Vec<String> {
        let right = Rect::everything_right_of(graph.right()).intersect(
            Rect::everything_below(graph.top()).intersect(Rect::everything_above(graph.bottom())),
        );
        texts_in(h, right).into_iter().map(|(t, _)| t).collect()
    };
    let has = |h: &Window, text: &str| side(h).iter().any(|t| t == text);
    assert!(has(&harness, "Instrument · 3 modules"));
    let at = middle(&harness, owner, SOUND);
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 4);
    let now = patch(&harness, owner).graph;
    let name = |id| now.module(id).unwrap().title();
    assert!(has(&harness, "Cable"), "{:?}", side(&harness));
    assert!(has(&harness, &format!("{} → {}", name(OSC), name(OUT))));
    assert!(has(&harness, "audio, each voice"), "{:?}", side(&harness));
    assert!(!has(&harness, "Instrument · 3 modules"));

    // Another cable, then the free place.
    let at = middle(&harness, owner, PITCH);
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 4);
    assert!(has(&harness, &format!("{} → {}", name(VOICE), name(OSC))));
    assert!(has(&harness, "control, each voice"), "{:?}", side(&harness));
    let empty = free(&harness);
    click_at(&mut harness, empty, Modifiers::NONE);
    frames(&mut harness, 4);
    assert!(!has(&harness, "Cable") && has(&harness, "Instrument · 3 modules"));

    let steps = controller(&harness).history_depth();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 4);
    click_exact(&mut harness, "Remove cable");
    frames(&mut harness, 3);
    assert_eq!(cables(&harness, owner), [SOUND]);
    assert_eq!(undo_label(&harness), "Remove cable");
    assert_eq!(controller(&harness).history_depth(), steps + 1);
    assert!(!has(&harness, "Cable") && has(&harness, "Instrument · 3 modules"));
}

/// The graph that opens has no selected cable: its number is of the other graph.
#[test]
fn a_sub_patch_opens_without_the_selected_cable() {
    let mut patch = small_patch();
    let ends_of = (PITCH.from, PITCH.output, PITCH.to, PITCH.input);
    let graph = &mut patch.graph;
    graph
        .connect(ends_of.0, ends_of.1, ends_of.2, ends_of.3)
        .unwrap();
    let sub = graph.add(ModuleKind::SubPatch).unwrap();
    let sub_patch = graph.module_mut(sub).unwrap();
    sub_patch.position = (210.0, 100.0);
    let inside = sub_patch.sub.as_mut().unwrap();
    let [first, second] = [(); 2].map(|()| inside.add(ModuleKind::Osc).unwrap());
    inside.connect(first, 0, second, 0).unwrap();
    let mut harness = window();
    let owner = patch_window(&mut harness, patch, patch_editor::View::Graph);
    let cable = |h: &Window| patch_editor::selected_cable(&h.ctx, owner);
    let (start, end) = ends(&harness, owner, PITCH);
    click_at(&mut harness, start.lerp(end, 0.5), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(cable(&harness), Some(0));
    let at = title(&harness, owner, sub);
    menu(&mut harness, at, "Open the sub-patch");
    frames(&mut harness, 3);
    assert_eq!(cable(&harness), None);
    // Delete has no cable to remove.
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    frames(&mut harness, 2);
    let now = self::patch(&harness, owner).graph;
    assert_eq!(
        now.module(sub).unwrap().sub.as_ref().unwrap().cables.len(),
        1
    );
}

/// A cable that comes off an input follows the pointer. The release is one undo step: on another
/// input, or on a free place. On the same input it changes nothing.
#[test]
fn a_cable_that_moves_is_one_undo_step() {
    let (mut harness, owner) = cable_window();
    let steps = controller(&harness).history_depth();
    let now = |h: &Window| (cables(h, owner), controller(h).history_depth() - steps);
    let (_, input) = ends(&harness, owner, PITCH);
    let empty = free(&harness);
    let away = |to: Pos2| {
        let mut events = ui_driver::drag_events(input, empty, Modifiers::NONE);
        let end = events.split_off(events.len() - 2);
        events.push_back(vec![Event::PointerMoved(to)]);
        events.extend(end.into_iter().map(|mut list| {
            for event in &mut list {
                if let Event::PointerButton { pos, .. } = event {
                    *pos = to;
                }
            }
            list
        }));
        events
    };
    play(&mut harness, away(input));
    frames(&mut harness, 3);
    assert_eq!(now(&harness), (vec![PITCH, SOUND], 0));

    let moved = Cable { input: 1, ..PITCH };
    let (_, other) = ends(&harness, owner, moved);
    play(&mut harness, away(other));
    frames(&mut harness, 3);
    assert_eq!(now(&harness), (vec![SOUND, moved], 1));
    assert_eq!(undo_label(&harness), "Connect");
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 3);
    assert_eq!(now(&harness), (vec![PITCH, SOUND], 0));

    play(&mut harness, away(empty));
    frames(&mut harness, 3);
    assert_eq!(now(&harness), (vec![SOUND], 1));
    assert_eq!(undo_label(&harness), "Remove cable");
}
