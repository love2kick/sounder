//! The color tokens of the views: one [`Palette`] for each theme (dark,
//! light and high contrast).
//!
//! The views take their colors from [`Palette::of`], not from literals. The
//! text tokens keep a WCAG contrast of 4.5:1 on their background in each
//! theme (see the tests). Weak text (`RichText::weak`) has the `hint` token and
//! is only for hints: a label that carries a value uses the `text` token. Lines
//! and marks without a text use [`sounder_ui::widgets::dim_color`]. The synth panels
//! have their own colors in `synth_skin.rs`.

use eframe::egui::{self, Color32, Rgba, Stroke, Visuals};

use crate::settings::{Accent, Theme};

/// The white keys of the piano keyboards in each theme.
pub const KEY_WHITE: Color32 = Color32::from_gray(215);

/// The black keys of the piano keyboards in each theme.
pub const KEY_BLACK: Color32 = Color32::from_gray(38);

/// Give the color of a piano key that is not in the scale of the keys: nearer
/// to the middle grey than `key`.
pub fn key_outside(key: Color32) -> Color32 {
    key.lerp_to_gamma(Color32::from_gray(118), 0.6)
}

/// The width of the lines in the high contrast theme, in points.
pub const HIGH_CONTRAST_STROKE: f32 = 1.5;

/// The track colors. A track without a color uses the color of its position.
pub const TRACK_COLORS: [Color32; 12] = [
    Color32::from_rgb(70, 130, 180),
    Color32::from_rgb(200, 120, 60),
    Color32::from_rgb(90, 160, 90),
    Color32::from_rgb(170, 90, 160),
    Color32::from_rgb(190, 170, 70),
    Color32::from_rgb(80, 160, 160),
    Color32::from_rgb(180, 80, 80),
    Color32::from_rgb(120, 110, 190),
    Color32::from_rgb(230, 140, 170),
    Color32::from_rgb(140, 190, 60),
    Color32::from_rgb(150, 120, 90),
    Color32::from_rgb(130, 130, 140),
];

/// The colors of the return tracks as places in [`TRACK_COLORS`]. The first
/// ones are not in the colors that tracks get from their position.
const RETURN_COLORS: [u8; 6] = [8, 9, 5, 7, 4, 1];

/// The named colors of the views in one theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// The theme of the palette.
    pub theme: Theme,
    /// The background of the panels (`visuals.panel_fill`).
    pub panel: Color32,
    /// The text of labels and values (`visuals.text_color()`).
    pub text: Color32,
    /// The text that stands out (`visuals.strong_text_color()`).
    pub strong: Color32,
    /// The text of hints: the weak text of egui (`visuals.weak_text_color()`).
    pub hint: Color32,
    /// The width of the lines that the views paint, in points.
    pub line_width: f32,
    /// The fill of a stopped slot without a clip color.
    pub cell_stopped: Color32,
    /// The fill of a queued slot: it grows up to the launch.
    pub cell_queued: Color32,
    /// The fill of a playing slot.
    pub cell_playing: Color32,
    /// The fill of a slot that stops at the next grid step.
    pub cell_stopping: Color32,
    /// The fill of a recording slot.
    pub cell_recording: Color32,
    /// The text on the slot fills and on the clip fills ([`Palette::clip_fill`]).
    pub cell_text: Color32,
    /// The border of a selected slot, clip or note.
    pub selected: Color32,
    /// The lines between the rows of a grid.
    pub grid_line: Color32,
    /// The background of a value lane (velocity, automation).
    pub lane: Color32,
    /// The fill of a muted note or step.
    pub muted: Color32,
    /// The fill of a badge without a synth skin.
    pub badge: Color32,
    /// The text of a badge without a synth skin.
    pub badge_text: Color32,
    /// The fill of a drum pad with a sound.
    pub pad: Color32,
    /// The text on [`Palette::pad`].
    pub pad_text: Color32,
    /// The fill of a drum pad that is silent through a mute or a solo.
    pub pad_silent: Color32,
    /// The text on [`Palette::pad_silent`].
    pub pad_silent_text: Color32,
    /// The fills of an off step: on a beat, off the beat and at the play position.
    pub step: [Color32; 3],
    /// The play position line of the Arrangement and the insert position.
    pub playhead: Color32,
    /// The play position line of the clip editors.
    pub play: Color32,
    /// The notes of the piano roll.
    pub note: Color32,
    /// The text of a warning and of a state that needs attention.
    pub warning: Color32,
    /// The text of an error.
    pub error: Color32,
    /// The text of a good state.
    pub ok: Color32,
    /// The record color of buttons and lines.
    pub record: Color32,
    /// The frame of a drop target.
    pub drop: Color32,
    /// The loop band when the loop is on.
    pub loop_on: Color32,
    /// The loop band when the loop is off.
    pub loop_off: Color32,
    /// The time signature changes and the tempo line.
    pub marker: Color32,
    /// The locators.
    pub locator: Color32,
    /// The modulation sources (see [`super::mod_colors`]): the rings, the meters
    /// and the tags with black text. In the order green, blue, pink, yellow,
    /// orange, purple, cyan, red.
    pub modulation: [Color32; 8],
    /// The levels of a spectrogram, from silence (like [`Palette::lane`]) to loud.
    pub heat: [Color32; 5],
}

