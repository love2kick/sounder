//! Window tests of the room in the window (phase 133): the detail area that
//! hides, the mixer that fits, and the pages of the step view.

use super::*;
use crate::controller::{InstrumentChoice, NewTrack};

/// The ticks of a bar in 4/4.
const BAR: f64 = 3840.0;

/// The ticks of a step of 1/16.
const STEP: f64 = 240.0;

/// Make a window with a drum track and a timeline clip of 8 bars. The kick is
/// on each beat, the snare on two beats of the bars 1 to 4, the hat on each
/// second step of bar 6. The clip is open in its own tab.
pub(super) fn step_window() -> (Harness<'static, SounderApp>, ClipRef, TrackId) {
    let mut harness = window();
    let live = controller_mut(&mut harness);
    let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let track = live.add_track(NewTrack::Midi(Some(drums)), None).unwrap();
    let clip = live
        .insert_timeline_midi_clip(track, 0.0, 8.0 * BAR)
        .unwrap();
    let clip = ClipRef::Timeline(clip);
    let pads = live.pad_notes(track).unwrap();
    let hit = |pad: usize, step: usize| {
        sounder_model::Note::new(step as f64 * STEP, STEP * 0.5, pads[pad], 100)
    };
    let mut notes: Vec<_> = (0..128).step_by(4).map(|step| hit(0, step)).collect();
    notes.extend((4..64).step_by(8).map(|step| hit(1, step)));
    notes.extend((80..96).step_by(2).map(|step| hit(2, step)));
    live.set_notes(clip, notes, "Notes").unwrap();
    frames(&mut harness, 3);
    harness.state_mut().editor.open(clip);
    harness
        .state_mut()
        .tabs
        .set_active(tabs::clip_tab(clip), false);
    frames(&mut harness, 3);
    (harness, clip, track)
}

/// Tell if the detail area shows only its bar.
fn hidden(harness: &Harness<'static, SounderApp>) -> bool {
    let panel = harness.state().layout_rects.1;
    let bar = !rects_of(harness, "Show the detail area").is_empty();
    assert_eq!(bar, panel.height() < 30.0, "{panel:?}");
    bar
}

/// Double-click at `at` with the primary button.
pub(super) fn double_click(harness: &mut Harness<'static, SounderApp>, at: Pos2) {
    // A frame of the test takes a quarter of a second.
    (harness.ctx).options_mut(|o| o.input_options.max_double_click_delay = 0.6);
    let events = ui_driver::click_events(at, PointerButton::Primary, Modifiers::NONE, 2);
    play(harness, events);
}

/// Turn the wheel at `at` by `delta` points and let the scroll end.
pub(super) fn wheel(harness: &mut Harness<'static, SounderApp>, at: Pos2, delta: Vec2) {
    let events = vec![
        Event::PointerMoved(at),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ];
    play(harness, VecDeque::from([events]));
    frames(harness, 20);
}

/// Phase 133 (A4): the "Hide" button, a double-click on the top border and
/// Ctrl+Alt+L hide the detail area. A click on the bar and the keys show it
/// with its old height. The second click of a double-click changes no knob.
#[test]
fn the_detail_area_hides_and_comes_back() {
    let (mut harness, _) = midi_window();
    let keys = Modifiers::COMMAND | Modifiers::ALT;
    for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 2);
        assert!(!hidden(&harness));
        let (view, panel) = harness.state().layout_rects;
        click_exact(&mut harness, "Hide");
        frames(&mut harness, 2);
        assert!(hidden(&harness));
        let (full, bar) = harness.state().layout_rects;
        assert!(full.height() > view.height() + panel.height() - 40.0);
        assert!(shows_text(&harness, "Devices hidden"));
        let texts = texts_in(&harness, bar);
        assert!(texts.iter().any(|(t, _)| t.contains("MIDI")), "{texts:?}");

        let before = controller(&harness).history_labels().0.len();
        double_click(&mut harness, Pos2::new(bar.left() + 60.0, bar.center().y));
        frames(&mut harness, 3);
        assert!(!hidden(&harness));
        assert_eq!(harness.state().layout_rects.1, panel, "the old height");
        assert_eq!(controller(&harness).history_labels().0.len(), before);

        double_click(&mut harness, Pos2::new(panel.center().x, panel.top()));
        frames(&mut harness, 2);
        assert!(hidden(&harness), "a double-click on the border");
        press_key(&mut harness, Key::L, keys);
        frames(&mut harness, 2);
        assert!(!hidden(&harness));
        press_key(&mut harness, Key::L, keys);
        frames(&mut harness, 2);
        assert!(hidden(&harness));
        press_key(&mut harness, Key::L, keys);
        frames(&mut harness, 2);
    }
}

