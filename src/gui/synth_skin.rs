//! The skins of the synth panels: one look for each synth, on the same
//! shared widgets.
//!
//! A [`SynthSkin`] is data: the accent colors for the dark and the light
//! theme, the panel fill, the knob style, the knob density, the font of the
//! numbers, the tabs and the header. [`apply`] puts the skin on a part of
//! the window: the knobs, the tabs, the displays and the source rail take
//! the accent from `visuals.selection`, so no widget has a copy for a skin.
//!
//! The colors that [`apply`] sets come from the accent: [`SkinColors::of`]
//! moves the accent to a luminance that keeps a contrast of 3:1 between the
//! panel, the knob arcs and the lines (see the tests).

use std::sync::Arc;

use eframe::egui::{self, Color32, Ui, Visuals};
use sounder_model::{InstrumentKind, InstrumentModel, TrackModel};
pub use sounder_ui::knob::KnobStyle;

pub use super::theme::on_color;
use super::theme::{Palette, accent_color, luminance, with_luminance};
use crate::settings::{Accent, SynthLooks};

/// The tabs of the pages of a synth panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tabs {
    /// One row of tabs.
    Row,
    /// The tabs in module groups with a separator between the groups, and
    /// the signal path at the right (Synth v2).
    Modules,
    /// No tabs: the synth has one page.
    None,
}

/// The preset header of a synth panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Header {
    /// All buttons: presets, tags, Save, Init, Random, A/B, Mutate.
    Full,
    /// The presets, Save, Init and A/B only.
    Compact,
}

/// The hero view of the first page of a synth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hero {
    /// The unison spread of Supernova.
    UnisonSpread,
    /// The one page of Mono with the module frames and the sequencer.
    OnePage,
    /// The operator graph of FM6 with the knobs of the selected operator.
    FmRouting,
    /// The program list, the zone map and the part strips of Workstation.
    Rompler,
}

/// The fill and the frame of a synth panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelStyle {
    /// A fill of its own (dark, light), or `None` for the panel fill of the
    /// theme with a little of the accent.
    pub fill: Option<(Color32, Color32)>,
    /// A frame around each block of a page in place of the separator.
    pub frames: bool,
    /// A line in the accent color along the top of the panel.
    pub top_line: bool,
    /// The part of the accent in a panel without a fill of its own.
    pub tint: f32,
}

/// The look of one synth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SynthSkin {
    /// The name of the synth.
    pub name: &'static str,
    /// The code of the instrument badge in the track headers (2 or 3 letters).
    pub code: &'static str,
    /// The accent color (dark theme, light theme).
    pub accent: (Color32, Color32),
    /// The panel fill and frames.
    pub panel: PanelStyle,
    /// The style of the knobs.
    pub knob: KnobStyle,
    /// The scale of the knob cells (1.0: [`sounder_ui::knob::KNOB_CELL`]).
    pub density: f32,
    /// The page tabs.
    pub tabs: Tabs,
    /// The preset header.
    pub header: Header,
    /// The hero view of the first page, or `None`.
    pub home: Option<Hero>,
}

/// The knob density of the hero knobs of a synth (the unison knobs of Supernova).
pub const HERO_DENSITY: f32 = 1.15;

/// The knob density of the `Bar` level strip of FM6 (the output levels of the operators).
pub const LEVEL_DENSITY: f32 = 0.55;

/// The knob density of the pages of MDRC: four knobs side by side in each of five blocks.
pub const CHIP_DENSITY: f32 = 0.72;

/// The knob density of MDRC with a little more room, for example in a tab on a small screen.
pub const CHIP_MEDIUM_DENSITY: f32 = 0.86;

impl SynthSkin {
    /// Tell if the tabs show their names in bold capitals (the synths with a hero view).
    pub fn capital_tabs(&self) -> bool {
        self.home.is_some()
    }
}

/// Give a color from its hex code `0xRRGGBB`.
const fn hex(code: u32) -> Color32 {
    Color32::from_rgb((code >> 16) as u8, (code >> 8) as u8, code as u8)
}