/// The colors of a palette that do not come from the egui visuals.
const DARK: Palette = Palette {
    theme: Theme::Dark,
    panel: Color32::PLACEHOLDER,
    text: Color32::PLACEHOLDER,
    strong: Color32::PLACEHOLDER,
    hint: Color32::from_gray(139),
    line_width: 1.0,
    cell_stopped: Color32::from_gray(75),
    cell_queued: Color32::from_rgb(130, 115, 30),
    cell_playing: Color32::from_rgb(35, 125, 55),
    cell_stopping: Color32::from_rgb(160, 90, 25),
    cell_recording: Color32::from_rgb(180, 40, 40),
    cell_text: Color32::WHITE,
    selected: Color32::WHITE,
    grid_line: Color32::from_rgba_premultiplied(14, 14, 14, 14),
    lane: Color32::from_gray(30),
    muted: Color32::from_gray(85),
    badge: Color32::PLACEHOLDER,
    badge_text: Color32::PLACEHOLDER,
    pad: Color32::from_rgb(70, 82, 104),
    pad_text: Color32::WHITE,
    pad_silent: Color32::from_rgb(42, 45, 52),
    pad_silent_text: Color32::from_gray(160),
    step: [
        Color32::from_gray(58),
        Color32::from_gray(44),
        Color32::from_gray(92),
    ],
    playhead: Color32::from_rgb(255, 210, 90),
    play: Color32::from_rgb(120, 230, 120),
    note: Color32::from_rgb(120, 180, 240),
    warning: Color32::from_rgb(255, 170, 60),
    error: Color32::from_rgb(255, 128, 128),
    ok: Color32::from_rgb(144, 238, 144),
    record: Color32::from_rgb(230, 70, 70),
    drop: Color32::from_rgb(173, 216, 230),
    loop_on: Color32::from_rgb(90, 140, 255),
    loop_off: Color32::from_gray(90),
    marker: Color32::from_rgb(240, 200, 90),
    locator: Color32::from_rgb(110, 200, 140),
    modulation: [
        Color32::from_rgb(80, 200, 120),
        Color32::from_rgb(95, 155, 255),
        Color32::from_rgb(255, 130, 205),
        Color32::from_rgb(235, 215, 80),
        Color32::from_rgb(255, 155, 50),
        Color32::from_rgb(190, 125, 255),
        Color32::from_rgb(70, 215, 225),
        Color32::from_rgb(255, 95, 90),
    ],
    heat: [
        Color32::from_gray(30),
        Color32::from_rgb(78, 34, 120),
        Color32::from_rgb(190, 55, 95),
        Color32::from_rgb(246, 142, 40),
        Color32::from_rgb(255, 244, 190),
    ],
};

