//! Window tests of phase 138: mute and solo of a drum pad.

use super::space::{step_grid, step_window};
use super::*;
use sounder_dsp::drums::{PADS, PadMutes};

/// Click with the right button.
fn right_click(harness: &mut Harness<'static, SounderApp>, at: Pos2) {
    play(
        harness,
        ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(harness, 2);
}

fn mutes(harness: &Harness<'static, SounderApp>, track: TrackId) -> PadMutes {
    controller(harness).pad_mutes(track).unwrap()
}

/// Give the rectangles of the pads that the window drew last.
fn pad_rects(harness: &Harness<'static, SounderApp>, track: TrackId) -> Vec<Rect> {
    (0..PADS)
        .map(|pad| drums::pad_rect(&harness.ctx, track, pad).expect("the pads show"))
        .collect()
}

/// Give the texts "M" and "S" in `area`.
fn marks(harness: &Harness<'static, SounderApp>, area: Rect) -> Vec<(String, Rect)> {
    let mut marks = texts_in(harness, area);
    marks.retain(|(text, _)| text == "M" || text == "S");
    marks
}

fn mark_names(harness: &Harness<'static, SounderApp>, area: Rect) -> String {
    marks(harness, area).into_iter().map(|(t, _)| t).collect()
}

/// Give the number of pad notes that the window sent, and forget them.
fn pad_notes(harness: &mut Harness<'static, SounderApp>) -> usize {
    let sent = std::mem::take(&mut controller_mut(harness).sent);
    sent.iter().filter(|c| c.starts_with("PadNote")).count()
}

/// Make a window with a drum machine in the device panel at an interface size.
fn panel_window(zoom: f32) -> (Harness<'static, SounderApp>, TrackId) {
    use crate::controller::{InstrumentChoice, NewTrack};
    let mut harness = window_with(|s| s.zoom = zoom);
    let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let track = controller_mut(&mut harness)
        .add_track(NewTrack::Midi(Some(drums)), None)
        .unwrap();
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    frames(&mut harness, 4);
    (harness, track)
}

/// D-1, D-2: a right-click on a pad mutes it, solos another one and clears
/// all, one undo step each. The marks have their places, no control moves, and
/// a click plays a silent pad.
#[test]
fn a_right_click_mutes_and_solos_a_pad() {
    check_pad_menu(1.0);
}

/// D-2: the same at the interface size 125 %.
#[test]
fn a_right_click_mutes_and_solos_a_pad_at_a_large_interface_size() {
    check_pad_menu(1.25);
}

fn check_pad_menu(zoom: f32) {
    let (mut harness, track) = panel_window(zoom);
    let panel = harness.state().layout_rects.1;
    for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 2);
        let rects = pad_rects(&harness, track);
        let controls = control_rects(&harness, panel);
        let depth = controller(&harness).history_depth();

        right_click(&mut harness, rects[2].center());
        assert!(!shows_text(&harness, "Clear all mutes"));
        click_exact(&mut harness, "Mute");
        frames(&mut harness, 3);
        assert!(mutes(&harness, track).muted[2]);
        assert_eq!(controller(&harness).history_depth(), depth + 1);
        assert_eq!(mark_names(&harness, rects[2]), "M");
        let mute_place = marks(&harness, rects[2])[0].1;

        right_click(&mut harness, rects[5].center());
        click_exact(&mut harness, "Solo");
        frames(&mut harness, 3);
        assert!(mutes(&harness, track).soloed[5]);
        assert_eq!(controller(&harness).history_depth(), depth + 2);
        assert_eq!(mark_names(&harness, rects[5]), "S");
        assert_eq!(marks(&harness, rects[2])[0].1, mute_place);
        assert_eq!(mark_names(&harness, rects[0]), "", "silent, but no mark");

        // Both marks on one pad: "M" keeps its place.
        right_click(&mut harness, rects[2].center());
        click_exact(&mut harness, "Solo");
        frames(&mut harness, 3);
        let both = marks(&harness, rects[2]);
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].1, mute_place);
        assert!(both[0].1.right() <= both[1].1.left() + 2.0, "{both:?}");
        assert_eq!(pad_rects(&harness, track), rects);
        assert_same_rects(&harness, panel, &controls, "mutes");

        // The muted pad and a pad without the solo play on a click.
        pad_notes(&mut harness);
        for pad in [2, 0] {
            click_at(&mut harness, rects[pad].center(), Modifiers::NONE);
            frames(&mut harness, 2);
            assert_eq!(pad_notes(&mut harness), 2, "a start and an end");
        }

        right_click(&mut harness, rects[9].center());
        click_exact(&mut harness, "Clear all mutes and solos");
        frames(&mut harness, 3);
        assert!(!mutes(&harness, track).any());
        controller_mut(&mut harness).undo().unwrap();
        assert!(mutes(&harness, track).muted[2] && mutes(&harness, track).soloed[2]);
        controller_mut(&mut harness).redo().unwrap();
        frames(&mut harness, 2);
    }
}

