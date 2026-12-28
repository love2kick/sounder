//! Window tests of the input of the Arrangement view: the take lanes, the scrub of the
//! ruler, the Groove menu, and who gets a click where two places overlap (phase 209).

use super::edge_scroll::{depth, hold, release, timeline};
use super::mixer::Window;
use super::*;
use crate::gui::actions::{Action, TransportAction};
use crate::gui::arrangement::ArrangementUi;
use crate::gui::theme::Palette;
use sounder_model::AutomationOwner;

/// The place of `tick` on the ruler: `down` points under its top.
fn ruler_point(harness: &Window, tick: f64, down: f32) -> Pos2 {
    let section = sounder_model::Section {
        name: String::new(),
        start: tick,
        end: tick + BAR,
    };
    // The section bar is above the ruler.
    let bar = harness.state().arrangement.section_rect(&section);
    bar.left_bottom() + Vec2::new(0.0, down)
}

/// The starts and the ends of the clips of `track`.
fn spans(harness: &Window, track: TrackId) -> Vec<(f64, f64)> {
    let live = controller(harness);
    let tempo = live.settings().tempo;
    let clips = live.project().track(track).unwrap().clips.iter();
    clips.map(|c| (c.start(), c.end(tempo))).collect()
}

/// A drag over the second take lane, also to the left, copies that range on the grid. The
/// marked range shows while the drag runs. A click copies the full take clip.
#[test]
fn a_drag_over_a_take_lane_copies_its_range() {
    let (mut harness, [track, _]) = midi_window();
    let live = controller_mut(&mut harness);
    let clip = live.project().track(track).unwrap().clips[0].id;
    live.add_take_for_tests(track);
    live.trim_clip_end(clip, 2.0 * BAR).unwrap();
    live.add_take_for_tests(track);
    live.delete_clip(clip).unwrap();
    frames(&mut harness, 3);
    let undo = depth(&harness);
    let row = harness.state().arrangement.row_rect(track).unwrap();
    // The take lanes are under the clip row, 22 points each.
    let place = |harness: &Window, lane: usize, tick: f64| {
        let x = row_point(harness, track, tick).x;
        Pos2::new(x, row.bottom() + 11.0 + 22.0 * lane as f32)
    };

    // A drag to the left: the ends are sorted and go to the grid.
    let from = place(&harness, 1, 1.52 * BAR);
    let to = place(&harness, 1, 0.48 * BAR);
    hold(&mut harness, from, to, Modifiers::NONE, 2);
    assert!(spans(&harness, track).is_empty(), "the drop makes the clip");
    let ink = Palette::of_ctx(&harness.ctx).ink(40);
    let (left, right) = (
        place(&harness, 1, 0.5 * BAR).x,
        place(&harness, 1, 1.5 * BAR).x,
    );
    let marked = harness.output().shapes.iter().any(|clipped| {
        matches!(&clipped.shape, egui::epaint::Shape::Rect(shape)
            if shape.fill == ink
                && (shape.rect.left() - left).abs() < 0.5
                && (shape.rect.right() - right).abs() < 0.5
                && shape.rect.contains(Pos2::new(left + 4.0, to.y)))
    });
    assert!(marked, "the drag marks its range");
    release(&mut harness, to);
    assert_eq!(spans(&harness, track), [(0.5 * BAR, 1.5 * BAR)]);
    assert_eq!(depth(&harness), undo + 1);

    // A click on the clip of the first take takes all of it, a click next to it nothing.
    let beside = place(&harness, 0, 1.7 * BAR);
    click_at(&mut harness, beside, Modifiers::NONE);
    assert_eq!(depth(&harness), undo + 1);
    let inside = place(&harness, 0, 0.7 * BAR);
    click_at(&mut harness, inside, Modifiers::NONE);
    assert_eq!(spans(&harness, track), [(0.0, BAR), (BAR, 1.5 * BAR)]);
    assert_eq!(depth(&harness), undo + 2);

    // The menu copies the full take and removes the lane.
    let second = place(&harness, 1, 0.7 * BAR);
    right_click(&mut harness, second);
    click_exact(&mut harness, "Use the full take");
    assert_eq!(spans(&harness, track), [(0.0, 2.0 * BAR)]);
    right_click(&mut harness, second);
    click_exact(&mut harness, "Remove take");
    let takes = &controller(&harness).project().track(track).unwrap().takes;
    assert_eq!(takes.len(), 1);
}