/// The light theme: light cells with black text.
const LIGHT: Palette = Palette {
    theme: Theme::Light,
    hint: Color32::from_gray(100),
    cell_stopped: Color32::from_gray(205),
    cell_queued: Color32::from_rgb(232, 212, 110),
    cell_playing: Color32::from_rgb(130, 205, 140),
    cell_stopping: Color32::from_rgb(240, 180, 110),
    cell_recording: Color32::from_rgb(240, 135, 135),
    cell_text: Color32::BLACK,
    selected: Color32::BLACK,
    grid_line: Color32::from_black_alpha(22),
    lane: Color32::from_gray(232),
    muted: Color32::from_gray(185),
    pad: Color32::from_rgb(196, 206, 224),
    pad_text: Color32::BLACK,
    pad_silent: Color32::from_rgb(232, 234, 238),
    pad_silent_text: Color32::from_gray(98),
    step: [
        Color32::from_gray(200),
        Color32::from_gray(222),
        Color32::from_gray(170),
    ],
    playhead: Color32::from_rgb(210, 120, 0),
    play: Color32::from_rgb(30, 150, 50),
    note: Color32::from_rgb(60, 125, 215),
    warning: Color32::from_rgb(160, 80, 0),
    error: Color32::from_rgb(190, 20, 20),
    ok: Color32::from_rgb(20, 120, 40),
    record: Color32::from_rgb(200, 30, 30),
    drop: Color32::from_rgb(30, 110, 210),
    loop_on: Color32::from_rgb(60, 110, 230),
    loop_off: Color32::from_gray(170),
    marker: Color32::from_rgb(190, 130, 0),
    locator: Color32::from_rgb(40, 150, 80),
    modulation: [
        Color32::from_rgb(0, 155, 62),
        Color32::from_rgb(50, 115, 240),
        Color32::from_rgb(230, 30, 155),
        Color32::from_rgb(142, 134, 0),
        Color32::from_rgb(205, 104, 0),
        Color32::from_rgb(158, 78, 250),
        Color32::from_rgb(0, 146, 160),
        Color32::from_rgb(238, 20, 35),
    ],
    heat: [
        Color32::from_gray(232),
        Color32::from_rgb(176, 196, 236),
        Color32::from_rgb(92, 124, 222),
        Color32::from_rgb(124, 44, 160),
        Color32::from_rgb(60, 0, 46),
    ],
    ..DARK
};

/// The high contrast theme: dark, with brighter text and lines.
const HIGH_CONTRAST: Palette = Palette {
    theme: Theme::HighContrast,
    hint: Color32::from_gray(185),
    line_width: HIGH_CONTRAST_STROKE,
    cell_stopped: Color32::from_gray(60),
    cell_queued: Color32::from_rgb(110, 95, 20),
    cell_playing: Color32::from_rgb(20, 105, 40),
    cell_stopping: Color32::from_rgb(135, 70, 10),
    cell_recording: Color32::from_rgb(160, 25, 25),
    grid_line: Color32::from_rgba_premultiplied(40, 40, 40, 40),
    lane: Color32::from_gray(20),
    muted: Color32::from_gray(110),
    pad: Color32::from_rgb(50, 62, 90),
    heat: [
        Color32::from_gray(20),
        Color32::from_rgb(90, 40, 145),
        Color32::from_rgb(220, 60, 105),
        Color32::from_rgb(255, 160, 40),
        Color32::WHITE,
    ],
    pad_silent: Color32::from_rgb(20, 23, 30),
    pad_silent_text: Color32::from_gray(185),
    step: [
        Color32::from_gray(70),
        Color32::from_gray(40),
        Color32::from_gray(120),
    ],
    warning: Color32::from_rgb(255, 190, 90),
    error: Color32::from_rgb(255, 150, 150),
    record: Color32::from_rgb(255, 80, 80),
    ..DARK
};

