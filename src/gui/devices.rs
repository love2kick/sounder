//! The device panel: the instrument and the effect chain of one channel.
//!
//! A menu in the title row of the detail area selects the channel: a track, a
//! return track or the master (see [`title`]). The title shows the channel
//! color, the instrument and the number of effects. A strip of small boxes
//! under it is the map of the chain: a click scrolls to the device, a drag
//! moves it. A MIDI track shows its MIDI effects, then its instrument, then
//! its audio effects. The panel keeps the scroll position of each channel. Each device is a compact box: a title bar (collapse, power switch,
//! name, plugin preset bar, remove) and knobs in sections (see
//! [`super::params`]).
//!
//! A click on a box selects the device: Delete removes it, Ctrl+D duplicates
//! it, Ctrl+C copies it and Ctrl+V pastes the copy after it. Drag the name of
//! a device to a new place in the chain, to the "+" at the end, or to a track
//! header in the Session view, the Arrangement view or the mixer. Ctrl at the
//! drop makes a copy. A right-click on a box opens its menu (see
//! [`super::menus`]).
//!
//! Each box shows what the device does: a meter of its output peak and its
//! CPU load in the title bar, the gain reduction of the compressor, and the
//! response curve of the EQ and the filter (see [`super::curves`]). The first
//! EQ or filter of the channel that is on also shows the spectrum of its output.

use eframe::egui::{Frame, Response, ScrollArea, Stroke, Ui, Vec2};
use sounder_engine::{ChannelTarget, DeviceId, TrackId};
use sounder_model::{DeviceModel, Project};
use std::collections::HashMap;

use super::actions::Action;
use super::browser::{self, BrowserDrag};
use super::{curves, instrument, menus};
use crate::browser::BrowserItem;
use crate::controller::Controller;

mod chain_strip;
mod channels;
mod device_box;
mod drops;
mod keys;
mod plugin_box;
mod title;

use self::chain_strip::chain_strip;
pub use self::channels::channel_name;
use self::channels::default_channel;
pub(crate) use self::device_box::device_box;
pub use self::device_box::{collapse_toggle, output_meter};
pub use self::drops::accept_device_drop;
use self::drops::{add_target, drop_target};
use self::keys::selection_keys;
pub use self::plugin_box::{plugin_menu, plugin_status, preset_bar, window_button, window_hint};
pub use self::title::{bar_title, clip_bar_title, clip_title, color_bar, drum_owner, title};

/// The space between two device boxes at the place of a drop, in points.
const DROP_GAP: f32 = 6.0;

/// The payload of a device drag: the dragged device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceDrag(pub DeviceId);

/// The selected box of the device panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selected {
    /// An effect device.
    Device(DeviceId),
    /// The instrument of a MIDI track.
    Instrument(TrackId),
}

/// The state of the device panel.
#[derive(Debug, Default)]
pub struct DevicePanelUi {
    /// The channel that the panel shows. `None` selects the keys track.
    channel: Option<ChannelTarget>,
    selected: Option<Selected>,
    /// Tells if the chain scrolls to the selected device in the next frame.
    scroll: bool,
    /// The chain position under a dragged item in the last frame: the boxes
    /// move apart there, so the place of the drop is clear.
    gap: Option<usize>,
    /// The scroll position of the chain of each channel that the panel showed.
    offsets: HashMap<ChannelTarget, Vec2>,
    /// The channel of the last frame: a new channel gets its own scroll position back.
    shown: Option<ChannelTarget>,
    /// The devices of the shown channel in the last frame: a new device in
    /// the same channel is selected and scrolls into view.
    known: Vec<DeviceId>,
    /// The favourite browser items of the settings, for the preset browser
    /// of the synth header (see [`Self::set_favorites`]).
    favorites: Vec<String>,
}

impl DevicePanelUi {
    /// Keep the favourite browser items of the settings for the synth header.
    pub fn set_favorites(&mut self, favorites: &[String]) {
        if self.favorites != favorites {
            self.favorites = favorites.to_vec();
        }
    }

    /// Show a channel. The selected device stays selected only if it is in the channel.
    pub fn show_channel(&mut self, target: ChannelTarget) {
        self.channel = Some(target);
    }

