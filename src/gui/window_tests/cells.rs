//! Window tests of the cells of the Session grid (phase 140): make, record,
//! stop, copy, duplicate, change and delete a clip with real clicks and keys.

use super::*;
use crate::controller::{InstrumentChoice, NewTrack};
use sounder_core::midi::MidiEvent;
use sounder_engine::{FinishedRecording, LaneStatus, LaunchMode, Queued, RecordedEvent, Source};
use sounder_model::SlotState;

pub(super) const BAR: f64 = 3840.0;

/// An empty project with a drum track, a synth track and an audio track, in the
/// Session view. It has no scenes.
pub(super) fn cells_window() -> (Harness<'static, SounderApp>, [TrackId; 3]) {
    let mut controller = offline_controller();
    controller.stop_autosave();
    let midi = |kind| NewTrack::Midi(Some(InstrumentChoice::Builtin(kind)));
    let tracks = [
        midi(InstrumentKind::Drums),
        midi(InstrumentKind::Synth),
        NewTrack::Audio,
    ]
    .map(|track| controller.add_track(track, None).unwrap());
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    (open_window(controller, saved, View::Session), tracks)
}

pub(super) fn cell(harness: &Harness<'static, SounderApp>, track: TrackId, row: usize) -> Rect {
    let rect = harness.state().session.slot_rect((track, row));
    rect.expect("the slot shows")
}

/// Give the rectangle of the node `label` in a cell.
fn part(harness: &Harness<'static, SounderApp>, at: Rect, label: &str) -> Rect {
    let mut found = rects_of(harness, label).into_iter();
    found
        .find(|rect| at.contains(rect.center()))
        .unwrap_or_else(|| panic!("the cell has no {label}"))
}

pub(super) fn click_part(harness: &mut Harness<'static, SounderApp>, at: Rect, label: &str) {
    let to = part(harness, at, label).center();
    click_at(harness, to, Modifiers::NONE);
    frames(harness, 2);
}

/// Give the painted texts of a cell.
pub(super) fn cell_texts(harness: &Harness<'static, SounderApp>, at: Rect) -> Vec<String> {
    let texts = texts_in(harness, at.shrink(2.0)).into_iter();
    texts.map(|(text, _)| text).collect()
}