/// Phase 133 (A4): each kind of view tab keeps its state and its height. The
/// mixer and a clip tab start with a hidden area.
#[test]
fn each_kind_of_view_tab_keeps_its_detail_area() {
    let (mut harness, _) = midi_window();
    let ctx = harness.ctx.clone();
    let show = |harness: &mut Harness<'static, SounderApp>, view| {
        harness.state_mut().view = view;
        frames(harness, 3);
    };
    harness.state_mut().set_panel_height(&ctx, 240.0);
    show(&mut harness, View::Mixer);
    assert!(hidden(&harness));
    show(&mut harness, View::Session);
    assert!(!hidden(&harness));
    assert_eq!(harness.state().detail_state().height, 360.0);
    // A drag of the border changes only the height for the Session view.
    let panel = harness.state().layout_rects.1;
    let border = Pos2::new(panel.center().x, panel.top());
    drag(&mut harness, border, border - egui::vec2(0.0, 60.0));
    frames(&mut harness, 2);
    let session = harness.state().layout_rects.1.height();
    assert!((session - 420.0).abs() < 8.0, "{session}");
    show(&mut harness, View::Arrangement);
    assert!((harness.state().layout_rects.1.height() - 240.0).abs() < 1.0);
    show(&mut harness, View::Session);
    assert!((harness.state().layout_rects.1.height() - session).abs() < 1.0);
    open_clip_tab(&mut harness, ClipRef::Timeline(ClipId(1)));
    frames(&mut harness, 2);
    assert!(hidden(&harness), "a clip tab uses the full window");
    // The clip is in its tab: "Clip" does not open the area, "Devices" does.
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 2);
    assert!(hidden(&harness));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 2);
    assert!(!hidden(&harness));
}

/// Phase 133 (A4): the selection of a track leaves a hidden area hidden. A
/// click on a device, a jump to a knob and a new track open it.
#[test]
fn actions_that_need_the_detail_area_open_it() {
    use sounder_model::{AutomationTarget, DeviceKind};
    let (mut harness, tracks) = midi_window();
    let choice = crate::controller::DeviceChoice::Builtin(DeviceKind::Eq);
    let target = ChannelTarget::Track(tracks[1]);
    let device = controller_mut(&mut harness)
        .insert_device(target, None, &choice)
        .unwrap();
    harness.state_mut().view = View::Mixer;
    frames(&mut harness, 4);
    assert!(hidden(&harness));
    let name = format!("{} ", tracks[1]);
    let title = |harness: &Harness<'static, SounderApp>| {
        let texts = texts_in(harness, harness.state().layout_rects.0);
        texts
            .into_iter()
            .find(|(t, _)| t.starts_with(&name))
            .unwrap()
            .1
    };
    let at = title(&harness).center();
    click_at(&mut harness, at, Modifiers::NONE);
    assert_eq!(harness.state().selected_track, Some(tracks[1]));
    assert!(hidden(&harness), "a selection opens nothing");
    let texts = texts_in(&harness, harness.state().layout_rects.1);
    assert!(texts.iter().any(|(t, _)| t.starts_with(&name)), "{texts:?}");

    let strip = title(&harness).x_range().expand(20.0);
    let effect = *rects_of(&harness, "EQ")
        .iter()
        .find(|rect| strip.contains(rect.left()))
        .expect("the effect in the strip");
    click_at(&mut harness, effect.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!hidden(&harness), "a click on a device");

    harness.state_mut().set_detail_hidden(true);
    frames(&mut harness, 2);
    let knob = AutomationTarget::Device(device, 0);
    knob_link::go(&harness.ctx, target, knob, egui::Color32::RED);
    frames(&mut harness, 3);
    assert!(!hidden(&harness), "a jump to a knob");

    harness.state_mut().set_detail_hidden(true);
    frames(&mut harness, 2);
    let events = ui_driver::click_events(
        Pos2::new(900.0, 600.0),
        PointerButton::Secondary,
        Modifiers::NONE,
        1,
    );
    play(&mut harness, events);
    let count = controller(&harness).project().tracks().len();
    click_label(&mut harness, "Add MIDI track");
    frames(&mut harness, 2);
    // The strips have this text too: the menu is on top.
    let item = nearest_rect(&harness, "No instrument", Pos2::new(1100.0, 640.0));
    click_at(&mut harness, item.center(), Modifiers::NONE);
    frames(&mut harness, 4);
    assert_eq!(controller(&harness).project().tracks().len(), count + 1);
    assert!(!hidden(&harness), "a new track");
}

