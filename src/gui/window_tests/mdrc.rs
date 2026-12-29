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