    /// Show a channel and select one of its devices. The chain scrolls to it.
    pub fn select_device(&mut self, target: ChannelTarget, device: DeviceId) {
        self.channel = Some(target);
        self.selected = Some(Selected::Device(device));
        self.scroll = true;
    }

    /// Show a track and select its instrument. The chain starts with it.
    pub fn select_instrument(&mut self, track: TrackId) {
        let target = ChannelTarget::Track(track);
        self.channel = Some(target);
        self.selected = Some(Selected::Instrument(track));
        self.offsets.remove(&target);
    }

    /// The channel that the panel shows, or `None` before the first frame.
    pub fn channel(&self) -> Option<ChannelTarget> {
        self.channel
    }

    /// The channel that the panel shows in this project: without a choice of
    /// the user, the keys track, the first track or the master.
    pub fn shown_channel(&self, controller: &Controller) -> ChannelTarget {
        self.channel
            .filter(|target| controller.project().has_channel(*target))
            .unwrap_or_else(|| default_channel(controller))
    }

    /// The selected device and its channel, or `None` if no device is selected.
    pub fn selected_device(&self) -> Option<(ChannelTarget, DeviceId)> {
        match (self.channel, self.selected) {
            (Some(target), Some(Selected::Device(device))) => Some((target, device)),
            _ => None,
        }
    }

    /// Tell if a device or the instrument is selected: then the Delete key
    /// and the copy keys act on it.
    pub fn has_selection(&self) -> bool {
        self.selected.is_some()
    }

    /// Clear the device selection: the Delete key and the copy keys go to the views again.
    pub fn deselect(&mut self) {
        self.selected = None;
    }
}

/// Give the channel that the panel shows. A channel that does not exist
/// selects the keys track (or the first track, or the master).
fn resolve_channel(controller: &Controller, panel: &mut DevicePanelUi) -> ChannelTarget {
    let target = panel.shown_channel(controller);
    panel.channel = Some(target);
    target
}

/// The smallest width of a device box in points: the title row fits.
const MIN_BOX_WIDTH: f32 = 140.0;

/// The width of the scroll bars of the chain in points: thick enough to see
/// and to grab (the default solid bar is 6 points).
const CHAIN_BAR_WIDTH: f32 = 10.0;