/// D-1: the check mark tells the state, and a second click on "Mute" plays
/// the pad again. The mute is also a target of MIDI learn.
#[test]
fn the_pad_menu_shows_the_state_and_maps_the_mute() {
    use egui::accesskit::Toggled;
    let (mut harness, track) = panel_window(1.0);
    let rect = pad_rects(&harness, track)[3];
    let checked = |harness: &Harness<'static, SounderApp>| {
        harness
            .get_by_label("Mute")
            .accesskit_node()
            .toggled()
            .expect("a check box")
    };
    right_click(&mut harness, rect.center());
    assert_eq!(checked(&harness), Toggled::False);
    click_exact(&mut harness, "Mute");
    frames(&mut harness, 2);
    right_click(&mut harness, rect.center());
    assert_eq!(checked(&harness), Toggled::True);
    click_exact(&mut harness, "Mute");
    frames(&mut harness, 2);
    assert!(!mutes(&harness, track).any());
    right_click(&mut harness, rect.center());
    click_label(&mut harness, "Map mute and solo");
    frames(&mut harness, 3);
    click_label(&mut harness, "MIDI learn: mute");
    frames(&mut harness, 2);
    let target = sounder_model::LearnTarget::Instrument(track, sounder_dsp::drums::mute_param(3));
    assert_eq!(controller(&harness).learn_waiting(), Some(target));
}

/// D-1, D-2: the menu of a row name of the step view has the same entries. A
/// silent row keeps its steps in their places, a click sets a step and plays it.
#[test]
fn a_silent_row_of_the_step_view_can_be_edited() {
    let (mut harness, clip, track) = step_window();
    let view = harness.state().layout_rects.0;
    let name = |harness: &Harness<'static, SounderApp>, prefix: &str| {
        let texts = texts_in(harness, view);
        // The small pads at the left show only a part of the name.
        let mut found = texts.into_iter().filter(|(t, _)| t.starts_with(prefix));
        found
            .next()
            .unwrap_or_else(|| panic!("no row {prefix}: {:?}", texts_in(harness, view)))
            .1
    };
    for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 2);
        let controls = control_rects(&harness, view);
        let grid = step_grid(&harness, 0, "1 ");
        let row = name(&harness, "1 Kick");
        right_click(&mut harness, row.center());
        click_exact(&mut harness, "Mute");
        frames(&mut harness, 3);
        assert!(mutes(&harness, track).muted[0]);
        let row = name(&harness, "1 Kick");
        let line = Rect::from_x_y_ranges(row.left()..=grid.0, row.y_range().expand(4.0));
        assert_eq!(mark_names(&harness, line), "M");
        assert_eq!(step_grid(&harness, 0, "1 "), grid);
        assert_same_rects(&harness, view, &controls, "a muted row");

        // Step 2 of the kick row is empty.
        let steps = |harness: &Harness<'static, SounderApp>| {
            let midi = controller(harness).midi_clip(clip).unwrap().1;
            midi.notes().iter().filter(|n| n.pitch == 36).count()
        };
        let before = steps(&harness);
        pad_notes(&mut harness);
        let step = Pos2::new(grid.0 + 1.5 * grid.1, row.center().y);
        click_at(&mut harness, step, Modifiers::NONE);
        frames(&mut harness, 2);
        assert_eq!(steps(&harness), before + 1);
        assert_eq!(pad_notes(&mut harness), 2, "the click plays the pad");
        controller_mut(&mut harness).undo().unwrap();

        // A solo of the rim row silences the other rows. The mark is a target too.
        let row = name(&harness, "2 Rim");
        right_click(&mut harness, row.center());
        click_exact(&mut harness, "Solo");
        frames(&mut harness, 3);
        assert!(mutes(&harness, track).soloed[1]);
        assert_eq!(
            mutes(&harness, track)
                .silent()
                .iter()
                .filter(|s| !**s)
                .count(),
            1
        );
        let line = name(&harness, "2 Rim");
        let area = Rect::from_x_y_ranges(line.left()..=grid.0, line.y_range().expand(4.0));
        let mark = marks(&harness, area)[0].1;
        right_click(&mut harness, mark.center());
        click_exact(&mut harness, "Clear all mutes and solos");
        frames(&mut harness, 3);
        assert!(!mutes(&harness, track).any());
    }
}

/// D-4: the export window tells about a forgotten solo.
#[test]
fn the_export_window_tells_about_silent_pads() {
    let (mut harness, track) = panel_window(1.0);
    harness.state_mut().file.export.open = true;
    frames(&mut harness, 3);
    assert!(!shows_text(&harness, "Some drum pads are silent"));
    controller_mut(&mut harness)
        .set_pad_solo(track, 1, true)
        .unwrap();
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "Some drum pads are silent"));
}