/// The part of the color of a group behind the strips of the mixer, which have
/// their own background.
pub const GROUP_TINT: f32 = 0.22;

/// The part of the color of a group in the background of its tracks: all texts of
/// the panel stay readable on it.
pub const GROUP_BACK: f32 = 0.06;

impl Palette {
    /// Give the palette of the theme of `visuals`: the text and the panel
    /// come from `visuals`, the other tokens from the theme.
    pub fn of(visuals: &Visuals) -> Self {
        Self {
            panel: visuals.panel_fill,
            text: visuals.text_color(),
            strong: visuals.strong_text_color(),
            badge: visuals.widgets.inactive.bg_fill,
            badge_text: visuals.widgets.inactive.text_color(),
            ..base(theme_of(visuals))
        }
    }

    /// Give the palette of the theme of `ui`.
    pub fn of_ui(ui: &egui::Ui) -> Self {
        Self::of(ui.visuals())
    }

    /// Give the palette of the theme of `ctx` (for code with a painter only).
    pub fn of_ctx(ctx: &egui::Context) -> Self {
        Self::of(&ctx.global_style().visuals)
    }

    /// Give a line or a band on the panel with the opacity `alpha`: white
    /// in the dark themes, black in the light theme. The high contrast
    /// theme doubles the opacity.
    pub fn ink(&self, alpha: u8) -> Color32 {
        match self.theme {
            Theme::Dark => Color32::from_white_alpha(alpha),
            Theme::Light => Color32::from_black_alpha(alpha),
            Theme::HighContrast => Color32::from_white_alpha(alpha.saturating_mul(2)),
        }
    }

    /// Give a line of `width` points times the line width of the theme.
    pub fn stroke(&self, width: f32, color: Color32) -> Stroke {
        Stroke::new(width * self.line_width, color)
    }

    /// Give the fill of a stopped slot clip with the palette color `index`:
    /// darker in the dark themes, lighter in the light theme, so that
    /// [`Palette::cell_text`] stays readable.
    pub fn clip_fill(&self, index: u8) -> Color32 {
        let color = palette_color(index);
        match self.theme {
            Theme::Light => color.lerp_to_gamma(Color32::WHITE, 0.5),
            Theme::Dark | Theme::HighContrast => {
                let [r, g, b, _] = color.to_array();
                let dark = |c: u8| (f32::from(c) * 0.6) as u8;
                Color32::from_rgb(dark(r), dark(g), dark(b))
            }
        }
    }

    /// Give the line of a frame around a group with the palette color `index`:
    /// the color of the group with a contrast of at least 3:1 on the panel.
    pub fn group_line(&self, index: u8) -> Color32 {
        // A bit more than 3:1: the color has 8 bits.
        const RATIO: f32 = 3.1;
        let color = palette_color(index);
        if contrast(color, self.panel) >= RATIO {
            return color;
        }
        let panel = luminance(self.panel) + 0.05;
        with_luminance(
            color,
            match self.theme {
                Theme::Light => panel / RATIO - 0.05,
                Theme::Dark | Theme::HighContrast => panel * RATIO - 0.05,
            },
        )
    }

    /// Give the background of a group with the palette color `index`: the
    /// panel with the part `strength` (0 to 1) of the color.
    pub fn group_fill(&self, index: u8, strength: f32) -> Color32 {
        self.panel.lerp_to_gamma(palette_color(index), strength)
    }

    /// Give the background of the title of a group with the palette color
    /// `index`: [`Palette::strong`] and [`Palette::warning`] stay readable on it.
    pub fn group_title(&self, index: u8) -> Color32 {
        let strength = match self.theme {
            Theme::Light => 0.11,
            Theme::Dark | Theme::HighContrast => GROUP_TINT,
        };
        self.group_fill(index, strength)
    }

