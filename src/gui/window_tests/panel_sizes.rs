//! Window tests with the fonts of the system, as in the real window: the panels keep
//! their size (RR-1) and the symbols have a glyph. Also the menu of the "+" at the end of
//! the device chain (RR-7).

use std::sync::Arc;

use egui_system_font_provider::SystemFontProvider;

use super::mixer::Window;
use super::*;

/// Give the window at the display scale `scale` with the same fonts as the program: a
/// symbol can be wider than in the fonts of `egui`.
fn real_window(scale: f32) -> Window {
    let harness = window_with(|saved| saved.zoom = scale);
    fonts::add_symbol_font(&harness.ctx);
    harness
        .ctx
        .add_font_provider(Arc::new(SystemFontProvider::new()));
    harness
}

/// The width of the browser.
fn browser_width(harness: &Window) -> f32 {
    let rect = harness.state().browser.rect();
    rect.expect("the browser shows").width()
}

/// RR-1: the browser got 1 point wider in each frame, because the search field left too
/// little room for its two buttons.
#[test]
fn the_browser_keeps_its_width_at_each_scale() {
    for scale in [1.0, 1.25, 1.5, 1.75] {
        let mut harness = real_window(scale);
        frames(&mut harness, 5);
        let before = browser_width(&harness);
        frames(&mut harness, 60);
        let after = browser_width(&harness);
        assert!((after - before).abs() < 0.1, "{scale}: {before} -> {after}");
        let area = list(&harness);
        for label in ["✕", "⟳"] {
            let rects = rects_of(&harness, label);
            assert!(rects.iter().any(|r| area.contains_rect(*r)), "{label}");
        }
    }
}

/// The place of the browser.
fn list(harness: &Window) -> Rect {
    harness.state().browser.rect().expect("the browser shows")
}

/// The agent panel and the devices next to the clip editor keep their width too.
#[test]
fn the_views_next_to_the_panels_keep_their_place() {
    let mut harness = real_window(1.25);
    harness.state_mut().agents.show_panel = true;
    frames(&mut harness, 10);
    let place = |h: &Window| h.state().layout_rects;
    let before = place(&harness);
    frames(&mut harness, 60);
    assert_eq!(place(&harness), before);
}

/// Content that is too wide does not make a sized panel wider.
#[test]
fn wide_content_does_not_push_a_sized_panel() {
    let ctx = egui::Context::default();
    let mut widths = Vec::new();
    for _ in 0..10 {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let panel = egui::Panel::left("wide")
                .resizable(true)
                .default_size(200.0);
            let shown = crate::gui::line_light::show_sized_panel(panel, ui, |ui| {
                let wide = Vec2::new(ui.available_width() + 5.0, 10.0);
                ui.allocate_space(wide);
            });
            widths.push(shown.response.rect.width());
        });
        output.textures_delta.clear();
    }
    assert!(widths.iter().all(|w| *w == widths[0]), "{widths:?}");
}

/// The symbols in the texts of the code files in `folder` and below it, without the tests.
fn symbols_below(folder: &std::path::Path, found: &mut std::collections::BTreeSet<char>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.contains("tests") {
            continue;
        }
        if path.is_dir() {
            symbols_below(&path, found);
        } else if name.ends_with(".rs") || name.ends_with(".txt") {
            let text = std::fs::read_to_string(&path).unwrap();
            let code = text.lines().filter(|l| !l.trim_start().starts_with("//"));
            // The blocks from the arrows on: before them are the letters and the dashes.
            found.extend(code.flat_map(str::chars).filter(|c| *c >= '\u{2190}'));
        }
    }
}

/// Each symbol of the window has a glyph without the fonts of the system. Some systems do not
/// have these symbols, and then a button was an empty box.
#[test]
fn each_symbol_of_the_window_has_a_glyph() {
    let mut symbols = std::collections::BTreeSet::new();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for folder in ["src", "crates/sounder-ui/src"] {
        symbols_below(&root.join(folder), &mut symbols);
    }
    assert!(symbols.contains(&'⏻') && symbols.len() > 30, "{symbols:?}");
    let mut harness = window();
    fonts::add_symbol_font(&harness.ctx);
    frames(&mut harness, 2);
    for font in [
        egui::FontId::proportional(14.0),
        egui::FontId::monospace(14.0),
    ] {
        let missing: String = (symbols.iter())
            .filter(|symbol| !harness.ctx.fonts_mut(|f| f.has_glyph(&font, **symbol)))
            .collect();
        assert_eq!(missing, "", "add them to scripts/make-symbol-font.py");
    }
}

/// RR-7: a click and a right-click on the large "+" open the effect menu, and an effect of
/// the menu goes to the end of the chain.
#[test]
fn the_plus_of_the_chain_opens_its_menu() {
    for button in [PointerButton::Primary, PointerButton::Secondary] {
        let mut harness = window_with(|saved| saved.show_browser = false);
        frames(&mut harness, 5);
        let plus = *rects_of(&harness, "+").last().expect("the chain has a +");
        let steps = controller(&harness).history_depth();
        play(
            &mut harness,
            ui_driver::click_events(plus.center(), button, Modifiers::NONE, 1),
        );
        frames(&mut harness, 5);
        // One menu, not two on top of each other.
        assert_eq!(rects_of(&harness, "Limiter").len(), 1, "{button:?}");
        click_exact(&mut harness, "Limiter");
        frames(&mut harness, 5);
        assert_eq!(controller(&harness).history_depth(), steps + 1);
        // An effect of a menu counts as used, as one from the browser does.
        let saved = harness.state().settings.saved();
        assert_eq!(saved.recent, ["effect:limiter"]);
        assert!(rects_of(&harness, "Auto pan").is_empty(), "the menu closes");
    }
}

/// A second click on the "+" closes its menu.
#[test]
fn a_second_click_on_the_plus_closes_the_menu() {
    let mut harness = window_with(|saved| saved.show_browser = false);
    frames(&mut harness, 5);
    let plus = *rects_of(&harness, "+").last().expect("the chain has a +");
    for shown in [1, 0] {
        click_at(&mut harness, plus.center(), Modifiers::NONE);
        frames(&mut harness, 5);
        assert_eq!(rects_of(&harness, "Limiter").len(), shown);
    }
}

/// The Devices tab with a synth is very low in the smallest window: no part of it asks for a
/// negative size (a debug build stops then).
#[test]
fn a_low_devices_tab_has_no_negative_size() {
    // Without the browser the rail of the sources has room. The Workstation has a display
    // above the rail.
    let mut harness = window_with(|s| s.show_browser = false);
    let track = plugin_track(&mut harness, sounder_workstation::ID);
    let ctx = harness.ctx.clone();
    for size in [Vec2::new(640.0, 420.0), Vec2::new(1000.0, 420.0)] {
        harness.set_size(size);
        for height in [120.0, 160.0] {
            harness.state_mut().set_panel_height(&ctx, height);
            for page in 0..6 {
                synth_ui::set_plugin_page(&ctx, track, page);
                frames(&mut harness, 3);
            }
        }
    }
    let height = harness.state().layout_rects.1.height();
    assert!(height < 200.0, "the tab is low: {height}");
}