/// The Arrangement view alone: its actions stay in the list.
type ViewOnly = (Controller, ArrangementUi, Vec<Action>);

/// Run one frame for each list of events. Give the transport actions of these frames.
fn play_view(
    harness: &mut Harness<'static, ViewOnly>,
    events: VecDeque<Vec<Event>>,
) -> Vec<TransportAction> {
    for list in events {
        harness.input_mut().events.extend(list);
        harness.step();
    }
    let actions = std::mem::take(&mut harness.state_mut().2);
    let transport = actions.into_iter().filter_map(|action| match action {
        Action::Transport(action) => Some(action),
        _ => None,
    });
    transport.collect()
}

/// Shift and a drag on the ruler scrub: one scrub for each move, not on the grid, and one
/// end. Without Shift the same drag sets the loop in full bars. The press decides.
#[test]
fn shift_and_a_drag_on_the_ruler_scrub() {
    let mut live = offline_controller();
    live.stop_autosave();
    let mut harness = Harness::builder()
        .with_size(SIZE)
        .allow_missing_glyphs()
        .build_ui_state(
            |ui, (controller, view, actions): &mut ViewOnly| {
                let levels = std::collections::HashMap::new();
                crate::gui::arrangement::show(ui, controller, view, &levels, false, actions);
            },
            (live, ArrangementUi::default(), Vec::new()),
        );
    harness.step();
    let area = harness.state().1.view.timeline;
    // One bar has 96 points. The ruler is over the timeline.
    let at = |bar: f32| Pos2::new(area.left() + bar * 96.0, area.top() - 8.0);
    let tick = |x: f32| f64::from(x - area.left()) * 40.0;
    let (from, to) = (at(1.1), at(2.3));

    let scrub = play_view(
        &mut harness,
        ui_driver::drag_events(from, to, Modifiers::SHIFT),
    );
    let (end, moves) = scrub.split_last().unwrap();
    assert_eq!(*end, TransportAction::ScrubEnd);
    let places: Vec<f64> = moves
        .iter()
        .map(|action| match action {
            TransportAction::Scrub(tick) => *tick,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        places.first(),
        Some(&tick(from.x)),
        "the place of the press"
    );
    assert_eq!(places.last(), Some(&tick(to.x)));
    assert!(places.is_sorted() && places.len() > 3, "{places:?}");

    let bars = [
        TransportAction::LoopRange {
            start_bar: 2,
            bars: 2,
        },
        TransportAction::LoopEnabled(true),
    ];
    let mut events = ui_driver::drag_events(from, to, Modifiers::NONE);
    assert_eq!(play_view(&mut harness, events.clone()), bars);
    events.insert(4, vec![Event::ModifiersChanged(Modifiers::SHIFT)]);
    assert_eq!(play_view(&mut harness, events), bars);
}

/// The Groove menu adds a factory groove, writes it into the selected MIDI clip with the
/// amounts of the sliders, extracts a groove and removes one.
#[test]
fn the_groove_menu_fills_the_pool_and_commits_to_the_clip() {
    let (mut harness, [track, _]) = midi_window();
    let id = controller(&harness).project().track(track).unwrap().clips[0].id;
    let clip = ClipRef::Timeline(id);
    let sixteenth = 240.0;
    controller_mut(&mut harness)
        .set_notes(
            clip,
            (0..4)
                .map(|n| sounder_model::Note::new(f64::from(n) * sixteenth, sixteenth, 60, 100))
                .collect(),
            "Notes",
        )
        .unwrap();
    frames(&mut harness, 2);
    let names = |h: &Window| -> Vec<String> {
        let grooves = controller(h).project().song().grooves.iter();
        grooves.map(|g| g.name.clone()).collect()
    };
    let starts = |h: &Window| -> Vec<f64> {
        let project = controller(h).project();
        let content = &project.clip(id).unwrap().1.content;
        let sounder_model::TimelineContent::Midi(midi) = content else {
            panic!("a MIDI clip");
        };
        midi.clip.notes().iter().map(|n| n.start).collect()
    };
    let straight = starts(&harness);

    click_exact(&mut harness, "Groove");
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "Empty. Add a factory groove"));
    click_exact(&mut harness, "Add a factory groove");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Swing 16 66%");
    frames(&mut harness, 2);
    assert_eq!(names(&harness), ["Swing 16 66%"]);

    // Without a selected clip the button does nothing.
    click_exact(&mut harness, "Groove");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Commit");
    assert_eq!(starts(&harness), straight);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);

    let body = timeline_clip(&harness, id).center();
    click_at(&mut harness, body, Modifiers::NONE);
    click_exact(&mut harness, "Groove");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Commit");
    frames(&mut harness, 2);
    let swung = starts(&harness);
    assert_eq!((swung[0], swung[2]), (straight[0], straight[2]));
    assert!(
        swung[1] > straight[1] && swung[3] > straight[3],
        "{swung:?}"
    );

    click_exact(&mut harness, "Groove");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Extract from the selected clip");
    frames(&mut harness, 2);
    assert_eq!(names(&harness).len(), 2);
    click_exact(&mut harness, "Groove");
    frames(&mut harness, 2);
    let first = rects_of(&harness, "Swing 16 66%")[0].center();
    let remove = nearest_rect(&harness, "✕", first).center();
    click_at(&mut harness, remove, Modifiers::NONE);
    assert_eq!(names(&harness).len(), 1);
}

