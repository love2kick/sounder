//! The chain of the shown channel: the boxes of the MIDI effects, of the instrument and of the
//! audio effects.

use eframe::egui::style::ScrollStyle;
use eframe::egui::{AsIdSalt, Frame, Response, ScrollArea, Stroke, Ui};
use sounder_engine::ChannelTarget;
use sounder_model::DeviceModel;

use super::device_box::device_box;
use super::drops::{add_target, drop_target};
use super::{DevicePanelUi, Selected};
use crate::browser::BrowserItem;
use crate::controller::Controller;
use crate::gui::actions::Action;
use crate::gui::browser::{self, BrowserDrag};
use crate::gui::{instrument, menus};

/// The space between two device boxes at the place of a drop, in points.
const DROP_GAP: f32 = 6.0;

/// The smallest width of a device box in points: the title row fits.
const MIN_BOX_WIDTH: f32 = 140.0;

/// The width of the scroll bars of the chain in points: thick enough to see
/// and to grab (the default solid bar is 6 points).
const CHAIN_BAR_WIDTH: f32 = 10.0;

/// The chain that the panel shows in one frame.
#[derive(Clone, Copy)]
pub(super) struct Chain<'a> {
    pub controller: &'a Controller,
    /// The channel of the chain.
    pub target: ChannelTarget,
    pub devices: &'a [DeviceModel],
    /// Tells if the computer keyboard plays notes.
    pub keys: bool,
}

impl Chain<'_> {
    /// Show the boxes in an area that scrolls inside the panel: the panel keeps the height that
    /// the user set.
    pub fn show(&self, ui: &mut Ui, panel: &mut DevicePanelUi, actions: &mut Vec<Action>) {
        // Solid scroll bars show that more of the chain is below or to the right.
        ui.spacing_mut().scroll = ScrollStyle {
            bar_width: CHAIN_BAR_WIDTH,
            ..ScrollStyle::solid()
        };
        let mut area = ScrollArea::both()
            .id_salt("device_chain")
            .auto_shrink([false, false])
            .max_height(ui.available_height());
        if panel.shown != Some(self.target) {
            let offset = panel.offsets.get(&self.target).copied();
            area = area.scroll_offset(offset.unwrap_or_default());
        }
        let output = area.show(ui, |ui| {
            ui.horizontal_top(|ui| self.boxes(ui, panel, actions));
        });
        panel
            .offsets
            .insert(self.target, output.state.clamped_offset());
        panel.shown = Some(self.target);
    }

    /// Give the place of the instrument: the MIDI effects come first, then the instrument, then
    /// the audio effects.
    fn instrument_position(&self) -> usize {
        self.devices.iter().take_while(|d| d.kind.is_midi()).count()
    }

    /// Show the boxes in their order, the space for a dragged item and the "+" at the end.
    fn boxes(&self, ui: &mut Ui, panel: &mut DevicePanelUi, actions: &mut Vec<Action>) {
        let gap = panel.gap.take();
        let instrument = self.instrument_position();
        for (position, device) in self.devices.iter().enumerate() {
            if position == instrument {
                self.instrument_box(ui, panel, position, actions);
            }
            if gap == Some(position) {
                ui.add_space(DROP_GAP);
            }
            self.effect_box(ui, panel, (position, device), actions);
        }
        let end = self.devices.len();
        if instrument == end {
            self.instrument_box(ui, panel, end, actions);
        }
        if gap == Some(end) {
            ui.add_space(DROP_GAP);
        }
        add_target(ui, self, actions);
    }

    /// Show the box of the effect `device` at `position` with its drops and its menu.
    fn effect_box(
        &self,
        ui: &mut Ui,
        panel: &mut DevicePanelUi,
        (position, device): (usize, &DeviceModel),
        actions: &mut Vec<Action>,
    ) {
        let this = Some(Selected::Device(device.id));
        let selected = panel.selected == this;
        let response = device_frame(ui, ("device box", device.id.0), selected, |ui| {
            device_box(ui, self.controller, device, actions);
        });
        if selected && std::mem::take(&mut panel.scroll) {
            response.scroll_to_me(None);
        }
        if response.clicked() || response.drag_started() {
            panel.selected = this;
        }
        self.accept_drop(ui, &response, panel, position, actions);
        response.context_menu(|ui| {
            menus::device_menu(
                ui,
                self.controller,
                self.target,
                device,
                position,
                self.devices.len(),
                actions,
            );
        });
    }

    /// Show the instrument box of a MIDI track. Other channels show nothing.
    ///
    /// A dropped device goes to `position`: after the MIDI effects.
    fn instrument_box(
        &self,
        ui: &mut Ui,
        panel: &mut DevicePanelUi,
        position: usize,
        actions: &mut Vec<Action>,
    ) {
        let ChannelTarget::Track(id) = self.target else {
            return;
        };
        let project = self.controller.project();
        let Some(track) = project.track(id).filter(|t| t.is_midi()) else {
            return;
        };
        let this = Some(Selected::Instrument(id));
        let selected = panel.selected == this;
        let response = device_frame(ui, ("instrument box", id.0), selected, |ui| {
            let favorites = &panel.favorites;
            instrument::show(ui, self.controller, track, self.keys, favorites, actions);
        });
        if response.clicked() && track.instrument.is_some() {
            panel.selected = this;
        }
        // A browser item on the instrument replaces it, or loads into it (a preset, a kit, a sample).
        let item_on_instrument = response
            .dnd_hover_payload::<BrowserDrag>()
            .is_some_and(|drag| !matches!(drag.0, BrowserItem::Effect(_)));
        if item_on_instrument {
            browser::accept_instrument_drop(ui, &response, self.controller, id, actions);
        } else {
            self.accept_drop(ui, &response, panel, position, actions);
        }
        response.context_menu(|ui| {
            menus::instrument_menu(ui, self.controller, track, actions);
        });
    }

    /// Take a drop on the box at `position`, and keep the place under a dragged item: the boxes
    /// move apart there in the next frame.
    fn accept_drop(
        &self,
        ui: &Ui,
        response: &Response,
        panel: &mut DevicePanelUi,
        position: usize,
        actions: &mut Vec<Action>,
    ) {
        if let Some(at) = drop_target(ui, response, self, position, actions) {
            panel.gap = Some(at);
        }
    }
}

/// Show a device box with a frame in the selection color for a selected
/// box. Give the response of its background for the clicks, the drops and
/// the right-click menu.
fn device_frame(
    ui: &mut Ui,
    id_salt: impl AsIdSalt,
    selected: bool,
    contents: impl FnOnce(&mut Ui),
) -> Response {
    menus::clickable(ui, id_salt, |ui| {
        let mut frame = Frame::group(ui.style());
        if selected {
            frame = frame.stroke(Stroke::new(2.0, ui.visuals().selection.stroke.color));
        }
        frame.show(ui, |ui| {
            // A folded box keeps room for its title row and its buttons.
            ui.set_min_width(MIN_BOX_WIDTH);
            ui.vertical(contents);
        });
    })
}
