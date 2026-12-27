//! The wavetable, the route and the effect page of the Sounder synth.

use super::*;

/// W-035: the Wave page of Synth v2 shows the user table and the warps of
/// each oscillator in the panel of the default height, with no text over text.
#[test]
fn the_wave_page_shows_the_tables_and_the_warps() {
    use sounder_core::wave::{FRAME_SIZE, TableData};

    use crate::controller::mods::ModOwner;
    use crate::controller::{InstrumentChoice, NewTrack};
    let mut harness = window();
    let track = {
        let controller = harness.state_mut().controller.as_mut().unwrap();
        let track = controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
                None,
            )
            .unwrap();
        let samples = (0..2 * FRAME_SIZE)
            .map(|n| (n as f32 * 0.01).sin())
            .collect();
        let table = TableData::new("Glass", samples).unwrap();
        controller
            .set_wavetable(ModOwner::Track(track), 0, Some(table))
            .unwrap();
        track
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    synth_panel::set_page(&harness.ctx, track, 9);
    frames(&mut harness, 4);
    assert_eq!(rects_of(&harness, "Import…").len(), 3);
    assert!(shows_text(&harness, "Glass · 2 frames"));
    assert!(shows_text(&harness, "No user table"));
    let depth = rects_of(&harness, "Depth 2");
    assert_eq!(depth.len(), 3);
    // The last row of knobs fits in the window.
    assert!(
        depth.iter().all(|rect| rect.bottom() < SIZE.y - 30.0),
        "{depth:?}"
    );
    let panel = Rect::from_min_max(egui::pos2(0.0, SIZE.y * 0.4), SIZE.to_pos2());
    assert_eq!(overlaps(&texts_in(&harness, panel)), []);
}

/// W-036: the wavetable editor makes a table from a formula, draws a frame,
/// morphs from a key frame, puts a factory table and draws a remap curve.
/// Each edit is one undo step.
#[test]
fn the_wavetable_editor_draws_morphs_and_undoes() {
    use crate::controller::mods::ModOwner;
    use crate::controller::{InstrumentChoice, NewTrack};
    let mut harness = window();
    let track = harness
        .state_mut()
        .controller
        .as_mut()
        .unwrap()
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
            None,
        )
        .unwrap();
    let owner = ModOwner::Track(track);
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    synth_panel::set_page(&harness.ctx, track, 9);
    frames(&mut harness, 4);
    assert_eq!(rects_of(&harness, "Edit…").len(), 3);
    assert_eq!(rects_of(&harness, "Factory").len(), 3);
    click_exact(&mut harness, "Edit…");
    frames(&mut harness, 2);
    assert_eq!(harness.state().wave_editor.target(), Some((track, 0)));
    let table =
        |h: &Harness<'static, SounderApp>| controller(h).waves(owner).unwrap().tables[0].clone();
    let undo_label =
        |h: &Harness<'static, SounderApp>| controller(h).undo_label().map(str::to_owned);
    // The formula of a new window makes a table of 64 frames.
    click_exact(&mut harness, "New table");
    let formula = table(&harness).expect("the formula makes a table");
    assert_eq!(
        (formula.name.as_str(), formula.frame_count()),
        ("Formula", 64)
    );
    assert_eq!(undo_label(&harness).as_deref(), Some("Wave formula"));
    // A freehand drag on the canvas changes frame 1 in one undo step.
    let line = rects_of(&harness, "Line")[0];
    let draw = nearest_rect(&harness, "Draw", line.center());
    let canvas = egui::pos2(draw.left() + 240.0, draw.bottom() + 90.0);
    drag(
        &mut harness,
        canvas - egui::vec2(120.0, 0.0),
        canvas + egui::vec2(120.0, -50.0),
    );
    let drawn = table(&harness).unwrap();
    assert_ne!(drawn.frame(0), formula.frame(0));
    assert_eq!(drawn.frame(1), formula.frame(1));
    assert_eq!(undo_label(&harness).as_deref(), Some("Draw wave"));
    // Frame 1 as the only key: the morph copies it to all 64 frames.
    click_exact(&mut harness, "Key frame");
    click_exact(&mut harness, "Morph");
    let morphed = table(&harness).unwrap();
    assert_eq!(morphed.frame_count(), 64);
    assert_eq!(morphed.frame(40), drawn.frame(0));
    assert_eq!(undo_label(&harness).as_deref(), Some("Morph frames"));
    // A remap curve: a drag on the empty square adds a point.
    let remap = rects_of(&harness, "Remap curve")[0];
    let square = egui::pos2(remap.left() + 70.0, remap.bottom() + 74.0);
    drag(&mut harness, square, square + egui::vec2(20.0, -30.0));
    assert_eq!(
        controller(&harness).waves(owner).unwrap().remaps[0].len(),
        1
    );
    // The factory menu of the window.
    let key = rects_of(&harness, "Key frame")[0];
    let factory = nearest_rect(&harness, "Factory", key.center());
    click_at(&mut harness, factory.center(), Modifiers::NONE);
    let pwm = nearest_rect(&harness, "PWM", factory.center());
    click_at(&mut harness, pwm.center(), Modifiers::NONE);
    assert_eq!(table(&harness).unwrap().name, "PWM");
    // Undo goes back one edit at a time.
    let c = harness.state_mut().controller.as_mut().unwrap();
    c.undo().unwrap();
    assert_eq!(
        c.waves(owner).unwrap().tables[0].as_deref(),
        Some(&*morphed)
    );
    c.undo().unwrap();
    assert!(c.waves(owner).unwrap().remaps[0].is_empty());
    c.undo().unwrap();
    assert_eq!(c.waves(owner).unwrap().tables[0].as_deref(), Some(&*drawn));
}

