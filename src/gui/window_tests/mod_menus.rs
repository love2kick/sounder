//! The modulators of a track: names, colors, knob menus, map mode and targets.

use super::*;

/// Add an audio track with a filter and `lfos` LFOs and show its devices. Give
/// the track, the filter and the LFOs.
fn filter_with_lfos(
    harness: &mut Harness<'static, SounderApp>,
    lfos: usize,
) -> (
    ChannelTarget,
    sounder_model::DeviceId,
    Vec<sounder_model::DeviceId>,
) {
    use crate::controller::{DeviceChoice, NewTrack};
    use sounder_model::DeviceKind;
    let c = controller_mut(harness);
    let track = ChannelTarget::Track(c.add_track(NewTrack::Audio, None).unwrap());
    let mut add = |kind| {
        c.insert_device(track, None, &DeviceChoice::Builtin(kind))
            .unwrap()
    };
    let filter = add(DeviceKind::Filter);
    let lfos = (0..lfos).map(|_| add(DeviceKind::Lfo)).collect();
    harness.state_mut().devices.show_channel(track);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(harness, 3);
    (track, filter, lfos)
}

/// M-4: "New LFO on this knob" adds an LFO with the route in one undo step and
/// opens the card and the depth mode. The knob keeps its place. "Modulate with"
/// lists the modulators of the track by their names.
#[test]
fn the_knob_menu_makes_an_lfo_and_uses_the_modulators_of_the_track() {
    use sounder_model::AutomationTarget;
    let mut harness = window();
    // All boxes have room next to each other.
    harness.set_size(WIDE);
    let (track, filter, _) = filter_with_lfos(&mut harness, 0);
    let cutoff = rects_of(&harness, "Cutoff")[0];
    let chain = |harness: &Harness<'static, SounderApp>| -> Vec<sounder_model::DeviceId> {
        let devices = controller(harness).project().devices(track).unwrap();
        devices.iter().map(|d| d.id).collect()
    };
    let steps = controller(&harness).history_labels().0.len();
    right_click(&mut harness, cutoff.center());
    assert!(
        rects_of(&harness, "Modulate with").is_empty(),
        "the track has no modulator"
    );
    click_exact(&mut harness, "New LFO on this knob");
    frames(&mut harness, 3);
    let lfo = *chain(&harness).last().unwrap();
    assert_eq!(chain(&harness), [filter, lfo]);
    let target = AutomationTarget::Device(filter, sounder_dsp::effects::filter::CUTOFF);
    assert_eq!(targets_of(&harness, lfo), [(target, 0.5)]);
    assert!(mod_card::depth_mode(&harness.ctx));
    assert!(card_title(&harness, "LFO 1 → Cutoff"));
    // The map of the chain shows above the second device: only then the knob moves down.
    let moved = rects_of(&harness, "Cutoff")[0];
    assert_eq!(
        moved.x_range(),
        cutoff.x_range(),
        "the knob stays in its column"
    );
    let cutoff = moved;
    drag_up(&mut harness, cutoff.center(), 40.0, Modifiers::NONE);
    let depth = targets_of(&harness, lfo)[0].1;
    assert!((depth - 0.75).abs() < 0.01, "{depth}");
    assert_eq!(controller(&harness).history_labels().0.len(), steps + 2);
    controller_mut(&mut harness).undo().unwrap();
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);
    assert_eq!(
        chain(&harness),
        [filter],
        "one step for the LFO and its route"
    );
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
    controller_mut(&mut harness).redo().unwrap();
    frames(&mut harness, 3);

    // The modulator that exists moves a second knob.
    let resonance = rects_of(&harness, "Resonance")[0];
    right_click(&mut harness, resonance.center());
    click_exact(&mut harness, "Modulate with");
    frames(&mut harness, 3);
    let panel = harness.state().layout_rects.1;
    let item = labels_and_rects(&harness, "LFO 1")
        .into_iter()
        .find(|rect| !panel.contains_rect(*rect) || rect.left() > resonance.left() + 60.0)
        .expect("the submenu lists the LFO");
    click_at(&mut harness, item.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(targets_of(&harness, lfo).len(), 2);
    assert!(mod_card::depth_mode(&harness.ctx));
    assert!(card_title(&harness, "LFO 1 → Resonance"));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);

    // A second LFO has its own name.
    right_click(&mut harness, resonance.center());
    click_exact(&mut harness, "New LFO on this knob");
    frames(&mut harness, 3);
    assert_eq!(chain(&harness).len(), 3);
    let new = chain(&harness)[2];
    assert_ne!(new, lfo);
    assert_eq!(targets_of(&harness, new).len(), 1);
    assert!(card_title(&harness, "LFO 2 → Resonance"));
}

