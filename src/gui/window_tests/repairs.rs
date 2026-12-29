//! Window tests of phase 182: the place of the toasts, the step menus and the
//! contrast of the hints.

use sounder_model::DeviceKind;

use super::reverb_panel::{Window, device_window};
use super::*;
use crate::controller::NewTrack;

const THEMES: [Theme; 3] = [Theme::Dark, Theme::Light, Theme::HighContrast];

/// The rectangle of the toast in the last frame.
fn toast_rect(harness: &Window) -> Rect {
    let id = egui::Id::unique("toast");
    let rect = harness.ctx.memory(|memory| memory.area_rect(id));
    rect.expect("the toast shows")
}

/// Show the error of a missing file. Give the rectangle of its toast.
fn missing_file(harness: &mut Window) -> Rect {
    harness.state_mut().add_notice(Notice {
        kind: NoticeKind::Error,
        text: "Missing file /home/somebody/Music/Samples/A long folder name/Another folder/\
               Vocals_of_the_second_verse_take_12_final.wav: No such file or directory. \
               Its clips are silent. Relink it or skip it."
            .into(),
    });
    frames(harness, 4);
    toast_rect(harness)
}

/// RP-4: the toast of a missing file stays in the view: not over the device panel, the
/// transport or the status bar. Its "×" closes it, and no control moves.
#[test]
fn a_toast_covers_no_panel() {
    for theme in THEMES {
        for (size, zoom) in [
            (SIZE, 1.0),
            (SIZE, 1.25),
            (Vec2::new(900.0, 600.0), 1.25),
            (Vec2::from(window_state::MIN_SIZE), 1.0),
        ] {
            let (mut harness, _) = device_window(
                DeviceKind::Reverb,
                "Decay handle",
                size,
                NewTrack::Midi(None),
                |s| {
                    s.theme = theme;
                    s.zoom = zoom;
                },
            );
            let places = harness.state().layout_rects;
            let toast = missing_file(&mut harness);
            let (view, panel) = places;
            // In a small window the view is larger than its free part.
            let view = view.intersect(harness.ctx.content_rect());
            let view = view.with_max_y(view.bottom().min(panel.top()));
            assert_eq!(harness.state().layout_rects, places, "nothing moves");
            assert!(
                view.contains_rect(toast),
                "{size} {zoom}: {toast:?} {view:?}"
            );
            assert!(
                !panel.intersects(toast),
                "{size} {zoom}: {toast:?} {panel:?}"
            );
            assert!(
                toast.height() >= 20.0 && toast.width() >= 200.0,
                "{toast:?}"
            );
            let text = texts_in(&harness, toast).into_iter();
            let mut text = text.filter(|(text, _)| text.starts_with("Missing file"));
            let shown = text.next().expect("the text shows").1;
            assert!(shown.height() >= 12.0, "{size} {zoom}: {shown:?}");
            if size == SIZE {
                assert!(shown.height() >= 40.0, "the full text shows: {shown:?}");
            }
            let close = rects_of(&harness, "×");
            let close = close.iter().find(|rect| toast.contains_rect(**rect));
            let close = close.expect("the close button is in the toast").center();
            click_at(&mut harness, close, Modifiers::NONE);
            assert!(
                harness.state().toasts.shown().is_none(),
                "the click closes the toast"
            );
        }
    }
}

/// RP-4: a message about a click in the device panel or in the transport shows in the view
/// at the height of that bar, and not over it.
#[test]
fn a_toast_of_a_click_stays_in_the_view() {
    let (mut harness, _) = device_window(
        DeviceKind::Reverb,
        "Decay handle",
        SIZE,
        NewTrack::Midi(None),
        |_| {},
    );
    let (view, panel) = harness.state().layout_rects;
    for (at, near_top) in [
        (panel.center(), false),
        (
            Pos2::new(panel.right() - 40.0, panel.bottom() - 30.0),
            false,
        ),
        (Pos2::new(view.center().x, 30.0), true),
    ] {
        let now = harness.ctx.input(|input| input.time);
        let widget = Rect::from_center_size(at, Vec2::splat(20.0));
        harness.state_mut().toasts.put_click(widget, now);
        let toast = missing_file(&mut harness);
        assert!(view.contains_rect(toast), "{at}: {toast:?} {view:?}");
        let gap = if near_top {
            toast.top() - view.top()
        } else {
            view.bottom() - toast.bottom()
        };
        assert!(gap < 10.0, "{at}: {toast:?} {view:?}");
        harness.state_mut().toasts.end();
    }
}

