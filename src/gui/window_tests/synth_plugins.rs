//! The panels of the synths and the instrument badges of the tracks.

use super::*;

/// W-042: the preset browser of the synth header finds a preset by search
/// and by category, loads it, marks a favourite, and "Mutate" moves the
/// knobs in one undo step.
#[test]
fn the_synth_header_browses_marks_and_mutates_presets() {
    let mut harness = window();
    let track = synth2_page(&mut harness, 0);
    let owner = sounder_plugin::Owner::Instrument(track);
    click_label(&mut harness, "Presets ⏷");
    type_text(&mut harness, "table pad");
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Choir table pad").is_empty());
    assert!(rects_of(&harness, "Sub bass").is_empty());
    // A category chip shows its presets only.
    let search = rects_of(&harness, "Search names, tags and descriptions");
    if let Some(field) = search.first() {
        click_at(&mut harness, field.center(), Modifiers::NONE);
    }
    press_key(&mut harness, egui::Key::A, Modifiers::COMMAND);
    press_key(&mut harness, egui::Key::Backspace, Modifiers::NONE);
    frames(&mut harness, 2);
    click_label(&mut harness, "Bass ");
    let listed = |h: &Harness<'static, SounderApp>, name: &str| !rects_of(h, name).is_empty();
    assert!(listed(&harness, "Ladder acid bass"));
    assert!(!listed(&harness, "Choir table pad"));
    click_label(&mut harness, "Ladder acid bass");
    frames(&mut harness, 2);
    assert_eq!(
        controller(&harness).preset_name(owner),
        Some("Ladder acid bass")
    );
    // The star marks a favourite in the settings, and the filter shows it.
    let preset = harness
        .state()
        .settings
        .saved()
        .favorites
        .iter()
        .any(|k| k.ends_with("Ladder acid bass.sounderpreset"));
    assert!(!preset);
    // The browser stays open after a load: the next preset is one click away.
    let row = nearest_rect(&harness, "Ladder acid bass", Pos2::ZERO);
    let star = nearest_rect(&harness, "☆", row.left_center());
    click_at(&mut harness, star.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(
        harness
            .state()
            .settings
            .saved()
            .favorites
            .iter()
            .any(|k| k.ends_with("Ladder acid bass.sounderpreset"))
    );
    click_label(&mut harness, "★ Favourites");
    assert!(shows_text(&harness, "1 of "));
    press_key(&mut harness, egui::Key::Escape, Modifiers::NONE);
    // Mutate changes knobs in one undo step, and undo brings them back.
    let before = instrument_values(&harness, track);
    click_exact(&mut harness, "Mutate");
    frames(&mut harness, 2);
    let after = instrument_values(&harness, track);
    assert_ne!(before, after);
    assert_eq!(controller(&harness).undo_label(), Some("Mutate"));
    let volume = sounder_dsp::synth2::VOLUME;
    assert_eq!(before[volume], after[volume]);
    controller_mut(&mut harness).undo().unwrap();
    assert_eq!(instrument_values(&harness, track), before);
}

/// W-043: Supernova shows the shared synth pages: the tabs, the displays
/// and the knobs of one page, the Mod page with the kit, and the synth header.
#[test]
fn supernova_shows_the_shared_synth_pages() {
    use crate::controller::{InstrumentChoice, NewTrack, register_builtin_synths};
    let mut harness = window();
    register_builtin_synths();
    let track = {
        let controller = controller_mut(&mut harness);
        controller.set_plugin_catalog(sounder_plugin::catalog::scan(
            &[],
            &sounder_plugin::Scanner::InProcess,
            None,
            false,
        ));
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Plugin(
                    sounder_supernova::ID.to_owned(),
                ))),
                None,
            )
            .unwrap()
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 4);
    for tab in ["Osc", "Filter", "Env", "LFO", "Voice", "Arp", "FX", "Mod"] {
        assert!(!rects_of(&harness, tab).is_empty(), "no tab {tab}");
    }
    assert!(!rects_of(&harness, "Control 1").is_empty());
    // The tab "Filter" is next to the tab "Osc" (the browser lists the Filter effect too).
    let osc = *rects_of(&harness, "Osc").last().unwrap();
    let filter = nearest_rect(&harness, "Filter", osc.center());
    click_at(&mut harness, filter.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Cutoff").is_empty());
    assert!(!rects_of(&harness, "Mutate").is_empty());
    assert!(!rects_of(&harness, "B").is_empty());
    // The preset browser lists the Supernova presets with categories.
    click_label(&mut harness, "Presets ⏷");
    type_text(&mut harness, "kit");
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Kit Wobble Bass").is_empty());
    let panel = Rect::from_min_max(egui::pos2(0.0, SIZE.y * 0.4), SIZE.to_pos2());
    press_key(&mut harness, egui::Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(overlaps(&texts_in(&harness, panel)), []);
}

/// W-044: the routing page of FM6 copies the algorithm into the matrix, a
/// drag changes an output level and the right-click menu clears a cell. The page of
/// operator 8 and the Wave page of Supernova show their knobs and the user
/// table buttons.
#[test]
fn the_fm6_matrix_and_the_supernova_wave_page_work() {
    use sounder_fm6::index;

    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_fm6::ID);
    for tab in ["Routing", "Ops", "Global", "LFO", "Pitch", "Mod"] {
        assert!(!rects_of(&harness, tab).is_empty(), "no tab {tab}");
    }
    click_label(&mut harness, "Edit as matrix");
    frames(&mut harness, 2);
    let values = instrument_values(&harness, track);
    assert_eq!(values[index::ROUTING], 1.0);
    // The init voice: operator 1 is the carrier, algorithm 1 has 2 into 1.
    assert_eq!((values[index::OUT1], values[index::fm(2, 1)]), (1.0, 1.0));
    let panel = Rect::from_min_max(egui::pos2(0.0, SIZE.y * 0.4), SIZE.to_pos2());
    let out = texts_in(&harness, panel)
        .into_iter()
        .find(|(text, _)| text == "Out")
        .map(|(_, rect)| rect.center())
        .expect("the matrix header");
    let cell =
        |from: usize, to: usize| out + egui::vec2((from as f32 - 9.0) * 15.0, to as f32 * 15.0);
    let out8 = cell(9, 8);
    drag(&mut harness, out8, out8 - egui::vec2(0.0, 30.0));
    frames(&mut harness, 2);
    let level = instrument_values(&harness, track)[index::OUT1 + 7];
    assert!(level > 0.1, "{level}");
    play(
        &mut harness,
        ui_driver::click_events(cell(2, 1), PointerButton::Secondary, Modifiers::NONE, 1),
    );
    click_exact(&mut harness, "Set to 0 %");
    frames(&mut harness, 2);
    assert_eq!(instrument_values(&harness, track)[index::fm(2, 1)], 0.0);
    let op8 = nearest_rect(&harness, "8", out);
    click_at(&mut harness, op8.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    // The page "Ops" shows the wave of the selected operator.
    let ops = *rects_of(&harness, "Ops").last().unwrap();
    click_at(&mut harness, ops.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(
        texts_in(&harness, panel)
            .iter()
            .any(|(text, _)| text == "Op 8 wave")
    );
    assert!(!rects_of(&harness, "Shape").is_empty());
    assert_eq!(overlaps(&texts_in(&harness, panel)), []);

    let nova = plugin_track(&mut harness, sounder_supernova::ID);
    let osc = *rects_of(&harness, "Osc").last().unwrap();
    let wave = nearest_rect(&harness, "Wave", osc.center());
    click_at(&mut harness, wave.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    for label in ["Import…", "Edit…", "Table mix", "Position", "Blend"] {
        assert!(!rects_of(&harness, label).is_empty(), "no {label}");
    }
    controller_mut(&mut harness)
        .factory_wavetable(crate::controller::mods::ModOwner::Track(nova), 0, "PWM")
        .unwrap();
    frames(&mut harness, 2);
    assert!(
        texts_in(&harness, panel)
            .iter()
            .any(|(text, _)| text.starts_with("PWM · 32 frames")),
        "the view names the user table"
    );
}

/// W-045: the sequencer of Mono (`SEQ ▸` opens it) adds a note lane and
/// switches a slide, the one page shows the second filter, and the home
/// page of Workstation shows the zones of dropped files and moves an edge.
#[test]
fn the_mono_sequencer_and_the_workstation_zones_work() {
    use crate::controller::mods::ModOwner;
    use sounder_modkit::LaneMode;

    let mut harness = window();
    let mono = plugin_track(&mut harness, sounder_mono::ID);
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert!(
        texts_in(&harness, all)
            .iter()
            .any(|(text, _)| text == "FILTER 2"),
        "the second filter on the one page"
    );
    click_label(&mut harness, "SEQ ▸");
    frames(&mut harness, 2);
    click_label(&mut harness, "Add a note lane");
    frames(&mut harness, 3);
    let lanes = |harness: &Harness<'static, SounderApp>| {
        controller(harness)
            .mods(ModOwner::Track(mono))
            .unwrap()
            .mods
            .into_owned()
            .lanes
    };
    let lane = &lanes(&harness)[0];
    assert_eq!(lane.settings.mode, LaneMode::Notes);
    assert_eq!(lane.steps.len(), 16);
    assert_eq!(
        instrument_values(&harness, mono)[sounder_mono::index::SEQUENCER],
        1.0
    );
    let painted = |harness: &Harness<'static, SounderApp>, text: &str| -> Vec<Rect> {
        texts_in(harness, all)
            .into_iter()
            .filter(|(t, _)| t == text)
            .map(|(_, rect)| rect)
            .collect()
    };
    // The S switches of the steps sit in one row, 26 points apart.
    let switches = painted(&harness, "S");
    let row = switches.iter().map(|r| r.center().y).fold(0.0, f32::max);
    let mut row: Vec<Rect> = switches
        .into_iter()
        .filter(|r| (r.center().y - row).abs() < 1.0)
        .collect();
    row.sort_by(|a, b| a.left().total_cmp(&b.left()));
    assert_eq!(row.len(), 16, "{row:?}");
    let slide = row[1];
    click_at(&mut harness, slide.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(lanes(&harness)[0].steps[1].glide);

    let ws = plugin_track(&mut harness, sounder_workstation::ID);
    let clap = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums/clap.wav");
    controller_mut(&mut harness)
        .add_zone_files(ModOwner::Track(ws), &[clap], 60)
        .unwrap();
    frames(&mut harness, 3);
    let name = *painted(&harness, "clap").last().expect("the zone name");
    click_at(&mut harness, name.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Root").is_empty(), "the zone fields");
    // The right edge of the zone (keys 48 to 72).
    let key = super::super::zones_page::key_width(&harness.ctx).expect("the zone map");
    let edge = egui::pos2(name.left() - 2.0 + 25.0 * key - 1.0, name.center().y + 10.0);
    drag(&mut harness, edge, edge + egui::vec2(20.0, 0.0));
    frames(&mut harness, 3);
    let zones = controller(&harness).zones(ModOwner::Track(ws)).unwrap();
    assert_eq!(zones.zones[0].keys.0, 48);
    assert!(zones.zones[0].keys.1 > 72, "{:?}", zones.zones[0].keys);
}

/// W-046 (D105): a click opens a step menu of each synth, a click on a step
/// changes the value, and the right click on the menu still shows the
/// control menu.
#[test]
fn a_click_opens_the_step_menus_of_each_synth() {
    let mut harness = window();
    each_synth(&mut harness, |harness, track, synth| {
        if step_menus(harness, track).is_empty() {
            // The home page of Workstation has no knobs: the next page.
            synth_ui::set_plugin_page(&harness.ctx, track, 1);
            frames(harness, 2);
        }
        let (index, rect) = *step_menus(harness, track)
            .first()
            .unwrap_or_else(|| panic!("{synth}: no step menu"));
        let info = {
            let project = controller(harness).project();
            let instrument = project.track(track).and_then(|t| t.instrument.as_ref());
            &sounder_engine::instrument_model_params(instrument.unwrap())[index]
        };
        let before = instrument_values(harness, track)
            .get(index)
            .copied()
            .unwrap_or(info.default);
        // A step name that is not on the window before the click.
        let (step, name) = info
            .steps
            .iter()
            .enumerate()
            .find(|&(n, name)| n != before.round() as usize && rects_of(harness, name).is_empty())
            .unwrap_or_else(|| panic!("{synth}: no free step name of {}", info.name));
        click_at(harness, rect.center(), Modifiers::NONE);
        frames(harness, 2);
        let found = rects_of(harness, name);
        assert_eq!(
            found.len(),
            1,
            "{synth}: the list of {} shows {name}",
            info.name
        );
        click_at(harness, found[0].center(), Modifiers::NONE);
        frames(harness, 2);
        assert_eq!(
            instrument_values(harness, track)[index],
            step as f32,
            "{synth}: {} changes",
            info.name
        );
        assert!(
            rects_of(harness, name).is_empty(),
            "{synth}: the list closes"
        );
        play(
            harness,
            ui_driver::click_events(rect.center(), PointerButton::Secondary, Modifiers::NONE, 1),
        );
        assert!(
            !labels_with(harness, "Default value").is_empty(),
            "{synth}: the right click shows the control menu"
        );
        press_key(harness, egui::Key::Escape, Modifiers::NONE);
        frames(harness, 2);
    });
}

/// The step menus of each synth page show the full step names: no text in
/// a menu has `…`. The Osc page of Synth v2 and Supernova with two effects
/// shows its second knob row inside the device panel at 1400 × 860.
#[test]
fn the_synth_pages_show_full_step_names_and_all_knob_rows() {
    let mut harness = window();
    each_synth(&mut harness, |harness, track, synth| {
        let tabs: Vec<Rect> = harness
            .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
            .map(|node| node.rect())
            .filter(|rect| harness.state().layout_rects.1.contains_rect(*rect))
            .collect();
        for tab in tabs.into_iter().chain([Rect::NOTHING]) {
            if tab.is_positive() {
                click_at(harness, tab.center(), Modifiers::NONE);
                frames(harness, 2);
            }
            for (index, rect) in step_menus(harness, track) {
                let cut = harness.output().shapes.iter().any(|clipped| {
                    matches!(&clipped.shape, egui::epaint::Shape::Text(text)
                        if text.galley.elided && rect.contains(text.pos))
                });
                assert!(!cut, "{synth}: the menu of parameter {index} shows `…`");
            }
        }
    });
    for page_of in [
        |h: &mut Harness<'static, SounderApp>| synth2_page(h, 0),
        |h: &mut Harness<'static, SounderApp>| plugin_track(h, sounder_supernova::ID),
    ] {
        let track = page_of(&mut harness);
        // Two effects show the chain row above the synth.
        for kind in [
            sounder_model::DeviceKind::Utility,
            sounder_model::DeviceKind::Compressor,
        ] {
            controller_mut(&mut harness)
                .insert_device(
                    sounder_engine::ChannelTarget::Track(track),
                    None,
                    &crate::controller::DeviceChoice::Builtin(kind),
                )
                .unwrap();
        }
        frames(&mut harness, 3);
        let panel = harness.state().layout_rects.1;
        // The knobs of the page: the cells of a knob size below the panel top.
        let knobs: Vec<Rect> = harness
            .query_all_by(|node| node.role() == egui::accesskit::Role::Slider)
            .map(|node| node.rect())
            .filter(|rect| rect.top() > panel.top() && rect.height() >= 60.0)
            .collect();
        assert!(knobs.len() >= 8, "{knobs:?}");
        let bottom = knobs.iter().map(|r| r.bottom()).fold(0.0, f32::max);
        assert!(
            // The solid scroll bar of the chain (10 points) and its margins.
            bottom <= panel.bottom() - 16.0,
            "the last knob row ends at {bottom}, the panel at {}",
            panel.bottom()
        );
    }
}

/// W-047 (D107): the Session header of a track shows its instrument under
/// the name, the pointer on it gives the full name and the preset. The
/// Arrangement header names the instrument after a short track name, and
/// the Mixer strip names it too.
#[test]
fn the_track_headers_show_the_instrument() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_supernova::ID);
    controller_mut(&mut harness)
        .rename_track(track, "Lead")
        .unwrap();
    frames(&mut harness, 4);
    let name = format!("{track} Lead");
    let in_view = |h: &Harness<'static, SounderApp>, text: &str| -> Vec<Rect> {
        texts_in(h, h.state().layout_rects.0)
            .into_iter()
            .filter(|(t, _)| t == text)
            .map(|(_, rect)| rect)
            .collect()
    };
    let header = *in_view(&harness, &name)
        .first()
        .expect("the Session header");
    let label = in_view(&harness, "Supernova")
        .into_iter()
        .find(|rect| {
            rect.top() >= header.bottom() - 1.0 && (rect.left() - header.left()).abs() < 2.0
        })
        .expect("the instrument under the name");
    play(
        &mut harness,
        VecDeque::from([vec![Event::PointerMoved(label.center())]]),
    );
    frames(&mut harness, 2);
    assert!(
        shows_text(&harness, "Instrument: Supernova"),
        "the hover text"
    );
    // The Arrangement header of the first track names its instrument after the name.
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 4);
    let (first, label) = {
        let model = &controller(&harness).project().tracks()[0];
        let label = super::super::menus::instrument_label(model).to_owned();
        (format!("{} {}", model.id, model.name), label)
    };
    let header = *in_view(&harness, &first)
        .first()
        .expect("the Arrangement header");
    assert!(
        in_view(&harness, &label).iter().any(|rect| {
            (rect.bottom() - header.bottom()).abs() < 3.0 && rect.left() > header.right()
        }),
        "{label} after {first}"
    );
    harness.set_size(Vec2::new(2600.0, 1080.0));
    harness.state_mut().view = View::Mixer;
    frames(&mut harness, 4);
    let label = controller(&harness)
        .project()
        .tracks()
        .iter()
        .find(|t| t.instrument.is_some())
        .map(|t| super::super::menus::instrument_label(t).to_owned())
        .unwrap();
    assert!(
        !in_view(&harness, &label).is_empty(),
        "the mixer strip names {label}"
    );
}