/// Phase 133 (A4): the view of a project keeps the hidden areas. A view of an
/// older version has only the height.
#[test]
fn a_project_view_keeps_the_states_of_the_detail_area() {
    use crate::project_views::ProjectView;
    let (mut harness, _) = midi_window();
    harness.state_mut().set_detail_hidden(true);
    let view = harness.state().project_view();
    harness.state_mut().set_detail_hidden(false);
    frames(&mut harness, 2);
    harness.state_mut().restore_details(&view);
    frames(&mut harness, 2);
    assert!(hidden(&harness));
    let old = ProjectView {
        detail_height: 240.0,
        ..ProjectView::default()
    };
    harness.state_mut().restore_details(&old);
    frames(&mut harness, 2);
    assert!(!hidden(&harness));
    assert!((harness.state().layout_rects.1.height() - 240.0).abs() < 1.0);
}

/// Phase 133 (A4): a device box is as high as its content, not as its panel.
#[test]
fn a_device_box_has_the_height_of_its_content() {
    let (mut harness, tracks) = midi_window();
    let choice = crate::controller::DeviceChoice::Builtin(sounder_model::DeviceKind::Glue);
    let channel = ChannelTarget::Track(tracks[0]);
    let device = controller_mut(&mut harness)
        .insert_device(channel, None, &choice)
        .unwrap();
    harness.state_mut().devices.select_device(channel, device);
    let ctx = harness.ctx.clone();
    let mut box_heights = Vec::new();
    for height in [360.0, 520.0] {
        harness.state_mut().set_panel_height(&ctx, height);
        frames(&mut harness, 4);
        let panel = harness.state().layout_rects.1;
        let mix = rects_of(&harness, "Mix")
            .into_iter()
            .find(|r| panel.contains_rect(*r))
            .unwrap();
        // The smallest frame around the "Mix" knob is the box of the device.
        let frame = (harness.output().shapes.iter())
            .filter_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Rect(rect) if rect.stroke.width > 0.0 => Some(rect.rect),
                _ => None,
            })
            .filter(|rect| rect.contains_rect(mix) && rect.width() > 300.0)
            .min_by(|a, b| a.area().total_cmp(&b.area()))
            .expect("the box of the device");
        box_heights.push(frame.height());
    }
    assert!(
        (box_heights[0] - box_heights[1]).abs() < 1.0,
        "{box_heights:?}"
    );
}

