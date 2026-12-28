//! The clips of the Arrangement view: selection, copies, drags and stretch.

use super::*;

/// W-016 step 4 and D16: Ctrl+click two clips, Ctrl+D copies both, one Ctrl+Z removes both.
#[test]
fn ctrl_click_selects_two_clips_and_ctrl_d_duplicates_both() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let (a, b) = (ClipId(11), ClipId(15));
    let (rect_a, rect_b) = (timeline_clip(&harness, a), timeline_clip(&harness, b));
    let before = timeline_clip_count(&harness);
    click_at(&mut harness, rect_a.center(), Modifiers::NONE);
    click_at(&mut harness, rect_b.center(), Modifiers::COMMAND);
    assert_eq!(harness.state().arrangement.selected_clips(), [a, b]);
    press_key(&mut harness, Key::D, Modifiers::COMMAND);
    assert_eq!(timeline_clip_count(&harness), before + 2);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(timeline_clip_count(&harness), before);
}

/// D16: the "Duplicate" button of the Arrangement view copies all selected clips.
#[test]
fn duplicate_button_duplicates_all_selected_clips() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let (rect_a, rect_b) = (
        timeline_clip(&harness, ClipId(11)),
        timeline_clip(&harness, ClipId(15)),
    );
    let before = timeline_clip_count(&harness);
    click_at(&mut harness, rect_a.center(), Modifiers::NONE);
    click_at(&mut harness, rect_b.center(), Modifiers::COMMAND);
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert!(
        texts_in(&harness, all)
            .iter()
            .any(|(text, _)| text.ends_with("+ 1 more ▾"))
    );
    // The clip menu of the toolbar has the buttons (phase 76: one toolbar row).
    click_label(&mut harness, "c11 ");
    let button = rects_of(&harness, "Duplicate")[0];
    click_at(&mut harness, button.center(), Modifiers::NONE);
    assert_eq!(timeline_clip_count(&harness), before + 2);
    click_label(&mut harness, "c11 ");
    let button = rects_of(&harness, "Delete")[0];
    click_at(&mut harness, button.center(), Modifiers::NONE);
    assert_eq!(timeline_clip_count(&harness), before);
}

/// W-016 step 6 and D2: Ctrl+C and Ctrl+V put a copy after the clicked clip and select it.
#[test]
fn copy_and_paste_puts_the_copy_after_the_clicked_clip() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let id = ClipId(11);
    let rect = timeline_clip(&harness, id);
    let (track, end) = {
        let controller = controller(&harness);
        let (track, clip) = controller
            .project()
            .clip(id)
            .expect("the demo has the clip");
        (track, clip.end(controller.settings().tempo))
    };
    let before = timeline_clip_count(&harness);
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    press_key(&mut harness, Key::C, Modifiers::COMMAND);
    press_key(&mut harness, Key::V, Modifiers::COMMAND);
    assert_eq!(timeline_clip_count(&harness), before + 1);
    let selected = harness.state().arrangement.selected_clips();
    let copy = selected
        .first()
        .and_then(|id| controller(&harness).project().clip(*id))
        .expect("the copy is selected");
    assert_eq!(copy.0, track);
    assert!(
        (copy.1.start() - end).abs() < 1.0,
        "the copy starts at the end of the clip"
    );
    let copy = copy.1.id;
    assert_eq!(harness.state().arrangement.selected_clips(), [copy]);
}

/// Phase 71: Alt+Right moves the selected clip by one grid step, Alt+Shift+Left
/// by one bar, and Ctrl+Z takes both nudges back in one step.
#[test]
fn alt_arrow_keys_nudge_the_selected_clip() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let id = ClipId(11);
    let start = |h: &Harness<'static, SounderApp>| {
        controller(h)
            .project()
            .clip(id)
            .expect("the clip exists")
            .1
            .start()
    };
    let before = start(&harness);
    let rect = timeline_clip(&harness, id);
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    press_key(&mut harness, Key::ArrowRight, Modifiers::ALT);
    assert_eq!(
        start(&harness),
        before + 960.0,
        "one quarter note (the snap)"
    );
    press_key(
        &mut harness,
        Key::ArrowRight,
        Modifiers::ALT | Modifiers::SHIFT,
    );
    assert_eq!(start(&harness), before + 960.0 + 3_840.0, "one bar");
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(start(&harness), before);
}

