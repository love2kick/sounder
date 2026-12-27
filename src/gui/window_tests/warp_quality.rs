//! Window tests of phase 188: the switch of the oversampled warps on the
//! page "Wave" of the synth.

use sounder_dsp::synth2::WARP_OVERSAMPLE;

use super::pad_editor::panel;
use super::reverb_panel::{Window, undo};
use super::*;
use crate::controller::{InstrumentChoice, NewTrack};

/// Open the page "Wave" of a new synth.
fn wave_page(change: impl FnOnce(&mut crate::settings::Settings)) -> (Window, TrackId) {
    let mut harness = window_with(change);
    let choice = InstrumentChoice::Builtin(InstrumentKind::Synth2);
    let track = controller_mut(&mut harness)
        .add_track(NewTrack::Midi(Some(choice)), None)
        .unwrap();
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    synth_panel::set_page(&harness.ctx, track, 9);
    frames(&mut harness, 4);
    (harness, track)
}

/// Give the switch of the page.
fn switch(harness: &Window, track: TrackId) -> Rect {
    let mut menus = step_menus(harness, track).into_iter();
    let found = menus.find(|(index, _)| *index == WARP_OVERSAMPLE);
    found.expect("the switch is on the page").1
}

/// Give the places of the other controls of the panel.
fn others(harness: &Window, track: TrackId) -> Vec<Rect> {
    let menus = step_menus(harness, track).into_iter();
    let menus = menus.filter(|(index, _)| *index != WARP_OVERSAMPLE);
    let menus = menus.map(|(_, rect)| rect);
    panel_knobs(harness).into_iter().chain(menus).collect()
}

/// Click the switch and then the step `name` of its list.
fn choose(harness: &mut Window, track: TrackId, name: &str) {
    let at = switch(harness, track).center();
    click_at(harness, at, Modifiers::NONE);
    frames(harness, 3);
    let step = nearest_rect(harness, name, at).center();
    click_at(harness, step, Modifiers::NONE);
    frames(harness, 3);
}

#[test]
fn the_switch_of_the_wave_page_turns_the_oversampled_warps_on() {
    let (mut harness, track) = wave_page(|_| {});
    let value = |h: &Window| instrument_values(h, track)[WARP_OVERSAMPLE];
    assert_eq!(value(&harness), 0.0);
    let (place, before) = (switch(&harness, track), others(&harness, track));
    choose(&mut harness, track, "2x");
    assert_eq!(value(&harness), 1.0);
    // No control moves, and one step takes the change back.
    assert_eq!(switch(&harness, track), place);
    assert_eq!(others(&harness, track), before);
    undo(&mut harness);
    assert_eq!(value(&harness), 0.0);
}

#[test]
fn the_switch_fits_in_the_panel_in_each_theme_and_size() {
    for (scale, theme) in [
        (1.0, Theme::Dark),
        (1.0, Theme::HighContrast),
        (1.25, Theme::Light),
        (1.25, Theme::HighContrast),
    ] {
        let (mut harness, track) = wave_page(|s| {
            s.zoom = scale;
            s.theme = theme;
            // The browser takes the room of the panel in a small window.
            s.show_browser = scale == 1.0;
        });
        // A larger interface has fewer points in the same window.
        harness.set_size(super::SIZE / scale);
        frames(&mut harness, 4);
        let (area, place) = (panel(&harness), switch(&harness, track));
        assert!(
            area.y_range().contains(place.bottom()),
            "{area:?} {place:?}"
        );
        assert!(others(&harness, track).iter().all(|r| !r.intersects(place)));
        assert_eq!(overlaps(&texts_in(&harness, area)), []);
        assert!(area.contains_rect(place));
    }
    // With the browser the row is longer than the panel: the switch is at its
    // end, and the panel scrolls to it.
    let (mut harness, track) = wave_page(|_| {});
    harness.set_size(super::SIZE / 1.25);
    frames(&mut harness, 4);
    let at = panel(&harness).center();
    for _ in 0..10 {
        harness.input_mut().events.push(Event::PointerMoved(at));
        harness.input_mut().events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(-20.0, 0.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        });
        frames(&mut harness, 3);
    }
    assert!(panel(&harness).contains_rect(switch(&harness, track)));
}
