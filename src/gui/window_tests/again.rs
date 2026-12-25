//! Window tests of phase 195: "Again" (F4), "Again on the next" (Shift+F4) and the
//! keys for the next and the previous clip.

use sounder_model::{Note, TrackId};

use super::*;
use crate::controller::ClipRef;
use crate::gui::again as commands;

type Window = Harness<'static, SounderApp>;

/// A window with two MIDI tracks and four clips on the first one, each with one note
/// beside the grid.
fn four_clips() -> (Window, TrackId, Vec<ClipId>) {
    let (mut harness, [track, _]) = midi_window();
    let c = controller_mut(&mut harness);
    let first = c.project().track(track).unwrap().clips[0].id;
    let mut clips = vec![first];
    for bar in [4.0, 40.0, 80.0] {
        let id = c.insert_timeline_midi_clip(track, bar * 3840.0, 3840.0);
        clips.push(id.unwrap());
    }
    for (n, id) in clips.iter().enumerate() {
        let clip = ClipRef::Timeline(*id);
        let notes = vec![Note::new(250.0, 240.0, 60, 100)];
        c.set_notes(clip, notes, "Notes").unwrap();
        c.rename_clip(clip, &format!("Amen {}", n + 1)).unwrap();
    }
    frames(&mut harness, 3);
    (harness, track, clips)
}

fn start_of(harness: &Window, clip: ClipId) -> f64 {
    let (_, midi) = controller(harness)
        .midi_clip(ClipRef::Timeline(clip))
        .unwrap();
    midi.notes()[0].start
}

fn status(harness: &Window) -> &str {
    let note = harness.state().status_note.as_ref();
    note.map_or("", |note| note.text.as_str())
}

fn select(harness: &mut Window, clip: ClipId) {
    let at = timeline_clip(harness, clip).center();
    click_at(harness, at, Modifiers::NONE);
    frames(harness, 2);
}

/// Select `clip` and run "Quantize" from the palette with the text field.
fn quantize(harness: &mut Window, clip: ClipId) {
    select(harness, clip);
    press_key(harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    type_text(harness, "quantize");
    press_key(harness, Key::Enter, Modifiers::NONE);
    frames(harness, 4);
    assert_eq!(start_of(harness, clip), 240.0);
}

#[test]
fn f4_runs_the_last_command_for_another_clip() {
    let (mut harness, _, clips) = four_clips();
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    assert!(status(&harness).starts_with("Again: nothing to repeat yet."));
    let steps = controller(&harness).history_depth();
    quantize(&mut harness, clips[0]);
    select(&mut harness, clips[1]);
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    assert_eq!(start_of(&harness, clips[1]), 240.0);
    assert_eq!(controller(&harness).history_depth(), steps + 2);
    assert_eq!(status(&harness), "Again: Quantize on clip Amen 2");
    assert!(shows_text(&harness, "Again: Quantize on clip Amen 2"));
    // The notes are on the grid now.
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    assert_eq!(controller(&harness).history_depth(), steps + 2);
    assert_eq!(
        status(&harness),
        "Again: 'Quantize' changes nothing on clip Amen 2."
    );
    // The palette shows it first.
    press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 2);
    let rows = labels_with(&harness, "Again");
    assert_eq!(rows[0], "Again: Clip · Quantize", "{rows:?}");
}

#[test]
fn a_track_without_a_clip_gets_a_text_and_no_change() {
    let (mut harness, track, clips) = four_clips();
    quantize(&mut harness, clips[0]);
    harness.state_mut().arrangement.clear_selection();
    harness.state_mut().select_track(track);
    harness.state_mut().editor.set_focus(false);
    frames(&mut harness, 2);
    let before = controller(&harness).project().revision();
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    assert_eq!(status(&harness), "Again: 'Quantize' needs a MIDI clip.");
    assert_eq!(controller(&harness).project().revision(), before);
}

