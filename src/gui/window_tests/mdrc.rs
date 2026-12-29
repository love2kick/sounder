//! Window tests of the synth MDRC: the browser and its panel.

use super::add_instrument::{bus_window, newest};
use super::browser_walk::row;
use super::*;

/// The user searches for MDRC in the browser, puts it on a track and turns a knob.
#[test]
fn mdrc_comes_from_the_browser_and_its_knobs_turn() {
    let (mut harness, _) = bus_window(View::Arrangement);
    let tracks = controller(&harness).project().tracks().len();
    press_key(&mut harness, Key::F, Modifiers::COMMAND);
    type_text(&mut harness, "MDRC");
    wait_for(&mut harness, "the row", |h| row(h, "MDRC").is_some());
    let at = row(&harness, "MDRC").unwrap().center();
    super::space::double_click(&mut harness, at);
    frames(&mut harness, 6);
    let project = controller(&harness).project();
    assert_eq!(project.tracks().len(), tracks + 1);
    let track = newest(&harness);
    let instrument = project.track(track).unwrap().instrument.as_ref().unwrap();
    let plugin = instrument.plugin.as_ref().unwrap();
    assert_eq!(
        (plugin.id.as_str(), plugin.name.as_str()),
        (sounder_mdrc::ID, "MDRC")
    );

    harness.state_mut().show_detail(DetailTab::Devices);
    synth_ui::set_plugin_page(&harness.ctx, track, 1);
    frames(&mut harness, 4);
    let cutoff = panel_node(&harness, "Cutoff", egui::accesskit::Role::Slider).unwrap();
    let at = cutoff.center();
    let before = instrument_values(&harness, track)[sounder_mdrc::index::CUTOFF];
    drag(&mut harness, at, at + Vec2::new(0.0, 40.0));
    let after = instrument_values(&harness, track)[sounder_mdrc::index::CUTOFF];
    assert!(after < before - 0.05, "{before} to {after}");
}

/// The standard "Mod" page of the Mod kit is the last page of MDRC: it names the envelopes of the
/// chip, and its text has no overlap.
#[test]
fn mdrc_has_the_mod_page() {
    use crate::controller::mods::ModOwner;
    use sounder_modkit::{Route, Source};

    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_mdrc::ID);
    let cutoff = sounder_mdrc::index::CUTOFF as u16;
    controller_mut(&mut harness)
        .add_mod_route(
            ModOwner::Track(track),
            Route::new(Source::Env(0), cutoff, 0.4),
        )
        .unwrap();
    let panel = harness.state().layout_rects.1;
    let tab = harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
        .filter(|node| node.accesskit_node().label().as_deref() == Some("Mod"))
        .map(|node| node.rect())
        .find(|rect| panel.contains_rect(*rect))
        .expect("the tab of the Mod page");
    click_at(&mut harness, tab.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    let page = Rect::from_min_max(egui::pos2(panel.left(), tab.top()), panel.max);
    let texts = texts_in(&harness, page);
    assert!(
        texts.iter().any(|(text, _)| text.contains("Osc 1 env")),
        "{texts:?}"
    );
    assert_eq!(overlaps(&texts), []);
}
