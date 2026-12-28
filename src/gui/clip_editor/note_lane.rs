//! The lane under the notes: its choice, its buttons and its top edge.

use eframe::egui::{
    self, Button, CursorIcon, Id, Popup, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use sounder_core::midi::ControlKind;
use sounder_model::MidiClip;

use super::{ClipEditorUi, KEY_WIDTH};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// The limits of the height of the lane under the notes in points.
pub(super) const MIN_LANE_HEIGHT: f32 = 56.0;

pub(super) const MAX_LANE_HEIGHT: f32 = 240.0;

/// The lane below the notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lane {
    /// The note velocities.
    Velocity,
    /// The note chances.
    Chance,
    /// The values of one controller.
    Control(ControlKind),
}

/// The lane that shows and the values of its menu.
pub(super) struct LaneChoice {
    pub(super) shown: Lane,
    /// The controller number of the "CC" choice.
    cc: u8,
    /// The key of the "Key pressure" choice (polyphonic aftertouch).
    pressure_key: u8,
}

impl Default for LaneChoice {
    fn default() -> Self {
        Self {
            shown: Lane::Velocity,
            cc: 74,
            pressure_key: 60,
        }
    }
}

/// The top edge of the lane under the notes: a drag changes the lane height.
/// The new height goes to `lane_height` at the end of the drag.
pub(super) fn lane_edge(
    ui: &mut Ui,
    grid: Rect,
    lane: Rect,
    state: &mut ClipEditorUi,
    lane_height: &mut f32,
) {
    let edge = Rect::from_min_max(
        Pos2::new(grid.left() - state.view.margins[0], grid.bottom()),
        Pos2::new(lane.right(), lane.top()),
    );
    let response = ui
        .interact(edge, Id::unique("lane edge"), Sense::drag())
        .on_hover_cursor(CursorIcon::ResizeVertical)
        .hint("Drag to change the height of the lane");
    let palette = Palette::of_ui(ui);
    let color = if response.hovered() || response.dragged() {
        palette.ink(120)
    } else {
        palette.ink(30)
    };
    ui.painter()
        .hline(edge.x_range(), edge.center().y, Stroke::new(1.0, color));
    if response.dragged() {
        let height = state.drags.lane_height.unwrap_or(lane.height()) - response.drag_delta().y;
        state.drags.lane_height = Some(height.clamp(MIN_LANE_HEIGHT, MAX_LANE_HEIGHT));
    }
    if response.drag_stopped()
        && let Some(height) = state.drags.lane_height.take()
    {
        *lane_height = height;
    }
}

/// The controller lanes that the lane menu always offers after "Bend" and "Mod".
const MORE_LANES: [ControlKind; 2] = [ControlKind::Cc(64), ControlKind::ChannelPressure];

/// The name of a lane for the menus.
pub(super) fn lane_name(lane: Lane) -> String {
    match lane {
        Lane::Velocity => "Velocity".to_owned(),
        Lane::Chance => "Chance".to_owned(),
        Lane::Control(kind) => kind.name(),
    }
}

/// The lane choices: velocity, chance and the controllers.
pub(super) fn lane_choices(ui: &mut Ui, lane: &mut LaneChoice, midi: &MidiClip) {
    ui.selectable_value(&mut lane.shown, Lane::Velocity, "Velocity");
    ui.selectable_value(&mut lane.shown, Lane::Chance, "Chance")
        .hint("The chance that a note plays at each pass");
    let mut kinds = vec![ControlKind::PitchBend, ControlKind::Cc(1)];
    kinds.extend(MORE_LANES);
    for kind in midi.control_kinds() {
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    for kind in kinds {
        let mark = if midi.controls().iter().any(|c| c.kind == kind) {
            "● "
        } else {
            ""
        };
        ui.selectable_value(
            &mut lane.shown,
            Lane::Control(kind),
            format!("{mark}{}", kind.name()),
        );
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut lane.cc)
                .range(0..=127)
                .prefix("CC "),
        );
        if ui
            .small_button("Show")
            .hint("Show the lane of this controller number")
            .clicked()
        {
            lane.shown = Lane::Control(ControlKind::Cc(lane.cc));
        }
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut lane.pressure_key)
                .range(0..=127)
                .custom_formatter(|value, _| sounder_dsp::param::note_name(value.round() as u8)),
        );
        if ui
            .small_button("Key pressure")
            .hint("Show the polyphonic aftertouch lane of this key")
            .clicked()
        {
            lane.shown = Lane::Control(ControlKind::PolyPressure(lane.pressure_key));
        }
    });
}

/// The column of lane buttons left of the lane: "Vel", "Chance", "Bend",
/// "Mod" and "CC…" (a menu with the other controllers).
pub(super) fn lane_buttons(ui: &mut Ui, rect: Rect, lane: &mut LaneChoice, midi: &MidiClip) {
    // A small padding: the names fit the narrow column. No minimum button
    // height: a button higher than its row goes below the lane, and the
    // detail area then grows a little in each frame.
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(2.0, 0.0);
        ui.spacing_mut().interact_size.y = 0.0;
        lane_button_column(ui, rect, lane, midi);
    });
}

/// Show the buttons of [`lane_buttons`].
fn lane_button_column(ui: &mut Ui, rect: Rect, lane: &mut LaneChoice, midi: &MidiClip) {
    let column = Rect::from_min_max(
        egui::pos2(rect.left() - KEY_WIDTH + 2.0, rect.top() + 2.0),
        egui::pos2(rect.left() - 2.0, rect.bottom() - 2.0),
    );
    let choices = [
        ("Vel", Lane::Velocity, "The note velocities"),
        ("Chance", Lane::Chance, "The chance that a note plays"),
        ("Bend", Lane::Control(ControlKind::PitchBend), "Pitch bend"),
        (
            "Mod",
            Lane::Control(ControlKind::Cc(1)),
            "The mod wheel (CC 1)",
        ),
    ];
    let height = (column.height() / 5.0).min(16.0);
    let size = Vec2::new(column.width(), height - 1.0);
    for (index, (text, choice, hint)) in choices.into_iter().enumerate() {
        let rect = Rect::from_min_size(column.min + Vec2::new(0.0, index as f32 * height), size);
        let button = Button::selectable(lane.shown == choice, RichText::new(text).size(8.5))
            .frame_when_inactive(true)
            .truncate();
        if ui.put(rect, button).hint(hint).clicked() {
            lane.shown = choice;
        }
    }
    let other = matches!(lane.shown, Lane::Control(kind)
        if kind != ControlKind::PitchBend && kind != ControlKind::Cc(1));
    let text = match lane.shown {
        Lane::Control(ControlKind::Cc(number)) if other => format!("CC{number}"),
        _ => "CC…".to_owned(),
    };
    let rect = Rect::from_min_size(column.min + Vec2::new(0.0, 4.0 * height), size);
    let response = ui
        .put(
            rect,
            Button::selectable(other, RichText::new(text).size(8.5))
                .frame_when_inactive(true)
                .truncate(),
        )
        .hint("The other controllers: sustain, pressure and any CC number");
    Popup::menu(&response).show(|ui| lane_choices(ui, lane, midi));
}
