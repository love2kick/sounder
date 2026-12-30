//! The keys of a line as key caps, and the mouse gestures as words.

use eframe::egui::{self, Color32, FontId, Rect, Stroke, StrokeKind, Ui};

use crate::gui::theme::Palette;

/// The space between the parts of one key combination in points.
const NEAR: f32 = 2.0;

/// The space between two key combinations in points.
const FAR: f32 = 8.0;

/// The space at the sides of the text of a key in points.
const PADDING: f32 = 5.0;

/// One part of the keys of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Part {
    /// A key.
    Cap(String),
    /// A mouse gesture, or a word between two keys.
    Word(String),
    /// The start of another key combination.
    Gap,
}

/// The keys of a line in parts.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Keys(pub(super) Vec<Part>);

/// Give the word of a mouse gesture at the start of `text`, for example `drag` of `drag a clip`.
fn gesture(text: &str) -> Option<&str> {
    let word = text.split(' ').next()?;
    let words = ["drag", "click", "wheel", "double-click"];
    words
        .contains(&word.to_lowercase().as_str())
        .then_some(word)
}

/// Give the text of a key cap: the arrow keys have their arrows.
fn cap(key: &str) -> String {
    match key {
        "Left" => "←",
        "Right" => "→",
        "Up" => "↑",
        "Down" => "↓",
        key => key,
    }
    .to_owned()
}

impl Keys {
    /// Read the keys of a table line, for example `Ctrl+Shift+S` or `Shift+drag on the ruler`.
    /// The place of a gesture and a note in parentheses stay out: the long text has them. Only
    /// "piano off" stays.
    pub(super) fn parse(keys: &str) -> Self {
        let (keys, note) = match keys.split_once(" (") {
            Some((keys, note)) => (keys, note.trim_end_matches(')')),
            None => (keys, ""),
        };
        let mut parts = Vec::new();
        // "Ctrl+drag on a knob, a slider or a handle": the other places of the gesture stay out.
        for combination in (keys.split(", ")).take_while(|text| !text.starts_with("a ")) {
            if !parts.is_empty() {
                parts.push(Part::Gap);
            }
            let mut rest = combination;
            // "A to L" and "Ctrl+E or S" have a word between two keys.
            for (between, word) in [(" to ", "–"), (" or ", "or")] {
                if let Some((first, second)) = rest.split_once(between) {
                    push_combination(&mut parts, first);
                    parts.push(Part::Word(word.to_owned()));
                    rest = second;
                }
            }
            push_combination(&mut parts, rest);
        }
        if note == "piano off" {
            parts.push(Part::Word(note.to_owned()));
        }
        Self(parts)
    }

    /// Paint the keys at the right side of `row`. Give their left side.
    pub(super) fn paint(&self, ui: &Ui, row: Rect, font: &FontId) -> f32 {
        let colors = Palette::of_ui(ui);
        let visuals = ui.visuals();
        let border = Stroke::new(colors.line_width, sounder_ui::widgets::dim_color(visuals));
        let height = (font.size * 1.5).min(row.height() - 2.0);
        let mut right = row.right();
        for part in self.0.iter().rev() {
            let (text, is_cap) = match part {
                Part::Gap => {
                    right -= FAR - NEAR;
                    continue;
                }
                Part::Cap(text) => (text, true),
                Part::Word(text) => (text, false),
            };
            let color = if is_cap { colors.strong } else { colors.text };
            let galley =
                ui.painter()
                    .layout_no_wrap(text.clone(), font.clone(), Color32::PLACEHOLDER);
            let mut width = galley.size().x + if is_cap { 2.0 * PADDING } else { 2.0 };
            if is_cap {
                width = width.max(height);
            }
            let rect = Rect::from_min_max(
                egui::pos2(right - width, row.center().y - height / 2.0),
                egui::pos2(right, row.center().y + height / 2.0),
            );
            if is_cap {
                let fill = visuals.widgets.inactive.bg_fill;
                ui.painter()
                    .rect(rect, 3.0, fill, border, StrokeKind::Inside);
            }
            let at = rect.center() - galley.size() / 2.0;
            ui.painter()
                .galley_with_override_text_color(at, galley, color);
            right -= width + NEAR;
        }
        right
    }
}

/// Add the keys and the gesture of one combination, for example `Ctrl+Shift+Left`.
fn push_combination(parts: &mut Vec<Part>, text: &str) {
    // The key "+" is the last sign after a "+".
    let (text, plus) = match text.strip_suffix("++") {
        Some(text) => (text, true),
        None => (text, false),
    };
    for key in text.split('+') {
        parts.push(match gesture(key) {
            Some(word) => Part::Word(word.to_lowercase()),
            None => Part::Cap(cap(key)),
        });
    }
    if plus {
        parts.push(Part::Cap("+".to_owned()));
    }
}