/// Open the menu of a cell and click through the items `path`.
pub(super) fn menu(
    harness: &mut Harness<'static, SounderApp>,
    (track, row): (TrackId, usize),
    path: &[&str],
) {
    let at = cell(harness, track, row);
    play(
        harness,
        ui_driver::click_events(at.center(), PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(harness, 3);
    for (index, label) in path.iter().enumerate() {
        let nodes = harness.query_all_by(|node| {
            let text = node.label().unwrap_or_default();
            let text = text.trim_end_matches('⏵').trim_end();
            text == *label || text.starts_with(&format!("{label} "))
        });
        // The menu is over the grid: the last node with the name is in it.
        let rect = nodes.map(|node| node.rect()).next_back();
        let rect = rect.unwrap_or_else(|| panic!("no menu item {label}"));
        click_at(harness, rect.center(), Modifiers::NONE);
        frames(harness, if index + 1 == path.len() { 3 } else { 6 });
    }
}

/// Act as the engine: the grid plays at `position` and `lanes` are the states of the tracks.
pub(super) fn engine(
    harness: &mut Harness<'static, SounderApp>,
    position: f64,
    lanes: &[(TrackId, LaneStatus)],
) {
    let live = controller_mut(harness);
    live.report_source_for_tests(Source::Grid, true, position);
    for &(track, lane) in lanes {
        live.report_lane_for_tests(track, lane);
    }
    frames(harness, 2);
}

pub(super) fn plays(row: usize) -> LaneStatus {
    LaneStatus {
        playing: Some(row),
        ..LaneStatus::default()
    }
}

/// Put a clip into a cell of a row that can be free.
pub(super) fn put_clip(live: &mut Controller, track: TrackId, row: usize) {
    live.add_scenes_until(row + 1);
    live.insert_midi_clip(track, row, None).unwrap();
}

pub(super) fn sent(harness: &mut Harness<'static, SounderApp>) -> String {
    std::mem::take(&mut controller_mut(harness).sent).join("\n")
}

/// C-2: one click on "+ 4 bars" makes a clip of the length of the line and
/// opens it with its full length, on a drum track and on a synth track. A click on
/// the length of the line changes the length of the next clip.
#[test]
fn one_click_makes_a_clip_of_the_length_of_the_line() {
    let (mut harness, [drums, synth, audio]) = cells_window();
    let at = cell(&harness, audio, 0);
    hover(&mut harness, at.center());
    assert_eq!(cell_texts(&harness, at), ["■", "Empty", "+ file…"]);
    for track in [drums, synth] {
        let at = cell(&harness, track, 0);
        click_part(&mut harness, at, "+ 4 bars");
        assert_eq!(
            cell(&harness, track, 0),
            at,
            "the selected track moves nothing"
        );
        let clip = ClipRef::Slot(track, 0);
        assert_eq!(controller(&harness).slot_bars(track, 0), Some(4.0));
        assert_eq!(harness.state().editor.clip(), Some(clip));
        assert_eq!(controller(&harness).keys_track(), Some(track));
        let texts = cell_texts(&harness, at);
        assert!(texts.contains(&"4 bars".to_owned()), "{texts:?}");
    }
    let slot = controller(&harness).project().slot(synth, 0).unwrap();
    assert_eq!(slot.mode, LaunchMode::Toggle);

    // The length of line 1: the click opens the lengths, and "2 bars" is one of them.
    let line = rects_of(&harness, "Line length 4 bars")[0];
    click_at(&mut harness, line.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    click_exact(&mut harness, "2 bars");
    frames(&mut harness, 3);
    assert_eq!(controller(&harness).line_bars(0), 2);
    assert_eq!(controller(&harness).slot_bars(synth, 0), Some(4.0));
    assert_eq!(rects_of(&harness, "Line length 2 bars"), [line]);
    menu(&mut harness, (synth, 0), &["Delete"]);
    let at = cell(&harness, synth, 0);
    click_part(&mut harness, at, "+ 2 bars");
    assert_eq!(controller(&harness).slot_bars(synth, 0), Some(2.0));

    // Undo takes back the new clip, the delete, the length and the clips.
    for bars in [None, Some(4.0)] {
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        frames(&mut harness, 2);
        assert_eq!(controller(&harness).slot_bars(synth, 0), bars);
    }
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).line_bars(0), 4);
}

/// C-4: a recording in a window where the keys have no track gives them its track.
#[test]
fn a_recording_gives_the_keys_a_track() {
    let (mut harness, [drums, synth, _]) = cells_window();
    controller_mut(&mut harness).remove_track(synth).unwrap();
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).keys_track(), None);
    let at = cell(&harness, drums, 0);
    click_part(&mut harness, at, "Empty");
    press_key(&mut harness, Key::R, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).keys_track(), Some(drums));
}

