//! Window tests of the zoom of the graph of a Sounder Patch.

use sounder_patch::{Cable, ModuleId};

use super::*;
use crate::controller::PatchOwner;
use crate::settings::Theme;

type Window = Harness<'static, SounderApp>;

/// Give the graph of the shown patch on the screen.
fn graph_rect(harness: &Window) -> Rect {
    rects_of(harness, patch_editor::GRAPH_LABEL)[0]
}

/// Turn the wheel by `lines` at `at` with `modifiers`, then let it end.
fn turn(harness: &mut Window, at: Pos2, lines: f32, modifiers: Modifiers) {
    let events = [
        Event::PointerMoved(at),
        Event::ModifiersChanged(modifiers),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers,
        },
    ];
    harness.input_mut().events.extend(events);
    frames(harness, 12);
    let free = Event::ModifiersChanged(Modifiers::NONE);
    harness.input_mut().events.push(free);
    frames(harness, 2);
}

/// Give the zoom of the graph of `owner`.
fn zoom_of(harness: &Window, owner: PatchOwner) -> f32 {
    patch_editor::camera(&harness.ctx, owner).zoom()
}

/// Give the screen place of the graph place `place`.
fn on_screen(harness: &Window, owner: PatchOwner, place: egui::Vec2) -> Pos2 {
    let camera = patch_editor::camera(&harness.ctx, owner);
    camera.to_screen(graph_rect(harness).min, place.to_pos2())
}

/// Connect the voice to the oscillator with a drag, then move the oscillator
/// by a drag of `step` points. Check the results, then undo both.
fn connect_and_move(harness: &mut Window, owner: PatchOwner, step: egui::Vec2) {
    let zoom = zoom_of(harness, owner);
    let patch = controller(harness).patch(owner).unwrap();
    let (from, to) = patch_editor::test_ports(&patch, (ModuleId(1), 0), (ModuleId(2), 0));
    let (from, to) = (
        on_screen(harness, owner, from),
        on_screen(harness, owner, to),
    );
    drag(harness, from, to);
    frames(harness, 2);
    let cable = Cable {
        from: ModuleId(1),
        output: 0,
        to: ModuleId(2),
        input: 0,
    };
    let now = controller(harness).patch(owner).unwrap();
    assert_eq!(now.graph.cables, [cable], "zoom {zoom}");
    let before = now.graph.module(ModuleId(2)).unwrap().position;
    // The middle of the title, away from the ports.
    let title = on_screen(harness, owner, egui::vec2(before.0 + 68.0, before.1 + 9.0));
    drag(harness, title, title + step);
    frames(harness, 2);
    let now = controller(harness).patch(owner).unwrap();
    let after = now.graph.module(ModuleId(2)).unwrap().position;
    let moved = egui::vec2(after.0 - before.0, after.1 - before.1) * zoom;
    assert!((moved - step).length() < 2.0, "zoom {zoom}: {moved:?}");
    for _ in 0..2 {
        controller_mut(harness).undo().unwrap();
    }
    frames(harness, 2);
}

/// Ctrl with the wheel zooms at the pointer. The ports, the cables and the boxes
/// take the pointer at the right place at each zoom, also with the interface at 125 %.
#[test]
fn the_wheel_zooms_at_the_pointer_and_the_ports_stay_exact() {
    for interface in [1.0, 1.25] {
        let mut harness = window();
        harness.ctx.set_zoom_factor(interface);
        let owner = patch_window(&mut harness, small_patch(), patch_editor::View::Graph);
        let timeline = harness.state().arrangement.view_place().0;
        let at = graph_rect(&harness).min + egui::vec2(215.0, 45.0);
        let under = |h: &Window| {
            let camera = patch_editor::camera(&h.ctx, owner);
            camera.to_graph(graph_rect(h).min, at)
        };
        let place = under(&harness);
        connect_and_move(&mut harness, owner, egui::vec2(12.0, 20.0));
        let depth = controller(&harness).history_depth();
        for lines in [2.0, 1.0, -5.0, -3.0] {
            let before = zoom_of(&harness, owner);
            turn(&mut harness, at, lines, Modifiers::COMMAND);
            let zoom = zoom_of(&harness, owner);
            assert_eq!(zoom > before, lines > 0.0, "{before} to {zoom}");
            assert!(under(&harness).distance(place) < 0.5, "{zoom}");
            connect_and_move(&mut harness, owner, egui::vec2(12.0, 20.0));
        }
        assert!(zoom_of(&harness, owner) < 0.7);
        // The zoom belongs to the window: no undo step and no other view changes.
        assert_eq!(controller(&harness).history_depth(), depth);
        assert_eq!(harness.state().arrangement.view_place().0, timeline);
    }
}

