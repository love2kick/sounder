//! The keys at the left of the notes and the note that the user hears.

use eframe::egui::{self, Align2, FontId, Id, Pos2, Rect, Sense, Ui, Vec2};
use sounder_dsp::param::note_name;
use sounder_engine::TrackId;

use super::ClipEditorUi;
use super::note_grid::{Grid, is_black};
use crate::controller::Controller;
use crate::gui::actions::{Action, MidiAction};
use crate::gui::drums;
use crate::gui::info::Hint;
use crate::gui::mixer::cut_text;
use crate::gui::theme::{KEY_BLACK, KEY_WHITE, Palette, on_color};

/// From this row height, the key column names each white key and the notes show their pitch.
pub(super) const LABEL_ROW: f32 = 14.0;

/// A press on the key column. The key under the pointer sounds until the
/// release, also while the drag scrolls the rows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct KeyPress {
    pitch: u8,
    /// The height of the pointer and the vertical scroll at the press.
    from: f32,
    scroll: f32,
}

/// What the user did on the key column in this frame.
pub(super) struct KeyColumn {
    /// The pitch of a clicked key: the editor selects its notes.
    pub(super) select: Option<u8>,
    /// The vertical pointer move of a Ctrl+Alt drag in points: down makes
    /// the rows higher, up makes them lower.
    pub(super) zoom: f32,
    /// The pointer height of the drag (the anchor of the row zoom).
    pub(super) anchor: f32,
}

/// Give the pitch and the name of each pad of a drum track, for example
/// "1 Kick". Empty for the other tracks.
pub(super) fn pad_names(controller: &Controller, track: TrackId) -> Vec<(u8, String)> {
    let instrument = (controller.project().track(track)).and_then(|t| t.instrument.as_ref());
    let (Some(instrument), Some(pitches)) = (instrument, controller.pad_notes(track)) else {
        return Vec::new();
    };
    let name = |pad| format!("{} {}", pad + 1, drums::pad_name(instrument, pad));
    (pitches.into_iter().enumerate())
        .map(|(pad, pitch)| (pitch, name(pad)))
        .collect()
}

/// Draw the keys on the left. A press on a key plays the note, a drag scrolls
/// the rows. With rows of [`LABEL_ROW`] points or more, each white key shows
/// its name, else only C. The keys of the `pads` of a drum track show the pad
/// names, and the `lit` pads light.
pub(super) fn keys(
    ui: &mut Ui,
    grid: &Grid,
    (pads, lit): (&[(u8, String)], [bool; sounder_dsp::drums::PADS]),
    state: &mut ClipEditorUi,
    pressed: &mut Option<u8>,
) -> KeyColumn {
    let width = state.margins[0];
    let column = Rect::from_min_max(
        Pos2::new(grid.rect.left() - width, grid.rect.top()),
        Pos2::new(grid.rect.left(), grid.rect.bottom()),
    );
    let painter = ui.painter_at(column);
    let palette = Palette::of_ui(ui);
    let all_names = grid.row >= LABEL_ROW;
    let font = FontId::proportional((grid.row * 0.7).clamp(8.0, 11.0));
    for (row, &pitch) in grid.rows.pitches.iter().enumerate() {
        let y = grid.row_y(row);
        if y + grid.row < column.top() || y > column.bottom() {
            continue;
        }
        let key = Rect::from_min_size(
            Pos2::new(column.left(), y),
            Vec2::new(width - 1.0, grid.row - 1.0),
        );
        if let Some(pad) = pads.iter().position(|(note, _)| *note == pitch) {
            let (fill, ink) = if lit[pad] {
                (drums::LIT_COLOR, on_color(drums::LIT_COLOR))
            } else {
                (palette.pad, palette.pad_text)
            };
            painter.rect_filled(key, 1.0, fill);
            let font = FontId::proportional((grid.row * 0.85).clamp(8.0, 12.0));
            let mut names = ui.new_child(egui::UiBuilder::new());
            names.set_clip_rect(key.intersect(painter.clip_rect()));
            cut_text(
                &names,
                key.shrink2(Vec2::new(3.0, 0.0)),
                &pads[pad].1,
                (font, ink),
                Align2::LEFT_CENTER,
            );
            continue;
        }
        let black = is_black(pitch);
        let fill = if black { KEY_BLACK } else { KEY_WHITE };
        painter.rect_filled(key, 1.0, fill);
        if pitch % 12 == 0 || (all_names && !black) {
            painter.text(
                key.right_center() - Vec2::new(3.0, 0.0),
                Align2::RIGHT_CENTER,
                note_name(pitch),
                font.clone(),
                on_color(fill),
            );
        }
    }
    let response = ui.interact(
        column,
        Id::unique("piano roll keys"),
        Sense::click_and_drag(),
    );
    let zooming = ui.input(|i| i.modifiers.command && i.modifiers.alt);
    if !zooming
        && response.is_pointer_button_down_on()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let press = *state.key_press.get_or_insert_with(|| KeyPress {
            pitch: grid.pitch_at(pointer.y),
            from: pointer.y,
            scroll: state.pitch_scroll,
        });
        *pressed = Some(press.pitch);
        if response.dragged() {
            // The next frame keeps the scroll in the rows and shows it.
            state.pitch_scroll = press.scroll - (pointer.y - press.from);
            ui.ctx().request_repaint();
        }
    } else {
        state.key_press = None;
    }
    let response = response.hint(
        "Press a key to hear it, drag to scroll. A click selects the notes of the pitch (Shift \
         adds them). Ctrl+Alt and a drag up or down change the row height.",
    );
    let zoom = if zooming && response.dragged() {
        response.drag_delta().y
    } else {
        0.0
    };
    KeyColumn {
        select: response
            .clicked()
            .then(|| response.interact_pointer_pos())
            .flatten()
            .map(|pointer| grid.pitch_at(pointer.y)),
        zoom,
        anchor: response
            .interact_pointer_pos()
            .map_or(grid.rect.center().y, |p| p.y),
    }
}

/// Start and end the note that the user hears: the pressed key or note.
pub(super) fn update_preview(
    state: &mut ClipEditorUi,
    track: TrackId,
    pressed: Option<u8>,
    actions: &mut Vec<Action>,
) {
    let wanted = pressed.map(|pitch| (track, pitch));
    if state.preview == wanted {
        return;
    }
    if let Some((track, pitch)) = state.preview.take() {
        actions.push(MidiAction::PreviewNote(track, pitch, 0).into());
    }
    if let Some((track, pitch)) = wanted {
        actions.push(MidiAction::PreviewNote(track, pitch, state.new_velocity).into());
        state.preview = wanted;
    }
}