/// Two clips that touch: the left side of the border trims the end of the first clip, the
/// right side the start of the second one, and next to the edges a drag moves a clip.
#[test]
fn the_side_of_the_border_of_two_clips_decides() {
    let (mut harness, [track, _]) = midi_window();
    let live = controller_mut(&mut harness);
    live.insert_timeline_midi_clip(track, BAR, BAR).unwrap();
    frames(&mut harness, 3);
    let whole = [(0.0, BAR), (BAR, 2.0 * BAR)];
    assert_eq!(spans(&harness, track), whole);
    let border = row_point(&harness, track, BAR);
    let quarter = row_point(&harness, track, BAR + 960.0).x - border.x;
    let step = Vec2::new(quarter, 0.0);

    let cases = [
        // (the place, the way, the clips after the drop)
        (-3.0, -step, [(0.0, BAR - 960.0), (BAR, 2.0 * BAR)]),
        (3.0, step, [(0.0, BAR), (BAR + 960.0, 2.0 * BAR)]),
        (9.0, step, [(0.0, BAR), (BAR + 960.0, 2.0 * BAR + 960.0)]),
    ];
    for (offset, way, after) in cases {
        let from = border + Vec2::new(offset, 0.0);
        drag(&mut harness, from, from + way);
        assert_eq!(spans(&harness, track), after, "{offset}");
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        assert_eq!(spans(&harness, track), whole);
    }
}

