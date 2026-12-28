//! The vertical view of the piano roll: the first view of a clip, the limits
//! of the scroll and the scroll bar at the right.

use eframe::egui::{self, Id, Rect, Sense, Ui, Vec2};
use sounder_model::MidiClip;

use super::ClipEditorUi;
use super::note_grid::Rows;
use super::note_view::{MAX_ROW, NoteView};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// The width of the scroll bar in points.
pub(super) const BAR_WIDTH: f32 = 14.0;

/// The smallest height of the handle of the scroll bar in points.
const MIN_HANDLE: f32 = 24.0;

/// The smallest row height of the first view of a drum clip in points: the pad names fit.
const MIN_PAD_ROW: f32 = 8.0;

/// Give the largest vertical scroll of `rows` rows in a view of `height` points.
pub(super) fn max_scroll(view: &NoteView, rows: usize, height: f32) -> f32 {
    (rows as f32 * view.row - height).max(0.0)
}

/// Keep the scroll in the rows: the view or the fold can change its size.
pub(super) fn clamp(view: &mut NoteView, rows: usize, height: f32) {
    view.pitch_scroll = (view.pitch_scroll).clamp(0.0, max_scroll(view, rows, height));
}

/// Center the rows on the notes of the clip, or on the notes of the computer
/// keyboard at `keys_pitch`. A clip that plays the `pads` of a drum machine shows the pads.
pub(super) fn center(
    view: &mut NoteView,
    (midi, keys_pitch): (&MidiClip, u8),
    pads: &[(u8, String)],
    rows: &Rows,
    height: f32,
) {
    let notes = midi.notes();
    let is_pad = |pitch: u8| pads.iter().any(|(pad, _)| *pad == pitch);
    let range = pads.iter().map(|(pad, _)| *pad);
    if let (Some(low), Some(high)) = (range.clone().min(), range.max())
        && (notes.is_empty() || notes.iter().any(|n| is_pad(n.pitch)))
    {
        return show_pads(view, rows, (low, high), height);
    }
    let sum: u32 = notes.iter().map(|n| u32::from(n.pitch)).sum();
    let center = sum
        .checked_div(notes.len() as u32)
        .map_or(keys_pitch, |pitch| pitch as u8);
    view.pitch_scroll = rows.nearest(center) as f32 * view.row - height / 2.0;
    clamp(view, rows.pitches.len(), height);
}

/// Show the rows of the pitches from `low` to `high`, and make the rows as
/// high as possible for it. In a low view the lowest pads (often the kick and
/// the snare) are at the bottom edge.
fn show_pads(view: &mut NoteView, rows: &Rows, (low, high): (u8, u8), height: f32) {
    let (top, bottom) = (rows.nearest(high), rows.nearest(low) + 1);
    let count = (bottom - top) as f32;
    view.row = (height / count).clamp(MIN_PAD_ROW, MAX_ROW);
    let free = (height - count * view.row).max(0.0);
    view.pitch_scroll = bottom as f32 * view.row + free / 2.0 - height;
    clamp(view, rows.pitches.len(), height);
}

/// Show the scroll bar of `rows` rows in `rect`. A drag of the handle scrolls,
/// a press on the free part puts the handle there. The bar keeps its place
/// when all rows are in view.
pub(super) fn bar(ui: &Ui, rect: Rect, state: &mut ClipEditorUi, rows: usize) {
    let max = max_scroll(&state.view, rows, rect.height());
    let share = rect.height() / (rows as f32 * state.view.row).max(rect.height());
    let size = (share * rect.height()).max(MIN_HANDLE).min(rect.height());
    let travel = rect.height() - size;
    let top = |scroll: f32| {
        rect.top()
            + if max > 0.0 {
                scroll / max * travel
            } else {
                0.0
            }
    };

    let response = ui
        .interact(
            rect,
            Id::unique("piano roll scroll bar"),
            Sense::click_and_drag(),
        )
        .hint("Drag to scroll the pitches. The mouse wheel and a drag on the keys scroll too.");
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::ScrollBar, true, "Scroll the pitches")
    });
    if response.is_pointer_button_down_on()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let place = pointer.y - top(state.view.pitch_scroll);
        let grab = *(state.drags.scroll_bar).get_or_insert(if (0.0..=size).contains(&place) {
            place
        } else {
            size / 2.0
        });
        if travel > 0.0 {
            let scroll = (pointer.y - grab - rect.top()) / travel * max;
            state.view.pitch_scroll = scroll.clamp(0.0, max);
        }
    } else {
        state.drags.scroll_bar = None;
    }

    let palette = Palette::of_ui(ui);
    let active = response.hovered() || state.drags.scroll_bar.is_some();
    ui.painter().rect_filled(rect, 0.0, palette.ink(14));
    let handle = Rect::from_min_size(
        egui::pos2(rect.left(), top(state.view.pitch_scroll)),
        Vec2::new(rect.width(), size),
    );
    let ink = palette.ink(if active { 170 } else { 100 });
    ui.painter()
        .rect_filled(handle.shrink2(Vec2::new(2.0, 1.0)), 4.0, ink);
}