/// W-049: each synth panel has the fill of its skin and knob cells of its
/// density in the three themes. A drag turns a `Cap` knob (Synth classic) like
/// a `Ring` knob: the style changes only the paint.
#[test]
fn each_synth_has_its_skin_and_a_cap_knob_turns() {
    use super::super::synth_skin::{self, SkinColors};
    for theme in [
        crate::settings::Theme::Dark,
        crate::settings::Theme::Light,
        crate::settings::Theme::HighContrast,
    ] {
        let mut harness = window_with(|settings| settings.theme = theme);
        assert_eq!(theme::Palette::of_ctx(&harness.ctx).theme, theme);
        each_synth(&mut harness, |harness, track, synth| {
            let skin = {
                let project = controller(harness).project();
                let instrument = project.track(track).and_then(|t| t.instrument.as_ref());
                synth_skin::instrument_skin(instrument.unwrap()).expect("a skin")
            };
            let colors = SkinColors::of(skin, &harness.ctx.global_style().visuals);
            let filled = harness.output().shapes.iter().any(|clipped| {
                matches!(&clipped.shape, egui::epaint::Shape::Rect(rect) if rect.fill == colors.panel)
            });
            assert!(filled, "{synth} ({theme:?}): the panel fill of the skin");
            let cell = sounder_ui::knob::KNOB_CELL * skin.density;
            // The hero knobs of Supernova are larger, the level strip of FM6 smaller. MDRC has
            // its small knobs only in the low device panel (see `mdrc_large`).
            let sizes = if synth == sounder_mdrc::ID {
                vec![synth_skin::CHIP_DENSITY]
            } else {
                vec![
                    skin.density,
                    synth_skin::HERO_DENSITY,
                    synth_skin::LEVEL_DENSITY,
                ]
            };
            let sizes = sizes.into_iter();
            let sizes: Vec<_> = sizes.map(|n| sounder_ui::knob::KNOB_CELL * n).collect();
            for rect in &panel_knobs(harness) {
                assert!(
                    sizes
                        .iter()
                        .any(|size| (rect.size() - *size).length() < 0.5),
                    "{synth}: a knob of {:?}, not {cell:?}",
                    rect.size()
                );
            }
        });
        // Synth (classic) has `Cap` knobs: a drag up turns one.
        let track = builtin_track(&mut harness, InstrumentKind::Synth);
        let before = instrument_values(&harness, track);
        let knob = panel_knobs(&harness)[0];
        drag(
            &mut harness,
            knob.center(),
            knob.center() - Vec2::new(0.0, 40.0),
        );
        frames(&mut harness, 2);
        assert_ne!(
            instrument_values(&harness, track),
            before,
            "a drag turns the Cap knob"
        );
    }
}