/// Give the audio clip `id` of the window project.
fn audio_clip(
    harness: &Harness<'static, SounderApp>,
    id: ClipId,
) -> sounder_model::AudioTimelineClip {
    match &controller(harness)
        .project()
        .clip(id)
        .expect("the clip exists")
        .1
        .content
    {
        sounder_model::TimelineContent::Audio(audio) => audio.clone(),
        sounder_model::TimelineContent::Midi(_) => panic!("clip {id} is not an audio clip"),
    }
}

/// W-026: Ctrl+Shift+W shows the labelled panel of the selected audio clip
/// in the Clip tab, with no text over text.
#[test]
fn ctrl_shift_w_shows_the_labelled_panel_of_an_audio_clip() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let id = ClipId(11);
    assert!(
        audio_clip(&harness, id).warp.is_some(),
        "the demo loop has warp"
    );
    let rect = timeline_clip(&harness, id);
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    // The toolbar tells the warp of the clip without a hover.
    assert!(
        shows_text(&harness, "W 120.0"),
        "the toolbar shows the warp"
    );
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 2);
    press_key(&mut harness, Key::W, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 2);
    for label in ["Warp", "Original", "Mode", "Gain", "Transpose"] {
        assert!(shows_text(&harness, label), "the panel shows {label}");
    }
    assert!(!rects_of(&harness, "Follow the tempo").is_empty());
    assert!(
        !rects_of(&harness, "Snap").is_empty(),
        "the warp view has Snap"
    );
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert_eq!(overlaps(&texts_in(&harness, all)), []);
    // The checkbox of the panel turns warp off.
    click_label(&mut harness, "Follow the tempo");
    assert_eq!(audio_clip(&harness, id).warp, None);
}

/// W-026: W turns warp of the selected audio clip off and on when the
/// computer keyboard piano is off. With the piano on, W is a note.
#[test]
fn w_turns_warp_of_the_selected_clip_off_and_on() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let id = ClipId(11);
    let rect = timeline_clip(&harness, id);
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    press_key(&mut harness, Key::W, Modifiers::NONE);
    assert!(audio_clip(&harness, id).warp.is_some(), "the piano plays W");
    press_key(&mut harness, Key::K, Modifiers::COMMAND | Modifiers::SHIFT);
    press_key(&mut harness, Key::W, Modifiers::NONE);
    assert_eq!(audio_clip(&harness, id).warp, None);
    press_key(&mut harness, Key::W, Modifiers::NONE);
    assert!(audio_clip(&harness, id).warp.is_some());
}

/// W-026: the menu of an audio clip has the warp items and Quantize audio,
/// and the hover text tells the warp.
#[test]
fn the_menu_and_the_hover_of_an_audio_clip_tell_the_warp() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let id = ClipId(11);
    let center = timeline_clip(&harness, id).center();
    harness.input_mut().events.push(Event::PointerMoved(center));
    frames(&mut harness, 3);
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert!(
        texts_in(&harness, all)
            .iter()
            .any(|(text, _)| text.contains("Warp 120.0 BPM, ")),
        "the hover text tells the warp"
    );
    play(
        &mut harness,
        ui_driver::click_events(center, PointerButton::Secondary, Modifiers::NONE, 1),
    );
    for label in ["Warp off", "Open in the Clip tab", "Quantize audio"] {
        assert!(
            !labels_with(&harness, label).is_empty(),
            "the menu has {label}"
        );
    }
    click_label(&mut harness, "Warp off");
    assert_eq!(audio_clip(&harness, id).warp, None);
}