#[test]
fn shift_f4_does_the_clips_of_a_track() {
    let (mut harness, track, clips) = four_clips();
    let steps = controller(&harness).history_depth();
    quantize(&mut harness, clips[0]);
    for clip in &clips[1..] {
        press_key(&mut harness, Key::F4, Modifiers::SHIFT);
        assert_eq!(start_of(&harness, *clip), 240.0);
        assert_eq!(
            harness.state().arrangement.selected_clip(),
            Some(*clip),
            "the next clip"
        );
    }
    assert_eq!(controller(&harness).history_depth(), steps + 4);
    let name = &controller(&harness).project().track(track).unwrap().name;
    let end = format!("No next clip on {track} {name}.");
    press_key(&mut harness, Key::F4, Modifiers::SHIFT);
    assert_eq!(status(&harness), end);
    assert_eq!(controller(&harness).history_depth(), steps + 4);
}

/// A held key runs the command once.
#[test]
fn a_held_f4_runs_once() {
    let (mut harness, _, clips) = four_clips();
    quantize(&mut harness, clips[0]);
    for repeat in [false, true, true] {
        let held = Event::ModifiersChanged(Modifiers::SHIFT);
        harness.input_mut().events.push(held);
        harness.input_mut().events.push(Event::Key {
            key: Key::F4,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: Modifiers::SHIFT,
        });
        frames(&mut harness, 1);
    }
    let selected = harness.state().arrangement.selected_clip();
    assert_eq!(selected, Some(clips[1]));
}

#[test]
fn the_keys_select_the_next_and_the_previous_clip() {
    let (mut harness, track, clips) = four_clips();
    let keys = Modifiers::COMMAND | Modifiers::SHIFT;
    let selected = |h: &Window| h.state().arrangement.selected_clip();
    harness.state_mut().select_track(track);
    frames(&mut harness, 2);
    press_key(&mut harness, Key::ArrowRight, keys);
    assert_eq!(
        selected(&harness),
        Some(clips[0]),
        "after the play position"
    );
    for clip in &clips[1..] {
        press_key(&mut harness, Key::ArrowRight, keys);
        frames(&mut harness, 1);
        assert_eq!(selected(&harness), Some(*clip));
        let view = harness.state().layout_rects.0;
        assert!(view.contains(timeline_clip(&harness, *clip).left_center()));
    }
    press_key(&mut harness, Key::ArrowRight, keys);
    assert!(status(&harness).starts_with("No next clip on "));
    press_key(&mut harness, Key::ArrowLeft, keys);
    assert_eq!(selected(&harness), Some(clips[2]));
    assert_eq!(
        harness.state().editor.clip(),
        Some(ClipRef::Timeline(clips[2]))
    );
}