/// W-049: the one page of Sketch fits 700 × 160 points: no tabs, all
/// blocks in one row of two knob rows.
#[test]
fn the_sketch_panel_fits_700_by_160() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_sketch::ID);
    assert!(
        harness
            .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
            .all(|node| !harness.state().layout_rects.1.contains_rect(node.rect())),
        "Sketch has no tabs"
    );
    let controls: Vec<Rect> = panel_knobs(&harness)
        .into_iter()
        .chain(
            step_menus(&harness, track)
                .into_iter()
                .map(|(_, rect)| rect),
        )
        .collect();
    let infos = sounder_sketch::PARAMS.len();
    assert_eq!(controls.len(), infos, "all parameters on one page");
    let all = controls
        .iter()
        .fold(Rect::NOTHING, |all, rect| all.union(*rect));
    // The block titles take one line above the knobs.
    assert!(
        all.width() <= 700.0 && all.height() + 20.0 <= 160.0,
        "Sketch takes {:?}",
        all.size()
    );
}

/// W-050 (D107): the Session, Arrangement and Mixer headers show the badge
/// of the instrument of each track: its code in the accent of its synth.
#[test]
fn the_track_headers_show_the_instrument_badge() {
    // The Session view shows a new track.
    let mut harness = window();
    plugin_track(&mut harness, sounder_supernova::ID);
    let painted = |harness: &Harness<'static, SounderApp>, code: &str| {
        let all = Rect::from_min_size(Pos2::ZERO, Vec2::new(2600.0, 1080.0));
        texts_in(harness, all).iter().any(|(text, _)| text == code)
    };
    frames(&mut harness, 2);
    assert!(painted(&harness, "SN"), "Session: the Supernova badge");
    // The first track is in view in the Arrangement, the first MIDI track
    // in the Mixer (its instrument line has the badge).
    let (first, midi) = {
        let tracks = controller(&harness).project().tracks();
        let midi = tracks.iter().find(|t| t.is_midi()).unwrap();
        let badge = super::super::synth_skin::badge;
        (badge(&tracks[0]).0, badge(midi).0)
    };
    for (view, code) in [(View::Arrangement, first), (View::Mixer, midi)] {
        harness.state_mut().view = view;
        // The return tracks and the master keep their place in the Mixer: a
        // wide window shows the first MIDI track next to them.
        harness.set_size(Vec2::new(2600.0, 1080.0));
        frames(&mut harness, 4);
        assert!(painted(&harness, code), "{view:?}: the badge {code}");
    }
    let project = controller(&harness).project();
    let model = project
        .tracks()
        .iter()
        .find(|t| {
            t.instrument
                .as_ref()
                .is_some_and(|i| i.name() == "Supernova")
        })
        .expect("the demo has Supernova");
    let (code, skin) = super::super::synth_skin::badge(model);
    assert_eq!((code, skin.map(|s| s.name)), ("SN", Some("Supernova")));
}