/// D73: a drag of a warp marker moves it to the place of the release.
#[test]
fn a_drag_of_a_warp_marker_moves_it() {
    use crate::browser::BrowserItem;
    use crate::controller::Place;
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    // The audio of the opened demo waits for an output: import a new loop instead.
    let track = TrackId(2);
    let file = crate::demo::find_dir()
        .unwrap()
        .join("audio/drums_main_120.wav");
    let tick = 3_840.0 * 40.0;
    harness
        .state_mut()
        .controller
        .as_mut()
        .unwrap()
        .use_item(&BrowserItem::Sample(file), Place::Timeline(track, tick))
        .unwrap();
    let find = |h: &Harness<'static, SounderApp>| {
        controller(h)
            .project()
            .track(track)
            .unwrap()
            .clips
            .iter()
            .find(|c| c.start() == tick)
            .map(|c| c.id)
    };
    let mut id = None;
    wait_for(&mut harness, "the audio of the new clip", |h| {
        id = find(h);
        id.is_some_and(|id| {
            let c = h.state_mut().controller.as_mut().unwrap();
            c.add_warp_marker(id, 48_000).is_ok()
        })
    });
    let id = id.unwrap();
    harness.state_mut().editor.open(ClipRef::Timeline(id));
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 3);
    // Snap off: the marker lands at the pointer.
    click_label(&mut harness, "Snap");
    let before = audio_clip(&harness, id).markers[0].tick;
    let handle = harness
        .ctx
        .data(|d| d.get_temp::<Vec<Rect>>(egui::Id::unique("warp-marker-handles")))
        .and_then(|rects| rects.first().copied())
        .expect("the warp view shows the marker");
    drag(
        &mut harness,
        handle.center(),
        handle.center() + Vec2::new(100.0, 0.0),
    );
    let after = audio_clip(&harness, id).markers[0].tick;
    assert!(
        after > before + 1.0,
        "the marker stayed at {before}, now {after}"
    );
}

/// Phase 121 (U-5): Ctrl+Shift+L sets the loop to the time selection on the
/// grid and turns it on. In the Session view it takes the length of the
/// selected slot clip.
#[test]
fn ctrl_shift_l_loops_the_time_selection_and_the_slot_clip() {
    let (mut harness, tracks) = midi_window();
    controller_mut(&mut harness).set_loop_enabled(false);
    let bar = 3840.0;
    // Bars 3 and 4: from the start of bar 3 to the start of bar 5.
    let row = harness
        .state()
        .arrangement
        .timeline_rect(tracks[0], 2.0 * bar, 4.0 * bar)
        .expect("the row shows");
    drag(&mut harness, row.left_center(), row.right_center());
    press_key(&mut harness, Key::L, Modifiers::COMMAND | Modifiers::SHIFT);
    let settings = controller(&harness).settings();
    assert_eq!(settings.loop_range.start(), 2.0 * bar);
    assert_eq!(
        settings.loop_range.end() - settings.loop_range.start(),
        2.0 * bar
    );
    assert!(settings.loop_enabled);
    // Ctrl+L still turns the loop off.
    press_key(&mut harness, Key::L, Modifiers::COMMAND);
    assert!(!controller(&harness).settings().loop_enabled);

    // A slot clip of two bars in the Session view.
    {
        let controller = controller_mut(&mut harness);
        controller.add_scenes_until(1);
        controller.insert_midi_clip(tracks[1], 0, Some(1)).unwrap();
        controller
            .set_midi_clip_length(crate::controller::ClipRef::Slot(tracks[1], 0), 2.0 * bar)
            .unwrap();
    }
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(harness.state().session.selection().0, Some((tracks[1], 0)));
    press_key(&mut harness, Key::L, Modifiers::COMMAND | Modifiers::SHIFT);
    let settings = controller(&harness).settings();
    assert_eq!(settings.loop_range.start(), 2.0 * bar);
    assert_eq!(settings.loop_range.end(), 4.0 * bar);
    assert!(settings.loop_enabled);
}