/// The panel of a skin without a fill of its own.
const PLAIN: PanelStyle = PanelStyle {
    fill: None,
    frames: false,
    top_line: false,
    tint: TINT,
};

/// The skin of the built-in synth (version 2): the workbench. The reference skin.
pub const SYNTH_V2: SynthSkin = SynthSkin {
    name: "Synth",
    code: "S2",
    accent: (hex(0x5A9BE6), hex(0x2F6FBF)),
    panel: PLAIN,
    knob: KnobStyle::Ring,
    density: 1.0,
    tabs: Tabs::Modules,
    header: Header::Full,
    home: None,
};

/// The skin of Supernova: the wall of sound.
pub const SUPERNOVA: SynthSkin = SynthSkin {
    name: "Supernova",
    code: "SN",
    accent: (hex(0xC86BFF), hex(0x8A3FD1)),
    panel: PanelStyle {
        top_line: true,
        ..PLAIN
    },
    knob: KnobStyle::Ring,
    density: 1.0,
    tabs: Tabs::Row,
    header: Header::Full,
    home: Some(Hero::UnisonSpread),
};

/// The skin of Mono: the hardware.
pub const MONO: SynthSkin = SynthSkin {
    name: "Mono",
    code: "MO",
    accent: (hex(0xFFB03B), hex(0xC7730A)),
    panel: PanelStyle {
        fill: Some((hex(0x24201C), hex(0xF1E9DD))),
        frames: true,
        ..PLAIN
    },
    knob: KnobStyle::Cap,
    density: 0.85,
    tabs: Tabs::None,
    header: Header::Full,
    home: Some(Hero::OnePage),
};

/// The skin of FM6: the algorithm.
pub const FM6: SynthSkin = SynthSkin {
    name: "FM6",
    code: "FM",
    accent: (hex(0x4FE3C1), hex(0x0E8C73)),
    panel: PanelStyle {
        fill: Some((hex(0x16202A), hex(0xE4EEF2))),
        ..PLAIN
    },
    knob: KnobStyle::Slim,
    density: 1.0,
    tabs: Tabs::Row,
    header: Header::Full,
    home: Some(Hero::FmRouting),
};

/// The skin of Workstation: the rompler.
pub const WORKSTATION: SynthSkin = SynthSkin {
    name: "Workstation",
    code: "WS",
    accent: (hex(0x6FB7E8), hex(0x1F6F9F)),
    panel: PLAIN,
    knob: KnobStyle::Ring,
    density: 0.9,
    tabs: Tabs::Row,
    header: Header::Full,
    home: Some(Hero::Rompler),
};

/// The skin of Sketch: one page for a fast idea.
pub const SKETCH: SynthSkin = SynthSkin {
    name: "Sketch",
    code: "SK",
    accent: (hex(0xB8E04A), hex(0x6E8F12)),
    panel: PLAIN,
    knob: KnobStyle::Slim,
    density: 0.8,
    tabs: Tabs::None,
    header: Header::Compact,
    home: None,
};

/// The skin of MDRC: the chip.
pub const MDRC: SynthSkin = SynthSkin {
    name: "MDRC",
    code: "MD",
    accent: (hex(0xE0705A), hex(0xA83E2A)),
    panel: PanelStyle {
        fill: Some((hex(0x1F2421), hex(0xE9EDE6))),
        frames: true,
        ..PLAIN
    },
    knob: KnobStyle::Slim,
    density: 0.9,
    tabs: Tabs::Row,
    header: Header::Full,
    home: None,
};

/// The skin of the first built-in synth: the vintage.
const CLASSIC: SynthSkin = SynthSkin {
    name: "Synth (classic)",
    code: "S1",
    accent: (hex(0xD9B36C), hex(0x8A6420)),
    panel: PLAIN,
    knob: KnobStyle::Cap,
    density: 1.0,
    tabs: Tabs::Row,
    header: Header::Full,
    home: None,
};