/// The size of a window with room for a device and three modulators.
const WIDE: Vec2 = Vec2::new(2_700.0, 860.0);

/// RP-9, RP-10: three LFOs on one knob have their names and colors in the
/// tooltip, the card, the boxes, the map strip and the lanes. They stay when
/// the first LFO goes away, in all themes and with a larger interface.
#[test]
fn modulators_keep_their_names_and_colors_in_the_window() {
    use sounder_model::{AutomationOwner, AutomationTarget};
    let mut harness = window();
    // All boxes have room next to each other.
    harness.set_size(WIDE);
    let (track, filter, lfos) = filter_with_lfos(&mut harness, 3);
    let index = sounder_dsp::effects::filter::CUTOFF;
    let cutoff = AutomationTarget::Device(filter, index);
    for (n, lfo) in lfos.iter().enumerate() {
        let c = controller_mut(&mut harness);
        c.set_modulation(*lfo, cutoff, Some(0.3 + 0.1 * n as f32))
            .unwrap();
    }
    frames(&mut harness, 3);
    let colors = |harness: &Harness<'static, SounderApp>| -> Vec<Color32> {
        let style = harness.ctx.global_style();
        lfos.iter()
            .map(|id| mod_colors::chain(&style.visuals, controller(harness), *id))
            .collect()
    };
    for theme in [Theme::Light, Theme::HighContrast, Theme::Dark] {
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 2);
        let colors = colors(&harness);
        assert!(colors[0] != colors[1] && colors[1] != colors[2] && colors[0] != colors[2]);
    }
    let before = colors(&harness);

    // Click the outer ring: the card has a button for each source.
    let knob = rects_of(&harness, "Cutoff")[0];
    harness.hover_at(knob.center());
    frames(&mut harness, 90);
    let all = Rect::from_min_size(Pos2::ZERO, WIDE);
    let texts = texts_in(&harness, all);
    let lines = ["LFO 1 +30 %: ", "\nLFO 2 +40 %: ", "\nLFO 3 +50 %: "];
    assert!(
        texts
            .iter()
            .any(|(text, _)| lines.iter().all(|line| text.contains(line))),
        "{texts:?}"
    );
    right_click(&mut harness, knob.center());
    click_exact(&mut harness, "Modulate with");
    frames(&mut harness, 3);
    let item = labels_and_rects(&harness, "LFO 2")
        .into_iter()
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap();
    click_at(&mut harness, item.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(card_title(&harness, "LFO 2 → Cutoff"));
    let button = in_card(&harness, "LFO 3");
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(card_title(&harness, "LFO 3 → Cutoff"));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);

    // The first LFO goes away with its lane: the others keep names, colors and lanes.
    let ChannelTarget::Track(id) = track else {
        unreachable!("filter_with_lfos makes a track")
    };
    let c = controller_mut(&mut harness);
    let rate = AutomationTarget::Device(lfos[1], sounder_dsp::modulator::lfo::RATE);
    c.add_automation_lane(AutomationOwner::Track(id), rate)
        .unwrap();
    c.remove_device(lfos[0]).unwrap();
    c.move_device(lfos[2], 0).unwrap();
    // The first track: its lane is in the view.
    c.move_track(id, 0).unwrap();
    frames(&mut harness, 3);
    assert_eq!(colors(&harness)[1..], before[1..]);
    let panel = harness.state().layout_rects.1;
    let shown = |harness: &Harness<'static, SounderApp>, name: &str| {
        texts_in(harness, panel)
            .iter()
            .any(|(text, _)| text == name)
    };
    assert!(shown(&harness, "LFO 2") && shown(&harness, "LFO 3"));
    assert!(!shown(&harness, "LFO 1"));
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 5);
    let lanes = texts_in(
        &harness,
        all.with_max_y(harness.state().layout_rects.1.top()),
    );
    for text in ["LFO 2", "Rate"] {
        assert!(lanes.iter().any(|(t, _)| t == text), "the lane: {lanes:?}");
    }

    // An interface of 125 %: the names have room.
    harness.ctx.set_zoom_factor(1.25);
    frames(&mut harness, 5);
    let panel = harness.state().layout_rects.1;
    assert_eq!(overlaps(&texts_in(&harness, panel)), []);
}

