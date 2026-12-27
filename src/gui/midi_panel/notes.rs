//! The picture of the notes that go into a MIDI effect and of the notes that come out, over the
//! last seconds. Now is at the right edge.

use eframe::egui::{Align2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use sounder_ui::widgets::dim_color;

use super::{Live, label};
use crate::controller::note_history::{NoteHistory, PlayedNote};
use crate::gui::info::Hint;
use crate::gui::lfo_picture;

/// The time of the picture in seconds.
pub(super) const SECONDS: f64 = 4.0;

/// The least number of semitones from the bottom to the top.
const LEAST_SPAN: u8 = 24;

/// The least height of a note that goes in and of a note that comes out in points.
const BARS: (f32, f32) = (5.0, 3.0);

/// The size of the marks of the legend in points.
const MARK: Vec2 = vec2(12.0, 8.0);

/// Show what the two looks of a note mean.
pub(super) fn legend(ui: &mut Ui) {
    for (name, is_output) in [("In", false), ("Out", true)] {
        let (rect, _) = ui.allocate_exact_size(MARK, eframe::egui::Sense::hover());
        paint_note(ui, rect, is_output, 1.0);
        ui.small(name);
    }
}

/// Show the picture.
pub(super) fn show(ui: &mut Ui, size: Vec2, live: Live<'_>) {
    let (rect, response) = lfo_picture::area(ui, size, "Notes picture");
    if ui.is_rect_visible(rect) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
        match live.history.filter(|history| history.notes().count() > 0) {
            Some(history) => paint(ui, rect, live, history),
            None => label(
                ui,
                &painter,
                (rect.center().x, rect.center().y),
                Align2::CENTER_CENTER,
                "Play some notes",
            ),
        }
    }
    response.hint(
        "The notes of the last 4 seconds: a frame is a note that goes in, a bar is a note that \
         comes out. High notes are at the top, loud notes are strong. Now is at the right edge. \
         The lines are the beats of the song",
    );
}

/// Give the lowest and the highest pitch of the picture. The range moves in steps of 6
/// semitones, so it does not follow each note.
fn range<'a>(notes: impl Iterator<Item = &'a PlayedNote>) -> (u8, u8) {
    let (low, high) = notes.fold((127, 0), |(low, high), note| {
        (note.pitch.min(low), note.pitch.max(high))
    });
    let low = low.saturating_sub(1) / 6 * 6;
    let high = ((high + 1) / 6 * 6 + 6).max(low + LEAST_SPAN);
    (low, high)
}

fn paint(ui: &Ui, rect: Rect, live: Live<'_>, history: &NoteHistory) {
    let painter = ui.painter_at(rect);
    let clock = history.clock();
    let x = |seconds: f64| rect.right() - ((clock - seconds) / SECONDS) as f32 * rect.width();
    let is_shown = |note: &&PlayedNote| note.end.is_none_or(|end| end > clock - SECONDS);
    let (low, high) = range(history.notes().filter(is_shown));
    let height = rect.height() / f32::from(high - low + 1);
    let y = |pitch: u8| rect.bottom() - (f32::from(pitch) - f32::from(low) + 0.5) * height;
    let line = ui.visuals().widgets.noninteractive.bg_stroke.color;
    for octave in (0..=10).map(|octave| octave * 12) {
        if (low..=high).contains(&octave) {
            let bottom = y(octave) + height / 2.0;
            painter.hline(rect.x_range(), bottom, Stroke::new(1.0, line));
            let name = format!("C{}", i32::from(octave) / 12 - 1);
            let at = (rect.left() + 3.0, bottom - 1.0);
            label(ui, &painter, at, Align2::LEFT_BOTTOM, &name);
        }
    }
    if let Some((now, beat)) = live.now.and_then(|now| Some((now, now.beat?))) {
        let faint = Stroke::new(1.0, line.gamma_multiply(0.6));
        let count = (SECONDS * now.quarters_per_second).min(64.0) as usize;
        for n in 0..=count {
            let ago = (beat.fract() + n as f64) / now.quarters_per_second;
            painter.vline(x(now.seconds - ago), rect.y_range(), faint);
        }
    }
    for is_output in [false, true] {
        let notes = (history.notes()).filter(|note| note.is_output == is_output);
        for note in notes.filter(is_shown) {
            let least = if is_output { BARS.1 } else { BARS.0 };
            let part = if is_output { 0.6 } else { 1.0 };
            let half = (height * part).max(least) / 2.0;
            let left = x(note.start);
            let right = x(note.end.unwrap_or(clock)).max(left + 2.0);
            let middle = y(note.pitch);
            let bar = Rect::from_min_max(pos2(left, middle - half), pos2(right, middle + half));
            let strength = 0.35 + 0.65 * f32::from(note.velocity) / 127.0;
            paint_note(ui, bar.intersect(rect), is_output, strength);
        }
    }
}

/// Paint a note: a frame if it goes in, a bar if it comes out.
fn paint_note(ui: &Ui, bar: Rect, is_output: bool, strength: f32) {
    let visuals = ui.visuals();
    if is_output {
        let color = visuals.selection.stroke.color.gamma_multiply(strength);
        ui.painter().rect_filled(bar, 1.0, color);
    } else {
        let edge = Stroke::new(1.0, dim_color(visuals).gamma_multiply(strength));
        ui.painter().rect_stroke(bar, 1.0, edge, StrokeKind::Inside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_range_has_all_notes_and_moves_in_steps() {
        let note = |pitch| PlayedNote {
            is_output: true,
            pitch,
            velocity: 100,
            start: 0.0,
            end: None,
        };
        for (pitches, wanted) in [
            (&[60_u8][..], (54, 78)),
            (&[60, 64, 67], (54, 78)),
            (&[0, 127], (0, 132)),
        ] {
            let notes: Vec<_> = pitches.iter().map(|pitch| note(*pitch)).collect();
            assert_eq!(range(notes.iter()), wanted);
        }
    }
}