/// C-3, C-4: a click on an empty cell and a click on ● of the transport bar record the line
/// with the computer keyboard, the cell counts the bars, and the clip has the length of the line.
#[test]
fn two_clicks_record_a_clip_that_ends_by_itself() {
    let (mut harness, [drums, synth, _]) = cells_window();
    let at = cell(&harness, drums, 0);
    click_part(&mut harness, at, "+ 4 bars");
    harness.state_mut().keyboard.enabled = false;
    sent(&mut harness);
    let at = cell(&harness, synth, 0);
    click_part(&mut harness, at, "Empty");
    assert_eq!(sent(&mut harness), "", "a selection does nothing else");
    click_exact(&mut harness, "●");
    frames(&mut harness, 2);
    let commands = sent(&mut harness);
    assert_eq!(commands.matches("RecordLine").count(), 1, "{commands}");
    assert!(commands.contains("length: 15360.0"), "{commands}");
    assert!(!commands.contains("PressSlot") && !commands.contains("CancelRecord"));
    assert!(harness.state().keyboard.enabled, "the keys play the notes");
    assert_eq!(harness.state().session.selected_slot(), Some((synth, 0)));

    // It waits for the start, then it counts the bars. Nothing moves.
    let waits = LaneStatus {
        queued: Some(Queued::Record(0)),
        queued_at: 0.0,
        fires_at: 2.0 * BAR,
        ..LaneStatus::default()
    };
    engine(&mut harness, BAR, &[(drums, plays(0)), (synth, waits)]);
    assert_eq!(
        cell_texts(&harness, at),
        ["■", "◌ in 4 beats", "click: cancel"]
    );
    let records = LaneStatus {
        recording: Some(0),
        record_start: 2.0 * BAR,
        record_length: Some(4.0 * BAR),
        ..LaneStatus::default()
    };
    engine(&mut harness, 3.5 * BAR, &[(synth, records)]);
    // The computer keyboard plays while the slot records.
    harness.input_mut().focused = true;
    for pressed in [true, false] {
        harness.event(Event::Key {
            key: Key::A,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        harness.step();
        let held = harness.state().keyboard.held_notes();
        assert_eq!(held.len(), usize::from(pressed));
    }
    let texts = cell_texts(&harness, at);
    assert!(texts.contains(&"● bar 2 / 4".to_owned()), "{texts:?}");
    assert!(texts.contains(&"click: end early".to_owned()), "{texts:?}");
    sent(&mut harness);
    click_at(&mut harness, at.center(), Modifiers::NONE);
    assert!(sent(&mut harness).contains(&format!("PressSlot({synth:?}, 0)")));

    let note = |tick: f64, velocity: u8| RecordedEvent {
        tick,
        event: MidiEvent::NoteOn {
            pitch: 60,
            velocity,
        },
        overdub: None,
        captured: false,
        step: false,
        slot: true,
    };
    let finished = FinishedRecording {
        slot: 0,
        start: 2.0 * BAR,
        end: 6.0 * BAR,
        length: 4.0 * BAR,
    };
    let live = controller_mut(&mut harness);
    live.report_recording_for_tests(synth, vec![note(2.0 * BAR, 100)], finished);
    engine(&mut harness, 6.0 * BAR, &[(synth, plays(0))]);
    assert_eq!(controller(&harness).slot_bars(synth, 0), Some(4.0));
    assert_eq!(
        controller(&harness).slot_state(synth, 0),
        SlotState::Playing
    );
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).slot_bars(synth, 0), None);
}

/// C-6: a click on ▶ launches, a click on the ▶ of a clip that plays stops it, a
/// click on the name selects and a double-click opens the editor.
#[test]
fn a_full_cell_launches_stops_selects_and_opens() {
    let (mut harness, [drums, ..]) = cells_window();
    let at = cell(&harness, drums, 0);
    click_part(&mut harness, at, "+ 4 bars");
    for state in [LaneStatus::default(), plays(0)] {
        engine(&mut harness, 0.0, &[(drums, state)]);
        sent(&mut harness);
        let mark = if state.playing.is_some() {
            "▶"
        } else {
            "▷"
        };
        click_part(&mut harness, at, mark);
        assert!(sent(&mut harness).contains(&format!("PressSlot({drums:?}, 0)")));
    }
    // The other line: its editor opens only with a double-click.
    let at = cell(&harness, drums, 1);
    put_clip(controller_mut(&mut harness), drums, 1);
    frames(&mut harness, 2);
    click_at(&mut harness, at.center(), Modifiers::NONE);
    assert_eq!(harness.state().session.selected_slot(), Some((drums, 1)));
    play(
        &mut harness,
        ui_driver::click_events(at.center(), PointerButton::Primary, Modifiers::NONE, 2),
    );
    frames(&mut harness, 2);
    assert_eq!(harness.state().editor.clip(), Some(ClipRef::Slot(drums, 1)));
}