/// RP-10: LFO 1 of a synth and LFO 1 of the chain on one knob have different
/// names and colors in the card.
#[test]
fn a_synth_source_and_a_chain_modulator_differ_on_one_knob() {
    use crate::controller::DeviceChoice;
    use sounder_model::{AutomationTarget, DeviceKind};
    let mut harness = window();
    // All boxes have room next to each other.
    harness.set_size(WIDE);
    let (track, cutoff, source) = supernova_filter_page(&mut harness);
    drag(&mut harness, source.center(), cutoff.center());
    frames(&mut harness, 2);
    let channel = ChannelTarget::Track(track);
    let c = controller_mut(&mut harness);
    let lfo = c
        .insert_device(channel, None, &DeviceChoice::Builtin(DeviceKind::Lfo))
        .unwrap();
    let target = AutomationTarget::Instrument(sounder_supernova::index::CUTOFF);
    c.set_modulation(lfo, target, Some(0.5)).unwrap();
    frames(&mut harness, 3);
    assert!(card_title(&harness, "LFO 1 → Cutoff"));
    let button = in_card(&harness, "LFO 1 (chain)");
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(card_title(&harness, "LFO 1 (chain) → Cutoff"));
    let visuals = harness.ctx.global_style().visuals.clone();
    assert_ne!(
        mod_colors::kit(&visuals, Source::Lfo(0)),
        mod_colors::chain(&visuals, controller(&harness), lfo)
    );
}

/// Give the rectangles of the buttons with the label `label`.
fn labels_and_rects(harness: &Harness<'static, SounderApp>, label: &str) -> Vec<Rect> {
    harness
        .query_all_by(|node| {
            node.role() == egui::accesskit::Role::Button && node.label().is_some_and(|l| l == label)
        })
        .map(|node| node.rect())
        .collect()
}

