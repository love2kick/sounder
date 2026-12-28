//! Window tests of the clicks in a strip of the mixer: who gets a click where two areas meet or
//! overlap (phase 210). [`super::mixer`] has the clicks on the controls of a strip.

use super::mixer::{Window, control, name_rect, small_mixer};
use super::*;

fn right_click(harness: &mut Window, at: Pos2) {
    let events = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
    play(harness, events);
    frames(harness, 3);
}

fn close(harness: &mut Window) {
    press_key(harness, Key::Escape, Modifiers::NONE);
    frames(harness, 3);
}

fn single_click(harness: &mut Window, at: Pos2) {
    click_at(harness, at, Modifiers::NONE);
    frames(harness, 4);
}

/// Give the left and the right edge of the strip of `target` at the height of its name.
fn edges(harness: &Window, target: ChannelTarget) -> [Pos2; 2] {
    let width = harness.state().settings.saved().mixer_strip_width;
    // The name starts after the margin of 4 points and the grip of 12 points in a track.
    let grip = match target {
        ChannelTarget::Track(_) => 12.0,
        _ => 0.0,
    };
    let name = name_rect(harness, target);
    let left = name.left() - grip - 4.0;
    [left, left + width].map(|x| Pos2::new(x, name.top() - 3.0))
}

/// The grip lies in the strip and before the name: a click on each of them selects the track one
/// time, and each of them has the menu of the track. Two strips do not share a click.
#[test]
fn the_parts_of_a_strip_share_no_click() {
    let (mut harness, [kick, snare, lead, _], _) = small_mixer();
    let first = name_rect(&harness, ChannelTarget::Track(kick)).center();
    let name = name_rect(&harness, ChannelTarget::Track(snare));
    let grip = name.left_center() - egui::vec2(6.0, 0.0);
    let steps = controller(&harness).history_depth();
    for at in [grip, name.left_center() + egui::vec2(2.0, 0.0)] {
        single_click(&mut harness, first);
        single_click(&mut harness, at);
        assert_eq!(
            harness.state().selected_channel(),
            Some(ChannelTarget::Track(snare))
        );
        right_click(&mut harness, at);
        assert!(shows_text(&harness, "Delete the track"));
        close(&mut harness);
    }
    let [_, right] = edges(&harness, ChannelTarget::Track(snare));
    single_click(&mut harness, first);
    single_click(&mut harness, right - egui::vec2(1.5, 0.0));
    assert_eq!(
        harness.state().selected_channel(),
        Some(ChannelTarget::Track(snare))
    );
    let [left, _] = edges(&harness, ChannelTarget::Track(lead));
    single_click(&mut harness, left + egui::vec2(1.5, 0.0));
    assert_eq!(
        harness.state().selected_channel(),
        Some(ChannelTarget::Track(lead))
    );
    // The gap between the strips selects nothing.
    single_click(&mut harness, first);
    single_click(&mut harness, right + egui::vec2(3.0, 0.0));
    assert_eq!(
        harness.state().selected_channel(),
        Some(ChannelTarget::Track(kick))
    );
    assert_eq!(controller(&harness).history_depth(), steps);
}

/// The background lies under the strips: a right-click between the strips and on the free place
/// adds a track, a right-click on a strip gives the menu of its channel only. "+ Track" is over the
/// background and opens its menu with the primary button.
#[test]
fn the_background_gets_the_clicks_next_to_the_strips() {
    let (mut harness, [_, snare, lead, _], [reverb, _]) = small_mixer();
    let [_, right] = edges(&harness, ChannelTarget::Track(snare));
    let free = name_rect(&harness, ChannelTarget::Return(reverb)).left() - 60.0;
    let add = |h: &Window| shows_text(h, "Add return track");
    let track = |h: &Window| shows_text(h, "Delete the track");
    for at in [right + egui::vec2(3.0, 60.0), Pos2::new(free, 400.0)] {
        right_click(&mut harness, at);
        assert!(add(&harness) && !track(&harness), "{at:?}");
        close(&mut harness);
    }
    let strip = control(&harness, ChannelTarget::Track(lead), "Pan");
    right_click(&mut harness, strip.left_top() - egui::vec2(0.0, 3.0));
    assert!(track(&harness) && !add(&harness));
    close(&mut harness);
    let button = nearest_rect(&harness, "+ Track", right).center();
    single_click(&mut harness, button);
    assert!(add(&harness));
    close(&mut harness);
    assert!(!add(&harness));
}

/// An open menu is over the strips: a click on its item does not select the strip under it.
#[test]
fn an_open_menu_takes_the_click_from_the_strip_under_it() {
    let (mut harness, [kick, snare, lead, _], _) = small_mixer();
    let first = name_rect(&harness, ChannelTarget::Track(kick)).center();
    single_click(&mut harness, first);
    let name = name_rect(&harness, ChannelTarget::Track(snare));
    right_click(&mut harness, name.right_center() - egui::vec2(2.0, 0.0));
    let tracks = controller(&harness).project().tracks().len();
    let texts = texts_in(&harness, harness.ctx.content_rect());
    let item = texts.iter().find(|(text, _)| text == "Add audio track");
    let item = item.expect("the menu").1;
    let next = name_rect(&harness, ChannelTarget::Track(lead)).x_range();
    let x = next.expand(10.0).clamp(item.center().x);
    assert!(
        item.x_range().contains(x),
        "the item is over the next strip"
    );
    click_at(&mut harness, Pos2::new(x, item.center().y), Modifiers::NONE);
    frames(&mut harness, 4);
    let project = controller(&harness).project();
    assert_eq!(project.tracks().len(), tracks + 1);
    assert_ne!(
        harness.state().selected_channel(),
        Some(ChannelTarget::Track(lead))
    );
}

/// The switch of an effect lies next to its name: the switch changes the effect and does not open
/// it, the name opens it and does not change it.
#[test]
fn the_switch_and_the_name_of_an_effect_share_no_click() {
    let (mut harness, [kick, snare, ..], _) = small_mixer();
    let target = ChannelTarget::Track(snare);
    let first = name_rect(&harness, ChannelTarget::Track(kick)).center();
    single_click(&mut harness, first);
    let bypass = |h: &Window| controller(h).project().track(snare).unwrap().devices[1].bypass;
    let switch = control(&harness, target, "Saturator on or off");
    single_click(&mut harness, switch.right_center() - egui::vec2(1.0, 0.0));
    assert!(bypass(&harness));
    assert_eq!(
        harness.state().selected_channel(),
        Some(ChannelTarget::Track(kick))
    );
    single_click(&mut harness, switch.right_center() + egui::vec2(3.0, 0.0));
    assert!(bypass(&harness), "the name does not change the effect");
    assert_eq!(harness.state().devices.channel(), Some(target));
}