/// W-037: the Route page links two blocks with a drag from a port, sets the
/// level and removes the link from the menu of the level, and the preset
/// buttons set the fixed flow. Each change is one undo step.
#[test]
fn the_route_page_draws_links_with_levels_and_undoes() {
    use crate::controller::mods::ModOwner;
    use sounder_core::route::{Node, RoutePatch};
    let mut harness = window();
    let track = synth2_page(&mut harness, synth_panel::ROUTE_PAGE);
    let owner = ModOwner::Track(track);
    let graph = rects_of(&harness, route_page::GRAPH_LABEL)[0];
    assert!(graph.bottom() < SIZE.y - 60.0, "{graph:?}");
    assert_eq!(rects_of(&harness, "Filter → FX").len(), 1);
    // The knobs of the selected block (FX 1) are next to the graph.
    assert!(!rects_of(&harness, "Key track").is_empty());
    let links =
        |h: &Harness<'static, SounderApp>| controller(h).route(owner).unwrap().links.clone();
    let undo_label =
        |h: &Harness<'static, SounderApp>| controller(h).undo_label().map(str::to_owned);
    // A drag from the output of Osc 2 to the box of FX 2 links them.
    let link = (Node::Osc(1), Node::Insert(1));
    let mut expected = RoutePatch::classic_links(false);
    expected.push(sounder_core::route::Link::new(link.0, link.1));
    let (from, middle) = route_page::test_points(Node::Osc(1), true, link, &expected);
    let (to, _) = route_page::test_points(Node::Insert(1), false, link, &expected);
    drag(
        &mut harness,
        graph.min + from,
        graph.min + to + egui::vec2(20.0, 0.0),
    );
    frames(&mut harness, 2);
    assert_eq!(links(&harness), expected);
    assert_eq!(undo_label(&harness).as_deref(), Some("Voice route"));
    // The menu of the level sets 50 %, then removes the link.
    let label = graph.min + middle;
    for item in ["Level 50%", "Remove link"] {
        play(
            &mut harness,
            ui_driver::click_events(label, PointerButton::Secondary, Modifiers::NONE, 1),
        );
        click_exact(&mut harness, item);
        frames(&mut harness, 2);
    }
    assert!(!links(&harness).iter().any(|l| (l.from, l.to) == link));
    controller_mut(&mut harness).undo().unwrap();
    let level = controller(&harness)
        .route(owner)
        .unwrap()
        .level(link.0, link.1);
    assert_eq!(level, Some(0.5));
    // A drag on the level moves it up.
    drag(&mut harness, label, label - egui::vec2(0.0, 30.0));
    frames(&mut harness, 2);
    let level = controller(&harness)
        .route(owner)
        .unwrap()
        .level(link.0, link.1);
    assert!((level.unwrap() - 0.8).abs() < 0.05, "{level:?}");
    // "Parallel" removes the links and sets the routing parameter.
    click_exact(&mut harness, "Parallel");
    assert!(links(&harness).is_empty());
    assert_eq!(
        instrument_values(&harness, track)[sounder_dsp::synth2::FILTER_ROUTING],
        1.0
    );
    // A click on a box shows its knobs.
    let (filter, _) = route_page::test_points(Node::Filter(1), true, link, &[]);
    click_at(
        &mut harness,
        graph.min + filter - egui::vec2(20.0, 0.0),
        Modifiers::NONE,
    );
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Morph").is_empty());
    let panel = Rect::from_min_max(egui::pos2(0.0, SIZE.y * 0.4), SIZE.to_pos2());
    assert_eq!(overlaps(&texts_in(&harness, panel)), []);
}