/// The skin of a Sounder Patch: the Sounder gray.
pub const PATCH: SynthSkin = SynthSkin {
    name: "Sounder Patch",
    code: "PT",
    accent: (hex(0x9AA4B0), hex(0x5B6673)),
    panel: PLAIN,
    knob: KnobStyle::Ring,
    density: 1.0,
    tabs: Tabs::Row,
    header: Header::Compact,
    home: None,
};

/// All skins, in the order of the Settings window.
pub const ALL: [&SynthSkin; 9] = [
    &SYNTH_V2,
    &SUPERNOVA,
    &MONO,
    &FM6,
    &WORKSTATION,
    &SKETCH,
    &MDRC,
    &CLASSIC,
    &PATCH,
];

/// The choices of the user for the look of the synth panels, for one frame of the window.
#[derive(Debug, Clone, Default)]
struct Looks {
    synths: SynthLooks,
    accent: Accent,
}

/// The place of the [`Looks`] in the memory of egui.
fn looks_id() -> egui::Id {
    egui::Id::unique("synth looks")
}

/// Use `synths` and the accent of the window for the synth panels.
pub fn set_looks(ctx: &egui::Context, synths: &SynthLooks, accent: Accent) {
    let looks = Arc::new(Looks {
        synths: synths.clone(),
        accent,
    });
    ctx.data_mut(|data| data.insert_temp(looks_id(), looks));
}

/// Give the skin that the window shows for the synth of `skin`: its layout
/// with the look that the user selected.
pub fn shown(ctx: &egui::Context, skin: &SynthSkin) -> SynthSkin {
    let looks: Option<Arc<Looks>> = ctx.data(|data| data.get_temp(looks_id()));
    looks.map_or(*skin, |looks| looks.of(skin))
}

impl Looks {
    /// Give `skin` with the look that the user selected for it.
    fn of(&self, skin: &SynthSkin) -> SynthSkin {
        if self.synths.window {
            return window_look(skin, self.accent);
        }
        let look = self.synths.changed.iter().find(|(s, _)| s == skin.name);
        look.and_then(|(_, look)| ALL.into_iter().find(|s| s.name == look))
            .map_or(*skin, |look| with_look(skin, look))
    }
}

/// Give `skin` with the colors and the knobs of `look`. The layout of the
/// synth stays: its pages, its frames, its header and its knob sizes.
fn with_look(skin: &SynthSkin, look: &SynthSkin) -> SynthSkin {
    SynthSkin {
        accent: look.accent,
        knob: look.knob,
        panel: PanelStyle {
            frames: skin.panel.frames,
            ..look.panel
        },
        ..*skin
    }
}

/// Give `skin` with the panel fill, the accent and the plain knobs of the window.
fn window_look(skin: &SynthSkin, accent: Accent) -> SynthSkin {
    let color = accent_color(accent);
    SynthSkin {
        accent: (color, color),
        knob: KnobStyle::Ring,
        panel: PanelStyle {
            frames: skin.panel.frames,
            tint: 0.0,
            ..PLAIN
        },
        ..*skin
    }
}

/// Give the skin of the Sounder synth plugin `plugin_id`, or `None` for another plugin.
fn plugin_skin(plugin_id: &str) -> Option<&'static SynthSkin> {
    match plugin_id {
        sounder_supernova::ID => Some(&SUPERNOVA),
        sounder_mono::ID => Some(&MONO),
        sounder_fm6::ID => Some(&FM6),
        sounder_workstation::ID => Some(&WORKSTATION),
        sounder_sketch::ID => Some(&SKETCH),
        sounder_mdrc::ID => Some(&MDRC),
        _ => None,
    }
}

/// Give the skin of `instrument`, or `None` for an instrument without a synth panel.
pub fn instrument_skin(instrument: &InstrumentModel) -> Option<&'static SynthSkin> {
    match (&instrument.plugin, instrument.kind) {
        (Some(plugin), _) => plugin_skin(&plugin.id),
        (None, InstrumentKind::Synth2) => Some(&SYNTH_V2),
        (None, InstrumentKind::Synth) => Some(&CLASSIC),
        (None, InstrumentKind::Patch) => Some(&PATCH),
        _ => None,
    }
}