/// M-5: the map mode shows a banner with the name of the modulator and what to
/// do. No control moves. Esc and a click on the banner stop it, and a knob of
/// another track does not take the click.
#[test]
fn the_map_mode_shows_a_banner_and_moves_nothing() {
    let mut harness = window();
    let (track, filter, lfos) = filter_with_lfos(&mut harness, 2);
    // The Session view scrolls to the new track first.
    frames(&mut harness, 40);
    let panel = harness.state().layout_rects.1;
    let before = control_rects(&harness, panel);
    let banner = "Mapping LFO 2: click a knob · Esc stops";
    let map = |harness: &mut Harness<'static, SounderApp>| {
        controller_mut(harness).set_modulation_mapping(Some(lfos[1]));
        frames(harness, 3);
        assert!(shows_text(harness, banner));
    };
    map(&mut harness);
    let shown = control_rects(&harness, panel);
    let without: Vec<(String, Rect)> = shown
        .into_iter()
        .filter(|(name, _)| !name.contains("Mapping") && !name.contains(mod_steps::COVER))
        .collect();
    assert_eq!(without, before, "the banner moves no control");
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).modulation_mapping(), None);
    assert!(!shows_text(&harness, "Mapping LFO"));
    assert_same_rects(&harness, panel, &before, "after the map mode");

    map(&mut harness);
    click_exact(&mut harness, banner);
    frames(&mut harness, 1);
    assert_eq!(controller(&harness).modulation_mapping(), None);

    // Another track: the banner names the track of the modulator.
    let (other, ..) = filter_with_lfos(&mut harness, 0);
    controller_mut(&mut harness).set_modulation_mapping(Some(lfos[1]));
    frames(&mut harness, 3);
    let name = controller(&harness).project().channel_label(track);
    assert!(shows_text(
        &harness,
        &format!("Mapping LFO 2: show {name} and")
    ));
    let cutoff = rects_of(&harness, "Cutoff")[0];
    click_at(&mut harness, cutoff.center(), Modifiers::NONE);
    frames(&mut harness, 1);
    assert_eq!(controller(&harness).modulation_mapping(), Some(lfos[1]));
    assert_eq!(harness.state().devices.channel(), Some(other));
    harness.state_mut().devices.show_channel(track);
    frames(&mut harness, 3);
    let cutoff = rects_of(&harness, "Cutoff")[0];
    click_at(&mut harness, cutoff.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let index = sounder_dsp::effects::filter::CUTOFF;
    let target = sounder_model::AutomationTarget::Device(filter, index);
    assert_eq!(targets_of(&harness, lfos[1]), [(target, 0.5)]);
    assert!(card_title(&harness, "LFO 2 → Cutoff"));
}

/// M-5: the pointer on a target row lights its knob. A click on the name opens
/// the synth page with the knob, unfolds a device box, and shows the mixer for
/// the volume.
#[test]
fn a_target_row_points_at_its_knob_and_goes_to_it() {
    use crate::controller::{DeviceChoice, LearnTarget};
    use sounder_model::{AutomationTarget, CollapsedBox, DeviceKind};
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_supernova::ID);
    let channel = ChannelTarget::Track(track);
    let cutoff = AutomationTarget::Instrument(sounder_supernova::index::CUTOFF);
    let c = controller_mut(&mut harness);
    let mut add = |kind| {
        c.insert_device(channel, None, &DeviceChoice::Builtin(kind))
            .unwrap()
    };
    let (lfo, filter) = (add(DeviceKind::Lfo), add(DeviceKind::Filter));
    let resonance = sounder_dsp::effects::filter::RESONANCE;
    for target in [
        cutoff,
        AutomationTarget::Device(filter, resonance),
        AutomationTarget::Volume,
    ] {
        c.set_modulation(lfo, target, Some(0.5)).unwrap();
    }
    c.set_collapsed(CollapsedBox::Device(filter), true);
    synth_ui::set_plugin_page(&harness.ctx, track, 1);
    harness.state_mut().devices.select_device(channel, lfo);
    frames(&mut harness, 40);
    let knob = LearnTarget::Instrument(track, sounder_supernova::index::CUTOFF);
    let row = |harness: &Harness<'static, SounderApp>, name: &str| rects_of(harness, name)[0];
    let name = "Supernova: Cutoff";
    let at = row(&harness, name).center();
    harness.input_mut().events.push(Event::PointerMoved(at));
    frames(&mut harness, 3);
    assert!(knob_link::lit(&harness.ctx, knob));
    let away = harness.state().layout_rects.0.center();
    harness.input_mut().events.push(Event::PointerMoved(away));
    frames(&mut harness, 3);
    assert!(!knob_link::lit(&harness.ctx, knob));

    assert!(!rects_of(&harness, "Table mix").is_empty(), "the Wave page");
    click_at(&mut harness, at, Modifiers::NONE);
    // A frame of the test takes a quarter of a second.
    frames(&mut harness, 5);
    assert!(knob_link::lit(&harness.ctx, knob), "the knob flashes");
    let panel = harness.state().layout_rects.1;
    assert!(rects_of(&harness, "Table mix").is_empty(), "another page");
    // The synth is left of the filter, which has a Cutoff too.
    let knobs = rects_of(&harness, "Cutoff").into_iter();
    let shown = knobs.min_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
    assert!(panel.contains_rect(shown), "{shown:?} in {panel:?}");

    harness.state_mut().devices.select_device(channel, lfo);
    frames(&mut harness, 40);
    let at = row(&harness, "Filter: Resonance").center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 5);
    assert!(!controller(&harness).is_collapsed(CollapsedBox::Device(filter)));
    let learn = LearnTarget::Device(filter, resonance);
    assert!(knob_link::lit(&harness.ctx, learn));

    harness.state_mut().devices.select_device(channel, lfo);
    frames(&mut harness, 40);
    let at = row(&harness, "Volume").center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 4);
    assert_eq!(harness.state().view, View::Mixer);
    assert!(knob_link::lit(&harness.ctx, LearnTarget::Volume(channel)));
}