/// The zoom keys of the Arrangement view go to the graph under the pointer. The
/// buttons do the same, and the value does not move them.
#[test]
fn the_keys_and_the_buttons_zoom_the_graph() {
    let mut harness = window();
    let owner = patch_window(&mut harness, small_patch(), patch_editor::View::Graph);
    let timeline = |h: &Window| h.state().arrangement.view_place().0;
    let start = timeline(&harness);
    let graph = graph_rect(&harness);
    let places = |h: &Window| [rects_of(h, "Fit"), rects_of(h, "100 %")].map(|r| r[0]);
    let buttons = places(&harness);
    harness.hover_at(graph.center());
    frames(&mut harness, 2);
    press_key(&mut harness, Key::Equals, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(zoom_of(&harness, owner), 1.5);
    press_key(&mut harness, Key::Minus, Modifiers::COMMAND);
    press_key(&mut harness, Key::Minus, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert!((zoom_of(&harness, owner) - 1.0 / 1.5).abs() < 1e-4);
    assert_eq!(places(&harness), buttons);
    // The selected module fills more of the view than all modules.
    let title = on_screen(&harness, owner, egui::vec2(20.0 + 68.0, 30.0 + 9.0));
    click_at(&mut harness, title, Modifiers::NONE);
    press_key(
        &mut harness,
        Key::Num0,
        Modifiers::COMMAND | Modifiers::SHIFT,
    );
    frames(&mut harness, 2);
    let near = zoom_of(&harness, owner);
    let middle = on_screen(&harness, owner, egui::vec2(20.0 + 68.0, 60.0));
    assert!((middle.x - graph.center().x).abs() < 2.0, "{middle:?}");
    press_key(&mut harness, Key::Num0, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert!(zoom_of(&harness, owner) < near);
    for corner in [
        egui::vec2(20.0, 30.0),
        egui::vec2(20.0 + 380.0 + 136.0, 48.0),
    ] {
        assert!(graph.contains(on_screen(&harness, owner, corner)));
    }
    assert_eq!(timeline(&harness), start);
    // A click on the buttons does the same.
    turn(&mut harness, graph.center(), -6.0, Modifiers::COMMAND);
    click_at(&mut harness, buttons[1].center(), Modifiers::NONE);
    assert!((zoom_of(&harness, owner) - 1.0).abs() < 1e-4);
    turn(&mut harness, graph.center(), 900.0, Modifiers::NONE);
    assert!(!graph.contains(on_screen(&harness, owner, egui::vec2(20.0, 30.0))));
    click_at(&mut harness, buttons[0].center(), Modifiers::NONE);
    assert!(graph.contains(on_screen(&harness, owner, egui::vec2(20.0, 30.0))));
    // Away from the graph the keys zoom the timeline.
    let zoom = zoom_of(&harness, owner);
    press_key(&mut harness, Key::Equals, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(zoom_of(&harness, owner), zoom);
    assert_ne!(timeline(&harness), start);
}

/// A drag of the empty graph moves the view and keeps the selection. With Shift
/// it selects the modules in a rectangle, at a small zoom too.
#[test]
fn a_drag_of_the_empty_graph_moves_the_view() {
    let mut harness = window();
    let owner = patch_window(&mut harness, small_patch(), patch_editor::View::Graph);
    let graph = graph_rect(&harness);
    let depth = controller(&harness).history_depth();
    let empty = graph.min + egui::vec2(60.0, graph.height() - 20.0);
    let step = egui::vec2(50.0, -30.0);
    drag(&mut harness, empty, empty + step);
    frames(&mut harness, 2);
    let pan = patch_editor::camera(&harness.ctx, owner).pan;
    assert!((pan - step).length() < 1.0, "{pan:?}");
    assert!(patch_editor::selected(&harness.ctx, owner).is_empty());
    press_key(&mut harness, Key::Minus, Modifiers::COMMAND);
    frames(&mut harness, 2);
    let corner = |h: &Window, x: f32, y: f32| on_screen(h, owner, egui::vec2(x, y));
    let (from, to) = (corner(&harness, 10.0, 200.0), corner(&harness, 300.0, 35.0));
    assert!(graph.contains(from) && graph.contains(to));
    play(
        &mut harness,
        ui_driver::drag_events(from, to, Modifiers::SHIFT),
    );
    frames(&mut harness, 2);
    let selected = patch_editor::selected(&harness.ctx, owner);
    assert_eq!(selected, [ModuleId(1), ModuleId(2)]);
    assert_eq!(controller(&harness).history_depth(), depth);
}

/// Delete with the pointer on the large window removes the selected module, not
/// the selected track behind the window.
#[test]
fn delete_over_the_large_window_stays_in_the_graph() {
    let mut harness = window();
    let owner = patch_window(&mut harness, small_patch(), patch_editor::View::Graph);
    let PatchOwner::Track(track) = owner else {
        unreachable!()
    };
    harness.state_mut().selection.put_track(Some(track));
    let tracks = controller(&harness).project().tracks().len();
    click_exact(&mut harness, "Large");
    frames(&mut harness, 3);
    let graphs = rects_of(&harness, patch_editor::GRAPH_LABEL);
    let large = graphs
        .into_iter()
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .unwrap();
    // The title of the voice module.
    click_at(
        &mut harness,
        large.min + egui::vec2(20.0 + 68.0, 30.0 + 9.0),
        Modifiers::NONE,
    );
    assert_eq!(patch_editor::selected(&harness.ctx, owner), [ModuleId(1)]);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    frames(&mut harness, 2);
    let now = controller(&harness);
    assert_eq!(now.patch(owner).unwrap().graph.modules.len(), 2);
    assert_eq!(now.project().tracks().len(), tracks);
}

/// The zoom works in the tab and in the large window of the patch in each theme.
/// The large window takes the wheel over the panel behind it.
#[test]
fn the_zoom_works_in_the_tab_and_in_the_large_window() {
    for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
        let mut harness = window();
        settings::apply_theme(&harness.ctx, theme);
        let owner = patch_window(&mut harness, small_patch(), patch_editor::View::Graph);
        click_exact(&mut harness, "Large");
        frames(&mut harness, 3);
        let graphs = rects_of(&harness, patch_editor::GRAPH_LABEL);
        assert_eq!(graphs.len(), 2);
        let large = graphs
            .into_iter()
            .max_by(|a, b| a.area().total_cmp(&b.area()))
            .unwrap();
        turn(&mut harness, large.center(), -2.0, Modifiers::COMMAND);
        let zoom = zoom_of(&harness, owner);
        assert!(zoom < 1.0);
        click_exact(&mut harness, "Large");
        frames(&mut harness, 3);
        assert_eq!(rects_of(&harness, patch_editor::GRAPH_LABEL).len(), 1);
        let button = rects_of(&harness, "Large")[0];
        let button = nearest_rect(&harness, "Open as a tab", button.center());
        click_at(&mut harness, button.center(), Modifiers::NONE);
        frames(&mut harness, 4);
        let tab = graph_rect(&harness);
        assert!(tab.width() > 800.0, "{tab:?}");
        turn(&mut harness, tab.center(), 3.0, Modifiers::COMMAND);
        assert!(zoom_of(&harness, owner) > zoom);
    }
}

/// Each text of the graph has a size that people can read at each zoom. No title
/// goes over another title.
#[test]
fn the_texts_of_the_graph_stay_readable() {
    let mut harness = window();
    let patch = sounder_patch::factory::all()
        .into_iter()
        .max_by_key(|p| p.graph.modules.len())
        .unwrap();
    patch_window(&mut harness, patch, patch_editor::View::Graph);
    let graph = graph_rect(&harness);
    let mut counts = Vec::new();
    harness.hover_at(graph.center());
    for _ in 0..7 {
        frames(&mut harness, 3);
        let shapes = &harness.output().shapes;
        for shape in shapes.iter().filter(|s| graph.contains_rect(s.clip_rect)) {
            if let egui::epaint::Shape::Text(text) = &shape.shape {
                let size = text.galley.job.sections[0].format.font_id.size;
                assert!(size >= 7.0, "{size}: {}", text.galley.text());
            }
        }
        let texts = texts_in(&harness, graph.shrink(4.0));
        let inside: Vec<_> = texts
            .into_iter()
            .filter(|(_, rect)| graph.contains_rect(*rect))
            .collect();
        assert_eq!(overlaps(&inside), []);
        counts.push(inside.len());
        press_key(&mut harness, Key::Minus, Modifiers::COMMAND);
    }
    assert!(counts[0] > 10, "{counts:?}");
    assert_eq!(counts.last(), Some(&0), "{counts:?}");
}