/// Give the index of the parameter `name` of the instrument of `track`.
fn param_index(harness: &Harness<'static, SounderApp>, track: TrackId, name: &str) -> usize {
    let project = controller(harness).project();
    let instrument = project.track(track).and_then(|t| t.instrument.as_ref());
    sounder_engine::instrument_model_params(instrument.unwrap())
        .iter()
        .position(|info| info.name == name)
        .unwrap_or_else(|| panic!("no parameter {name}"))
}

/// Check that the preset header of the synth of `track` still shows
/// (`Init` resets a changed value) and that the tab `Mod` (or the button
/// `Mod ▸`) opens the Mod page.
fn check_header_and_mod(harness: &mut Harness<'static, SounderApp>, track: TrackId, synth: &str) {
    let init = panel_node(harness, "Init", egui::accesskit::Role::Button)
        .unwrap_or_else(|| panic!("{synth}: the preset header has Init"));
    let mod_tab = panel_node(harness, "Mod", egui::accesskit::Role::Tab)
        .unwrap_or_else(|| panic!("{synth}: the Mod page has a tab or a button"));
    click_at(harness, mod_tab.center(), Modifiers::NONE);
    frames(harness, 2);
    assert!(
        panel_node(harness, "+ Route", egui::accesskit::Role::Button).is_some(),
        "{synth}: the Mod page shows"
    );
    let changed = instrument_values(harness, track);
    click_at(harness, init.center(), Modifiers::NONE);
    frames(harness, 2);
    let project = controller(harness).project();
    let instrument = project.track(track).and_then(|t| t.instrument.as_ref());
    let defaults =
        sounder_dsp::param::defaults(sounder_engine::instrument_model_params(instrument.unwrap()));
    let values = instrument_values(harness, track);
    assert!(
        values == defaults || values != changed,
        "{synth}: Init sets the default values"
    );
    synth_ui::set_plugin_page(&harness.ctx, track, 0);
    frames(harness, 2);
}

