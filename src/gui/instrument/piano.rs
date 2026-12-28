//! The piano strip of the instrument: it shows the notes of the computer keyboard and plays a
//! note on a click.

use eframe::egui::{self, Ui};
use sounder_engine::TrackId;

use crate::gui::actions::{Action, MidiAction};
use crate::gui::info::Hint;

/// The state of the computer keyboard for the piano strip.
#[derive(Debug, Clone, Default)]
pub struct KeysState {
    /// The octave of the keys: it starts with the note `(octave + 1) * 12`.
    pub octave: i32,
    /// The number of octaves that hold the notes of all keys.
    pub octaves: i32,
    /// The scale that the keys play, or `None` for the keys of a piano.
    pub scale: Option<sounder_model::ProjectScale>,
    /// The velocity of the keys.
    pub velocity: u8,
    /// The pitches of the held keys.
    pub held: Vec<u8>,
}

/// The ID of the [`KeysState`] in the egui data.
pub fn keys_state_id() -> egui::Id {
    egui::Id::unique("computer keyboard state")
}

/// The width of the piano strip in points: two octaves with white keys of 14 points.
const PIANO_WIDTH: f32 = 196.0;

/// The height of the piano strip in points.
const PIANO_HEIGHT: f32 = 32.0;

/// Show a piano strip of all notes of the computer keyboard: two octaves, or
/// more octaves in the same width with "Keys in scale". The keys that are not
/// in the scale are grey. A click plays a note on the instrument of the track. `played`
/// tells if the computer keyboard plays the track. The held
/// notes (mouse and computer keyboard) show in color.
pub(super) fn piano(ui: &mut Ui, track: TrackId, played: bool, actions: &mut Vec<Action>) {
    const WHITE: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    const BLACK: [(i32, f32); 5] = [(1, 1.0), (3, 2.0), (6, 4.0), (8, 5.0), (10, 6.0)];
    let keys = ui
        .data(|d| d.get_temp::<KeysState>(keys_state_id()))
        .unwrap_or(KeysState {
            octave: 3,
            octaves: 2,
            scale: None,
            velocity: 100,
            held: Vec::new(),
        });
    let base = (keys.octave + 1) * 12;
    let whites = 7 * keys.octaves as usize;
    let key_width = PIANO_WIDTH / whites as f32;
    let size = egui::vec2(PIANO_WIDTH, PIANO_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let black_height = PIANO_HEIGHT * 0.6;
    let pitch_at = |pos: egui::Pos2| -> Option<i32> {
        let x = pos.x - rect.left();
        if !rect.contains(pos) {
            return None;
        }
        let octave = (x / (7.0 * key_width)).floor() as i32;
        if pos.y - rect.top() < black_height {
            for (semitone, at) in BLACK {
                let center = (octave as f32 * 7.0 + at) * key_width;
                if (x - center).abs() < key_width * 0.3 {
                    return Some(base + octave * 12 + semitone);
                }
            }
        }
        let white = ((x / key_width) as usize).min(whites - 1);
        Some(base + (white / 7) as i32 * 12 + WHITE[white % 7])
    };
    let pressed_id = egui::Id::unique(("piano pressed", track.0));
    let pressed: Option<u8> = ui.data(|d| d.get_temp(pressed_id)).flatten();
    let pointer = response.interact_pointer_pos();
    let now = if response.is_pointer_button_down_on() {
        pointer
            .and_then(pitch_at)
            .and_then(|p| u8::try_from(p).ok())
            .filter(|p| *p < 128)
    } else {
        None
    };
    if now != pressed {
        if let Some(old) = pressed {
            actions.push(MidiAction::PreviewNote(track, old, 0).into());
        }
        if let Some(new) = now {
            actions.push(MidiAction::PreviewNote(track, new, keys.velocity).into());
        }
        ui.data_mut(|d| d.insert_temp(pressed_id, now));
    }
    let lit = |pitch: i32| {
        now.is_some_and(|p| i32::from(p) == pitch)
            || (played && keys.held.iter().any(|p| i32::from(*p) == pitch))
    };
    let painter = ui.painter_at(rect);
    let accent = ui.visuals().selection.bg_fill;
    let fill = |pitch: i32, key: egui::Color32| {
        let outside = |s: sounder_model::ProjectScale| !s.scale.contains(s.root, pitch as u8);
        if lit(pitch) {
            accent
        } else if played && keys.scale.is_some_and(outside) {
            crate::gui::theme::key_outside(key)
        } else {
            key
        }
    };
    let palette = crate::gui::theme::Palette::of_ui(ui);
    let stroke = palette.stroke(1.0, egui::Color32::from_gray(90));
    for white in 0..whites {
        let pitch = base + (white / 7) as i32 * 12 + WHITE[white % 7];
        let left = rect.left() + white as f32 * key_width;
        let key = egui::Rect::from_min_size(
            egui::pos2(left, rect.top()),
            egui::vec2(key_width, PIANO_HEIGHT),
        );
        let fill = fill(pitch, crate::gui::theme::KEY_WHITE);
        painter.rect_filled(key.shrink(0.5), 1.0, fill);
        painter.rect_stroke(key, 1.0, stroke, egui::StrokeKind::Inside);
        if white % 7 == 0 && pitch < 128 {
            painter.text(
                egui::pos2(key.center().x, key.bottom() - 2.0),
                egui::Align2::CENTER_BOTTOM,
                sounder_dsp::param::note_name(pitch.clamp(0, 127) as u8),
                crate::gui::small_font(ui.style()),
                crate::gui::theme::on_color(fill),
            );
        }
    }
    for octave in 0..keys.octaves {
        for (semitone, at) in BLACK {
            let pitch = base + octave * 12 + semitone;
            let center = rect.left() + (octave as f32 * 7.0 + at) * key_width;
            let key = egui::Rect::from_center_size(
                egui::pos2(center, rect.top() + black_height / 2.0),
                egui::vec2(key_width * 0.6, black_height),
            );
            painter.rect_filled(key, 1.0, fill(pitch, crate::gui::theme::KEY_BLACK));
        }
    }
    response.hint(
        "Click to play the instrument of this track. The colored keys play now. \
         Z and X change the octave of the computer keyboard. With \"Keys in scale\" the grey keys \
         are not in the project scale.",
    );
}