/// Phase 143 (M-9): with the devices and the clip side by side, the rows and the
/// steps of the clip editor stay left of the devices, and each control of the
/// rows stays in reach.
#[test]
fn the_clip_editor_stays_out_of_the_devices_side_by_side() {
    let (mut harness, clip, track) = step_window();
    harness.state_mut().view = View::Arrangement;
    harness
        .state_mut()
        .tabs
        .set_active(ViewTab::Arrangement, false);
    harness.state_mut().editor.open(clip);
    harness.set_size(Vec2::new(1700.0, 1000.0));
    for (part, zoom) in [(0.4, 1.0), (0.6, 1.0), (0.4, 1.04)] {
        for piano_roll in [false, true] {
            harness.ctx.set_zoom_factor(zoom);
            harness.state_mut().update_settings(move |s| {
                s.side_by_side = true;
                s.side_part = part;
            });
            harness.state_mut().select_track(track);
            harness.state_mut().show_detail(DetailTab::Clip);
            frames(&mut harness, 4);
            let mode = if piano_roll { "Piano roll" } else { "Steps" };
            click_exact(&mut harness, mode);
            frames(&mut harness, 2);
            let editor = harness.state().editor_rect.expect("the editor shows");
            let panel = harness.state().layout_rects.1;
            assert!(editor.right() < panel.right() - 100.0, "side by side");
            let texts = texts_in(&harness, panel);
            assert_eq!(overlaps(&texts), [], "{part} {piano_roll}");
            let mut names = vec!["Snap", "Quantize", "Transform", "Generate…", "…", "Loop"];
            if !piano_roll {
                names.push("Pattern ⏷");
            }
            for name in names {
                let rect = *(rects_of(&harness, name).iter())
                    .find(|r| panel.contains(r.center()))
                    .unwrap_or_else(|| panic!("{name}"));
                assert!(
                    editor.contains_rect(rect),
                    "{part} {piano_roll}: {name} {rect:?} in {editor:?}"
                );
            }
        }
    }
}

/// Open the J-Core demo in the Mixer in a window of `size`.
pub(super) fn jcore_mixer(size: Vec2) -> Harness<'static, SounderApp> {
    let dir = crate::demo::find_dir().expect("the source tree has the demo");
    let song = dir.join("jcore/neon_sakura_overdrive.sounder");
    let mut controller = offline_controller();
    controller
        .open_template(&song, "J-Core")
        .expect("the song opens");
    controller.stop_autosave();
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(controller, saved, View::Mixer);
    harness.set_size(size);
    frames(&mut harness, 5);
    harness
}

/// The vertical faders that show, from the left.
pub(super) fn faders(harness: &Harness<'static, SounderApp>) -> Vec<Rect> {
    let view = harness.state().layout_rects.0;
    let mut faders: Vec<Rect> = (controls(harness).into_iter())
        .filter(|(_, role, rect)| {
            *role == egui::Role::Slider && rect.height() > 100.0 && view.contains_rect(*rect)
        })
        .map(|(_, _, rect)| rect)
        .collect();
    faders.sort_by(|a, b| a.left().total_cmp(&b.left()));
    faders
}

/// Phase 133 (A5), 143 and 150: with "Fit all", all 22 channels of the J-Core
/// demo show at 1900 × 1000 points, with the browser. The faders have one height and one
/// top. The other themes keep the strips whole, an interface of 125 % too: then
/// the tracks scroll.
#[test]
fn all_channels_of_a_large_song_show() {
    let mut harness = jcore_mixer(Vec2::new(1900.0, 1000.0));
    click_exact(&mut harness, "Fit all");
    frames(&mut harness, 3);
    let project = controller(&harness).project();
    let channels = project.tracks().len() + project.returns().len() + 1;
    assert_eq!(channels, 22);
    let first = faders(&harness);
    assert_eq!(first.len(), channels);
    assert!(first.iter().all(|r| r.y_range() == first[0].y_range()));
    let view = harness.state().layout_rects.0;
    for theme in [Theme::Light, Theme::HighContrast, Theme::Dark] {
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 3);
        let same = |(a, b): (&Rect, &Rect)| (a.left() - b.left()).abs() < 1.0;
        let shown = faders(&harness);
        assert!(shown.iter().zip(&first).all(same), "{theme:?}: {shown:?}");
        assert_eq!(shown.len(), channels);
        assert_eq!(overlaps(&texts_in(&harness, view)), [], "{theme:?}");
    }
    harness.ctx.set_zoom_factor(1.25);
    frames(&mut harness, 5);
    let zoomed = faders(&harness);
    assert!(
        zoomed.len() < channels && zoomed.len() > 12,
        "{}",
        zoomed.len()
    );
    let view = harness.state().layout_rects.0;
    assert_eq!(overlaps(&texts_in(&harness, view)), []);
}