/// Give the texts with their font size that show in `area`.
fn sizes_in(harness: &Window, area: Rect) -> Vec<(String, f32, bool)> {
    let shapes = harness.output().shapes.iter();
    shapes
        .filter_map(|clipped| match &clipped.shape {
            egui::epaint::Shape::Text(text) if area.contains(text.pos) => {
                let galley = &text.galley;
                let size = galley.job.sections.first()?.format.font_id.size;
                Some((galley.text().to_owned(), size, galley.elided))
            }
            _ => None,
        })
        .collect()
}

/// Give the names of the steps of the instrument parameter `index` of `track`.
fn steps_of(harness: &Window, track: TrackId, index: usize) -> &'static [&'static str] {
    let project = controller(harness).project();
    let instrument = project.track(track).and_then(|t| t.instrument.as_ref());
    sounder_engine::instrument_model_params(instrument.unwrap())[index].steps
}

/// RP-5: the closed step menus of the synths follow "Larger text", also when it changes in
/// the open window, and keep full names.
#[test]
fn the_step_menus_follow_larger_text() {
    let mut harness = window_with(|s| s.zoom = 1.25);
    let track = plugin_track(&mut harness, sounder_supernova::ID);
    let sizes = |harness: &Window| -> Vec<f32> {
        let menus = step_menus(harness, track);
        assert!(menus.len() >= 3);
        let text = |(_, rect)| {
            let (text, size, cut) = sizes_in(harness, rect).swap_remove(0);
            assert!(!cut, "{text} is cut");
            size
        };
        menus.into_iter().map(text).collect()
    };
    assert!(sizes(&harness).iter().all(|size| *size == 12.0));
    let mut larger = crate::settings::Settings::default();
    larger.zoom = 1.25;
    larger.larger_text = true;
    settings::apply_interface(&harness.ctx, &larger);
    frames(&mut harness, 3);
    let sizes = sizes(&harness);
    assert!(sizes.iter().all(|size| *size >= 12.0), "{sizes:?}");
    assert!(sizes.contains(&(12.0 + settings::LARGER_TEXT)), "{sizes:?}");
}

/// The step menu of `track` with the longest name: its parameter and its place.
fn longest_menu(harness: &Window, track: TrackId) -> (usize, Rect) {
    let length = |index| {
        let steps = steps_of(harness, track, index).iter();
        steps.map(|step| step.len()).max()
    };
    let menus = step_menus(harness, track).into_iter();
    menus.max_by_key(|(index, _)| length(*index)).unwrap()
}

/// Select each step of the menu at `rect`. Give the steps whose closed menu has no full name.
/// The menu keeps its place with each step.
fn cut_steps(harness: &mut Window, track: TrackId, (index, rect): (usize, Rect)) -> Vec<usize> {
    let steps = steps_of(harness, track, index);
    let cut = |step: &usize| {
        controller_mut(harness)
            .set_instrument_param(track, index, *step as f32)
            .unwrap();
        frames(harness, 3);
        assert_eq!(
            longest_menu(harness, track),
            (index, rect),
            "{}",
            steps[*step]
        );
        let (text, _, elided) = sizes_in(harness, rect).swap_remove(0);
        elided || text != steps[*step]
    };
    (0..steps.len()).filter(cut).collect()
}