/// Commands of a track, a device and the console.
#[test]
fn again_works_for_tracks_devices_and_console_lines() {
    let (mut harness, track, clips) = four_clips();
    let armed = |h: &Window| -> Vec<bool> {
        let tracks = controller(h).project().tracks();
        tracks.iter().map(|track| track.armed).collect()
    };
    harness.state_mut().select_track(track);
    frames(&mut harness, 2);
    let palette = |harness: &mut Window, text: &str| {
        press_key(harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
        type_text(harness, text);
        press_key(harness, Key::Enter, Modifiers::NONE);
        frames(harness, 3);
    };
    let start = armed(&harness);
    palette(&mut harness, "arm");
    let first = armed(&harness);
    assert_ne!(first, start);
    press_key(&mut harness, Key::F4, Modifiers::SHIFT);
    assert_eq!(armed(&harness)[1], first[0]);
    press_key(&mut harness, Key::F4, Modifiers::SHIFT);
    assert!(status(&harness).starts_with("No next track after "));

    let line = format!("transform {} scale 1", clips[0]);
    palette(&mut harness, &format!("> {line}"));
    let pitch = |h: &Window| {
        let clip = ClipRef::Timeline(clips[0]);
        controller(h).midi_clip(clip).unwrap().1.notes()[0].pitch
    };
    assert_eq!(pitch(&harness), 62);
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    assert_eq!(pitch(&harness), 64);
    assert_eq!(status(&harness), format!("Again: {line}"));
    press_key(&mut harness, Key::F4, Modifiers::SHIFT);
    assert_eq!(pitch(&harness), 64);
    assert!(status(&harness).starts_with("A console line has no next object."));
}

/// The next filled slot down the column.
#[test]
fn shift_f4_goes_down_the_column_of_the_session_view() {
    let (mut harness, track, _) = four_clips();
    let slots = [0, 2];
    {
        let c = controller_mut(&mut harness);
        while c.project().scenes().len() < 3 {
            c.add_scene("");
        }
        for scene in slots {
            c.insert_midi_clip(track, scene, None).unwrap();
            let notes = vec![Note::new(250.0, 240.0, 60, 100)];
            c.set_notes(ClipRef::Slot(track, scene), notes, "Notes")
                .unwrap();
        }
    }
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    harness.state_mut().session.show_slot((track, 0));
    harness.state_mut().editor.open(ClipRef::Slot(track, 0));
    frames(&mut harness, 2);
    press_key(&mut harness, Key::U, Modifiers::COMMAND);
    frames(&mut harness, 3);
    let start = |h: &Window, scene| {
        let clip = ClipRef::Slot(track, scene);
        controller(h).midi_clip(clip).unwrap().1.notes()[0].start
    };
    if start(&harness, 0) != 240.0 {
        press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
        type_text(&mut harness, "quantize");
        press_key(&mut harness, Key::Enter, Modifiers::NONE);
        frames(&mut harness, 4);
    }
    assert_eq!(start(&harness, 0), 240.0);
    press_key(&mut harness, Key::F4, Modifiers::SHIFT);
    assert_eq!(start(&harness, 2), 240.0);
    assert_eq!(harness.state().session.selected_slot(), Some((track, 2)));
    press_key(&mut harness, Key::F4, Modifiers::SHIFT);
    assert!(status(&harness).starts_with("No next clip on "));
}

/// Phase 198: a copied clip goes in again and again, each time after the last one, and on
/// another track.
#[test]
fn f4_pastes_again_after_the_last_paste() {
    let (mut harness, track, clips) = four_clips();
    let other = controller(&harness).project().tracks()[1].id;
    let starts = |h: &Window, track| -> Vec<f64> {
        let clips = &controller(h).project().track(track).unwrap().clips;
        clips.iter().map(|clip| clip.start()).collect()
    };
    let before = starts(&harness, track).len();
    let depth = controller(&harness).history_depth();
    select(&mut harness, clips[1]);
    press_key(&mut harness, Key::C, Modifiers::COMMAND);
    press_key(&mut harness, Key::V, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(starts(&harness, track).len(), before + 1);
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    frames(&mut harness, 2);
    let all = starts(&harness, track);
    for bar in [4.0, 5.0, 6.0, 7.0] {
        assert!(all.contains(&(bar * 3840.0)), "{bar}: {all:?}");
    }
    assert_eq!(controller(&harness).history_depth(), depth + 3);
    let name = |h: &Window, id| commands::track_name(controller(h), id);
    assert_eq!(
        status(&harness),
        format!("Again: Paste clips on {}", name(&harness, track))
    );
    let count = starts(&harness, other).len();
    harness.state_mut().select_track(other);
    frames(&mut harness, 2);
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    assert_eq!(starts(&harness, other).len(), count + 1);
    press_key(&mut harness, Key::F4, Modifiers::SHIFT);
    assert!(status(&harness).starts_with("Click the next place first"));
    // Another view has no insert position.
    harness.state_mut().view = View::Mixer;
    frames(&mut harness, 2);
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    assert!(status(&harness).starts_with("Again: 'Paste clips' needs the Arrangement view"));
    assert_eq!(starts(&harness, other).len(), count + 1);
}

/// Phase 198: a paste into an empty cell of the Session view.
#[test]
fn f4_pastes_into_the_selected_cell() {
    let (mut harness, track, _) = four_clips();
    let c = controller_mut(&mut harness);
    while c.project().scenes().len() < 3 {
        c.add_scene("");
    }
    c.insert_midi_clip(track, 0, None).unwrap();
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    harness.state_mut().session.show_slot((track, 0));
    frames(&mut harness, 2);
    press_key(&mut harness, Key::C, Modifiers::COMMAND);
    harness.state_mut().session.show_slot((track, 1));
    frames(&mut harness, 2);
    press_key(&mut harness, Key::V, Modifiers::COMMAND);
    harness.state_mut().session.show_slot((track, 2));
    frames(&mut harness, 2);
    let full = |h: &Window, row| controller(h).project().slot(track, row).is_some();
    assert!(full(&harness, 1) && !full(&harness, 2));
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    assert!(full(&harness, 2));
    assert_eq!(
        status(&harness),
        format!("Again: Paste clips on slot {track}:3")
    );
}

/// Phase 198: "Duplicate" of several clips, a device for each track, and a color.
#[test]
fn f4_repeats_duplicates_devices_and_colors() {
    use crate::controller::DeviceChoice;
    let (mut harness, track, clips) = four_clips();
    let count = |h: &Window| controller(h).project().track(track).unwrap().clips.len();
    select(&mut harness, clips[0]);
    let second = timeline_clip(&harness, clips[1]).center();
    click_at(&mut harness, second, Modifiers::SHIFT);
    frames(&mut harness, 2);
    let selected = harness.state().arrangement.selection().len();
    assert!(selected > 1);
    let before = count(&harness);
    press_key(&mut harness, Key::D, Modifiers::COMMAND);
    frames(&mut harness, 2);
    let again = harness.state().arrangement.selection().len();
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    assert_eq!(count(&harness), before + selected + again);

    let other = controller(&harness).project().tracks()[1].id;
    let c = controller_mut(&mut harness);
    let choice = DeviceChoice::Builtin(sounder_model::DeviceKind::Filter);
    let device = c.insert_device(ChannelTarget::Track(track), None, &choice);
    c.copy_device(device.unwrap()).unwrap();
    harness.state_mut().select_track(track);
    let again = &mut harness.state_mut().again;
    again.keep(commands::Repeat::Track(commands::TrackCommand::PasteDevice));
    frames(&mut harness, 2);
    press_key(&mut harness, Key::F4, Modifiers::SHIFT);
    let devices = |h: &Window| controller(h).project().track(other).unwrap().devices.len();
    assert_eq!(devices(&harness), 1);

    let color = commands::ClipCommand::Color(Some(3));
    let again = &mut harness.state_mut().again;
    again.keep(commands::Repeat::Clip(color));
    select(&mut harness, clips[0]);
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    let clip = controller(&harness).project().clip(clips[0]).unwrap().1;
    assert_eq!(clip.color, Some(3));
}

/// Phase 198: the Edit menu names the command of F4 and lists all that it repeats.
#[test]
fn the_edit_menu_names_the_command_of_f4() {
    let (mut harness, _, clips) = four_clips();
    let open = |harness: &mut Window| {
        click_exact(harness, "Edit");
        frames(harness, 2);
    };
    open(&mut harness);
    assert!(shows_text(&harness, "Again: nothing yet"));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    quantize(&mut harness, clips[0]);
    select(&mut harness, clips[1]);
    open(&mut harness);
    click_label(&mut harness, "What F4 repeats");
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "Paste, duplicate"));
    click_label(&mut harness, "Again: Quantize");
    frames(&mut harness, 3);
    assert_eq!(start_of(&harness, clips[1]), 240.0);
}

/// Phase 198: the clip of the editor with the keys, not the clips that the view has selected.
#[test]
fn f4_duplicates_the_clip_of_the_editor() {
    let (mut harness, track, clips) = four_clips();
    select(&mut harness, clips[0]);
    let editor = &mut harness.state_mut().editor;
    editor.open(ClipRef::Timeline(clips[3]));
    editor.set_focus(true);
    let last = commands::Repeat::Clip(commands::ClipCommand::Duplicate);
    harness.state_mut().again.keep(last);
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    assert_eq!(status(&harness), "Again: Duplicate the clip on clip Amen 4");
    let clips = &controller(&harness).project().track(track).unwrap().clips;
    assert_eq!(clips.len(), 5);
    assert_eq!(clips[4].start(), 81.0 * 3840.0);
}