/// W-038: the FX page moves an effect in the chain, turns it on and shows
/// its knobs, and A/B swaps the whole state (the effect chain and the voice route).
#[test]
fn the_fx_page_orders_the_chain_and_a_b_keeps_the_route() {
    use crate::controller::mods::ModOwner;
    use sounder_core::route::Node;
    use sounder_dsp::synth2::{self as s2, Fx};
    let mut harness = window();
    let track = synth2_page(&mut harness, synth_panel::FX_PAGE);
    let order = |h: &Harness<'static, SounderApp>| s2::chain_order(&instrument_values(h, track));
    assert_eq!(order(&harness), Fx::ALL);
    let first = rects_of(&harness, "Hyper")[0];
    // The compressor moves one place to the left: before the delay.
    let in_row = |h: &Harness<'static, SounderApp>, label: &str| {
        rects_of(h, label)
            .into_iter()
            .find(|r| (r.center().y - first.center().y).abs() < 2.0)
            .unwrap_or_else(|| panic!("no {label} in the row of the chain"))
    };
    let chip = in_row(&harness, "Compressor");
    click_at(&mut harness, chip.center(), Modifiers::NONE);
    assert!(shows_text(&harness, "Compressor (off)"));
    let left = in_row(&harness, "◀");
    click_at(&mut harness, left.center(), Modifiers::NONE);
    assert_eq!(order(&harness)[5..7], [Fx::Compressor, Fx::Delay]);
    assert_eq!(
        controller(&harness).undo_label(),
        Some("Instrument parameters")
    );
    // Turn it on: its knobs stay without "(off)".
    controller_mut(&mut harness)
        .set_instrument_param(track, s2::COMP_ON, 1.0)
        .unwrap();
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Down").is_empty());
    assert!(!shows_text(&harness, "Compressor (off)"));
    // A keeps this state. B gets a voice route and no compressor.
    click_exact(&mut harness, "B");
    let owner = ModOwner::Track(track);
    controller_mut(&mut harness)
        .link_nodes(owner, Node::Filter(1), Node::Insert(0), 1.0)
        .unwrap();
    controller_mut(&mut harness)
        .set_instrument_param(track, s2::COMP_ON, 0.0)
        .unwrap();
    frames(&mut harness, 2);
    click_exact(&mut harness, "A");
    assert!(controller(&harness).route(owner).unwrap().links.is_empty());
    assert_eq!(instrument_values(&harness, track)[s2::COMP_ON], 1.0);
    assert_eq!(controller(&harness).undo_label(), Some("A/B compare: A"));
    click_exact(&mut harness, "B");
    assert_eq!(controller(&harness).route(owner).unwrap().links.len(), 9);
    assert_eq!(instrument_values(&harness, track)[s2::COMP_ON], 0.0);
    // A drag of the reverb chip onto the first chip puts the reverb first.
    let reverb = in_row(&harness, "Reverb");
    let first = in_row(&harness, "Hyper");
    drag(&mut harness, reverb.center(), first.center());
    frames(&mut harness, 2);
    assert_eq!(order(&harness)[..2], [Fx::Reverb, Fx::Hyper]);
}

/// W-039: a "Drawn" filter shows the editor of its curve. A drag adds a
/// point in one undo step, "Default" removes the points.
#[test]
fn the_drawn_filter_curve_is_drawn_with_the_mouse() {
    use crate::controller::mods::ModOwner;
    use sounder_dsp::synth2 as s2;
    let mut harness = window();
    let track = synth2_page(&mut harness, 2);
    assert!(rects_of(&harness, "Filter 1 curve").is_empty());
    let drawn = s2::FILTER_TYPES.iter().position(|n| *n == "Drawn").unwrap();
    controller_mut(&mut harness)
        .set_instrument_param(track, s2::FILTER1 + s2::FILTER_TYPE, drawn as f32)
        .unwrap();
    frames(&mut harness, 2);
    let editor = rects_of(&harness, "Filter 1 curve editor")[0];
    assert!(editor.bottom() < SIZE.y - 60.0, "{editor:?}");
    // A drag in the empty right part of the editor adds a point.
    let start = egui::pos2(editor.right() - 15.0, editor.bottom() - 20.0);
    drag(&mut harness, start, start - egui::vec2(0.0, 40.0));
    frames(&mut harness, 2);
    let owner = ModOwner::Track(track);
    let points = controller(&harness).route(owner).unwrap().responses[0].clone();
    assert_eq!(
        points.len(),
        sounder_core::route::DEFAULT_RESPONSE.len() + 1
    );
    assert_eq!(controller(&harness).undo_label(), Some("Voice route"));
    click_exact(&mut harness, "Default");
    assert!(controller(&harness).route(owner).unwrap().responses[0].is_empty());
}
