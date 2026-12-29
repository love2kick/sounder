//! Fixed cells for values in rows of controls.
//!
//! A value text that changes its width moves the controls after it in the
//! row: a meter text pushes the piano keys, a slider value box pushes the
//! next checkbox. The cells of this module have a width that comes from a
//! number of characters, not from the text. The values show in the monospace
//! font, so the digits do not move in the cell either.
//!
//! The rules:
//!
//! - A value text in a row goes into [`value_text`], [`strong_value_text`]
//!   or [`small_value_text`]. A status text with a value goes into
//!   [`fixed_label`].
//! - A slider in a panel hides the egui value box and shows its value in a
//!   cell ([`slider_cell`]).
//! - A slider or a drag value that keeps its egui value box (to type a value)
//!   gets a box of a fixed width ([`slider_box`], [`drag_box`]).

use std::ops::RangeInclusive;

use egui::{
    Align2, Color32, DragValue, FontId, Response, Sense, Slider, TextStyle, Ui, WidgetInfo, vec2,
};

use sounder_dsp::{ParamInfo, Unit};

use crate::snap::{self, Rail};

/// The space on each side of the text in a fixed value box, in points.
const BOX_PADDING: f32 = 4.0;

/// Give the width of `chars` characters of the monospace `font` in points.
pub fn chars_width(ui: &Ui, font: &FontId, chars: usize) -> f32 {
    // A laid out text, not `glyph_width`: that gives 0 for a font face that
    // no text has used yet. egui keeps the galley in its cache.
    let digits = "0".repeat(chars);
    let galley = ui
        .painter()
        .layout_no_wrap(digits, font.clone(), Color32::WHITE);
    galley.size().x.ceil()
}

/// Show `text` in a cell of `width` points in `font` and `color`, at the
/// left or the right edge (`align`).
///
/// A longer text runs over the edge of the cell: the layout stays the same.
/// The response has the text as its label, for screen readers and the
/// window tools of agents.
fn cell_text(
    ui: &mut Ui,
    text: &str,
    width: f32,
    (font, color): (FontId, Color32),
    align: Align2,
) -> Response {
    let size = vec2(width, ui.spacing().interact_size.y.max(font.size));
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        let pos = align.pos_in_rect(&rect);
        ui.painter().text(pos, align, text, font, color);
    }
    response
}

/// Show a value text right-aligned in a cell of `chars` characters, in the
/// monospace font of the `Monospace` text style.
pub fn value_text(ui: &mut Ui, text: &str, chars: usize) -> Response {
    let font = TextStyle::Monospace.resolve(ui.style());
    let width = chars_width(ui, &font, chars);
    let color = ui.visuals().text_color();
    cell_text(ui, text, width, (font, color), Align2::RIGHT_CENTER)
}

/// Show a value text as [`value_text`] does, in the strong text color.
pub fn strong_value_text(ui: &mut Ui, text: &str, chars: usize) -> Response {
    let font = TextStyle::Monospace.resolve(ui.style());
    let width = chars_width(ui, &font, chars);
    let color = ui.visuals().strong_text_color();
    cell_text(ui, text, width, (font, color), Align2::RIGHT_CENTER)
}

/// Show a weak value text right-aligned in a cell of `chars` characters,
/// in the monospace font at the size of the `Small` text style.
pub fn small_value_text(ui: &mut Ui, text: &str, chars: usize) -> Response {
    let font = FontId::monospace(TextStyle::Small.resolve(ui.style()).size);
    let width = chars_width(ui, &font, chars);
    let color = ui.visuals().weak_text_color();
    cell_text(ui, text, width, (font, color), Align2::RIGHT_CENTER)
}

/// Show a status text left-aligned in the body font and `color`, in a cell
/// as wide as the text `widest`: the longest text that the place shows.
pub fn fixed_label(ui: &mut Ui, text: &str, widest: &str, color: Color32) -> Response {
    let font = TextStyle::Body.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(widest.to_owned(), font.clone(), color);
    let width = galley.size().x.ceil();
    cell_text(ui, text, width, (font, color), Align2::LEFT_CENTER)
}