/// Give the badge of the instrument of `track`: its code (2 or 3 letters)
/// and the skin for the color (`None`: the gray of the theme).
pub fn badge(track: &TrackModel) -> (&'static str, Option<&'static SynthSkin>) {
    let Some(instrument) = &track.instrument else {
        return match () {
            () if track.is_midi() => ("MI", None),
            () if track.routing.group => ("GR", None),
            () => ("AU", None),
        };
    };
    if let Some(skin) = instrument_skin(instrument) {
        return (skin.code, Some(skin));
    }
    let code = match instrument.kind {
        InstrumentKind::Drums => "DR",
        InstrumentKind::Sampler => "SM",
        InstrumentKind::Rack => "RK",
        InstrumentKind::External => "EX",
        _ => "PL",
    };
    (code, None)
}

/// Give the size of the badge of the instrument of `track`.
pub fn badge_size(ui: &Ui, track: &TrackModel) -> egui::Vec2 {
    let (galley, _) = badge_text(ui, track, BADGE_FONT);
    galley.size() + padding(BADGE_FONT)
}

/// Paint the badge of the instrument of `track` with its code at `font`
/// points and its left edge in the middle at `left`. Give its rectangle.
pub fn paint_badge(ui: &Ui, left: egui::Pos2, track: &TrackModel, font: f32) -> egui::Rect {
    let (galley, fill) = badge_text(ui, track, font);
    let size = galley.size() + padding(font);
    let rect = egui::Rect::from_min_size(left - egui::vec2(0.0, size.y / 2.0), size);
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, fill);
    painter.galley(
        rect.center() - galley.size() / 2.0,
        galley,
        Color32::PLACEHOLDER,
    );
    rect
}

/// The font size of the code of a badge in points.
pub const BADGE_FONT: f32 = 9.0;

/// Give the space around the code of a badge with the `font` size.
fn padding(font: f32) -> egui::Vec2 {
    egui::vec2(font * 0.5, 1.0)
}

/// Give the code of the badge of the instrument of `track` as text in its
/// color and the fill of the badge.
fn badge_text(ui: &Ui, track: &TrackModel, font: f32) -> (std::sync::Arc<egui::Galley>, Color32) {
    let (code, skin) = badge(track);
    let (fill, text) = match skin {
        Some(skin) => {
            let fill = badge_fill(ui.ctx(), skin, ui.visuals().dark_mode);
            (fill, on_color(fill))
        }
        None => {
            let palette = Palette::of_ui(ui);
            (palette.badge, palette.badge_text)
        }
    };
    let galley = ui
        .painter()
        .layout_no_wrap(code.to_owned(), egui::FontId::monospace(font), text);
    (galley, fill)
}

/// Give the fill of the badge of `skin`: the accent of its look. The badge
/// tells the synths apart, so the look of the window does not change it.
fn badge_fill(ctx: &egui::Context, skin: &SynthSkin, dark: bool) -> Color32 {
    let looks: Option<Arc<Looks>> = ctx.data(|data| data.get_temp(looks_id()));
    match looks {
        Some(looks) if !looks.synths.window => accent(&looks.of(skin), dark),
        _ => accent(skin, dark),
    }
}

/// Give the accent of `skin` for the dark or the light theme.
pub fn accent(skin: &SynthSkin, dark: bool) -> Color32 {
    if dark { skin.accent.0 } else { skin.accent.1 }
}

/// The contrast that [`SkinColors`] keeps between the panel, the fill and the line.
const CONTRAST: f32 = 3.1;

/// The part of the accent in the panel fill of a skin without a fill of its own.
const TINT: f32 = 0.05;

/// The colors that a skin puts on the widgets in one theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkinColors {
    /// The panel fill.
    pub panel: Color32,
    /// The fill of the knob arcs and the selected tabs (`selection.bg_fill`).
    pub fill: Color32,
    /// The lines of the displays and the text of the selected tabs (`selection.stroke`).
    pub line: Color32,
    /// The background of the source rail (`faint_bg_color`).
    pub faint: Color32,
}