/// W-051: Supernova opens on its unison spread with the hero knobs and
/// the tabs in capitals (the names for the tools stay). A click in the
/// spread sets the detune and the mix of the side saws.
#[test]
fn supernova_opens_on_the_unison_spread() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_supernova::ID);
    let spread = panel_node(&harness, "Unison spread", egui::accesskit::Role::Image)
        .expect("the unison spread on the first page");
    assert!(panel_node(&harness, "Osc", egui::accesskit::Role::Tab).is_some());
    let panel = harness.state().layout_rects.1;
    assert!(
        texts_in(&harness, panel)
            .iter()
            .any(|(text, _)| text == "INSERT")
    );
    // The hero knobs are larger than the other knobs.
    let hero = sounder_ui::knob::KNOB_CELL * super::super::synth_skin::HERO_DENSITY;
    let large = panel_knobs(&harness)
        .iter()
        .filter(|rect| (rect.size() - hero).length() < 0.5)
        .count();
    assert_eq!(large, 3, "the three continuous hero knobs");
    let (detune, mix) = (
        param_index(&harness, track, "Osc 1 control 1"),
        param_index(&harness, track, "Osc 1 control 2"),
    );
    click_at(
        &mut harness,
        spread.right_top() + egui::vec2(-20.0, 30.0),
        Modifiers::NONE,
    );
    frames(&mut harness, 2);
    let values = instrument_values(&harness, track);
    assert!(
        values[detune] > 0.9,
        "the detune follows the click: {}",
        values[detune]
    );
    assert!(
        values[mix] > 0.6,
        "the mix follows the click: {}",
        values[mix]
    );
    check_header_and_mod(&mut harness, track, "Supernova");
}