/// C-7: the menu of a full cell copies, pastes, duplicates, renames, changes the
/// length and deletes. The text of the duplicate names its line. Each has an undo step.
#[test]
fn the_menu_of_a_cell_edits_the_clip() {
    let (mut harness, [drums, synth, _]) = cells_window();
    let at = cell(&harness, synth, 0);
    click_part(&mut harness, at, "+ 4 bars");
    let full =
        |h: &Harness<'static, SounderApp>, row| controller(h).project().slot(synth, row).is_some();
    menu(&mut harness, (synth, 0), &["Length", "2 bars"]);
    assert_eq!(controller(&harness).slot_bars(synth, 0), Some(2.0));
    menu(&mut harness, (synth, 0), &["Duplicate to new line 2"]);
    assert!(full(&harness, 1));
    assert_eq!(harness.state().session.selected_slot(), Some((synth, 1)));
    // Line 2 is full now: the copy goes to line 3 and no line moves.
    let name = |h: &Harness<'static, SounderApp>, row: usize| {
        controller(h).project().scenes()[row].name.clone()
    };
    let second = name(&harness, 1);
    menu(&mut harness, (synth, 0), &["Duplicate to new line 3"]);
    assert!(full(&harness, 2));
    assert_eq!(name(&harness, 1), second);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).project().scenes().len(), 2);

    menu(&mut harness, (synth, 0), &["Copy"]);
    menu(&mut harness, (synth, 3), &["Paste"]);
    assert!(full(&harness, 3) && !full(&harness, 2));
    menu(&mut harness, (synth, 3), &["Delete"]);
    assert!(!full(&harness, 3));
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert!(full(&harness, 3));

    menu(&mut harness, (synth, 0), &["Rename…"]);
    press_key(&mut harness, Key::A, Modifiers::COMMAND);
    type_text(&mut harness, "Bass");
    click_exact(&mut harness, "OK");
    frames(&mut harness, 2);
    let slot = controller(&harness).project().slot(synth, 0).unwrap();
    assert_eq!(slot.name, "Bass");
    // The empty cell makes a clip and records from its menu too.
    menu(&mut harness, (drums, 0), &["New clip, 2 bars"]);
    assert_eq!(controller(&harness).slot_bars(drums, 0), Some(2.0));
    sent(&mut harness);
    menu(
        &mut harness,
        (drums, 1),
        &["More", "Record without a length"],
    );
    assert!(sent(&mut harness).contains("RecordSlot("));
}

/// C-7: no entry of the old menus went away.
#[test]
fn the_menus_keep_all_old_entries() {
    let (mut harness, [drums, synth, _]) = cells_window();
    put_clip(controller_mut(&mut harness), synth, 0);
    put_clip(controller_mut(&mut harness), drums, 1);
    frames(&mut harness, 2);
    let first = |labels: &[&str], harness: &Harness<'static, SounderApp>| {
        for label in labels {
            assert!(!labels_with(harness, label).is_empty(), "{label}");
        }
    };
    menu(&mut harness, (synth, 0), &["More"]);
    first(
        &[
            "Edit",
            "● Overdub",
            "Length",
            "Loop",
            "Rename…",
            "Color",
            "Copy",
            "Paste",
            "Duplicate to",
            "Delete",
            "Launch mode",
            "Launch settings…",
            "MIDI learn: launch this slot",
            "Open as a tab",
            "Ask the agent…",
            "Freeze",
            "To the arrangement, at the end",
            "To the arrangement, at the play head",
            "Put on timeline (bar 1, 4 times)",
            "Copy from the Arrangement",
            "Load another file…",
            "Cut",
        ],
        &harness,
    );
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);
    menu(&mut harness, (drums, 0), &["More"]);
    first(
        &[
            "New clip, 4 bars",
            "● Record 4 bars",
            "Load sample or MIDI file…",
            "Paste",
            "Record without a length",
            "Capture MIDI here",
            "Copy from the Arrangement",
        ],
        &harness,
    );
}