/// Tell if the ghost of a clip drag shows the copy mark.
fn shows_copy_mark(harness: &Harness<'static, SounderApp>) -> bool {
    let timeline = harness.state().arrangement.view.timeline;
    texts_in(harness, timeline)
        .iter()
        .any(|(text, _)| text == "+")
}

/// A2: Ctrl+drag copies all selected clips in one undo step, also to another
/// track. Ctrl+click adds to the selection as before.
#[test]
fn ctrl_drag_copies_the_selected_clips_in_one_undo_step() {
    for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
        let (mut harness, [a, b]) = midi_window();
        settings::apply_theme(&harness.ctx, theme);
        controller_mut(&mut harness)
            .insert_timeline_midi_clip(a, 4.0 * BAR, BAR)
            .unwrap();
        frames(&mut harness, 2);
        let clips: Vec<_> = {
            let track = controller(&harness).project().track(a).unwrap();
            track.clips.iter().map(|c| c.id).collect()
        };
        let first = timeline_clip(&harness, clips[0]);
        let second = timeline_clip(&harness, clips[1]);
        click_at(&mut harness, first.center(), Modifiers::NONE);
        click_at(&mut harness, second.center(), Modifiers::COMMAND);
        assert_eq!(harness.state().arrangement.selected_clips().len(), 2);

        // One bar later and one track down.
        let down = harness.state().arrangement.row_rect(b).unwrap().center().y;
        let to = Pos2::new(first.center().x + first.width(), down);
        play(
            &mut harness,
            ui_driver::drag_events(first.center(), to, Modifiers::COMMAND),
        );
        assert_eq!(clip_starts(&harness, a), [0.0, 4.0 * BAR]);
        assert_eq!(clip_starts(&harness, b), [0.0, BAR, 5.0 * BAR]);
        // The copies are the selection, and the song starts with them.
        let selected = harness.state().arrangement.selected_clips();
        assert_eq!(selected.len(), 2);
        assert!(selected.iter().all(|id| !clips.contains(id)));
        assert_eq!(harness.state().arrangement.start_marker(), BAR);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        assert_eq!(clip_starts(&harness, b), [0.0]);
    }
}

/// A2: Ctrl during a clip drag changes between move and copy, and the ghost
/// shows "+" while the drop copies.
#[test]
fn ctrl_during_a_clip_drag_changes_between_move_and_copy() {
    for copy in [true, false] {
        let (mut harness, [a, _]) = midi_window();
        let clip = controller(&harness).project().track(a).unwrap().clips[0].id;
        let rect = timeline_clip(&harness, clip);
        let to = rect.center() + Vec2::new(rect.width(), 0.0);
        let (at_press, at_drop) = if copy {
            (Modifiers::NONE, Modifiers::COMMAND)
        } else {
            (Modifiers::COMMAND, Modifiers::NONE)
        };
        let mut events = ui_driver::drag_events(rect.center(), to, at_press);
        let release = events.split_off(events.len() - 2);
        for list in events {
            harness.input_mut().events.extend(list);
            frames(&mut harness, 1);
        }
        assert_eq!(shows_copy_mark(&harness), !copy);
        let change = vec![Event::ModifiersChanged(at_drop)];
        play(&mut harness, VecDeque::from([change]));
        assert_eq!(shows_copy_mark(&harness), copy);
        drop(release);
        let button = Event::PointerButton {
            pos: to,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: at_drop,
        };
        play(&mut harness, VecDeque::from([vec![button]]));
        let starts = clip_starts(&harness, a);
        if copy {
            assert_eq!(starts, [0.0, BAR]);
        } else {
            assert_eq!(starts, [BAR]);
        }
    }
}