/// Show a slider for an amount `value` in `range` without the egui value box. It has the
/// steps and the marks of an amount (see [`snap`]), and the mouse wheel turns it as it turns
/// a knob. The response tells if the value changed.
pub fn plain_slider(ui: &mut Ui, value: &mut f32, range: RangeInclusive<f32>) -> Response {
    let info = ParamInfo::linear("", *range.start(), *range.end(), 0.0, Unit::Percent);
    let slider = ui.add(Slider::new(value, range).show_value(false));
    let rail = Rail {
        rect: slider.rect,
        is_vertical: false,
        handle: snap::handle_half(ui, slider.rect),
    };
    let mut response = snap::slide(ui, &slider, rail, &info, value);
    if let Some(new) = snap::turned(ui, &response, response.id, &info, *value) {
        *value = new;
        response.mark_changed();
    }
    response
}

/// Show a [`plain_slider`] and `text` in a value cell of `chars` characters after
/// it. Give the response of the slider.
pub fn slider_cell(
    ui: &mut Ui,
    value: &mut f32,
    range: RangeInclusive<f32>,
    text: &str,
    chars: usize,
) -> Response {
    let response = plain_slider(ui, value, range);
    value_text(ui, text, chars);
    response
}

/// Give the width in points of a fixed value box ([`slider_box`],
/// [`drag_box`]) for `chars` characters.
pub fn box_width(ui: &Ui, chars: usize) -> f32 {
    let font = TextStyle::Monospace.resolve(ui.style());
    chars_width(ui, &font, chars) + 2.0 * BOX_PADDING
}

/// Set the value boxes of `ui` to a fixed width for `chars` characters in
/// the monospace font.
fn fixed_value_boxes(ui: &mut Ui, chars: usize) {
    let width = box_width(ui, chars);
    let spacing = ui.spacing_mut();
    // A narrow padding: the box needs no more room than the proportional box had.
    spacing.button_padding.x = BOX_PADDING;
    spacing.interact_size.x = width;
    ui.style_mut().drag_value_text_style = TextStyle::Monospace;
}

/// Show `slider` with its egui value box (a click types a value) at a fixed
/// width for `chars` characters. Give the response of the slider.
pub fn slider_box(ui: &mut Ui, slider: Slider<'_>, chars: usize) -> Response {
    ui.scope(|ui| {
        fixed_value_boxes(ui, chars);
        ui.add(slider)
    })
    .inner
}

/// Show `drag` at a fixed width for `chars` characters (with the prefix
/// and the suffix). Give its response.
pub fn drag_box(ui: &mut Ui, drag: DragValue<'_>, chars: usize) -> Response {
    ui.scope(|ui| {
        fixed_value_boxes(ui, chars);
        ui.add(drag)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wheel;

    /// Give the rectangle of the value cell of `text` in a fresh frame.
    fn cell_rect(text: &str, chars: usize) -> egui::Rect {
        let ctx = egui::Context::default();
        let mut rect = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            rect = value_text(ui, text, chars).rect;
        });
        output.textures_delta.clear();
        rect
    }

    #[test]
    fn a_value_cell_keeps_its_width_for_each_text() {
        let short = cell_rect("1 %", 6);
        let long = cell_rect("-100 %", 6);
        assert_eq!(short, long);
        assert!(short.width() > cell_rect("1 %", 3).width());
    }

    #[test]
    fn a_drag_box_keeps_its_width_for_each_value() {
        let width = |value: f64| {
            let ctx = egui::Context::default();
            let mut width = 0.0;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let mut value = value;
                let drag = DragValue::new(&mut value).fixed_decimals(1);
                width = drag_box(ui, drag, 6).rect.width();
            });
            output.textures_delta.clear();
            width
        };
        assert_eq!(width(1.0), width(-100.0));
        assert!(width(1.0) > 40.0);
    }

    #[test]
    fn the_wheel_turns_a_slider_by_a_part_of_its_range() {
        use egui::{Event, MouseWheelSource, MouseWheelUnit, TouchPhase};
        let ctx = egui::Context::default();
        let mut value = 0.0;
        let mut changes = 0;
        let mut at = egui::Pos2::ZERO;
        let turn = Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0.0, 1.0),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        };
        for frame in 0..8 {
            let events = match frame {
                2 => vec![Event::PointerMoved(at)],
                5 | 6 => vec![turn.clone()],
                _ => Vec::new(),
            };
            let input = egui::RawInput {
                time: Some(f64::from(frame) * 0.2),
                events,
                ..egui::RawInput::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                wheel::watch(ui.ctx(), true);
                let response = slider_cell(ui, &mut value, -1.0..=1.0, "0 %", 6);
                changes += usize::from(response.changed());
                at = response.rect.center();
            });
            output.textures_delta.clear();
        }
        assert!((value - 0.04).abs() < 1e-4, "{value}");
        assert_eq!(changes, 2);
    }
}