/// W-052: Mono opens on one page without tabs: the module frames, the
/// switches of the short step parameters and the note sequencer in one
/// row. A switch and a step box change values.
#[test]
fn mono_opens_on_one_page_with_switches_and_the_sequencer() {
    use crate::controller::mods::ModOwner;
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_mono::ID);
    let panel = harness.state().layout_rects.1;
    let tabs = harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
        .filter(|node| panel.contains_rect(node.rect()))
        .count();
    assert_eq!(tabs, 1, "Mono has the button Mod ▸ only");
    // The switch "Sine" of "Sub wave" (Square, Sine).
    let wave = param_index(&harness, track, "Sub wave");
    let sine = harness
        .query_all_by(|node| node.label().as_deref() == Some("Sine"))
        .map(|node| node.rect())
        .find(|rect| panel.contains_rect(*rect))
        .expect("a switch Sine");
    assert_eq!(instrument_values(&harness, track)[wave], 0.0);
    click_at(&mut harness, sine.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(
        instrument_values(&harness, track)[wave],
        1.0,
        "the switch selects Sine"
    );
    // The step boxes of the sequencer (the demo lane of Mono or a new one).
    let lanes = |h: &Harness<'static, SounderApp>| {
        controller(h)
            .mods(ModOwner::Track(track))
            .unwrap()
            .mods
            .into_owned()
            .lanes
    };
    if let Some(step) = panel_node(&harness, "Step 1", egui::accesskit::Role::Button) {
        let before = lanes(&harness);
        click_at(&mut harness, step.center(), Modifiers::NONE);
        frames(&mut harness, 2);
        assert_ne!(
            lanes(&harness),
            before,
            "a click on a step box changes the lane"
        );
    } else {
        assert!(
            shows_text(&harness, "No note lane"),
            "the sequencer row shows"
        );
    }
    assert!(
        panel_node(&harness, "SEQ ▸", egui::accesskit::Role::Button).is_some()
            || shows_text(&harness, "SEQ"),
        "the sequencer button"
    );
    check_header_and_mod(&mut harness, track, "Mono");
}

