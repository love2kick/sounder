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

use std::collections::HashMap;

use eframe::egui::{Context, Ui, Vec2};
use sounder_engine::{ChannelTarget, DeviceId, TrackId};

use self::chain::Chain;
use self::chain_strip::chain_strip;
use self::channels::default_channel;
use self::keys::selection_keys;
use super::actions::Action;
use super::{curves, mod_card};
use crate::controller::Controller;

mod chain;
mod chain_strip;
mod channels;
mod device_box;
mod drops;
mod keys;
mod plugin_box;
mod plugin_menu;
mod title;
mod title_bar;

pub use self::channels::channel_name;
pub(crate) use self::device_box::device_box;
pub use self::drops::accept_device_drop;
pub use self::plugin_box::{plugin_status, preset_bar, window_button, window_hint};
pub use self::plugin_menu::plugin_menu;
pub use self::title::{bar_title, clip_bar_title, clip_title, color_bar, drum_owner, title};
pub use self::title_bar::{collapse_toggle, output_meter};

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

    /// Keep the selection right for the devices of now: a removed device is not selected, and a
    /// new device and the source of a modulation that the user opens are.
    fn update_selection(&mut self, ctx: &Context, chain: &Chain<'_>) {
        let devices = chain.devices;
        self.selected = self.selected.filter(|selected| match *selected {
            Selected::Device(id) => devices.iter().any(|d| d.id == id),
            Selected::Instrument(track) => {
                let project = chain.controller.project();
                chain.target == ChannelTarget::Track(track)
                    && project.track(track).is_some_and(|t| t.instrument.is_some())
            }
        });
        // A device that came new in this channel (from a menu, the browser or an
        // agent) is selected, and the chain scrolls to it.
        if self.shown == Some(chain.target)
            && let Some(new) = devices.iter().rev().find(|d| !self.known.contains(&d.id))
            // "New LFO on this knob": the knob with the card stays in view.
            && !mod_card::edits_device(ctx, new.id)
        {
            self.selected = Some(Selected::Device(new.id));
            self.scroll = true;
        }
        self.known = devices.iter().map(|d| d.id).collect();
        if let Some(device) = mod_card::take_device(ctx) {
            self.select_device(chain.target, device);
        }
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
    let target = resolve_channel(controller, panel);
    let devices = controller.project().devices(target).unwrap_or_default();
    let chain = Chain {
        controller,
        target,
        devices,
        keys,
    };
    panel.update_selection(ui.ctx(), &chain);
    selection_keys(ui, &chain, panel, actions);
    // A visible tuner or spectrum analyzer comes first: else the first EQ or filter.
    let curve = devices
        .iter()
        .find(|d| curves::has_curve(d.kind) && !d.bypass);
    super::scope_choice::offer(ui.ctx(), curve.map(|d| d.id));
    if devices.len() > 1 {
        chain_strip(ui, &chain, panel, actions);
    }
    chain.show(ui, panel, actions);
}

#[cfg(test)]
mod tests;