    /// Give the color of the return track at `index` in the list of the return
    /// tracks: the mixer uses it for the return track and for its sends.
    pub fn return_color(&self, index: usize) -> Color32 {
        TRACK_COLORS[usize::from(RETURN_COLORS[index % RETURN_COLORS.len()])]
    }

    /// Give the fill of a send bar to the return track at `index`:
    /// [`Palette::cell_text`] stays readable on it.
    pub fn return_fill(&self, index: usize) -> Color32 {
        self.clip_fill(RETURN_COLORS[index % RETURN_COLORS.len()])
    }

    /// Give the brightest color of the lines that move with the music, in the
    /// hue of `accent`. All accents have the same luminance, so a change of
    /// the color is not a flash.
    pub fn line_light(&self, accent: Accent) -> Color32 {
        let luminance = match self.theme {
            Theme::Dark => 0.25,
            Theme::Light => 0.12,
            Theme::HighContrast => 0.65,
        };
        with_luminance(accent_color(accent), luminance)
    }

    /// Give the text tokens with their background, for the contrast test.
    #[cfg(test)]
    fn text_pairs(&self) -> Vec<(String, Color32, Color32)> {
        let mut pairs = vec![
            ("text".to_owned(), self.text, self.panel),
            ("strong".to_owned(), self.strong, self.panel),
            ("hint".to_owned(), self.hint, self.panel),
            ("hint on a lane".to_owned(), self.hint, self.lane),
            ("warning".to_owned(), self.warning, self.panel),
            ("error".to_owned(), self.error, self.panel),
            ("ok".to_owned(), self.ok, self.panel),
            ("text on a lane".to_owned(), self.text, self.lane),
            ("strong on a lane".to_owned(), self.strong, self.lane),
            ("cell text on a lane".to_owned(), self.cell_text, self.lane),
            ("badge".to_owned(), self.badge_text, self.badge),
            ("pad".to_owned(), self.pad_text, self.pad),
            (
                "silent pad".to_owned(),
                self.pad_silent_text,
                self.pad_silent,
            ),
        ];
        for (name, fill) in [
            ("stopped", self.cell_stopped),
            ("queued", self.cell_queued),
            ("playing", self.cell_playing),
            ("stopping", self.cell_stopping),
            ("recording", self.cell_recording),
        ] {
            pairs.push((format!("cell text on {name}"), self.cell_text, fill));
        }
        for index in 0..TRACK_COLORS.len() as u8 {
            let fill = self.clip_fill(index);
            pairs.push((
                format!("cell text on clip color {index}"),
                self.cell_text,
                fill,
            ));
            let title = self.group_title(index);
            pairs.push((format!("title on group color {index}"), self.strong, title));
            pairs.push((
                format!("warning on group color {index}"),
                self.warning,
                title,
            ));
            let back = self.group_fill(index, GROUP_BACK);
            pairs.push((format!("text in group color {index}"), self.text, back));
            pairs.push((format!("strong in group color {index}"), self.strong, back));
            pairs.push((format!("hint in group color {index}"), self.hint, back));
        }
        pairs
    }
}

/// Give the tokens of `theme` that do not come from the egui visuals.
const fn base(theme: Theme) -> Palette {
    match theme {
        Theme::Dark => DARK,
        Theme::Light => LIGHT,
        Theme::HighContrast => HIGH_CONTRAST,
    }
}

/// Give the theme of `visuals`: the high contrast theme has wider lines.
pub fn theme_of(visuals: &Visuals) -> Theme {
    if !visuals.dark_mode {
        Theme::Light
    } else if visuals.widgets.noninteractive.bg_stroke.width >= HIGH_CONTRAST_STROKE {
        Theme::HighContrast
    } else {
        Theme::Dark
    }
}

/// Give the palette color of a color index.
pub fn palette_color(index: u8) -> Color32 {
    TRACK_COLORS[usize::from(index) % TRACK_COLORS.len()]
}