impl SkinColors {
    /// Give the colors of `skin` on the theme `visuals`.
    pub fn of(skin: &SynthSkin, visuals: &Visuals) -> Self {
        let dark = visuals.dark_mode;
        let accent = accent(skin, dark);
        let panel = match skin.panel.fill {
            Some((on_dark, on_light)) => {
                if dark {
                    on_dark
                } else {
                    on_light
                }
            }
            None => visuals.panel_fill.lerp_to_gamma(accent, skin.panel.tint),
        };
        let back = luminance(panel);
        let (fill, line) = if dark {
            // A dark fill that still stands out from the panel, a bright line.
            let fill = (CONTRAST * (back + 0.05) - 0.05).max(0.18);
            let line = (CONTRAST * (fill + 0.05) - 0.05).max(luminance(accent));
            (fill, line)
        } else {
            // A fill that stands out from the light panel, a darker line.
            let fill = ((back + 0.05) / CONTRAST - 0.05).min(0.25);
            let line = ((fill + 0.05) / CONTRAST - 0.05).min(luminance(accent));
            (fill, line)
        };
        Self {
            panel,
            fill: with_luminance(accent, fill),
            line: with_luminance(accent, line),
            faint: panel.lerp_to_gamma(accent, 2.0 * TINT),
        }
    }
}

