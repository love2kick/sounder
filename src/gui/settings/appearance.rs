//! The tab "Appearance" of the Settings window: the theme, the accent color,
//! the looks of the synth panels, the sizes and the frame rate.

use eframe::egui::{
    self, ComboBox, CornerRadius, DragValue, Grid, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, pos2, vec2,
};

use super::SettingsUi;
use crate::gui::info::Hint;
use crate::gui::synth_skin::{self, SkinColors, SynthSkin};
use crate::gui::theme::{self, Palette};
use crate::settings::{
    Accent, MAX_ZOOM, MIN_ZOOM, PLAY_FRAME_RATES, SynthLooks, Theme, ZOOM_STEP, clamp_zoom,
};

/// The size of the picture of a theme in points.
const PICTURE: Vec2 = vec2(180.0, 96.0);

/// The size of the sample of an accent color in points.
const SWATCH: Vec2 = vec2(72.0, 26.0);

/// The size of the sample of a synth look in points.
const LOOK: Vec2 = vec2(34.0, 18.0);

impl SettingsUi {
    /// Show the tab "Appearance".
    pub(super) fn appearance_tab(&mut self, ui: &mut Ui) {
        let draft = &mut self.draft;
        ui.strong("Theme");
        ui.horizontal(|ui| {
            for (theme, name, hint) in [
                (Theme::Dark, "Dark", "Light text on a dark background"),
                (Theme::Light, "Light", "Dark text on a light background"),
                (
                    Theme::HighContrast,
                    "High contrast",
                    "Bright text and wider lines on a black background",
                ),
            ] {
                let selected = draft.theme == theme;
                if theme_picture(ui, theme, draft.accent, name, selected)
                    .hint(hint)
                    .clicked()
                {
                    draft.theme = theme;
                }
            }
        });
        ui.add_space(4.0);
        ui.strong("Accent color");
        ui.horizontal(|ui| {
            for accent in Accent::ALL {
                let selected = draft.accent == accent;
                if accent_swatch(ui, accent, selected)
                    .hint("The color of selections, lines of the displays and links")
                    .clicked()
                {
                    draft.accent = accent;
                }
            }
        });
        ui.separator();
        synth_looks(ui, &mut draft.synth_looks);
        ui.separator();
        self.sizes(ui);
    }

    /// Show the interface size, the text size and the frame rate.
    fn sizes(&mut self, ui: &mut Ui) {
        let draft = &mut self.draft;
        ui.strong("Size and frame rate");
        Grid::new("settings-window").num_columns(2).show(ui, |ui| {
            ui.label("Interface size");
            let mut percent = (draft.zoom * 100.0).round();
            let changed = ui
                .add(
                    DragValue::new(&mut percent)
                        .range(MIN_ZOOM * 100.0..=MAX_ZOOM * 100.0)
                        .speed(1.0)
                        .suffix(" %"),
                )
                .hint(format!(
                    "The size of all controls and texts, in steps of {:.0} %. Keys: \
                     Ctrl+Alt+= larger, Ctrl+Alt+- smaller, Ctrl+Alt+0 100 %.",
                    ZOOM_STEP * 100.0
                ))
                .changed();
            if changed {
                draft.zoom = clamp_zoom(percent / 100.0);
            }
            ui.end_row();

            ui.label("Text");
            ui.checkbox(&mut draft.larger_text, "Larger text")
                .hint("All texts are 1.5 points larger. The controls keep their size.");
            ui.end_row();

            ui.label("Play frame rate");
            ui.horizontal(|ui| {
                for rate in PLAY_FRAME_RATES {
                    ui.radio_value(&mut draft.play_frame_rate, rate, format!("{rate} fps"));
                }
            })
            .response
            .hint(
                "The frames per second of the window while the transport plays. A lower rate \
                 uses less CPU, the play head and the meters move less smoothly.",
            );
            ui.end_row();

            ui.label("Frame times");
            ui.checkbox(
                &mut draft.show_frame_times,
                "Show the frame rate in the info view",
            )
            .hint("The frames per second of the window and the time of one frame, for tests");
            ui.end_row();
        });
    }
}

