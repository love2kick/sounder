//! The record state of the tracks and the clips.

use super::*;

/// W-030 step 2: a new track (here from an agent) selects itself, its device
/// panel shows, and the computer keyboard plays it. Pinned keys stay on their
/// track. No track is armed by the selection (phase 130).
#[test]
fn a_new_track_selects_itself_and_gets_the_keys() {
    use crate::controller::{InstrumentChoice, NewTrack};
    use sounder_model::InstrumentKind;
    let mut harness = window();
    let tracks = controller(&harness).project().tracks();
    let chords = tracks.iter().find(|t| t.is_midi()).unwrap().id;
    controller_mut(&mut harness)
        .set_armed(chords, true)
        .expect("the track arms");
    let armed = controller(&harness).armed_track();
    assert_eq!(armed, Some(chords));
    let drums = Some(InstrumentChoice::Builtin(InstrumentKind::Drums));
    let first = controller_mut(&mut harness)
        .add_track(NewTrack::Midi(drums), None)
        .expect("the track comes");
    frames(&mut harness, 2);
    assert_eq!(harness.state().selection.track(), Some(first));
    assert_eq!(
        harness.state().devices.channel(),
        Some(ChannelTarget::Track(first))
    );
    assert_eq!(controller(&harness).keys_track(), Some(first));
    // The pad grid of the drum machine shows at once.
    assert!(!rects_of(&harness, "Note repeat 1/16").is_empty() || shows_text(&harness, "1 · "));

    let synth = Some(InstrumentChoice::Builtin(InstrumentKind::Synth2));
    let second = controller_mut(&mut harness)
        .add_track(NewTrack::Midi(synth), None)
        .expect("the track comes");
    // The Session view scrolls to the new track in a few frames.
    frames(&mut harness, 6);
    assert_eq!(harness.state().selection.track(), Some(second));
    assert_eq!(controller(&harness).keys_track(), Some(second));
    // A click on the header of a MIDI track gives it the keys, unless they are pinned.
    let header = |h: &Harness<'static, SounderApp>, id: TrackId| {
        let model = controller(h).project().track(id).unwrap();
        let name = format!("{} {}", model.id, model.name);
        let (view, _) = h.state().layout_rects;
        texts_in(h, view)
            .into_iter()
            .find(|(text, _)| *text == name)
            .map(|(_, rect)| rect.center())
            .expect("the header shows")
    };
    toggle_pin(&mut harness);
    // The armed track of the user plays too, and the status bar tells it.
    let keys = format!("Keys: C3 · vel 100 → {second} Synth 1 + 1 armed (pinned)");
    assert!(shows_text(&harness, &keys));
    let at = header(&harness, first);
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(harness.state().selection.track(), Some(first));
    assert_eq!(
        controller(&harness).keys_track(),
        Some(second),
        "pinned keys stay on their track"
    );
    toggle_pin(&mut harness);
    assert_eq!(
        controller(&harness).keys_track(),
        Some(first),
        "free keys go to the selected track"
    );
    let at = header(&harness, second);
    click_at(&mut harness, at, Modifiers::NONE);
    let at = header(&harness, first);
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).keys_track(), Some(first));
    assert_eq!(controller(&harness).armed_track(), armed, "no arm changes");
}