/// Phase 133 (A5): the return tracks and the master stay while the tracks
/// scroll, no strip changes its height, and each strip has one width.
#[test]
fn the_master_and_the_returns_stay_while_the_tracks_scroll() {
    let mut harness = jcore_mixer(SIZE);
    let before = faders(&harness);
    let at = before[1].center();
    let count = before.len();
    wheel(&mut harness, at, egui::vec2(-300.0, 0.0));
    let after = faders(&harness);
    let fixed = |list: &[Rect]| list[list.len() - 3..].to_vec();
    assert_ne!(before, after, "the tracks scroll");
    assert_eq!(fixed(&before), fixed(&after));
    assert!(after.iter().all(|r| r.y_range() == before[0].y_range()));
    wheel(&mut harness, at, egui::vec2(300.0, 0.0));
    assert_eq!(faders(&harness), before);
    // The steps are 2 points wider than a strip in a group and 8 points wider
    // between two groups.
    let steps: Vec<f32> = (before[..count - 3].windows(2))
        .map(|w| w[1].left() - w[0].left())
        .collect();
    let inside = steps.iter().copied().fold(f32::INFINITY, f32::min);
    let width = crate::settings::DEFAULT_STRIP_WIDTH;
    assert_eq!(inside, width + 2.0, "{steps:?}");
    let known = |step: &f32| (step - inside).abs() < 0.1 || (step - inside - 6.0).abs() < 0.1;
    assert!(steps.iter().all(known), "{steps:?}");
}

/// The left edge and the width of the steps, and the center of the row `name`.
pub(super) fn step_grid(
    harness: &Harness<'static, SounderApp>,
    first: usize,
    name: &str,
) -> (f32, f32, f32) {
    step_grid_in(harness, harness.state().layout_rects.0, first, name)
}

/// Do the work of [`step_grid`] for a step view in `area`.
pub(super) fn step_grid_in(
    harness: &Harness<'static, SounderApp>,
    area: Rect,
    first: usize,
    name: &str,
) -> (f32, f32, f32) {
    let texts = texts_in(harness, area);
    let header = texts.iter().find(|(t, _)| t == "Row").unwrap().1;
    let number = |step: usize| {
        let same = |(t, r): &&(String, Rect)| {
            *t == (step + 1).to_string() && (r.center().y - header.center().y).abs() < 6.0
        };
        texts
            .iter()
            .find(same)
            .unwrap_or_else(|| panic!("{step}: {texts:?}"))
            .1
            .left()
            - 2.0
    };
    let left = number(first);
    let width = (number(first + 12) - left) / 12.0;
    let row = (texts.iter())
        .find(|(t, r)| t.starts_with(name) && r.left() < left && r.top() > header.bottom());
    (left, width, row.expect("the row").1.center().y)
}

/// The steps with a note of `pad`.
pub(super) fn pad_steps(
    harness: &Harness<'static, SounderApp>,
    clip: ClipRef,
    track: TrackId,
    pad: usize,
) -> Vec<usize> {
    let live = controller(harness);
    let pitch = live.pad_notes(track).unwrap()[pad];
    let clip = live.midi_clip(clip).unwrap();
    let notes = clip.1.notes().iter().filter(|n| n.pitch == pitch);
    let mut steps: Vec<usize> = notes.map(|n| (n.start / STEP).round() as usize).collect();
    steps.sort_unstable();
    steps
}