/// B3: Alt+drag of the right edge stretches a clip with its notes and holds
/// at × 0.5. The same drag without Alt trims it as before.
#[test]
fn alt_drag_of_the_right_edge_stretches_a_clip() {
    for zoom in [1.0, 1.25] {
        for alt in [true, false] {
            let (mut harness, [a, _]) = midi_window();
            scale_interface(&mut harness, zoom);
            frames(&mut harness, 3);
            let id = controller(&harness).project().track(a).unwrap().clips[0].id;
            let rect = timeline_clip(&harness, id);
            let from = Pos2::new(rect.right() - 2.0, rect.center().y);
            // Some points away from the middle: the factor holds the edge.
            let to = from - Vec2::new(rect.width() / 2.0 - 5.0, 0.0);
            let modifiers = if alt { Modifiers::ALT } else { Modifiers::NONE };
            let mut events = ui_driver::drag_events(from, to, modifiers);
            let release = events.split_off(events.len() - 2);
            for list in events {
                harness.input_mut().events.extend(list);
                frames(&mut harness, 1);
            }
            assert_eq!(shows_text(&harness, "× 0.5"), alt);
            play(&mut harness, release);
            let note = |harness: &Harness<'static, SounderApp>| {
                let (_, clip) = controller(harness).project().clip(id).unwrap();
                let sounder_model::TimelineContent::Midi(midi) = &clip.content else {
                    panic!("a MIDI clip");
                };
                (midi.length, midi.clip.notes()[0].length)
            };
            let (length, note_length) = note(&harness);
            if alt {
                assert_eq!((length, note_length), (BAR / 2.0, 960.0));
            } else {
                assert!(length < BAR && note_length == 1_920.0);
            }
            press_key(&mut harness, Key::Z, Modifiers::COMMAND);
            assert_eq!(note(&harness), (BAR, 1_920.0));
        }
    }
}

/// Delete with a section, a time range or lane points acts on them. The
/// selected track stays (it went away with them before).
#[test]
fn delete_of_a_selection_in_the_arrangement_keeps_the_selected_track() {
    use sounder_model::{AutomationOwner, AutomationTarget};

    let (mut harness, [a, b]) = midi_window();
    let volume = AutomationTarget::Volume;
    let c = controller_mut(&mut harness);
    c.add_automation_lane(AutomationOwner::Track(a), volume)
        .unwrap();
    c.add_locator(0.0, "Verse");
    c.add_locator(4.0 * BAR, "End");
    frames(&mut harness, 2);
    let tracks = |harness: &Harness<'static, SounderApp>| -> Vec<sounder_model::TrackId> {
        let tracks = controller(harness).project().tracks();
        tracks.iter().map(|t| t.id).collect()
    };
    let scale = controller(&harness).target_info(a, volume).unwrap().scale;
    let lane = |harness: &Harness<'static, SounderApp>, tick: f64| {
        let arrangement = &harness.state().arrangement;
        arrangement.lane_point(a, 0, (tick, 0.3), scale).unwrap()
    };

    // A lane range with a point, and then the range that is left.
    harness.state_mut().select_track(a);
    let (from, to) = (lane(&harness, 200.0), lane(&harness, BAR));
    play(
        &mut harness,
        ui_driver::drag_events(from, to, Modifiers::SHIFT),
    );
    assert!(harness.state().arrangement.takes_delete());
    for _ in 0..2 {
        press_key(&mut harness, Key::Delete, Modifiers::NONE);
        assert_eq!(tracks(&harness), [a, b]);
    }
    let lanes = &controller(&harness).project().track(a).unwrap().automation;
    assert!(lanes[0].envelope.points().is_empty());

    // A time range on a track.
    let row = harness.state().arrangement.row_rect(b).unwrap();
    let from = Pos2::new(row.left() + row.width() * 0.9, row.center().y);
    let clip = controller(&harness).project().track(b).unwrap().clips[0].id;
    let to = timeline_clip(&harness, clip).center();
    drag(&mut harness, from, to);
    harness.state_mut().selection.put_track(Some(b));
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(tracks(&harness), [a, b]);

    let section = controller(&harness).sections()[0].clone();
    let at = harness.state().arrangement.section_rect(&section).center();
    harness.state_mut().selection.put_track(Some(b));
    click_at(&mut harness, at, Modifiers::NONE);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(controller(&harness).sections().len(), 1);
    assert_eq!(tracks(&harness), [a, b]);
}
