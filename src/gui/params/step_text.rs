//! The size of the text of a step and its short form.

use eframe::egui::{self, Id, RichText, Ui};
use sounder_dsp::ParamInfo;

use super::cell::cell_size;

/// Give the width in points for the text of a step menu of `width`: the
/// menu button has its padding, the arrow and the space before the arrow.
pub(super) fn step_text_width(ui: &Ui, width: f32) -> f32 {
    let spacing = ui.spacing();
    width - 2.0 * spacing.button_padding.x - spacing.icon_width - spacing.icon_spacing
}

/// The most knob columns of a step menu: the longest names (the algorithms of FM6) need three.
const MAX_STEP_SPAN: usize = 3;

/// Give the number of knob columns (1 to [`MAX_STEP_SPAN`]) of the control of `info`
/// in knob cells of `scale`: a step menu takes the columns that its longest step name
/// needs at the smallest size of [`step_font_sizes`].
pub(super) fn step_span(ui: &Ui, info: &ParamInfo, scale: f32) -> usize {
    let [.., smallest] = step_font_sizes(ui);
    (1..MAX_STEP_SPAN)
        .find(|&span| {
            let width = step_text_width(ui, cell_size(span, scale).x - 4.0);
            let fits = |step: &&str| step_fits(ui, step, smallest, width);
            info.steps.iter().all(fits)
        })
        .unwrap_or(MAX_STEP_SPAN)
}

/// The smallest font size of a step name, also with "Larger text": a name that fits is
/// better than a larger one with `…`.
pub(super) const SMALLEST_STEP_FONT: f32 = 10.0;

/// Give the font sizes that a step menu tries, the largest first (12, 11 and 10 points
/// at the default text size). They follow "Larger text".
pub(super) fn step_font_sizes(ui: &Ui) -> [f32; 3] {
    let small = crate::gui::small_font(ui.style()).size;
    [small + 3.0, small + 2.0, small + 1.0]
}

/// Tell if `text` at the font `size` fits into `width` points.
pub(super) fn step_fits(ui: &Ui, text: &str, size: f32, width: f32) -> bool {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(size),
        egui::Color32::WHITE,
    );
    galley.size().x <= width
}

/// Give the font size of the step names of a parameter in `width` points:
/// the largest of [`step_font_sizes`] at which each name, or its short form,
/// fits, else [`SMALLEST_STEP_FONT`]. One size for all values: the text does not
/// change its size when the value changes. The window keeps the result for each list,
/// width and text size.
pub(super) fn step_font_size(ui: &Ui, steps: &'static [&'static str], width: f32) -> f32 {
    let sizes = step_font_sizes(ui);
    let id = Id::unique((
        "step font size",
        steps.as_ptr() as usize,
        width.to_bits(),
        sizes[0].to_bits(),
    ));
    if let Some(size) = ui.data(|d| d.get_temp::<f32>(id)) {
        return size;
    }
    let size = sizes
        .into_iter()
        .find(|&size| {
            steps.iter().all(|step| {
                step_fits(ui, step, size, width)
                    || step_fits(ui, &abbreviate_step(step), size, width)
            })
        })
        .unwrap_or(SMALLEST_STEP_FONT);
    ui.data_mut(|d| d.insert_temp(id, size));
    size
}

/// Give the text of a step menu at the font `size` (see [`step_font_size`]):
/// the full name if it fits into `width` points, else a short form (see
/// [`abbreviate_step`]). The menu shows the full names, and the tooltip too.
pub(super) fn fit_step_text(ui: &Ui, text: &str, width: f32, size: f32) -> RichText {
    if step_fits(ui, text, size, width) {
        RichText::new(text)
    } else {
        RichText::new(abbreviate_step(text))
    }
    .size(size)
}

/// Give a short form of a step name: note values lose their spaces and long
/// words (`1/8 dotted` gives `1/8d`, `1/4 triplet` gives `1/4t`), other words
/// after the first one become their first three letters (`Sample and hold`
/// gives `Sample and hol`).
pub(super) fn abbreviate_step(text: &str) -> String {
    let mut words = text.split_whitespace();
    let Some(first) = words.next() else {
        return String::new();
    };
    let mut short = first.to_owned();
    for word in words {
        match word {
            "dotted" => short.push('d'),
            "triplet" => short.push('t'),
            _ => {
                // Only a word is clear without its end: "6>5>4" is not "6>5".
                let word_only = word.chars().all(char::is_alphabetic);
                let length = if word_only { 3 } else { word.len() };
                short.push(' ');
                short.extend(word.chars().take(length));
            }
        }
    }
    short
}