/// Phase 133 (A8): a clip of 8 bars shows pages with cells of 14 points or
/// more. A click on each page changes the step under the pointer.
#[test]
fn step_pages_edit_the_step_under_the_pointer() {
    let (mut harness, clip, track) = step_window();
    for bars in ["1", "2", "4"] {
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            settings::apply_theme(&harness.ctx, theme);
            frames(&mut harness, 1);
        }
        let row = rects_of(&harness, "Used rows")[0].center().y;
        let button = (rects_of(&harness, bars).into_iter())
            .find(|r| (r.center().y - row).abs() < 3.0)
            .unwrap();
        click_at(&mut harness, button.center(), Modifiers::NONE);
        let size = 16 * bars.parse::<usize>().unwrap();
        for page in 0..128 / size {
            let bar = format!("Bar {}", page * size / 16 + 1);
            click_exact(&mut harness, &bar);
            frames(&mut harness, 1);
            let first = page * size;
            let (left, width, y) = step_grid(&harness, first, "1 ");
            assert!(width > 13.9, "{bars} bars: {width}");
            let mut want = pad_steps(&harness, clip, track, 0);
            for step in [first + 1, first + size - 1] {
                let x = left + ((step - first) as f32 + 0.5) * width;
                if !harness.state().layout_rects.0.x_range().contains(x + width) {
                    continue; // The page scrolls to the right in a narrow window.
                }
                click_at(&mut harness, Pos2::new(x, y), Modifiers::NONE);
                frames(&mut harness, 1);
                want.push(step);
                want.sort_unstable();
                assert_eq!(
                    pad_steps(&harness, clip, track, 0),
                    want,
                    "{bar} step {step}"
                );
                click_at(&mut harness, Pos2::new(x, y), Modifiers::NONE);
                frames(&mut harness, 1);
                want.retain(|s| *s != step);
                assert_eq!(pad_steps(&harness, clip, track, 0), want);
            }
        }
    }
}

/// Phase 133 (A8): the velocity lane of a later page changes the steps of
/// this page, and the handle at the end of the last page removes steps.
#[test]
fn the_velocity_lane_and_the_step_count_use_the_page() {
    let (mut harness, clip, track) = step_window();
    click_exact(&mut harness, "Bar 8");
    frames(&mut harness, 2);
    let (left, width, y) = step_grid(&harness, 96, "1 ");
    let texts = texts_in(&harness, harness.state().layout_rects.0);
    let lane = texts.iter().find(|(t, _)| t.starts_with("1 · ")).unwrap().1;
    let at = |step: f32, up: f32| Pos2::new(left + (step - 95.5) * width, lane.bottom() + 2.0 - up);
    drag(&mut harness, at(96.0, 10.0), at(124.0, 45.0));
    frames(&mut harness, 2);
    let pitch = controller(&harness).pad_notes(track).unwrap()[0];
    let velocities: Vec<(usize, u8)> = {
        let midi = controller(&harness).midi_clip(clip).unwrap();
        let kick = midi.1.notes().iter().filter(|n| n.pitch == pitch);
        kick.map(|n| ((n.start / STEP).round() as usize, n.velocity))
            .collect()
    };
    let (before, page) = velocities.split_at(24);
    assert!(before.iter().all(|(_, v)| *v == 100), "{velocities:?}");
    assert!(
        page.windows(2).all(|w| w[1].1 > w[0].1),
        "a crescendo: {page:?}"
    );

    // Alt+drag on step 101 (the second kick of the page): 20 points down.
    let kick = |h: &Harness<'static, SounderApp>| {
        let midi = controller(h).midi_clip(clip).unwrap();
        let at = |n: &&sounder_model::Note| n.pitch == pitch && n.start == 100.0 * STEP;
        midi.1.notes().iter().find(at).unwrap().velocity
    };
    let old = kick(&harness);
    let cell = Pos2::new(left + 4.5 * width, y);
    let events = ui_driver::drag_events(cell, cell + egui::vec2(0.0, 20.0), Modifiers::ALT);
    play(&mut harness, events);
    frames(&mut harness, 2);
    assert_eq!(kick(&harness), old.saturating_sub(20).max(1));

    // One group of 4 steps less: the handle is after the last step.
    let end = Pos2::new(left + 32.0 * width + 7.0, y);
    drag(&mut harness, end, end - egui::vec2(4.0 * width, 0.0));
    frames(&mut harness, 2);
    let steps = pad_steps(&harness, clip, track, 0);
    assert_eq!(steps.last(), Some(&120), "{steps:?}");
}

