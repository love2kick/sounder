//! Window tests of phase 144: the lines of the window that move with the music.

use eframe::egui::epaint::Shape;

use sounder_engine::Source as PlaySource;

use super::settings::Tab;
use super::settings_tabs::{open_tab, settings_rect};
use super::*;
use crate::gui::line_light::{Glow, color};
use crate::settings::{Accent, LightMode, LineLight, Settings, Theme};

type Window = Harness<'static, SounderApp>;

/// Give the brightest color of the lines with the settings of the window.
fn bright(harness: &Window) -> Color32 {
    let saved = harness.state().settings.saved();
    let level = saved.line_light.strength;
    color(Glow { level, bar: 1 }, saved)
}

/// Give the lines and the frames with `color`: their places and widths.
fn lines_with(harness: &Window, color: Color32) -> Vec<Rect> {
    let shapes = harness.output().shapes.iter();
    shapes
        .filter_map(|clipped| {
            let (rect, own) = match &clipped.shape {
                Shape::LineSegment { points, stroke } => {
                    (Rect::from_two_pos(points[0], points[1]), stroke.color)
                }
                Shape::Rect(rect) if rect.stroke.width > 0.0 => (rect.rect, rect.stroke.color),
                _ => return None,
            };
            (own == color).then_some(rect)
        })
        .collect()
}

/// Give all shapes of the window as text, without the times of the meters.
fn picture(harness: &Window) -> Vec<String> {
    let shapes = harness.output().shapes.iter();
    shapes.map(|clipped| format!("{clipped:?}")).collect()
}

/// Play the arrangement at the start of a bar: the brightest moment. The
/// position stands still, so each frame has the same light.
fn play_bar(harness: &mut Window) {
    controller_mut(harness).report_source_for_tests(PlaySource::Arrangement, true, 0.0);
    frames(harness, 3);
}

fn stop(harness: &mut Window) {
    controller_mut(harness).report_source_for_tests(PlaySource::Arrangement, false, 0.0);
}

fn delay(harness: &Window) -> Duration {
    harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

/// G-1, G-3, G-8: the lines between the parts move in each view, theme and
/// size. The timeline grid, the displays and the devices do not. After the
/// stop the picture is the same as before, and the window sleeps.
#[test]
fn the_lines_move_in_each_view_and_theme_and_go_back() {
    for (theme, zoom, accent) in [
        (Theme::Dark, 1.0, Accent::Blue),
        (Theme::Light, 1.25, Accent::Amber),
        (Theme::HighContrast, 1.0, Accent::Pink),
    ] {
        let mut harness = window_with(|saved| {
            (saved.theme, saved.zoom, saved.accent) = (theme, zoom, accent);
            saved.line_light.strength = 1.0;
        });
        for view in [View::Session, View::Arrangement, View::Mixer] {
            let name = format!("{theme:?} {view:?}");
            harness.state_mut().view = view;
            frames(&mut harness, 3);
            wait_for(&mut harness, "a quiet window", |h| {
                delay(h) > Duration::from_secs(1)
            });
            let skin = harness.ctx.global_style().visuals.widgets.noninteractive;
            let still = lines_with(&harness, skin.bg_stroke.color);
            let light = bright(&harness);
            assert_eq!(lines_with(&harness, light), [], "{name}");

            play_bar(&mut harness);
            // A second start in half a second begins without light.
            wait_for(&mut harness, "the light", |h| {
                !lines_with(h, light).is_empty()
            });
            let moving = lines_with(&harness, light);
            assert!(moving.len() >= 10, "{name}: {}", moving.len());
            for rect in &moving {
                assert!(still.contains(rect), "{name}: {rect:?} is a new line");
            }
            let style = harness.ctx.global_style();
            assert_eq!(
                style.visuals.widgets.noninteractive, skin,
                "menus are still"
            );
            assert!(style.visuals.widgets.noninteractive.bg_stroke.color != light);

            stop(&mut harness);
            frames(&mut harness, 1);
            assert!(
                delay(&harness) < Duration::from_millis(100),
                "{name}: fades"
            );
            wait_for(&mut harness, "the end of the light", |h| {
                delay(h) > Duration::from_secs(1)
            });
            assert_eq!(lines_with(&harness, skin.bg_stroke.color), still, "{name}");
        }
    }
}

/// G-1: the frames of the device boxes and the menus keep the skin color.
#[test]
fn the_devices_and_the_menus_stand_still() {
    let mut harness = window_with(|saved| saved.line_light.strength = 1.0);
    frames(&mut harness, 3);
    play_bar(&mut harness);
    let light = bright(&harness);
    let screen = harness.ctx.content_rect();
    let bar = rects_of(&harness, "Hide")[0];
    let devices = Rect::from_min_max(
        egui::pos2(262.0, bar.bottom() + 8.0),
        screen.max - egui::vec2(0.0, 60.0),
    );
    let inside = |rect: &&Rect| devices.contains_rect(**rect);
    let moving = lines_with(&harness, light);
    assert_eq!(moving.iter().filter(inside).count(), 0, "{moving:?}");
    let count = moving.len();
    click_exact(&mut harness, "View");
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "Moving lines"));
    let open = lines_with(&harness, light).len();
    assert!(open <= count, "the menu has no moving line: {open} {count}");
}