/// Give the egui visuals of the high contrast theme: a black panel, bright
/// text and lines of 1.5 points.
fn high_contrast_visuals() -> Visuals {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = Color32::from_gray(10);
    visuals.window_fill = Color32::from_gray(14);
    visuals.extreme_bg_color = Color32::BLACK;
    visuals.faint_bg_color = Color32::from_gray(24);
    // The lines and marks of `sounder_ui::widgets::dim_color` keep a high contrast too.
    visuals.weak_text_alpha = 0.78;
    visuals.window_stroke = Stroke::new(HIGH_CONTRAST_STROKE, Color32::from_gray(170));
    visuals.selection.stroke.width = HIGH_CONTRAST_STROKE;
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = visuals.panel_fill;
    widgets.noninteractive.weak_bg_fill = visuals.panel_fill;
    widgets.noninteractive.bg_stroke.color = Color32::from_gray(140);
    widgets.noninteractive.fg_stroke.color = Color32::from_gray(235);
    widgets.inactive.bg_stroke.color = Color32::from_gray(150);
    widgets.inactive.fg_stroke.color = Color32::WHITE;
    for state in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        state.bg_stroke.width = state.bg_stroke.width.max(HIGH_CONTRAST_STROKE);
        state.fg_stroke.width = state.fg_stroke.width.max(HIGH_CONTRAST_STROKE);
    }
    visuals
}

/// Give the base color of `accent`. The visuals and the synth panels move it
/// to the luminance that they need.
pub fn accent_color(accent: Accent) -> Color32 {
    match accent {
        Accent::Blue => Color32::from_rgb(0, 143, 199),
        Accent::Teal => Color32::from_rgb(0, 165, 145),
        Accent::Green => Color32::from_rgb(70, 165, 60),
        Accent::Amber => Color32::from_rgb(215, 135, 10),
        Accent::Pink => Color32::from_rgb(225, 75, 140),
        Accent::Violet => Color32::from_rgb(145, 105, 235),
    }
}

/// Put `accent` into the selection and the links of `visuals`. The new colors
/// keep the luminance of the blue ones, so they keep their contrast too. The
/// blue accent changes nothing.
fn use_accent(visuals: &mut Visuals, accent: Accent) {
    if accent == Accent::Blue {
        return;
    }
    let color = accent_color(accent);
    for token in [
        &mut visuals.selection.bg_fill,
        &mut visuals.selection.stroke.color,
        &mut visuals.hyperlink_color,
    ] {
        *token = with_luminance(color, luminance(*token));
    }
}

/// Give the egui visuals of `theme` with `accent`. The weak, warning and error texts
/// of egui widgets get the `hint`, `warning` and `error` tokens: egui's own colors are
/// under 4.5:1 (weak and red text on dark grey, orange on white).
pub fn visuals(theme: Theme, accent: Accent) -> Visuals {
    let mut visuals = match theme {
        Theme::Dark => Visuals::dark(),
        Theme::Light => Visuals::light(),
        Theme::HighContrast => high_contrast_visuals(),
    };
    let tokens = base(theme);
    visuals.weak_text_color = Some(tokens.hint);
    visuals.warn_fg_color = tokens.warning;
    visuals.error_fg_color = tokens.error;
    use_accent(&mut visuals, accent);
    visuals
}

/// Give the relative luminance of `color` (0 to 1, WCAG).
pub fn luminance(color: Color32) -> f32 {
    let rgba = Rgba::from(color);
    0.2126 * rgba.r() + 0.7152 * rgba.g() + 0.0722 * rgba.b()
}

/// Give `color` with the luminance `target`: darker in the same hue, or
/// lighter to white.
pub fn with_luminance(color: Color32, target: f32) -> Color32 {
    let rgba = Rgba::from(color);
    let now = luminance(color).max(1e-4);
    let target = target.clamp(0.0, 1.0);
    // Scale only the color: the alpha stays 1.
    let (r, g, b) = (rgba.r(), rgba.g(), rgba.b());
    let moved = if target <= now {
        let k = target / now;
        Rgba::from_rgb(r * k, g * k, b * k)
    } else {
        let t = (target - now) / (1.0 - now).max(1e-4);
        let lift = |c: f32| c * (1.0 - t) + t;
        Rgba::from_rgb(lift(r), lift(g), lift(b))
    };
    Color32::from(moved)
}