/// The keys: N makes a clip in the selected cell, R records, Delete cancels the
/// recording, Ctrl+D duplicates and goes to the copy.
#[test]
fn the_keys_make_record_and_duplicate_in_the_selected_cell() {
    let (mut harness, [drums, synth, _]) = cells_window();
    for key in [Key::ArrowRight, Key::N] {
        press_key(&mut harness, key, Modifiers::NONE);
        frames(&mut harness, 2);
    }
    assert_eq!(controller(&harness).slot_bars(drums, 0), Some(4.0));
    press_key(&mut harness, Key::D, Modifiers::COMMAND);
    press_key(&mut harness, Key::D, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).slot_bars(drums, 2), Some(4.0));
    assert_eq!(controller(&harness).project().scenes().len(), 3);
    assert_eq!(harness.state().session.selected_slot(), Some((drums, 2)));

    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    sent(&mut harness);
    press_key(&mut harness, Key::R, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(sent(&mut harness).contains("RecordLine"));
    let records = LaneStatus {
        recording: Some(2),
        record_length: Some(4.0 * BAR),
        ..LaneStatus::default()
    };
    engine(&mut harness, BAR, &[(synth, records)]);
    press_key(&mut harness, Key::R, Modifiers::NONE);
    assert!(sent(&mut harness).contains(&format!("PressSlot({synth:?}, 2)")));
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert!(sent(&mut harness).contains(&format!("CancelRecord({synth:?})")));
    assert!(controller(&harness).slot_bars(drums, 2).is_some());
}

/// No place of the grid changes when a clip waits, plays, stops or records, and
/// the texts of the cells do not overlap: in all themes, at 100 % and at 125 %.
#[test]
fn nothing_in_the_grid_moves_when_a_clip_plays_or_records() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.25),
    ] {
        let (mut harness, tracks @ [drums, synth, _]) = cells_window();
        settings::apply_theme(&harness.ctx, theme);
        harness.ctx.set_zoom_factor(zoom);
        let live = controller_mut(&mut harness);
        put_clip(live, drums, 0);
        live.set_slot_bars(drums, 0, 1).unwrap();
        live.set_scene_bars(0, Some(8)).unwrap();
        frames(&mut harness, 3);
        let places = |h: &Harness<'static, SounderApp>| -> Vec<Rect> {
            // The larger interface shows only the first line.
            let session = &h.state().session;
            let cells = (0..3).flat_map(|row| tracks.map(|t| session.slot_rect((t, row))));
            let cells = cells.flatten();
            cells.chain(rects_of(h, "Line length 8 bars")).collect()
        };
        let before = places(&harness);
        let queued = |queued| LaneStatus {
            queued: Some(queued),
            fires_at: BAR,
            ..LaneStatus::default()
        };
        let records = LaneStatus {
            recording: Some(0),
            record_length: Some(8.0 * BAR),
            ..LaneStatus::default()
        };
        let stops = LaneStatus {
            queued: Some(Queued::Stop),
            ..plays(0)
        };
        for (drum, bass) in [
            (queued(Queued::Launch(0)), queued(Queued::Record(0))),
            (plays(0), records),
            (stops, LaneStatus::default()),
        ] {
            engine(&mut harness, 0.5 * BAR, &[(drums, drum), (synth, bass)]);
            assert_eq!(places(&harness), before, "{theme:?}");
            for track in tracks {
                let at = cell(&harness, track, 0);
                let texts = texts_in(&harness, at.shrink(2.0));
                assert_eq!(overlaps(&texts), [], "{theme:?} {texts:?}");
                for (text, rect) in texts {
                    assert!(at.contains_rect(rect), "{text} {rect:?} {at:?}");
                }
            }
        }
        let texts = cell_texts(&harness, cell(&harness, drums, 0));
        assert!(texts.contains(&"1 bar ×8".to_owned()), "{texts:?}");
    }
}