/// Click "Pin the keys to this track" in the menu of "Keys" in the status bar.
fn toggle_pin(harness: &mut Harness<'static, SounderApp>) {
    let label = labels_with(harness, "Keys: ").remove(0);
    let at = rects_of(harness, &label)[0].center();
    play(
        harness,
        ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(harness, 2);
    click_label(harness, "Pin the keys");
    frames(harness, 2);
}

/// Phase 130, R-2: the selection of a MIDI track arms nothing. Phase 149: a recording
/// into a cell of another track needs no arm and does not move the keys track.
#[test]
fn a_selection_arms_nothing_and_a_cell_records_without_the_arm() {
    let (mut harness, [first, second]) = midi_window();
    harness.state_mut().view = View::Session;
    controller_mut(&mut harness).add_scenes_until(2);
    frames(&mut harness, 2);
    let name = |h: &Harness<'static, SounderApp>, id: TrackId| {
        let (view, _) = h.state().layout_rects;
        let text = format!("{id} {}", controller(h).project().track(id).unwrap().name);
        let mut found = texts_in(h, view).into_iter();
        let found = found.find(|(t, _)| *t == text);
        found.expect("the header shows").1.center()
    };
    for track in [first, second] {
        let at = name(&harness, track);
        click_at(&mut harness, at, Modifiers::NONE);
        frames(&mut harness, 2);
        assert_eq!(controller(&harness).keys_track(), Some(track));
        assert_eq!(controller(&harness).armed_track(), None);
    }

    // The keys are on the second track, the first track records.
    let slot = harness.state().session.slot_rect((first, 0)).unwrap();
    click_at(
        &mut harness,
        slot.left_center() + Vec2::new(40.0, 0.0),
        Modifiers::NONE,
    );
    controller_mut(&mut harness).sent.clear();
    press_key(&mut harness, Key::R, Modifiers::COMMAND);
    frames(&mut harness, 2);
    let sent = controller(&harness).sent.join("\n");
    assert!(
        sent.contains(&format!("RecordLine {{ track: {first:?}, scene: 0")),
        "{sent}"
    );
    assert!(!sent.contains("SetArmed"));
    assert_eq!(controller(&harness).armed_track(), None);
    assert_eq!(controller(&harness).keys_track(), Some(second));
}

/// Phase 130, R-4 and phase 149: the slot menu starts the overdub into one clip. Only then
/// the clip shows "●", in all themes, and a click on it ends the overdub. Nothing moves.
#[test]
fn the_overdub_of_a_clip_shows_its_mark_only_while_it_runs() {
    let (mut harness, [first, second]) = midi_window();
    harness.state_mut().view = View::Session;
    let c = controller_mut(&mut harness);
    c.add_scene("one");
    c.insert_midi_clip(first, 0, Some(1)).unwrap();
    frames(&mut harness, 2);
    let mark = "● Overdub clip";
    let slot = harness.state().session.slot_rect((first, 0)).unwrap();
    let from_menu = |harness: &mut Harness<'static, SounderApp>, item: &str| {
        play(
            harness,
            ui_driver::click_events(slot.center(), PointerButton::Secondary, Modifiers::NONE, 1),
        );
        frames(harness, 2);
        // The transport bar has a "● Overdub" too: the menu item is under it.
        let named = |label: String| label.starts_with(item) && !label.ends_with("clip");
        let nodes = harness.query_all_by(|node| node.label().is_some_and(named));
        let rects = nodes.map(|node| node.rect());
        let rect = rects.max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        click_at(harness, rect.center(), Modifiers::NONE);
        frames(harness, 2);
    };
    for theme in [
        crate::settings::Theme::Dark,
        crate::settings::Theme::Light,
        crate::settings::Theme::HighContrast,
    ] {
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 2);
        let slot = harness.state().session.slot_rect((first, 0)).unwrap();
        hover(&mut harness, slot.center());
        assert!(rects_of(&harness, mark).is_empty(), "no mark on a hover");
        harness.state_mut().keyboard.enabled = false;
        from_menu(&mut harness, "● Overdub");
        assert!(harness.state().keyboard.enabled, "the keys play the notes");
        assert_eq!(controller(&harness).clip_overdub(), Some((first, 0)));
        assert_eq!(controller(&harness).armed_track(), None);
        assert_eq!(controller(&harness).keys_track(), Some(second));
        assert!(shows_text(
            &harness,
            &format!("Keys: C3 · vel 100 → {first} ")
        ));
        hover(&mut harness, Pos2::new(2.0, 2.0));
        let rect = rects_of(&harness, mark)[0];
        assert!(slot.contains_rect(rect));
        let now = harness.state().session.slot_rect((first, 0));
        assert_eq!(now, Some(slot), "no control moves");
        click_at(&mut harness, rect.center(), Modifiers::NONE);
        frames(&mut harness, 2);
        assert_eq!(controller(&harness).clip_overdub(), None);
        assert!(rects_of(&harness, mark).is_empty());
    }
    from_menu(&mut harness, "● Overdub");
    from_menu(&mut harness, "End the overdub");
    assert_eq!(controller(&harness).clip_overdub(), None);
}