/// RP-5: the longest names of the synths are the algorithms of FM6. The closed menu shows
/// each name in full and keeps its place. The open list shows the names in full too.
#[test]
fn a_long_step_name_is_readable() {
    for (theme, larger) in [
        (Theme::Dark, false),
        (Theme::Light, true),
        (Theme::HighContrast, true),
    ] {
        let mut harness = window_with(|s| {
            s.theme = theme;
            s.zoom = 1.25;
            s.larger_text = larger;
        });
        let track = plugin_track(&mut harness, sounder_fm6::ID);
        let (index, rect) = longest_menu(&harness, track);
        let cut = cut_steps(&mut harness, track, (index, rect));
        assert!(cut.is_empty(), "{theme:?}: {cut:?}");
        let steps = steps_of(&harness, track, index);
        click_at(&mut harness, rect.center(), Modifiers::NONE);
        frames(&mut harness, 3);
        let screen = harness.ctx.content_rect();
        let list = sizes_in(&harness, screen).into_iter();
        let list: Vec<_> = list.filter(|t| steps.contains(&t.0.as_str())).collect();
        assert!(list.len() >= 5, "{theme:?}: {list:?}");
        assert!(list.iter().all(|(_, _, cut)| !cut), "{theme:?}: {list:?}");
        for (text, place) in texts_in(&harness, screen) {
            if steps.contains(&text.as_str()) {
                assert!(screen.contains_rect(place), "{text}: {place:?}");
            }
        }
    }
}

/// RP-5: the small menus of Sketch can cut a name. The menu keeps its place, and its tooltip
/// has the full name.
#[test]
fn the_tooltip_has_the_full_name_of_a_cut_step() {
    let mut harness = window_with(|s| {
        s.zoom = 1.25;
        s.larger_text = true;
    });
    let track = plugin_track(&mut harness, sounder_sketch::ID);
    let (index, rect) = longest_menu(&harness, track);
    let cut = cut_steps(&mut harness, track, (index, rect));
    let step = *cut.first().expect("a name that is cut");
    controller_mut(&mut harness)
        .set_instrument_param(track, index, step as f32)
        .unwrap();
    let moved = Event::PointerMoved(rect.center());
    harness.input_mut().events.push(moved);
    let name = format!(": {}", steps_of(&harness, track, index)[step]);
    wait_for(&mut harness, "the full name in the tooltip", |h| {
        let texts = texts_in(h, h.ctx.content_rect());
        texts.iter().any(|(text, _)| text.ends_with(&name))
    });
}

/// RP-6: a hint of the window has the color of the hint token.
#[test]
fn a_hint_has_the_contrast_of_a_text() {
    const HINT: &str = "Select an item to see where it goes.";
    for theme in THEMES {
        let harness = window_with(|s| {
            s.theme = theme;
            s.zoom = 1.25;
        });
        let palette = theme::Palette::of_ctx(&harness.ctx);
        let ink = harness.output().shapes.iter().find_map(|c| match &c.shape {
            egui::epaint::Shape::Text(text) if text.galley.text().starts_with(HINT) => {
                let color = text.galley.job.sections[0].format.color;
                let own = color != Color32::PLACEHOLDER;
                Some(if own { color } else { text.fallback_color })
            }
            _ => None,
        });
        let ink = ink.expect("the hint shows");
        assert_eq!(ink, palette.hint, "{theme:?}");
        let ratio = theme::contrast(ink, palette.panel);
        assert!(ratio >= 4.5, "{theme:?}: {ratio:.2}");
    }
}

/// A text of a knob: the text, the font size, and if it is cut.
type KnobText = (String, f32, bool);

/// The size of a knob cell and its texts.
type Knob = (Vec2, Vec<KnobText>);

/// Give the texts of the knob at `rect`, its name and its value: the text, the font size,
/// and if it is cut.
fn knob_texts(harness: &Window, rect: Rect) -> Vec<KnobText> {
    // A text starts in the cell. The mark of a knob starts under the name.
    let texts = sizes_in(harness, rect.expand(0.5));
    assert!(texts.len() >= 2, "{rect:?}: {texts:?}");
    texts
}