/// Show the panel. Add the actions of the user to `actions`.
///
/// The title row of the detail area shows the channel menu (see [`title`]).
/// `keys` tells if the computer keyboard plays notes.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    panel: &mut DevicePanelUi,
    keys: bool,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let target = resolve_channel(controller, panel);
    let devices = project.devices(target).unwrap_or_default();
    panel.selected = panel
        .selected
        .filter(|selected| is_in_channel(project, target, devices, *selected));
    // A device that came new in this channel (from a menu, the browser or an
    // agent) is selected, and the chain scrolls to it.
    if panel.shown == Some(target)
        && let Some(new) = devices.iter().rev().find(|d| !panel.known.contains(&d.id))
        // "New LFO on this knob": the knob with the card stays in view.
        && !super::mod_card::edits_device(ui.ctx(), new.id)
    {
        panel.selected = Some(Selected::Device(new.id));
        panel.scroll = true;
    }
    panel.known = devices.iter().map(|d| d.id).collect();
    if let Some(device) = super::mod_card::take_device(ui.ctx()) {
        panel.select_device(target, device);
    }
    selection_keys(ui, controller, panel, target, devices, actions);
    // A visible tuner or spectrum analyzer comes first: else the first EQ or filter.
    let curve = devices
        .iter()
        .find(|d| curves::has_curve(d.kind) && !d.bypass);
    super::scope_choice::offer(ui.ctx(), curve.map(|d| d.id));

    if devices.len() > 1 {
        chain_strip(ui, controller, panel, target, devices, actions);
    }

    // The chain scrolls inside the panel: the panel keeps the height that the user set.
    // Solid scroll bars show that more of the chain is below or to the right.
    ui.spacing_mut().scroll = eframe::egui::style::ScrollStyle {
        bar_width: CHAIN_BAR_WIDTH,
        ..eframe::egui::style::ScrollStyle::solid()
    };
    let mut area = ScrollArea::both()
        .id_salt("device_chain")
        .auto_shrink([false, false])
        .max_height(ui.available_height());
    if panel.shown != Some(target) {
        area = area.scroll_offset(panel.offsets.get(&target).copied().unwrap_or_default());
    }
    let output = area.show(ui, |ui| {
        ui.horizontal_top(|ui| {
            let gap = panel.gap.take();
            // The MIDI effects come first, then the instrument, then the audio effects.
            let midi_count = devices.iter().take_while(|d| d.kind.is_midi()).count();
            for (position, device) in devices.iter().enumerate() {
                if position == midi_count {
                    instrument_box(ui, controller, panel, target, midi_count, keys, actions);
                }
                if gap == Some(position) {
                    ui.add_space(DROP_GAP);
                }
                let selected = panel.selected == Some(Selected::Device(device.id));
                let response = device_frame(ui, ("device box", device.id.0), selected, |ui| {
                    device_box(ui, controller, device, actions);
                });
                if selected && std::mem::take(&mut panel.scroll) {
                    response.scroll_to_me(None);
                }
                if response.clicked() || response.drag_started() {
                    panel.selected = Some(Selected::Device(device.id));
                }
                drop_target(ui, &response, controller, panel, target, position, actions);
                response.context_menu(|ui| {
                    menus::device_menu(
                        ui,
                        controller,
                        target,
                        device,
                        position,
                        devices.len(),
                        actions,
                    );
                });
            }
            if midi_count == devices.len() {
                instrument_box(ui, controller, panel, target, midi_count, keys, actions);
            }
            if gap == Some(devices.len()) {
                ui.add_space(DROP_GAP);
            }
            add_target(ui, controller, target, devices.is_empty(), actions);
        });
    });
    panel.offsets.insert(target, output.state.clamped_offset());
    panel.shown = Some(target);
}

/// Tell if the selection is a device of the channel, or the instrument of the channel.
fn is_in_channel(
    project: &Project,
    target: ChannelTarget,
    devices: &[DeviceModel],
    selected: Selected,
) -> bool {
    match selected {
        Selected::Device(id) => devices.iter().any(|d| d.id == id),
        Selected::Instrument(track) => {
            target == ChannelTarget::Track(track)
                && project.track(track).is_some_and(|t| t.instrument.is_some())
        }
    }
}

/// Show the instrument box of a MIDI track. Other channels show nothing.
///
/// A dropped device goes to `position`: after the MIDI effects.
fn instrument_box(
    ui: &mut Ui,
    controller: &Controller,
    panel: &mut DevicePanelUi,
    target: ChannelTarget,
    position: usize,
    keys: bool,
    actions: &mut Vec<Action>,
) {
    let ChannelTarget::Track(id) = target else {
        return;
    };
    let Some(track) = controller.project().track(id).filter(|t| t.is_midi()) else {
        return;
    };
    let selected = panel.selected == Some(Selected::Instrument(id));
    let response = device_frame(ui, ("instrument box", id.0), selected, |ui| {
        instrument::show(ui, controller, track, keys, &panel.favorites, actions);
    });
    if response.clicked() && track.instrument.is_some() {
        panel.selected = Some(Selected::Instrument(id));
    }
    // A browser item on the instrument replaces it, or loads into it (a preset, a kit, a sample).
    let item_on_instrument = response
        .dnd_hover_payload::<BrowserDrag>()
        .is_some_and(|drag| !matches!(drag.0, BrowserItem::Effect(_)));
    if item_on_instrument {
        browser::accept_instrument_drop(ui, &response, controller, id, actions);
    } else {
        drop_target(ui, &response, controller, panel, target, position, actions);
    }
    response.context_menu(|ui| {
        menus::instrument_menu(ui, controller, track, actions);
    });
}

/// Show a device box with a frame in the selection color for a selected
/// box. Give the response of its background for the clicks, the drops and
/// the right-click menu.
fn device_frame(
    ui: &mut Ui,
    id_salt: impl eframe::egui::AsIdSalt,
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

#[cfg(test)]
mod tests;