/// Show the choice of the look of the synth panels: one switch for all, and
/// one menu for each synth.
fn synth_looks(ui: &mut Ui, looks: &mut SynthLooks) {
    ui.strong("Synth panels");
    ui.horizontal(|ui| {
        ui.radio_value(&mut looks.window, false, "Own look of each synth")
            .hint("Each synth has its colors and its knobs. The menus change single synths.");
        ui.radio_value(&mut looks.window, true, "The look of the window")
            .hint("All synth panels have the background and the accent color of the window.");
    });
    ui.add_enabled_ui(!looks.window, |ui| {
        Grid::new("settings-synth-looks")
            .num_columns(6)
            .show(ui, |ui| {
                for row in synth_skin::ALL.chunks(2) {
                    for skin in row {
                        synth_look(ui, skin, &mut looks.changed);
                    }
                    ui.end_row();
                }
            });
    });
}

/// Show the sample, the name and the look menu of the synth of `skin`.
fn synth_look(ui: &mut Ui, skin: &SynthSkin, changed: &mut Vec<(String, String)>) {
    let look = changed
        .iter()
        .find(|(synth, _)| synth == skin.name)
        .and_then(|(_, look)| synth_skin::ALL.into_iter().find(|s| s.name == look));
    look_sample(ui, look.unwrap_or(skin));
    ui.label(skin.name);
    let mut choice = look.map(|look| look.name);
    let own = "Own look";
    let response = ComboBox::from_id_salt(("synth-look", skin.name))
        .width(130.0)
        .selected_text(choice.unwrap_or(own))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut choice, None, own);
            for other in synth_skin::ALL.iter().filter(|s| s.name != skin.name) {
                ui.selectable_value(&mut choice, Some(other.name), other.name);
            }
        })
        .response;
    response.widget_info(|| {
        WidgetInfo::labeled(egui::Role::ComboBox, true, format!("Look of {}", skin.name))
    });
    response.hint("The colors and the knobs of the panel. The controls keep their places.");
    if choice != look.map(|look| look.name) {
        changed.retain(|(synth, _)| synth != skin.name);
        changed.extend(choice.map(|look| (skin.name.to_owned(), look.to_owned())));
    }
}

/// Paint the panel fill of `skin` with an accent line and a knob arc fill.
fn look_sample(ui: &mut Ui, skin: &SynthSkin) {
    let colors = SkinColors::of(skin, ui.visuals());
    let (rect, _) = ui.allocate_exact_size(LOOK, Sense::hover());
    let painter = ui.painter();
    let border = ui.visuals().widgets.noninteractive.bg_stroke;
    painter.rect(rect, 3.0, colors.panel, border, StrokeKind::Inside);
    let inner = rect.shrink(5.0);
    painter.rect_filled(inner.with_max_x(inner.center().x), 1.0, colors.fill);
    painter.hline(
        inner.center().x + 2.0..=inner.right(),
        inner.center().y,
        Stroke::new(2.0, colors.line),
    );
}

/// Show a picture of the window in `theme` with its name. The colors come
/// from the palette of the theme.
fn theme_picture(
    ui: &mut Ui,
    theme: Theme,
    accent: Accent,
    name: &str,
    selected: bool,
) -> Response {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let size = PICTURE + vec2(0.0, font.size + 8.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), selected, name)
    });
    let picture = Rect::from_min_size(rect.min, PICTURE);
    paint_window(ui, picture.shrink(3.0), &theme::visuals(theme, accent));
    let painter = ui.painter();
    let visuals = ui.visuals();
    let frame = if selected {
        Stroke::new(3.0, visuals.selection.stroke.color)
    } else if response.hovered() {
        visuals.widgets.hovered.fg_stroke
    } else {
        visuals.widgets.noninteractive.bg_stroke
    };
    painter.rect_stroke(picture, 4.0, frame, StrokeKind::Inside);
    let color = if selected {
        visuals.strong_text_color()
    } else {
        visuals.text_color()
    };
    let place = pos2(rect.center().x, rect.bottom());
    painter.text(place, egui::Align2::CENTER_BOTTOM, name, font, color);
    response
}