/// G-3, G-8: with "Off" the picture while playing has the lines of the skin,
/// and no frame more than before.
#[test]
fn off_gives_the_picture_without_the_light() {
    let mut off = window_with(|saved| saved.line_light.set_mode(LightMode::Off));
    frames(&mut off, 3);
    let light = bright(&off);
    let before = lines_with(
        &off,
        off.ctx
            .global_style()
            .visuals
            .widgets
            .noninteractive
            .bg_stroke
            .color,
    );
    play_bar(&mut off);
    assert_eq!(lines_with(&off, light), []);
    let skin = off
        .ctx
        .global_style()
        .visuals
        .widgets
        .noninteractive
        .bg_stroke
        .color;
    assert_eq!(lines_with(&off, skin), before);
    // The light changes only colors: the shapes of a bright picture without
    // the moving lines are the shapes of the picture with "Off".
    let mut on = window_with(|saved| saved.line_light.strength = 1.0);
    frames(&mut on, 3);
    play_bar(&mut on);
    let places = |h: &Window| -> Vec<(String, Rect)> { texts_in(h, h.ctx.content_rect()) };
    assert_eq!(places(&on), places(&off), "nothing changes its place");
    stop(&mut off);
    frames(&mut off, 1);
    let one = picture(&off);
    frames(&mut off, 1);
    assert_eq!(picture(&off), one, "no fade");
}

/// G-3: the View menu and the command palette turn the light on and off. The
/// mode stays.
#[test]
fn the_view_menu_and_the_palette_turn_the_light_off_and_on() {
    let mut harness = window_with(|saved| saved.line_light.set_mode(LightMode::Breathing));
    let mode = |h: &Window| h.state().settings.saved().line_light.mode;
    frames(&mut harness, 2);
    click_exact(&mut harness, "View");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Moving lines");
    frames(&mut harness, 2);
    assert_eq!(mode(&harness), LightMode::Off);
    assert!(shows_text(&harness, "The lines of the window stand still."));
    press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 3);
    let typed = egui::Event::Text("moving lines".into());
    play(&mut harness, vec![vec![typed]].into());
    frames(&mut harness, 3);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(mode(&harness), LightMode::Breathing);
}

/// Click `label` in the Settings window.
fn choose(harness: &mut Window, label: &str) {
    let window = settings_rect(harness);
    let rect = rects_of(harness, label)
        .into_iter()
        .find(|rect| window.contains_rect(*rect))
        .unwrap_or_else(|| panic!("no {label} in the Settings window"));
    click_at(harness, rect.center(), Modifiers::NONE);
    frames(harness, 3);
}

fn saved_light(harness: &Window) -> LineLight {
    harness.state().settings.saved().line_light
}

/// G-3, G-6: the controls of the tab "Appearance". The first strobe asks, and
/// the preview asks for frames only while it shows.
#[test]
fn the_settings_of_the_lines_have_a_preview_and_a_strobe_warning() {
    for zoom in [1.0, 1.25] {
        let mut harness = window_with(|saved| saved.zoom = zoom);
        open_tab(&mut harness, Tab::Appearance);
        assert_eq!(saved_light(&harness), LineLight::default());
        let area = settings_rect(&harness);
        assert!(delay(&harness) <= Duration::from_millis(40), "it moves");

        choose(&mut harness, "Strobe");
        assert!(shows_text(&harness, "Flashing lines"), "the warning");
        assert_eq!(saved_light(&harness).mode, LightMode::Pulse);
        click_exact(&mut harness, "Cancel");
        frames(&mut harness, 3);
        assert!(!shows_text(&harness, "Flashing lines"));
        assert_eq!(saved_light(&harness).mode, LightMode::Pulse);
        choose(&mut harness, "Strobe");
        click_exact(&mut harness, "Use the strobe");
        frames(&mut harness, 3);
        assert_eq!(saved_light(&harness).mode, LightMode::Strobe);
        choose(&mut harness, "1/2 beat");
        choose(&mut harness, "New color in each bar");
        choose(&mut harness, "Follow the loudness");
        choose(&mut harness, "Breathing");
        choose(&mut harness, "2 bars");
        let light = saved_light(&harness);
        assert_eq!(light.speed, crate::settings::LightSpeed::HalfBeat);
        assert_eq!(light.color, crate::settings::LightColor::EachBar);
        assert!(light.follow_loudness && light.two_bars);
        choose(&mut harness, "Strobe");
        assert_eq!(saved_light(&harness).mode, LightMode::Strobe, "asks once");

        choose(&mut harness, "Off");
        assert_eq!(saved_light(&harness).mode, LightMode::Off);
        wait_for(&mut harness, "a still preview", |h| {
            delay(h) > Duration::from_secs(1)
        });
        choose(&mut harness, "Defaults");
        let light = LineLight {
            strobe_allowed: true,
            ..LineLight::default()
        };
        assert_eq!(saved_light(&harness), light);
        let grown = settings_rect(&harness).size() - area.size();
        assert!(grown.length() < 2.0, "the window keeps its size: {grown:?}");
        open_tab(&mut harness, Tab::General);
        wait_for(&mut harness, "no preview", |h| {
            delay(h) > Duration::from_secs(1)
        });
    }
}

/// G-3: a new installation has the quiet pulse, and "What's new" tells where
/// to turn it off.
#[test]
fn whats_new_tells_how_to_turn_the_light_off() {
    assert_eq!(Settings::default().line_light.mode, LightMode::Pulse);
    let line = WHATS_NEW.lines().find(|line| line.contains("Moving lines"));
    let line = line.expect("a line about the light");
    assert!(line.contains("View") && line.contains("Settings → Appearance"));
}