/// Show `add` with `skin` (nothing changes for `None`): the panel fill, the
/// accent in `visuals.selection` and the top line of the skin.
pub fn apply<R>(ui: &mut Ui, skin: Option<&SynthSkin>, add: impl FnOnce(&mut Ui) -> R) -> R {
    let Some(skin) = skin else {
        return add(ui);
    };
    let colors = SkinColors::of(skin, ui.visuals());
    let shown = egui::Frame::new()
        .fill(colors.panel)
        .corner_radius(3)
        .show(ui, |ui| {
            let visuals = ui.visuals_mut();
            visuals.selection.bg_fill = colors.fill;
            visuals.selection.stroke.color = colors.line;
            visuals.panel_fill = colors.panel;
            visuals.faint_bg_color = colors.faint;
            add(ui)
        });
    if skin.panel.top_line {
        // A gradient from the accent line at the left to the panel at the right.
        let rect = shown.response.rect;
        let line = egui::Rect::from_x_y_ranges(rect.x_range(), rect.top() - 1.0..=rect.top() + 1.0);
        let mut mesh = egui::Mesh::default();
        let end = colors.line.lerp_to_gamma(colors.panel, 0.85);
        for (pos, color) in [
            (line.left_top(), colors.line),
            (line.right_top(), end),
            (line.right_bottom(), end),
            (line.left_bottom(), colors.line),
        ] {
            mesh.colored_vertex(pos, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(mesh);
    }
    shown.inner
}

#[cfg(test)]
mod tests {
    use super::super::theme::contrast;
    use super::*;
    use crate::settings::Theme;

    /// The contrast rule: on the panel of each skin in the three themes, the
    /// text and the hints reach 4.5:1,
    /// the lines, the knob arcs and the text of the selected tabs 3:1, and
    /// the badge text 4.5:1 on the accent. It applies to the look of the
    /// window with each accent and to each synth with the look of another synth.
    #[test]
    fn each_skin_keeps_the_contrast_in_each_theme() {
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let visuals = super::super::theme::visuals(theme, Accent::Blue);
            let looks = ALL.into_iter().flat_map(|skin| {
                let other = ALL.into_iter().map(move |look| with_look(skin, look));
                other.chain(Accent::ALL.map(|accent| window_look(skin, accent)))
            });
            for skin in ALL.into_iter().copied().chain(looks) {
                let skin = &skin;
                let colors = SkinColors::of(skin, &visuals);
                let checks = [
                    ("text on the panel", visuals.text_color(), colors.panel, 4.5),
                    (
                        "hint on the panel",
                        visuals.weak_text_color(),
                        colors.panel,
                        4.5,
                    ),
                    ("line on the panel", colors.line, colors.panel, 3.0),
                    ("knob arc on the panel", colors.fill, colors.panel, 3.0),
                    ("selected tab text", colors.line, colors.fill, 3.0),
                    (
                        "line on a display",
                        colors.line,
                        visuals.extreme_bg_color,
                        3.0,
                    ),
                    ("line on the rail", colors.line, colors.faint, 3.0),
                ];
                for (what, a, b, least) in checks {
                    let ratio = contrast(a, b);
                    assert!(
                        ratio >= least,
                        "{} ({theme:?}): {what} {ratio:.2} < {least}",
                        skin.name
                    );
                }
                let fill = accent(skin, visuals.dark_mode);
                let badge = contrast(on_color(fill), fill);
                assert!(badge >= 4.5, "{} ({theme:?}): badge {badge:.2}", skin.name);
            }
        }
    }

    /// V-3: the default and a wrong name keep the own look. Another look changes
    /// the colors and the knobs, and the layout of the synth stays.
    #[test]
    fn a_look_changes_the_colors_and_keeps_the_layout() {
        let ctx = egui::Context::default();
        assert_eq!(shown(&ctx, &FM6), FM6);
        let mut looks = SynthLooks::default();
        set_looks(&ctx, &looks, Accent::Pink);
        for skin in ALL {
            assert_eq!(shown(&ctx, skin), *skin);
        }
        looks.changed = vec![
            ("FM6".into(), "Mono".into()),
            ("Mono".into(), "No such synth".into()),
        ];
        set_looks(&ctx, &looks, Accent::Pink);
        let fm6 = shown(&ctx, &FM6);
        assert_eq!((fm6.accent, fm6.knob), (MONO.accent, MONO.knob));
        assert_eq!(fm6.panel.fill, MONO.panel.fill);
        assert_eq!((fm6.home, fm6.tabs, fm6.density), (FM6.home, FM6.tabs, 1.0));
        assert_eq!((fm6.name, fm6.panel.frames), ("FM6", false));
        assert_eq!(badge_fill(&ctx, &FM6, true), MONO.accent.0);
        assert_eq!(shown(&ctx, &MONO), MONO);

        looks.window = true;
        set_looks(&ctx, &looks, Accent::Pink);
        for theme in [Visuals::dark(), Visuals::light()] {
            let colors = SkinColors::of(&shown(&ctx, &FM6), &theme);
            assert_eq!(colors.panel, theme.panel_fill, "the fill of the window");
        }
        assert_eq!(badge_fill(&ctx, &FM6, true), FM6.accent.0);
    }

    #[test]
    fn each_skin_has_its_own_accent_code_and_plugin() {
        for (n, a) in ALL.iter().enumerate() {
            for b in &ALL[n + 1..] {
                assert_ne!(a.accent, b.accent, "{} and {}", a.name, b.name);
                assert_ne!(a.code, b.code, "{} and {}", a.name, b.name);
            }
            assert!((2..=3).contains(&a.code.len()), "{}", a.name);
        }
        for id in [
            sounder_supernova::ID,
            sounder_mono::ID,
            sounder_fm6::ID,
            sounder_workstation::ID,
            sounder_sketch::ID,
            sounder_mdrc::ID,
        ] {
            assert!(plugin_skin(id).is_some(), "{id} has a skin");
            assert!(
                super::super::synth_layouts::plugin_layout(id).is_some(),
                "{id} has a layout"
            );
        }
        assert_eq!(plugin_skin("com.other.synth"), None);
    }

    #[test]
    fn a_color_moves_to_the_target_luminance() {
        let violet = hex(0xC86BFF);
        for target in [0.05, 0.18, 0.6, 0.9] {
            let moved = with_luminance(violet, target);
            assert_eq!(moved.a(), 255, "{target}: opaque");
            let moved = luminance(moved);
            assert!((moved - target).abs() < 0.02, "{target}: {moved}");
        }
        assert!(contrast(Color32::BLACK, Color32::WHITE) > 20.0);
    }
}
