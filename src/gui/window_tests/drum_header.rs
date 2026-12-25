//! Window tests of the title row of the drum machine (phase 202): the MIDI
//! routes and the kit buttons, and the note that no pad plays.

use sounder_engine::InstrumentStatus;

use super::pad_editor::{control, editor_window, panel};
use super::*;
use crate::controller::{InstrumentChoice, NewTrack};
use crate::settings::PANEL_HEIGHTS;

/// Act as the engine: the instrument of `track` got notes with the pitches `pitches`.
fn play_notes(harness: &mut Harness<'static, SounderApp>, track: TrackId, pitches: &[u8]) {
    let status = InstrumentStatus {
        notes: true,
        voices: 1,
        started: pitches.iter().fold(0, |set, pitch| set | 1 << pitch),
        peak: 0.2,
        load: 0.0,
        display: 0.0,
        held: 0,
    };
    controller_mut(harness).report_instrument(track, status);
    frames(harness, 1);
}

/// Tell if the title row has the tools of the kit.
fn one_row(harness: &Harness<'static, SounderApp>) -> bool {
    let (notes, load) = (control(harness, "✎ Notes"), control(harness, "Load kit…"));
    (notes.center().y - load.center().y).abs() < 4.0
}

/// The pads start high in the panel at each height of the detail area. In a
/// narrow window the tools have their own row.
#[test]
fn the_pads_start_under_the_title_row() {
    for (width, wide) in [(1100.0, false), (1400.0, true), (1920.0, true)] {
        for (_, height) in PANEL_HEIGHTS {
            let mut harness = window_with(|s| s.device_panel_height = height);
            harness.set_size(Vec2::new(width, 860.0));
            let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
            let track = controller_mut(&mut harness)
                .add_track(NewTrack::Midi(Some(drums)), None)
                .unwrap();
            let target = ChannelTarget::Track(track);
            harness.state_mut().devices.show_channel(target);
            frames(&mut harness, 4);
            assert_eq!(one_row(&harness), wide, "{width} {height}");
            // It was 98 points with the small keyboard.
            let top = drums::pad_rect(&harness.ctx, track, 12).unwrap().top();
            let expected = if wide { 62.0 } else { 86.0 };
            let place = top - panel(&harness).top();
            assert!((place - expected).abs() < 2.0, "{width} {height}: {place}");
            assert!(panel(&harness).right() >= control(&harness, "Save kit…").right());
        }
    }
}

/// A note without a pad shows for a short time in a fixed cell, and a note
/// with a pad does not hide it. No control moves in all themes and at 125 %.
#[test]
fn a_note_without_a_pad_shows_and_moves_nothing() {
    for (width, zoom) in [(1400.0, 1.0), (1400.0, 1.25), (1100.0, 1.0)] {
        let (mut harness, track) = editor_window(Vec2::new(width, 860.0), zoom);
        let pads = controller(&harness).pad_notes(track).unwrap();
        assert!(!pads.contains(&100) && !pads.contains(&1));
        let places = |h: &Harness<'static, SounderApp>| {
            let names = ["✎ Notes", "Load kit…", "Save kit…", "Level", "Decay"];
            let mut rects: Vec<Rect> = names.iter().map(|name| control(h, name)).collect();
            rects.push(drums::pad_rect(&h.ctx, track, 0).unwrap());
            rects
        };
        play_notes(&mut harness, track, &[pads[3]]);
        assert_eq!(controller(&harness).note_without_pad(track), None);
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            settings::apply_theme(&harness.ctx, theme);
            frames(&mut harness, 2);
            let before = places(&harness);
            for (pitch, text) in [(100, "E7: no pad"), (1, "C#-1: no pad")] {
                play_notes(&mut harness, track, &[pitch]);
                play_notes(&mut harness, track, &[pads[0]]);
                assert!(shows_text(&harness, text), "{text} {width} {zoom}");
                assert_eq!(places(&harness), before, "{text} {width} {zoom}");
                let texts = texts_in(&harness, panel(&harness));
                assert_eq!(overlaps(&texts), [], "{text} {width} {zoom} {theme:?}");
            }
        }
        wait_for(&mut harness, "the end of the text", |h| {
            controller(h).note_without_pad(track).is_none()
        });
        frames(&mut harness, 1);
        assert!(!shows_text(&harness, "C#-1: no pad"));
    }
}

/// Only the drum machine has no small keyboard. The help of the computer
/// keyboard shows only where it fits.
#[test]
fn the_keys_help_does_not_make_the_drum_machine_wider() {
    const HELP: &str = "Press A to L to play";
    let shows = |h: &Harness<'static, SounderApp>| {
        let texts = texts_in(h, panel(h));
        texts.iter().any(|(text, _)| text.starts_with(HELP))
    };
    for (width, expected) in [(1400.0, false), (1920.0, true)] {
        let (mut harness, track) = editor_window(Vec2::new(width, 860.0), 1.0);
        harness.state_mut().select_track(track);
        harness.state_mut().keyboard.enabled = true;
        frames(&mut harness, 3);
        assert_eq!(shows(&harness), expected, "{width}");
        assert!(one_row(&harness), "{width}");
    }
}