/// W-053: FM6 opens on the routing with the knobs of the selected
/// operator. A click on an operator number selects it, and the knobs of
/// the page change that operator. The output levels are `Bar` knobs.
#[test]
fn fm6_opens_on_the_routing_with_the_selected_operator() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_fm6::ID);
    let three =
        panel_node(&harness, "3", egui::accesskit::Role::Button).expect("the operator buttons");
    click_at(&mut harness, three.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(super::super::synth_hero::operator(&harness.ctx, track), 3);
    let panel = harness.state().layout_rects.1;
    assert!(
        texts_in(&harness, panel)
            .iter()
            .any(|(text, _)| text.starts_with("OP 3")),
        "the readout of operator 3"
    );
    // The knob "Coarse" of the page is the knob of operator 3.
    let coarse =
        panel_node(&harness, "Coarse", egui::accesskit::Role::Slider).expect("the knob Coarse");
    let index = param_index(&harness, track, "Op 3 coarse");
    let before = instrument_values(&harness, track)[index];
    drag(
        &mut harness,
        coarse.center(),
        coarse.center() - egui::vec2(0.0, 40.0),
    );
    frames(&mut harness, 2);
    assert_ne!(
        instrument_values(&harness, track)[index],
        before,
        "Op 3 coarse turns"
    );
    // The level bar of operator 5.
    let bar = panel_node(&harness, "Op 5", egui::accesskit::Role::Slider).expect("the level bars");
    let index = param_index(&harness, track, "Op 5 output level");
    let before = instrument_values(&harness, track)[index];
    drag(
        &mut harness,
        bar.center(),
        bar.center() - egui::vec2(0.0, 30.0),
    );
    frames(&mut harness, 2);
    assert_ne!(
        instrument_values(&harness, track)[index],
        before,
        "Op 5 level moves"
    );
    check_header_and_mod(&mut harness, track, "FM6");
}

