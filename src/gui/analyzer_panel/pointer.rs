//! The frequency, the note and the level under the pointer.

use eframe::egui::{Pos2, Rect, Stroke, Ui, pos2};
use sounder_ui::handle::Tag;
use sounder_ui::widgets::dim_color;

use crate::controller::analyzers::tuner::Tuned;
use crate::gui::label_mono;

/// The pitch of the note A4 in Hz.
const A4: f32 = 440.0;

/// Give a frequency with its nearest note and a level as text: `440 Hz  A4 +0 ct  -23.4 dB`.
pub fn text(hz: f32, level: Option<f32>) -> String {
    let tuned = Tuned::of(hz, A4);
    let note = sounder_dsp::param::note_name(tuned.note);
    let hz = if hz < 999.95 {
        format!("{hz:.1} Hz")
    } else {
        format!("{:.2} kHz", hz / 1_000.0)
    };
    let level = level.map_or_else(String::new, |db| format!("  {db:.1} dB"));
    format!("{hz}  {note} {:+.0} ct{level}", tuned.cents)
}

/// Paint a line at the pointer and the text next to it.
pub fn paint(ui: &Ui, rect: Rect, at: Pos2, text: String) {
    let painter = ui.painter_at(rect);
    let line = Stroke::new(1.0, dim_color(ui.visuals()));
    painter.vline(at.x, rect.y_range(), line);
    let tag = Tag::new(ui, text, label_mono(ui.style()));
    let size = tag.size();
    // The text is on the side with more room, over the pointer.
    let x = if at.x + 10.0 + size.x <= rect.right() {
        at.x + 10.0
    } else {
        at.x - 10.0 - size.x
    };
    let y = (at.y - size.y - 6.0).max(rect.top() + 2.0);
    tag.paint(ui, &painter, rect, pos2(x, y));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_has_the_frequency_the_note_and_the_level() {
        assert_eq!(text(440.0, Some(-23.44)), "440.0 Hz  A4 +0 ct  -23.4 dB");
        assert_eq!(text(999.97, None), "1.00 kHz  B5 +21 ct");
        assert_eq!(text(4_186.0, None), "4.19 kHz  C8 -0 ct");
        assert_eq!(text(450.0, None), "450.0 Hz  A4 +39 ct");
    }
}