/// The later of two overlapping places gets the click: a clip before its row, a locator
/// before the ruler, a tempo point before its lane, and the lower edge of a header and the
/// drag handle before the header.
#[test]
fn the_upper_place_gets_the_click() {
    let (mut harness, [first, second]) = midi_window();
    let live = controller_mut(&mut harness);
    live.add_locator(2.0 * BAR, "Drop");
    let tempo = live.settings().tempo;
    live.add_tempo_point(3.0 * BAR, tempo, false).unwrap();
    frames(&mut harness, 3);
    let count = timeline_clip_count(&harness);
    let id = controller(&harness).project().track(first).unwrap().clips[0].id;
    let place = |h: &Window| h.state().arrangement.time_selection();
    // One bar has 96 points.
    harness
        .state_mut()
        .arrangement
        .set_view_place((24.0, 0.0, 0.0));
    frames(&mut harness, 2);

    // The clip: a drag moves it and selects no time. On the row next to it the drag
    // selects a time range.
    let on_clip = timeline_clip(&harness, id).center();
    let on_row = row_point(&harness, first, 1.5 * BAR);
    let bar = row_point(&harness, first, BAR).x - row_point(&harness, first, 0.0).x;
    drag(&mut harness, on_clip, on_clip + Vec2::new(bar, 0.0));
    assert_eq!(clip_starts(&harness, first), [BAR]);
    assert_eq!(place(&harness), None);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    drag(&mut harness, on_row, on_row + Vec2::new(bar, 0.0));
    assert_eq!(place(&harness), Some((vec![first], 1.5 * BAR, 2.5 * BAR)));

    // The flag of the locator: a click goes to it, a click on the ruler to the grid.
    let position = |h: &Window| controller(h).settings().position;
    let flag = ruler_point(&harness, 2.0 * BAR, 7.0) + Vec2::new(26.0, 0.0);
    click_at(&mut harness, flag, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(position(&harness), 2.0 * BAR);
    let under = Pos2::new(flag.x, flag.y + 12.0);
    click_at(&mut harness, under, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(position(&harness), 2.25 * BAR);
    let locators = |h: &Window| controller(h).project().song().locators.len();
    assert_eq!(locators(&harness), 1);

    // The tempo point: a double-click removes it, next to it a double-click adds one.
    let points = |h: &Window| controller(h).project().song().tempo.len();
    let y = timeline(&harness).top() - 27.0;
    let point = Pos2::new(row_point(&harness, first, 3.0 * BAR).x, y);
    let twice = |harness: &mut Window, at: Pos2| {
        // One frame takes 0.25 s: both clicks come in one frame.
        let clicks = ui_driver::click_events(at, PointerButton::Primary, Modifiers::NONE, 2);
        let clicks = clicks.into_iter().flatten().collect();
        play(harness, VecDeque::from([clicks]));
        frames(harness, 2);
    };
    let beside = point + Vec2::new(bar, 0.0);
    twice(&mut harness, beside);
    assert_eq!(points(&harness), 2);
    twice(&mut harness, point);
    assert_eq!(points(&harness), 1);
    assert_eq!(
        controller(&harness).project().song().tempo[0].tick,
        4.0 * BAR
    );

    // The header: its lower edge changes the height and selects no track.
    let header = harness.state().arrangement.row_rect(second).unwrap();
    let body = header.left_top() + Vec2::new(60.0, 40.0);
    click_at(
        &mut harness,
        header.left_top() + Vec2::new(4.0, 40.0),
        Modifiers::NONE,
    );
    assert_eq!(harness.state().selection.track(), Some(second));
    let above = harness.state().arrangement.row_rect(first).unwrap();
    let edge = Pos2::new(body.x, above.bottom() - 2.0);
    drag(&mut harness, edge, edge + Vec2::new(0.0, 20.0));
    frames(&mut harness, 1);
    assert_eq!(harness.state().selection.track(), Some(second));
    let height = |h: &Window| h.state().arrangement.row_rect(first).unwrap().height();
    assert_eq!(height(&harness), above.height() + 20.0);

    // A lane under the clips: a click on it selects no clip and makes no clip.
    let lane = super::edge_scroll::volume_lane(&mut harness, first);
    assert_eq!(lane, AutomationOwner::Track(first));
    let rect = harness.state().arrangement.lane_rect(first, 0).unwrap();
    let on_lane = Pos2::new(on_clip.x, rect.top() + 2.0);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    click_at(&mut harness, on_lane, Modifiers::NONE);
    assert_eq!(harness.state().arrangement.selected_clip(), None);
    assert_eq!(timeline_clip_count(&harness), count);
}
