//! The header of a track.

use eframe::egui::{self, Color32, Label, Rect, Response, RichText, Sense, Ui, vec2};
use sounder_engine::ChannelTarget;
use sounder_model::TrackModel;

use super::cell_paint::CELL_WIDTH;
use crate::controller::Controller;
use crate::gui::actions::{Action, SelectAction};
use crate::gui::groups::Order;
use crate::gui::info::Hint;
use crate::gui::{View, devices, groups, menus, mixer, synth_skin, track_controls, track_name};

/// The size of the arm, mute and solo buttons in a track header, in points.
const KIT_BUTTON: egui::Vec2 = vec2(22.0, 16.0);

/// A track in the header row.
#[derive(Clone, Copy)]
pub(super) struct Header<'a> {
    pub(super) track: &'a TrackModel,
    /// The place of the track in the project.
    pub(super) index: usize,
    pub(super) selected: bool,
}

/// Show the header of a track: the color, the name, the instrument, and the
/// arm, mute and solo buttons, with the track menu.
/// A selected header has the track color as its background. Give the response of
/// the header, and the place under a dragged track.
pub(super) fn track_header(
    ui: &mut Ui,
    controller: &Controller,
    header: Header<'_>,
    actions: &mut Vec<Action>,
) -> (Response, Option<groups::Target>) {
    let Header { track, index, .. } = header;
    let color = menus::track_color(track, index);
    let mut name_line = Rect::NOTHING;
    let response = menus::clickable(ui, ("session header", track.id.0), |ui| {
        header_frame(color, header.selected).show(ui, |ui| {
            // Three lines: the color, the handle and the name on the full
            // width, then the instrument, its badge and the MIDI activity
            // under the name, then the arm, mute and solo buttons.
            ui.vertical(|ui| {
                ui.set_width(CELL_WIDTH - 2.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                let (name_left, line) = first_line(ui, controller, track, color, actions);
                name_line = line;
                let indent = |ui: &mut Ui| {
                    ui.add_space((name_left - ui.cursor().left()).max(0.0));
                };
                ui.horizontal(|ui| {
                    indent(ui);
                    header_contents(ui, controller, track, actions);
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    indent(ui);
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.spacing_mut().button_padding = vec2(1.0, 0.0);
                    track_controls::buttons(ui, controller, track, true, KIT_BUTTON, actions);
                });
            });
        });
    });
    if response.clicked() {
        actions.push(SelectAction::Track(track.id).into());
    }
    let font = egui::TextStyle::Body.resolve(ui.style());
    let place = ("session name", name_line);
    track_name::show(ui, &response, place, track, font, actions);
    response.context_menu(|ui| menus::track_menu(ui, controller, track, View::Session, actions));
    let target = ChannelTarget::Track(track.id);
    devices::accept_device_drop(ui, &response, controller, target, actions);
    let drop = groups::accept_drop(ui, &response, controller, (index, Order::Right), actions);
    (response, drop)
}

/// The background and the border of a header in the track color `color`.
fn header_frame(color: Color32, selected: bool) -> egui::Frame {
    if selected {
        egui::Frame::new()
            .fill(color.gamma_multiply(0.45))
            .stroke(egui::Stroke::new(1.5, color))
            .corner_radius(3.0)
    } else {
        // The same border without a color: a selection moves nothing.
        egui::Frame::new().stroke(egui::Stroke::new(1.5, Color32::TRANSPARENT))
    }
}

/// Show the color, the handle and the name of a track. Give the left edge of the name, and the
/// place of the name up to the right end of the header.
fn first_line(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    color: Color32,
    actions: &mut Vec<Action>,
) -> (f32, Rect) {
    let text = RichText::new(format!("{} {}", track.id, track.name)).strong();
    ui.horizontal(|ui| {
        let (bar, _) = ui.allocate_exact_size(vec2(4.0, 16.0), Sense::hover());
        ui.painter().rect_filled(bar, 0.0, color);
        mixer::drag_handle(ui, controller, track, View::Session, actions);
        let left = ui.cursor().left();
        let name = ui
            .add(Label::new(text).truncate().selectable(false))
            .hint("Click: select the track. Double-click: rename it. Right-click: the track menu.");
        let line = name.rect.with_max_x(ui.max_rect().right());
        (left, line)
    })
    .inner
}

/// Show the instrument of a track with its badge, then the MIDI activity of
/// a MIDI track at the right end.
fn header_contents(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    // The activity dot takes this width at the right end.
    let tail = if track.is_midi() { 12.0 } else { 0.0 };
    let badge = synth_skin::badge_size(ui, track).x + 4.0;
    // A selectable label takes the clicks: the header background must get them.
    let label = ui
        .scope(|ui| {
            ui.set_max_width((ui.available_width() - badge - tail).max(0.0));
            ui.add(
                Label::new(RichText::new(menus::instrument_label(track)).small())
                    .truncate()
                    .selectable(false),
            )
        })
        .inner
        .hint_with(|| menus::instrument_hover(controller, track));
    let (badge_rect, _) = ui.allocate_exact_size(vec2(badge, label.rect.height()), Sense::hover());
    synth_skin::paint_badge(
        ui,
        badge_rect.left_center() + vec2(2.0, 0.0),
        track,
        synth_skin::BADGE_FONT,
    );
    let spot = ("session instrument", label.rect.union(badge_rect));
    menus::instrument_spot(ui, controller, track, spot, actions);
    if track.is_midi() {
        sounder_ui::widgets::activity_dot(ui, controller.midi_activity(track.id))
            .hint("MIDI activity: lights up when a note starts");
    }
}