/// Give the contrast ratio of two opaque colors (1 to 21, WCAG).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Give black or white: the color with more contrast on `fill`.
pub fn on_color(fill: Color32) -> Color32 {
    if contrast(Color32::BLACK, fill) >= contrast(Color32::WHITE, fill) {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Give `color` (premultiplied, maybe not opaque) painted on the opaque `back`.
    fn over(color: Color32, back: Color32) -> Color32 {
        let alpha = f32::from(color.a()) / 255.0;
        let mix = |c: u8, b: u8| (f32::from(c) + f32::from(b) * (1.0 - alpha)).round() as u8;
        Color32::from_rgb(
            mix(color.r(), back.r()),
            mix(color.g(), back.g()),
            mix(color.b(), back.b()),
        )
    }

    /// The contrast rule (U-8, RP-6): each text token reaches 4.5:1 on its
    /// background in each theme, also the hints. A disabled hint, a disabled
    /// text and a dim line look weaker than a hint.
    #[test]
    fn each_text_token_keeps_4_5_to_1_in_each_theme() {
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let visuals = visuals(theme, Accent::Blue);
            assert_eq!(theme_of(&visuals), theme);
            let palette = Palette::of(&visuals);
            assert_eq!(visuals.warn_fg_color, palette.warning);
            assert_eq!(visuals.error_fg_color, palette.error);
            let mut pairs = palette.text_pairs();
            pairs.push((
                "text on a window".to_owned(),
                palette.text,
                visuals.window_fill,
            ));
            assert_eq!(visuals.weak_text_color(), palette.hint);
            let striped = over(visuals.faint_bg_color, visuals.panel_fill);
            for (place, back) in [
                ("a window", visuals.window_fill),
                ("a text field", visuals.extreme_bg_color),
                ("a striped row", striped),
            ] {
                pairs.push((format!("hint on {place}"), palette.hint, back));
            }
            let panel = palette.panel;
            let hint = contrast(palette.hint, panel);
            for (what, color) in [
                ("disabled hint", visuals.disable(palette.hint)),
                ("disabled text", visuals.disable(palette.text)),
                ("dim line", sounder_ui::widgets::dim_color(&visuals)),
            ] {
                let ratio = contrast(over(color, panel), panel);
                assert!(ratio <= hint, "{theme:?}: {what} {ratio:.2} > {hint:.2}");
            }
            for (what, text, back) in pairs {
                let ratio = contrast(over(text, back), back);
                assert!(ratio >= 4.5, "{theme:?}: {what} {ratio:.2} < 4.5");
            }
        }
    }

    /// V-2: each accent keeps 4.5:1 for the text of a selected item and for
    /// the accent as a text or a line, in each theme. The blue accent is the
    /// look of egui, as before the choice.
    #[test]
    fn each_accent_keeps_4_5_to_1_in_each_theme() {
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let blue = visuals(theme, Accent::Blue);
            let egui_look = match theme {
                Theme::Light => Visuals::light(),
                Theme::Dark | Theme::HighContrast => Visuals::dark(),
            };
            assert_eq!(blue.selection.bg_fill, egui_look.selection.bg_fill);
            assert_eq!(
                blue.selection.stroke.color,
                egui_look.selection.stroke.color
            );
            assert_eq!(blue.hyperlink_color, egui_look.hyperlink_color);
            for accent in Accent::ALL {
                let visuals = visuals(theme, accent);
                assert_eq!(theme_of(&visuals), theme);
                let (fill, line) = (visuals.selection.bg_fill, visuals.selection.stroke.color);
                for (what, text, back) in [
                    ("selected text", line, fill),
                    (
                        "strong text on a selection",
                        visuals.strong_text_color(),
                        fill,
                    ),
                    ("line on the panel", line, visuals.panel_fill),
                    ("line on a window", line, visuals.window_fill),
                    ("line on a display", line, visuals.extreme_bg_color),
                    ("line on a lane", line, base(theme).lane),
                ] {
                    let ratio = contrast(text, back);
                    assert!(
                        ratio >= 4.5,
                        "{theme:?} {accent:?}: {what} {ratio:.2} < 4.5"
                    );
                }
                // The selection stands out from the panel as much as the blue one.
                let out = contrast(fill, visuals.panel_fill);
                let blue_out = contrast(blue.selection.bg_fill, blue.panel_fill);
                assert!(out >= blue_out - 0.05, "{theme:?} {accent:?}: {out:.2}");
            }
        }
    }

    #[test]
    fn the_frame_lines_of_groups_keep_3_to_1_in_each_theme() {
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let palette = Palette::of(&visuals(theme, Accent::default()));
            for index in 0..TRACK_COLORS.len() as u8 {
                let ratio = contrast(palette.group_line(index), palette.panel);
                assert!(ratio >= 3.0, "{theme:?}, color {index}: {ratio}");
            }
        }
    }

    #[test]
    fn the_light_theme_has_light_cells_and_dark_lines() {
        let palette = Palette::of(&Visuals::light());
        for fill in [
            palette.cell_stopped,
            palette.cell_playing,
            palette.lane,
            palette.pad,
            palette.clip_fill(0),
        ] {
            assert!(luminance(fill) > 0.3, "{fill:?} is dark");
        }
        assert!(luminance(over(palette.ink(40), palette.panel)) < luminance(palette.panel));
    }

    #[test]
    fn apply_theme_switches_between_the_three_themes() {
        let ctx = egui::Context::default();
        for theme in [
            Theme::HighContrast,
            Theme::Dark,
            Theme::Light,
            Theme::HighContrast,
        ] {
            super::super::settings::apply_theme(&ctx, theme);
            assert_eq!(theme_of(&ctx.global_style().visuals), theme);
        }
        let settings: crate::settings::Settings = ron::from_str("(theme: HighContrast)").unwrap();
        assert_eq!(settings.theme, Theme::HighContrast);
    }

    /// M-7: a modulation color shows on the panel (3:1, the WCAG limit for
    /// graphics), black text on it is readable, and no two are alike.
    #[test]
    fn the_modulation_colors_show_in_each_theme() {
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let palette = Palette::of(&visuals(theme, Accent::Blue));
            for (n, &color) in palette.modulation.iter().enumerate() {
                let panel = contrast(color, palette.panel);
                assert!(panel >= 3.0, "{theme:?} {n}: {panel:.2} on the panel");
                let text = contrast(color, Color32::BLACK);
                assert!(text >= 4.5, "{theme:?} {n}: {text:.2} under black text");
                for (m, &other) in palette.modulation.iter().enumerate().skip(n + 1) {
                    let channels = color.to_array().into_iter().zip(other.to_array());
                    let far: u32 = channels.map(|(a, b)| u32::from(a.abs_diff(b))).sum();
                    assert!(far >= 90, "{theme:?}: {n} and {m} are alike ({far})");
                }
            }
        }
    }

    #[test]
    fn the_high_contrast_theme_has_wide_lines() {
        let visuals = high_contrast_visuals();
        assert!(visuals.widgets.noninteractive.bg_stroke.width >= HIGH_CONTRAST_STROKE);
        assert!(visuals.widgets.inactive.bg_stroke.width >= HIGH_CONTRAST_STROKE);
        let palette = Palette::of(&visuals);
        assert_eq!(
            palette.stroke(1.0, palette.selected).width,
            HIGH_CONTRAST_STROKE
        );
        assert_eq!(Palette::of(&Visuals::dark()).line_width, 1.0);
    }
}