/// W-054: Workstation opens on the rompler: the LCD strip, the program
/// list, the zone map and the part strips. A click on a part strip sets
/// its level.
#[test]
fn workstation_opens_on_the_rompler() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_workstation::ID);
    let panel = harness.state().layout_rects.1;
    let texts = texts_in(&harness, panel);
    assert!(
        texts
            .iter()
            .any(|(text, _)| text.contains("ZONES") && text.contains("VOICES")),
        "the LCD strip"
    );
    assert!(
        harness
            .query_all_by(|node| node.label().is_some_and(|l| l.starts_with("A01 ")))
            .count()
            >= 1,
        "the program list"
    );
    assert!(
        panel_node(&harness, "Import…", egui::accesskit::Role::Button).is_some(),
        "the zone map"
    );
    let t2 = texts
        .iter()
        .find(|(text, _)| text == "T2")
        .map(|(_, rect)| *rect)
        .expect("the part strips");
    let index = param_index(&harness, track, "T2 level");
    let before = instrument_values(&harness, track)[index];
    click_at(
        &mut harness,
        t2.center_bottom() + egui::vec2(0.0, 12.0),
        Modifiers::NONE,
    );
    frames(&mut harness, 2);
    assert_ne!(
        instrument_values(&harness, track)[index],
        before,
        "T2 level follows the click"
    );
    check_header_and_mod(&mut harness, track, "Workstation");
}
