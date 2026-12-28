//! The rows of the MIDI input ports in the Settings and in the MIDI window: a light, the name
//! and the hint of each port.

use eframe::egui::{Response, Role, Sense, Ui, Vec2, WidgetInfo};
use sounder_io::midi::{MidiPort, PortKind};

use super::theme::Palette;
use crate::controller::Controller;
use crate::gui::info::Hint;

/// The radius of a light in points.
const LIGHT_RADIUS: f32 = 4.0;

/// Show the light of an input port: it is on for a short time after each message. The light has
/// a fixed place, also for a closed port.
pub fn light(ui: &mut Ui, controller: &Controller, port: &MidiPort) {
    let size = Vec2::new(LIGHT_RADIUS * 2.0 + 4.0, ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let rest = controller.midi_light(&port.id);
    let name = if rest.is_some() {
        "MIDI comes in"
    } else {
        "No MIDI comes in"
    };
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, name));
    let palette = Palette::of_ui(ui);
    if let Some(rest) = rest {
        (ui.painter()).circle_filled(rect.center(), LIGHT_RADIUS, palette.ok);
        ui.ctx().request_repaint_after(rest);
    }
    let edge = eframe::egui::Stroke::new(1.0, palette.hint);
    (ui.painter()).circle_stroke(rect.center(), LIGHT_RADIUS, edge);
    response.hint("Lights when notes or controller values come in from this port");
}

/// Add the hint of an input port to its control: what the port is, and what a click does.
pub fn port_hint(
    response: Response,
    controller: &Controller,
    ports: &[MidiPort],
    port: &MidiPort,
) -> Response {
    response.hint_with(|| {
        let on = |port: &MidiPort| controller.midi_input_is_on(&port.id);
        let other =
            |other: &MidiPort| other.id != port.id && other.device == port.device && on(other);
        match port.kind {
            _ if on(port) => "This port is open. Click to close it: it stays closed.",
            PortKind::Hardware if ports.iter().any(other) => {
                "Another port of this device is open. Two open ports can play each note two times."
            }
            PortKind::Hardware => "Click to open this port. It opens at each start.",
            PortKind::Unknown => {
                "The system does not tell if this is a device. Click to open it if your keyboard \
                 uses it. It opens at each start."
            }
            PortKind::Program => {
                "A port of another program or a virtual cable, not a keyboard. Click to open it."
            }
            PortKind::System => "A port of the system, not a keyboard. Click to open it.",
        }
        .to_owned()
    })
}