/// Paint a small Sounder window in `rect` with `visuals`: the transport, the
/// browser, a grid of clips and a selected line.
fn paint_window(ui: &Ui, rect: Rect, visuals: &egui::Visuals) {
    let palette = Palette::of(visuals);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, palette.panel);
    // The transport: a play button and the position.
    let bar = rect.with_max_y(rect.top() + 14.0);
    let button = Rect::from_center_size(bar.left_center() + vec2(10.0, 0.0), Vec2::splat(7.0));
    painter.rect_filled(button, 1.0, palette.play);
    let text_line = |x: f32, y: f32, width: f32, color| {
        painter.rect_filled(
            Rect::from_min_size(pos2(x, y), vec2(width, 3.0)),
            1.0,
            color,
        );
    };
    text_line(
        bar.left() + 20.0,
        bar.center().y - 1.5,
        34.0,
        palette.strong,
    );
    let line = palette.stroke(1.0, palette.ink(60));
    painter.hline(rect.x_range(), bar.bottom(), line);
    // The browser: a list with one selected item.
    let side = rect.left() + rect.width() * 0.3;
    painter.vline(side, bar.bottom()..=rect.bottom(), line);
    let selected = Rect::from_x_y_ranges(
        rect.left() + 3.0..=side - 3.0,
        bar.bottom() + 12.0..=bar.bottom() + 22.0,
    );
    painter.rect_filled(selected, 1.0, visuals.selection.bg_fill);
    for (row, width) in [30.0, 24.0, 34.0, 20.0, 28.0].into_iter().enumerate() {
        let color = if row == 1 {
            visuals.selection.stroke.color
        } else {
            palette.text
        };
        let y = bar.bottom() + 5.0 + 11.0 * row as f32;
        text_line(rect.left() + 7.0, y, width, color);
    }
    // The grid: three tracks with clips, one clip plays.
    let grid = Rect::from_min_max(
        pos2(side + 4.0, bar.bottom() + 4.0),
        rect.max - Vec2::splat(4.0),
    );
    let cell = vec2(grid.width() / 3.0, grid.height() / 4.0);
    for track in 0..3_u8 {
        for row in 0..4_u8 {
            let min = grid.min + vec2(f32::from(track) * cell.x, f32::from(row) * cell.y);
            let place = Rect::from_min_size(min, cell).shrink(1.5);
            let fill = match (track, row) {
                (1, 1) => palette.cell_playing,
                (2, 2) | (0, 3) => palette.lane,
                _ => palette.clip_fill(track),
            };
            painter.rect_filled(place, CornerRadius::same(2), fill);
            if fill != palette.lane {
                let left = place.left() + 4.0;
                text_line(left, place.center().y - 1.5, 14.0, palette.cell_text);
            }
        }
    }
}

/// Show the sample of `accent` in the theme of the window, with its name.
fn accent_swatch(ui: &mut Ui, accent: Accent, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(SWATCH, Sense::click());
    response.widget_info(|| {
        let label = accent.label();
        WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), selected, label)
    });
    let theme = theme::theme_of(ui.visuals());
    let colors = theme::visuals(theme, accent).selection;
    let border = if selected {
        Stroke::new(2.0, ui.visuals().strong_text_color())
    } else if response.hovered() {
        ui.visuals().widgets.hovered.fg_stroke
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke
    };
    let painter = ui.painter();
    painter.rect(rect, 4.0, colors.bg_fill, border, StrokeKind::Inside);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        accent.label(),
        egui::TextStyle::Body.resolve(ui.style()),
        colors.stroke.color,
    );
    response
}
