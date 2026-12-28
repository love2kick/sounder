//! The routes of the mod kit: the source rail, the depth mode and the card of a route.

use super::*;

/// Give the kit routes of the instrument of `track` as (source, parameter) pairs.
fn kit_routes(harness: &Harness<'static, SounderApp>, track: TrackId) -> Vec<(Source, usize)> {
    use crate::controller::mods::ModOwner;
    use sounder_modkit::Target;
    let place = controller(harness).mods(ModOwner::Track(track)).unwrap();
    place
        .mods
        .routes
        .iter()
        .filter_map(|route| match route.target {
            Target::Param(param) => Some((route.source, usize::from(param))),
            Target::Route(_) => None,
        })
        .collect()
}

/// W-048 (D106): the source rail of Supernova lists LFO 1 and the amp
/// envelope. A click arms LFO 1, a click on `Cutoff` makes the route and
/// disarms. Esc disarms. The fold keeps the knobs and their width.
#[test]
fn the_source_rail_arms_a_source_and_a_click_on_a_knob_makes_the_route() {
    use crate::controller::mods::ModOwner;
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_supernova::ID);
    let owner = ModOwner::Track(track);
    let lfo = rail_cell(&harness, "LFO 1").expect("the rail lists LFO 1");
    assert!(
        rail_cell(&harness, "Amp env").is_some(),
        "the rail lists Amp env"
    );
    let osc = *rects_of(&harness, "Osc").last().unwrap();
    let filter = nearest_rect(&harness, "Filter", osc.center());
    assert!(
        lfo.right() < osc.left(),
        "the rail is at the left of the tabs"
    );
    click_at(&mut harness, filter.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    click_at(&mut harness, lfo.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(
        source_rail::armed(&harness.ctx, owner),
        Some(Source::Lfo(0))
    );
    let cutoff = rects_of(&harness, "Cutoff")[0];
    click_at(&mut harness, cutoff.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let index = sounder_supernova::PARAMS
        .iter()
        .position(|p| p.name == "Cutoff")
        .unwrap();
    assert_eq!(kit_routes(&harness, track), [(Source::Lfo(0), index)]);
    assert_eq!(
        source_rail::armed(&harness.ctx, owner),
        None,
        "one route disarms"
    );
    // Esc disarms.
    click_at(&mut harness, lfo.center(), Modifiers::NONE);
    frames(&mut harness, 1);
    assert!(source_rail::armed(&harness.ctx, owner).is_some());
    press_key(&mut harness, egui::Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(source_rail::armed(&harness.ctx, owner), None);
    // The fold: the rail is a strip, the knobs keep their width.
    let width = rects_of(&harness, "Cutoff")[0].width();
    click_label(&mut harness, "◂");
    frames(&mut harness, 3);
    let folded = rail_cell(&harness, "LFO 1").expect("the folded rail keeps the dots");
    assert!(folded.width() <= 20.0, "{folded:?}");
    let cutoff = rects_of(&harness, "Cutoff")[0];
    assert_eq!(cutoff.width(), width);
    assert!(cutoff.left() > folded.right());
    click_label(&mut harness, "▸");
    frames(&mut harness, 3);
    assert!(rail_cell(&harness, "LFO 1").unwrap().width() > 60.0);
}

/// A drag of a source from the rail of Synth v2 onto a knob makes a route,
/// and `Remove all routes` of the right-click menu of the source removes it.
#[test]
fn a_drag_from_the_source_rail_makes_a_route() {
    let mut harness = window();
    let track = synth2_page(&mut harness, 0);
    let lfo = rail_cell(&harness, "LFO 3").expect("the rail lists LFO 3");
    let shape = rects_of(&harness, "Shape")[0];
    drag(&mut harness, lfo.center(), shape.center());
    frames(&mut harness, 2);
    let routes = kit_routes(&harness, track);
    assert_eq!(routes.len(), 1, "{routes:?}");
    assert_eq!(routes[0].0, Source::Lfo(2));
    play(
        &mut harness,
        ui_driver::click_events(lfo.center(), PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(&mut harness, 2);
    click_label(&mut harness, "Remove all routes");
    frames(&mut harness, 2);
    assert!(kit_routes(&harness, track).is_empty());
}

/// Each synth with the Mod kit shows the rail at the left of each page
/// inside the device panel at 1400 × 860 with no text over another text,
/// and a click on a source and then on a knob makes a route.
#[test]
fn each_kit_synth_shows_the_rail_and_makes_a_route_with_clicks() {
    use crate::controller::mods::ModOwner;
    let mut harness = window();
    each_synth(&mut harness, |harness, track, synth| {
        let Ok(place) = controller(harness).mods(ModOwner::Track(track)) else {
            assert!(
                rail_cell(harness, "Velocity").is_none(),
                "{synth}: no kit, no rail"
            );
            return;
        };
        let (infos, kit) = (place.infos, place.kit);
        let panel = harness.state().layout_rects.1;
        let tabs: Vec<Rect> = harness
            .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
            .map(|node| node.rect())
            .filter(|rect| panel.contains_rect(*rect))
            .collect();
        for tab in tabs {
            click_at(harness, tab.center(), Modifiers::NONE);
            frames(harness, 2);
            let Some(rail) = rail_cell(harness, "Velocity") else {
                continue; // The matrix page of Synth v2 has no rail.
            };
            assert!(
                panel.contains_rect(rail),
                "{synth}: the rail {rail:?} in {panel:?}"
            );
            assert!(
                rail.right() < tab.left(),
                "{synth}: the rail is left of the tabs"
            );
            let page = Rect::from_min_max(egui::pos2(panel.left(), tab.top()), panel.max);
            assert_eq!(overlaps(&texts_in(harness, page)), [], "{synth}");
        }
        // The first page with a knob that takes a route.
        let mut target = None;
        for tab in 0..4 {
            synth_ui::set_plugin_page(&harness.ctx, track, tab);
            synth_panel::set_page(&harness.ctx, track, tab);
            frames(harness, 2);
            target = harness
                .query_all_by(|node| node.role() == egui::Role::Slider)
                .filter_map(|node| {
                    let label = node.accesskit_node().label()?.to_lowercase();
                    (0..infos.len()).find(|&i| {
                        kit.is_target(i) && infos[i].name.to_lowercase().ends_with(&label)
                    })?;
                    Some((label, node.rect()))
                })
                .find(|(_, rect)| panel.contains_rect(*rect));
            if target.is_some() {
                break;
            }
        }
        let (label, knob) = target.unwrap_or_else(|| panic!("{synth}: no target knob"));
        let velocity = rail_cell(harness, "Velocity").unwrap();
        click_at(harness, velocity.center(), Modifiers::NONE);
        frames(harness, 1);
        click_at(harness, knob.center(), Modifiers::NONE);
        frames(harness, 2);
        let routes = kit_routes(harness, track);
        assert!(
            matches!(routes[..], [(Source::Velocity, param)]
                if infos[param].name.to_lowercase().ends_with(label.as_str())),
            "{synth}: {label} {routes:?}"
        );
    });
}

/// Give the amounts of the kit routes of the instrument of `track`.
fn kit_amounts(harness: &Harness<'static, SounderApp>, track: TrackId) -> Vec<f32> {
    let place = controller(harness)
        .mods(crate::controller::mods::ModOwner::Track(track))
        .unwrap();
    place.mods.routes.iter().map(|route| route.amount).collect()
}

/// Give the value of the Cutoff parameter of the Supernova of `track`.
fn cutoff_value(harness: &Harness<'static, SounderApp>, track: TrackId) -> Option<f32> {
    instrument_values(harness, track)
        .get(sounder_supernova::index::CUTOFF)
        .copied()
}

/// M-1, M-2, M-8: a drop of LFO 1 on Cutoff opens the depth mode and the card.
/// A drag of 40 points up changes the depth from 50 % to 75 % and not the
/// value. Undo takes back the depth drag first and then the route, and the
/// card closes with its route. No control of the panel moves.
#[test]
fn a_drop_of_a_source_opens_the_depth_mode_and_undo_goes_back_in_two_steps() {
    let mut harness = window();
    let (track, cutoff, lfo) = supernova_filter_page(&mut harness);
    let value = cutoff_value(&harness, track);
    let panel = harness.state().layout_rects.1;
    let knobs = panel_knobs(&harness);
    let steps = controller(&harness).history_labels().0.len();
    drag(&mut harness, lfo.center(), cutoff.center());
    frames(&mut harness, 2);
    assert_eq!(kit_amounts(&harness, track), [0.5]);
    assert!(mod_card::depth_mode(&harness.ctx));
    assert!(card_title(&harness, "LFO 1 → Cutoff"));
    let card = mod_card::card_rect(&harness.ctx).unwrap();
    assert!(!card.intersects(cutoff), "{card:?} covers {cutoff:?}");
    assert!(harness.ctx.content_rect().contains_rect(card));

    drag_up(&mut harness, cutoff.center(), 40.0, Modifiers::NONE);
    let amount = kit_amounts(&harness, track)[0];
    assert!((amount - 0.75).abs() < 0.01, "{amount}");
    // Shift: a tenth of the speed.
    drag_up(&mut harness, cutoff.center(), 40.0, Modifiers::SHIFT);
    let fine = kit_amounts(&harness, track)[0];
    assert!((fine - amount - 0.025).abs() < 0.01, "{amount} {fine}");
    assert_eq!(cutoff_value(&harness, track), value, "the value stays");
    assert_eq!(panel_knobs(&harness), knobs, "no knob moves");
    assert_eq!(harness.state().layout_rects.1, panel);
    assert_eq!(
        controller(&harness).history_labels().0.len(),
        steps + 2,
        "the route and the depth"
    );

    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);
    assert_eq!(kit_amounts(&harness, track), [0.5]);
    assert!(mod_card::card_rect(&harness.ctx).is_some());
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);
    assert!(kit_amounts(&harness, track).is_empty());
    assert_eq!(mod_card::card_rect(&harness.ctx), None, "no route, no card");
    // The knob turns again.
    drag_up(&mut harness, cutoff.center(), -40.0, Modifiers::NONE);
    assert_ne!(cutoff_value(&harness, track), value);
}

/// M-1: `Esc` and a press outside end the depth mode and close the card, 3
/// seconds without a movement end the depth mode. A drag then turns the knob.
#[test]
fn esc_a_press_outside_and_three_seconds_end_the_depth_mode() {
    let mut harness = window();
    let (track, cutoff, lfo) = supernova_filter_page(&mut harness);
    let connect = |harness: &mut Harness<'static, SounderApp>| {
        // The armed click: the second time it opens the route that exists.
        click_at(harness, lfo.center(), Modifiers::NONE);
        click_at(harness, cutoff.center(), Modifiers::NONE);
        frames(harness, 1);
        assert!(mod_card::depth_mode(&harness.ctx));
        assert_eq!(kit_amounts(harness, track).len(), 1, "one route only");
    };
    connect(&mut harness);
    press_key(&mut harness, egui::Key::Escape, Modifiers::NONE);
    frames(&mut harness, 1);
    assert!(!mod_card::depth_mode(&harness.ctx));
    assert_eq!(mod_card::card_rect(&harness.ctx), None);

    connect(&mut harness);
    let card = mod_card::card_rect(&harness.ctx).unwrap();
    let outside = lfo.center_top() - egui::vec2(0.0, 14.0);
    assert!(!card.contains(outside));
    click_at(&mut harness, outside, Modifiers::NONE);
    frames(&mut harness, 1);
    assert!(!mod_card::depth_mode(&harness.ctx));
    assert_eq!(mod_card::card_rect(&harness.ctx), None);

    connect(&mut harness);
    let start = harness.ctx.input(|i| i.time);
    while harness.ctx.input(|i| i.time) - start < mod_card::DEPTH_IDLE + 0.5 {
        frames(&mut harness, 1);
    }
    assert!(!mod_card::depth_mode(&harness.ctx));
    assert!(
        mod_card::card_rect(&harness.ctx).is_some(),
        "the card stays for the slider"
    );
    let value = cutoff_value(&harness, track);
    drag_up(&mut harness, cutoff.center(), -40.0, Modifiers::NONE);
    assert_eq!(kit_amounts(&harness, track), [0.5]);
    assert_ne!(cutoff_value(&harness, track), value);
}

/// M-2, M-3: a click on the ring opens the card, a click on the dial does not.
/// The switch, the slider and `Remove` change the route, and `Edit LFO 1`
/// shows the LFO page.
#[test]
fn a_click_on_a_ring_opens_the_card_that_edits_the_route() {
    use crate::controller::mods::ModOwner;
    use sounder_modkit::Route;
    let mut harness = window();
    let (track, cutoff, _) = supernova_filter_page(&mut harness);
    let owner = ModOwner::Track(track);
    let index = sounder_supernova::index::CUTOFF as u16;
    for source in [Source::Velocity, Source::Lfo(0)] {
        controller_mut(&mut harness)
            .add_mod_route(owner, Route::new(source, index, 0.5))
            .unwrap();
    }
    frames(&mut harness, 2);
    let ring = |ring: usize| {
        let right = (0..60)
            .map(|x| cutoff.center() + egui::vec2(x as f32 * 0.5 + 1.0, -3.0))
            .find(|pos| sounder_ui::knob::ring_at(cutoff, *pos, 2) == Some(ring));
        right.expect("the band of the ring")
    };
    click_at(&mut harness, ring(0), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(card_title(&harness, "Velocity → Cutoff"));
    assert!(!mod_card::depth_mode(&harness.ctx));
    // The button of the other source shows its route.
    let card = mod_card::card_rect(&harness.ctx).unwrap();
    let both = in_card(&harness, "± Both directions");
    click_at(&mut harness, both.center(), Modifiers::NONE);
    let on = in_card(&harness, "On");
    click_at(&mut harness, on.center(), Modifiers::NONE);
    frames(&mut harness, 1);
    let route = controller(&harness).mods(owner).unwrap().mods.routes[0];
    assert!(route.bipolar && !route.on, "{route:?}");
    let other = in_card(&harness, "LFO 1");
    click_at(&mut harness, other.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(card_title(&harness, "LFO 1 → Cutoff"));
    let slider = plain_sliders(&harness, card)[0];
    drag(
        &mut harness,
        slider.center(),
        slider.right_center() + egui::vec2(30.0, 0.0),
    );
    frames(&mut harness, 1);
    assert_eq!(kit_amounts(&harness, track), [0.5, 1.0]);
    let remove = in_card(&harness, "Remove");
    click_at(&mut harness, remove.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(kit_amounts(&harness, track), [0.5]);
    assert_eq!(mod_card::card_rect(&harness.ctx), None);

    // The dial takes the click for its text field.
    click_at(&mut harness, cutoff.center(), Modifiers::NONE);
    frames(&mut harness, 1);
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
    press_key(&mut harness, egui::Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);

    controller_mut(&mut harness)
        .add_mod_route(owner, Route::new(Source::Lfo(0), index, 0.5))
        .unwrap();
    frames(&mut harness, 2);
    click_at(&mut harness, ring(1), Modifiers::NONE);
    frames(&mut harness, 2);
    let edit = rects_of(&harness, "Edit LFO 1")[0];
    click_at(&mut harness, edit.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
    assert!(rects_of(&harness, "Cutoff").is_empty(), "another page");
    let panel = harness.state().layout_rects.1;
    assert!(
        texts_in(&harness, panel).iter().any(|(t, _)| t == "LFO 2"),
        "the LFO page"
    );
}

/// M-3: Alt+drag on a knob changes the depth of its newest route and keeps
/// the value and the other routes. On a knob without a route it turns the knob.
#[test]
fn alt_drag_changes_the_depth_of_the_newest_route() {
    use crate::controller::mods::ModOwner;
    use sounder_modkit::Route;
    let mut harness = window();
    let (track, cutoff, _) = supernova_filter_page(&mut harness);
    let value = cutoff_value(&harness, track);
    drag_up(&mut harness, cutoff.center(), -16.0, Modifiers::ALT);
    let turned = cutoff_value(&harness, track);
    assert_ne!(turned, value, "no route: the knob turns");
    for source in [Source::Velocity, Source::Lfo(0)] {
        controller_mut(&mut harness)
            .add_mod_route(
                ModOwner::Track(track),
                Route::new(source, sounder_supernova::index::CUTOFF as u16, 0.5),
            )
            .unwrap();
    }
    frames(&mut harness, 2);
    drag_up(&mut harness, cutoff.center(), -40.0, Modifiers::ALT);
    let amounts = kit_amounts(&harness, track);
    assert_eq!(amounts[0], 0.5);
    assert!((amounts[1] - 0.25).abs() < 0.01, "{amounts:?}");
    assert_eq!(cutoff_value(&harness, track), turned);
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
    // The next drag without Alt turns the knob again.
    drag_up(&mut harness, cutoff.center(), -16.0, Modifiers::NONE);
    assert_eq!(kit_amounts(&harness, track), amounts);
    assert_ne!(cutoff_value(&harness, track), turned);
}

/// M-3: the kit routes give a live value for the dot while a note sounds: the
/// LFO of Supernova itself moves the dot between the ends of its ring.
#[test]
fn a_kit_route_has_a_live_value_while_a_note_sounds() {
    let mut harness = window();
    let (track, cutoff, lfo) = supernova_filter_page(&mut harness);
    drag(&mut harness, lfo.center(), cutoff.center());
    frames(&mut harness, 2);
    let quiet = sounder_engine::InstrumentStatus {
        peak: 0.0,
        voices: 0,
        notes: false,
        load: 0.0,
        display: 0.0,
        held: 0,
        started: 0,
    };
    let live = |harness: &Harness<'static, SounderApp>| {
        let mut value = None;
        let _ = harness.ctx.run_ui(egui::RawInput::default(), |ui| {
            let c = controller(harness);
            let place = c
                .mods(crate::controller::mods::ModOwner::Track(track))
                .unwrap();
            let voices = synth_voices::Voices::of(ui, c, track);
            let values = instrument_values(harness, track);
            let layout = synth_layouts::plugin_layout(sounder_supernova::ID).unwrap();
            let view = mod_kit::KitView {
                owner: crate::controller::mods::ModOwner::Track(track),
                own_lfos: synth_ui::own_lfos(layout, place.infos, &values, &voices),
                place,
                voices: Some(voices),
            };
            let index = sounder_supernova::index::CUTOFF;
            value = knob_routes::routes(ui, c, Some(&view), index, None)[0].now;
        });
        value
    };
    assert_eq!(live(&harness), None, "no note, no dot");
    controller_mut(&mut harness).report_instrument(
        track,
        sounder_engine::InstrumentStatus {
            voices: 1,
            notes: true,
            held: 1 << 60,
            started: 1 << 60,
            ..quiet
        },
    );
    frames(&mut harness, 1);
    let now = live(&harness).expect("a value while the note sounds");
    assert!(now.abs() <= 0.5, "{now}");
}

/// M-2: a modulator of the chain uses the same card. A map click opens the
/// depth mode on the knob, the button of the target row opens the card, and
/// `Edit LFO` selects the modulator.
#[test]
fn a_chain_modulator_uses_the_same_card() {
    use crate::controller::{DeviceChoice, NewTrack};
    let mut harness = window();
    let (track, filter, lfo) = {
        let c = controller_mut(&mut harness);
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let mut add = |kind| {
            c.insert_device(
                ChannelTarget::Track(track),
                None,
                &DeviceChoice::Builtin(kind),
            )
            .unwrap()
        };
        let filter = add(sounder_model::DeviceKind::Filter);
        (track, filter, add(sounder_model::DeviceKind::Lfo))
    };
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 3);
    let map = rects_of(&harness, "Map")[0];
    click_at(&mut harness, map.center(), Modifiers::NONE);
    let cutoff = rects_of(&harness, "Cutoff")[0];
    click_at(&mut harness, cutoff.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let amount = |harness: &Harness<'static, SounderApp>| {
        let device = controller(harness).project().device(lfo).unwrap();
        device.modulation.first().map(|m| m.amount)
    };
    assert_eq!(amount(&harness), Some(0.5));
    assert!(mod_card::depth_mode(&harness.ctx));
    assert!(card_title(&harness, "LFO 1 → Cutoff"));
    let value = controller(&harness)
        .project()
        .device(filter)
        .unwrap()
        .params[0];
    drag_up(&mut harness, cutoff.center(), -80.0, Modifiers::NONE);
    let depth = amount(&harness).unwrap();
    assert!(depth.abs() < 0.01, "{depth}");
    let device = controller(&harness).project().device(filter).unwrap();
    assert_eq!(device.params[0], value);
    assert!(
        card_title(&harness, "LFO 1 → Cutoff"),
        "depth 0 keeps the card"
    );
    let edit = rects_of(&harness, "Edit LFO 1")[0];
    click_at(&mut harness, edit.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(
        harness.state().devices.selected_device(),
        Some((ChannelTarget::Track(track), lfo))
    );
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
    let row = labels_with(&harness, "Depth ");
    click_exact(&mut harness, &row[0]);
    frames(&mut harness, 2);
    assert!(mod_card::card_rect(&harness.ctx).is_some());
    let remove = rects_of(&harness, "Remove")[0];
    click_at(&mut harness, remove.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(amount(&harness), None);
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
}

/// M-8: the rail of a kit without a route shows the first-use hint inside its
/// place. The first route removes it, and no knob and no source moves.
#[test]
fn the_rail_shows_a_hint_until_the_first_route() {
    let mut harness = window();
    let (_, cutoff, lfo) = supernova_filter_page(&mut harness);
    let hint = "Drag a source onto a knob";
    assert!(shows_text(&harness, hint));
    let panel = harness.state().layout_rects.1;
    let shown = texts_in(&harness, panel);
    let (_, rect) = shown.iter().find(|(t, _)| t.starts_with(hint)).unwrap();
    assert!(panel.contains_rect(*rect));
    assert!(rect.height() > 15.0, "the panel cuts the hint: {rect:?}");
    assert_eq!(overlaps(&shown), []);
    let knobs = panel_knobs(&harness);
    drag(&mut harness, lfo.center(), cutoff.center());
    frames(&mut harness, 2);
    assert!(!shows_text(&harness, hint));
    assert_eq!(panel_knobs(&harness), knobs);
    assert_eq!(rail_cell(&harness, "LFO 1"), Some(lfo));
}