/// RP-23: the names and the values of the knobs follow "Larger text" in the open window, in
/// the synths and in a device. A text that fits at the default size is not cut, and the
/// cells keep their size.
#[test]
fn the_knob_texts_follow_larger_text() {
    let mut large = crate::settings::Settings::default();
    large.zoom = 1.25;
    let default = large.clone();
    large.larger_text = true;
    let mut harness = window_with(|s| s.zoom = 1.25);
    let mut between = 0;
    each_synth(&mut harness, |harness, track, synth| {
        // The home page of Workstation has no knobs.
        if synth == sounder_workstation::ID {
            synth_ui::set_plugin_page(&harness.ctx, track, 1);
        }
        // The low device panel has the small knobs of MDRC: they have no room for a larger name.
        let is_mdrc = synth == sounder_mdrc::ID;
        if is_mdrc {
            harness.set_size(Vec2::new(1_900.0, 1_000.0));
            frames(harness, 3);
            click_exact(harness, "Open as a tab");
            frames(harness, 3);
        }
        let all = |harness: &Window| -> Vec<Knob> {
            let knobs = if is_mdrc {
                super::mdrc_large::knobs_in(harness, harness.ctx.content_rect())
            } else {
                panel_knobs(harness)
            };
            let knobs = knobs.into_iter();
            knobs
                .map(|rect| (rect.size(), knob_texts(harness, rect)))
                .collect()
        };
        settings::apply_interface(&harness.ctx, &default);
        frames(harness, 4);
        let before = all(harness);
        settings::apply_interface(&harness.ctx, &large);
        frames(harness, 4);
        let after = all(harness);
        assert!(before.len() >= 4, "{synth}");
        let mut larger = 0;
        for (cell, texts) in &before {
            // A larger text can move a knob to the part of the panel that scrolls.
            let same = |new: &&Knob| (&new.1[0].0, &new.1[1].0) == (&texts[0].0, &texts[1].0);
            let Some((new_cell, new)) = after.iter().find(same) else {
                continue;
            };
            assert!((*new_cell - *cell).length() < 0.5, "{synth}: {texts:?}");
            for (old, new) in texts.iter().zip(new).take(2) {
                assert!(
                    new.1 >= old.1 && new.1 <= old.1 + 2.0,
                    "{synth}: {old:?} {new:?}"
                );
                assert_eq!(old.2, new.2, "{synth}: {old:?} {new:?}");
            }
            let extra = new[0].1 - texts[0].1;
            larger += usize::from(extra > 1.2);
            between += usize::from(extra > 0.0 && extra < 1.2);
        }
        // Eight of the knobs of FM6 are in the low cells of the level strip.
        assert!(larger >= 3, "{synth}: {larger} of {}", before.len());
    });
    assert!(
        between > 0,
        "a name that fits only at a size between the two"
    );
}

/// RP-23: a macro name that does not fit is cut, and the tooltip of the knob has all of it.
#[test]
fn the_tooltip_has_the_full_name_of_a_cut_knob() {
    const NAME: &str = "A long name of a macro";
    let mut harness = window_with(|s| {
        s.zoom = 1.25;
        s.larger_text = true;
    });
    let track = builtin_track(&mut harness, InstrumentKind::Rack);
    let live = controller_mut(&mut harness);
    let owner = sounder_model::RackOwner::Instrument(track);
    live.rename_macro(owner, 0, NAME).unwrap();
    frames(&mut harness, 3);
    let rect = rects_of(&harness, NAME)[0];
    let name = knob_texts(&harness, rect).swap_remove(0);
    assert!(name.0 == NAME && name.2, "{name:?}");
    let moved = Event::PointerMoved(rect.center());
    harness.input_mut().events.push(moved);
    wait_for(&mut harness, "the full name in the tooltip", |h| {
        let texts = texts_in(h, h.ctx.content_rect());
        texts
            .iter()
            .any(|(text, _)| text.starts_with(&format!("{NAME}: ")))
    });
}