/// M-6: the "+ Target" menu has a group for each device. The search finds the
/// parameters by the device and the name, and Enter adds the first one.
#[test]
fn the_target_menu_has_groups_and_a_search() {
    use sounder_model::AutomationTarget;
    let mut harness = window();
    let (_, filter, lfos) = filter_with_lfos(&mut harness, 1);
    click_exact(&mut harness, "+ Target");
    frames(&mut harness, 3);
    for group in ["Mixer", "Filter", "LFO 1"] {
        assert!(shows_text(&harness, group), "no group {group}");
    }
    click_exact(&mut harness, "Pan");
    frames(&mut harness, 3);
    assert_eq!(
        targets_of(&harness, lfos[0]),
        [(AutomationTarget::Pan, 0.5)]
    );
    click_exact(&mut harness, "+ Target");
    frames(&mut harness, 3);
    type_text(&mut harness, "filt reso");
    frames(&mut harness, 2);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    let resonance = sounder_dsp::effects::filter::RESONANCE;
    assert_eq!(
        targets_of(&harness, lfos[0])[1].0,
        AutomationTarget::Device(filter, resonance)
    );
}

/// M-4: a knob that no modulator can reach (an instrument in a rack chain)
/// shows "New LFO on this knob" disabled. A click adds nothing.
#[test]
fn a_knob_of_a_rack_chain_instrument_takes_no_new_lfo() {
    use crate::controller::{InstrumentChoice, NewTrack};
    use sounder_engine::InstrumentKind;
    let mut harness = window();
    let c = controller_mut(&mut harness);
    let rack = InstrumentChoice::Builtin(InstrumentKind::Rack);
    let track = c.add_track(NewTrack::Midi(Some(rack)), None).unwrap();
    c.set_chain_instrument(track, 0, Some(InstrumentKind::Synth))
        .unwrap();
    let channel = ChannelTarget::Track(track);
    harness.state_mut().devices.show_channel(channel);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 40);
    // The knobs are below the visible part of the panel: scroll down.
    let panel = harness.state().layout_rects.1;
    let input = harness.input_mut();
    input.events.push(Event::PointerMoved(panel.center()));
    input.events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -400.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    frames(&mut harness, 20);
    let knob = rects_of(&harness, "Resonance")[0];
    assert!(panel.contains(knob.center()), "{knob:?} in {panel:?}");
    right_click(&mut harness, knob.center());
    let steps = controller(&harness).history_labels().0.len();
    let item = harness.get_by_label("New LFO on this knob");
    assert!(item.accesskit_node().is_disabled());
    click_exact(&mut harness, "New LFO on this knob");
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).history_labels().0.len(), steps);
    let devices = controller(&harness).project().devices(channel).unwrap();
    assert!(devices.is_empty());
}
