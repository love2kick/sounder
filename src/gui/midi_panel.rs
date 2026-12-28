//! The panels of the MIDI effects: the arpeggiator ([`arp`]), the chord ([`chord`]), the scale
//! ([`scale`]), the note length ([`length`]), the velocity ([`velocity`]) and the random pitch
//! ([`random`]).
//!
//! Each panel has the picture of its values with a row of buttons and a row of knobs. To the
//! right of it, [`notes`] shows the notes that go in and that come out.
//!
//! While the pointer is on a panel, the keys of its `keys` belong to it.

use eframe::egui::{Align2, Button, Painter, Rect, Response, Ui, Vec2, pos2, vec2};
use sounder_engine::{DeviceKind, MidiNow};
use sounder_model::DeviceModel;

use super::actions::Action;
use super::info::Hint;
use super::lfo_panel::button_row;
use super::panel_parts::{PanelKnobs, Parts};
use super::panel_window::DevicePanel;
use super::picture::Keys;
use super::{history_picture, panel_window, picture, small_mono};
use crate::controller::Controller;
use crate::controller::note_history::NoteHistory;

mod arp;
mod chord;
mod length;
mod notes;
mod random;
mod scale;
mod velocity;

/// The width of the picture of the notes in the device panel in points.
const NOTES_WIDTH: f32 = 170.0;

/// The part of the width of a large panel that the picture of the notes takes.
const NOTES_PART: f32 = 0.4;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The height of the row of buttons in points.
const BUTTON_HEIGHT: f32 = 20.0;

/// Give the width of the picture of the values of a kind in points, or `None` without a panel.
fn main_width(kind: DeviceKind) -> Option<f32> {
    Some(match kind {
        DeviceKind::Arpeggiator => 424.0,
        DeviceKind::Chord => 300.0,
        DeviceKind::Scale | DeviceKind::Velocity => 260.0,
        DeviceKind::NoteLength | DeviceKind::Random => 280.0,
        _ => return None,
    })
}

/// Give the width of the panel of a kind in points.
fn width(kind: DeviceKind) -> f32 {
    main_width(kind).unwrap_or(0.0) + GAP + NOTES_WIDTH
}

/// What the engine tells of a MIDI effect.
#[derive(Clone, Copy)]
struct Live<'a> {
    /// The notes of the last seconds.
    history: Option<&'a NoteHistory>,
    /// The state of now while the engine runs the device.
    now: Option<&'a MidiNow>,
}

/// The part of a panel that its kind has for itself.
trait Kind {
    /// The controls over the picture.
    fn buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>);

    /// The picture of the values.
    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>);

    /// The controls under the picture.
    fn lower(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>);

    /// Do the keys of the panel.
    fn keys(&self, ui: &Ui, keys: &Keys, actions: &mut Vec<Action>);
}

/// Give the panel of a kind of MIDI effect.
pub fn panel(kind: DeviceKind) -> DevicePanel {
    DevicePanel::new(show, width(kind), [1000.0, 440.0], 300.0).quiet()
}

/// Show the panel of a MIDI effect. In the large view (`large`) the pictures fill the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let parts = Parts::new(
        controller,
        device,
        large,
        "MIDI effect panel",
        "Reset value",
    );
    let history = controller.note_history(device.id);
    let live = Live {
        history,
        now: history.and_then(NoteHistory::now),
    };
    let parts = &parts;
    let panel: Box<dyn Kind + '_> = match device.kind {
        DeviceKind::Arpeggiator => Box::new(arp::Panel::new(ui, parts, live)),
        DeviceKind::Chord => Box::new(chord::Panel::new(ui, parts, live)),
        DeviceKind::Scale => Box::new(scale::Panel::new(parts, live)),
        DeviceKind::NoteLength => Box::new(length::Panel::new(parts)),
        DeviceKind::Velocity => Box::new(velocity::Panel::new(parts, live)),
        _ => Box::new(random::Panel::new(parts, live)),
    };
    let least = width(device.kind);
    let whole = if large {
        ui.available_width().max(least)
    } else {
        least
    };
    let side = if large {
        (whole * NOTES_PART).round()
    } else {
        NOTES_WIDTH
    };
    let height = parts.picture_height(ui, BUTTON_HEIGHT, 1.0);
    let shown = ui.horizontal_top(|ui| {
        let gap = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.x = GAP;
        let main = whole - side - GAP;
        ui.vertical(|ui| {
            ui.set_width(main);
            parts.with_knobs(|knobs| {
                button_row(ui, main, |ui| panel.buttons(ui, knobs, actions));
                panel.picture(ui, vec2(main, height), actions);
                ui.horizontal_top(|ui| panel.lower(ui, knobs, actions));
            });
        });
        ui.vertical(|ui| {
            button_row(ui, side, |ui| {
                notes::legend(ui);
                parts.large_button(ui);
            });
            notes::show(ui, vec2(side, height + gap + parts.knob_height()), live);
        });
    });
    let rect = shown.response.rect;
    if ui.is_rect_visible(rect) {
        history_picture::ask(ui.ctx(), device.id);
        if history.is_some_and(|history| history.moves(notes::SECONDS)) {
            history_picture::keep_moving(ui.ctx());
        }
    }
    if panel_window::takes_keys(ui, rect) {
        panel.keys(ui, &picture::keys(ui), actions);
    }
}

/// Show a button over a picture. Give `true` for a click.
fn button(ui: &mut Ui, (name, width): (&str, f32), is_on: bool, hint: &str) -> bool {
    let button = Button::selectable(is_on, name);
    (ui.add_sized(vec2(width, BUTTON_HEIGHT), button).hint(hint)).clicked()
}

/// Paint a small text on a picture.
fn label(ui: &Ui, painter: &Painter, at: (f32, f32), align: Align2, text: &str) {
    let ink = ui.visuals().text_color().gamma_multiply(0.8);
    painter.text(pos2(at.0, at.1), align, text, small_mono(ui.style()), ink);
}

/// Give the part of the picture under the pointer, if the pointer is in `room`.
fn hover_in(response: &Response, room: Rect) -> Option<eframe::egui::Pos2> {
    response.hover_pos().filter(|at| room.contains(*at))
}