/// Phase 133 (A8): "Follow" turns the page with the song, a page that the user
/// selects stays until then, and no page turns under a pressed button.
#[test]
fn follow_turns_the_step_page_but_not_under_a_drag() {
    let (mut harness, ..) = step_window();
    let play_at = |harness: &mut Harness<'static, SounderApp>, bar: f64| {
        let live = controller_mut(harness);
        live.set_playing_for_tests(false);
        live.locate(bar * BAR);
        live.set_playing_for_tests(true);
        frames(harness, 1);
        // The offline engine reports "stopped" in each frame.
        controller_mut(harness).set_playing_for_tests(true);
    };
    let first = |harness: &Harness<'static, SounderApp>| {
        let texts = texts_in(harness, harness.state().layout_rects.0);
        let header = texts.iter().find(|(t, _)| t == "Len").unwrap().1;
        let numbers = texts.iter().filter(|(_, r)| {
            (r.center().y - header.center().y).abs() < 6.0 && r.left() > header.right()
        });
        let left = numbers.min_by(|a, b| a.1.left().total_cmp(&b.1.left()));
        left.unwrap().0.parse::<usize>().unwrap()
    };
    play_at(&mut harness, 0.5);
    assert_eq!(first(&harness), 1);
    play_at(&mut harness, 4.5);
    assert_eq!(first(&harness), 65, "the page of bar 5");
    click_exact(&mut harness, "Bar 1");
    play_at(&mut harness, 5.0);
    assert_eq!(first(&harness), 1, "the selected page stays");
    let (left, width, y) = step_grid(&harness, 0, "1 ");
    let at = Pos2::new(left + 1.5 * width, y);
    let press = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    harness.input_mut().events.push(Event::PointerMoved(at));
    harness.input_mut().events.push(press(true));
    play_at(&mut harness, 6.5);
    assert_eq!(first(&harness), 1, "no turn under the pressed button");
    harness.input_mut().events.push(press(false));
    play_at(&mut harness, 6.5);
    play_at(&mut harness, 6.5);
    assert_eq!(first(&harness), 97, "the page of bar 7");
}

/// Phase 133 (A8): "Used rows" hides the pads without steps. A row stays
/// while the user clears its last step. The names are whole.
#[test]
fn used_rows_hide_the_pads_without_steps() {
    let (mut harness, clip, track) = step_window();
    let rows = |harness: &Harness<'static, SounderApp>| {
        let view = harness.state().layout_rects.0;
        let texts = texts_in(harness, view);
        let header = texts.iter().find(|(t, _)| t == "Row").unwrap().1;
        let column = header.center().x;
        let mut names: Vec<(String, Rect)> = (texts.into_iter())
            .filter(|(t, r)| {
                r.top() > header.bottom() && (r.center().x - column).abs() < 6.0 && t.contains(' ')
            })
            .collect();
        names.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        names.into_iter().map(|(t, _)| t).collect::<Vec<_>>()
    };
    let all = rows(&harness);
    assert_eq!(all.len(), 16, "{all:?}");
    assert!(all.iter().all(|name| !name.contains('…')), "{all:?}");
    click_exact(&mut harness, "Used rows");
    frames(&mut harness, 2);
    let used = rows(&harness);
    assert_eq!(used, all[13..], "the pads 3, 2 and 1");
    click_exact(&mut harness, "Bar 5");
    frames(&mut harness, 1);
    // The hat has only the steps of bar 6: clear them.
    for step in (80..96).step_by(2) {
        let (left, width, y) = step_grid(&harness, 64, "3 ");
        let x = left + ((step - 64) as f32 + 0.5) * width;
        click_at(&mut harness, Pos2::new(x, y), Modifiers::NONE);
    }
    frames(&mut harness, 2);
    assert_eq!(pad_steps(&harness, clip, track, 2), Vec::<usize>::new());
    assert_eq!(rows(&harness), used, "the row does not jump away");
    click_exact(&mut harness, "Used rows");
    click_exact(&mut harness, "Used rows");
    frames(&mut harness, 2);
    assert_eq!(rows(&harness), all[14..]);
}
