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

use eframe::egui::{
    Button, ComboBox, DragAndDrop, Frame, Id, Key, Modifiers, Popup, Rect, Response, RichText,
    Role, ScrollArea, Sense, SetOpenCommand, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use sounder_engine::{ChannelTarget, DeviceId, TrackId, model_params};
use sounder_model::{DeviceModel, PluginFormat, Project, RackOwner};
use sounder_plugin::{Owner, PluginStatus};

use super::actions::Action;
use super::browser::{self, BrowserDrag};
use super::params::{self, ParamTarget};
use super::{curves, instrument, layouts, menus, modulators, racks};
use crate::browser::BrowserItem;
use crate::controller::{Controller, LearnTarget, Place, percent};
use crate::gui::info::Hint;

/// The size of the "+" button at the end of the chain in points.
const ADD_SIZE: [f32; 2] = [56.0, 56.0];

/// The width of the hint of an empty device chain in points.
const EMPTY_TEXT_WIDTH: f32 = 150.0;

/// The width of the line that shows where a dragged device goes, in points.
const DROP_LINE: f32 = 3.0;

/// The space between two device boxes at the place of a drop, in points.
const DROP_GAP: f32 = 6.0;

/// The width of the output meter in the title bar of a device, in points.
const METER_WIDTH: f32 = 36.0;

/// The characters of the CPU load cell of a device: `99.9 %`. A load of
/// 100 % or more runs over the left edge of the cell.
const LOAD_CHARS: usize = 6;

/// The width of the gain reduction bar of the compressor, in points.
const REDUCTION_WIDTH: f32 = 140.0;

/// The width of the meter in a box of the chain strip, in points.
const STRIP_METER_WIDTH: f32 = 18.0;

/// The longest device name in a box of the chain strip, in characters.
const STRIP_NAME_CHARS: usize = 18;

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

/// Show the channel part of the title row of the detail area: the channel
/// color, the channel menu, the instrument and the effect count, and the
/// "+ Add effect" menu.
pub fn title(
    ui: &mut Ui,
    controller: &Controller,
    panel: &mut DevicePanelUi,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let target = resolve_channel(controller, panel);
    color_bar(ui, channel_color(project, target), 18.0);
    let mut selected = target;
    ComboBox::from_id_salt("device_channel")
        .selected_text(RichText::new(channel_name(project, target)).strong())
        .show_ui(ui, |ui| {
            for channel in channels(project) {
                ui.selectable_value(&mut selected, channel, channel_name(project, channel));
            }
        })
        .response
        .hint("The channel that the device panel shows");
    if selected != target {
        panel.channel = Some(selected);
        panel.selected = None;
        actions.push(Action::SelectChannel(selected));
    }
    let summary = ui.label(channel_summary(controller, target)).rect;
    let add = ui.menu_button("+ Add effect", |ui| {
        menus::effect_items(
            ui,
            controller,
            menus::is_midi_track(controller, target),
            |choice| Action::InsertDevice(target, None, choice),
            actions,
        );
    });
    if let Some(modulator) = controller.modulation_mapping() {
        let place = summary.union(add.response.rect);
        map_banner(ui, controller, target, modulator, place, actions);
    }
}

/// Give the channel color and the text of the bar of hidden devices, for
/// example "6 Bass · Synth · 3 effects".
pub fn bar_title(
    controller: &Controller,
    panel: &mut DevicePanelUi,
) -> (eframe::egui::Color32, String) {
    let target = resolve_channel(controller, panel);
    let project = controller.project();
    let name = channel_name(project, target);
    let summary = channel_summary(controller, target);
    (channel_color(project, target), format!("{name} {summary}"))
}

/// Give the track color and the text of the bar of a hidden clip editor.
pub fn clip_bar_title(
    controller: &Controller,
    track: TrackId,
    clip: &str,
) -> (eframe::egui::Color32, String) {
    let target = ChannelTarget::Track(track);
    let project = controller.project();
    let name = channel_name(project, target);
    (channel_color(project, target), format!("{name} · {clip}"))
}

/// Show the banner of the map mode of `modulator` over the texts in `place`: no
/// control moves while the user maps. `shown` is the channel of the panel. A
/// click on the banner ends the map mode.
fn map_banner(
    ui: &Ui,
    controller: &Controller,
    shown: ChannelTarget,
    modulator: DeviceId,
    place: Rect,
    actions: &mut Vec<Action>,
) {
    let name = controller.device_label(modulator);
    let text = match controller.project().device_channel(modulator) {
        Some(channel) if channel != shown => {
            let channel = controller.project().channel_label(channel);
            format!("Mapping {name}: show {channel} and click a knob · Esc stops")
        }
        _ => format!("Mapping {name}: click a knob · Esc stops"),
    };
    let color = super::mod_colors::chain(ui.visuals(), controller, modulator);
    let font = eframe::egui::TextStyle::Button.resolve(ui.style());
    let black = eframe::egui::Color32::BLACK;
    let galley = ui.painter().layout_no_wrap(text.clone(), font, black);
    let width = place.width().max(galley.size().x + 16.0);
    let rect = Rect::from_min_size(place.min, vec2(width, place.height()));
    let response = ui
        .interact(rect, Id::unique("modulation map banner"), Sense::click())
        .hint(
            "Click a knob with a frame: the modulator moves it. Click here or press Esc to stop.",
        );
    response
        .widget_info(|| eframe::egui::WidgetInfo::labeled(eframe::egui::Role::Button, true, &text));
    ui.painter().rect_filled(rect, 4.0, color);
    let at = eframe::egui::Align2::CENTER_CENTER.anchor_size(rect.center(), galley.size());
    ui.painter().galley(at.min, galley, black);
    if response.clicked() {
        actions.push(Action::ModulationMap(None));
    }
}

/// Show the drum track of a clip and its instrument in the clip editor, for
/// example "3 Kit B · Drum machine": two drum machines look the same else.
pub fn drum_owner(ui: &mut Ui, controller: &Controller, track: TrackId) {
    let project = controller.project();
    let target = ChannelTarget::Track(track);
    color_bar(ui, channel_color(project, target), 14.0);
    let instrument = instrument_text(controller, track).unwrap_or_default();
    let name = channel_name(project, target);
    // A long name leaves room for the clip that plays.
    let width = ui.available_width() * 0.6;
    ui.scope(|ui| {
        ui.set_max_width(width);
        let text = RichText::new(format!("{name} · {instrument}")).strong();
        ui.add(eframe::egui::Label::new(text).truncate()).hint(
            "The track of this clip and its drum machine. All clips of the track play this drum \
             machine: a mute or a change of a pad acts on all of them.",
        );
    });
}

/// Show the title of a clip in the title row of the detail area: the color
/// of its track, the track, the clip and the devices of the track, for
/// example "3 Bass · Chords · Synth · 2 effects".
pub fn clip_title(ui: &mut Ui, controller: &Controller, track: TrackId, clip: &str) {
    let project = controller.project();
    let target = ChannelTarget::Track(track);
    color_bar(ui, channel_color(project, target), 18.0);
    ui.label(RichText::new(format!("{} · {clip}", channel_name(project, target))).strong());
    ui.label(channel_summary(controller, target));
}

/// The smallest width of a device box in points: the title row fits.
const MIN_BOX_WIDTH: f32 = 140.0;

/// The width of the scroll bars of the chain in points: thick enough to see
/// and to grab (the default solid bar is 6 points).
const CHAIN_BAR_WIDTH: f32 = 10.0;

/// Show the color bar of a channel at the start of a title row.
pub fn color_bar(ui: &mut Ui, color: eframe::egui::Color32, height: f32) {
    let (bar, _) = ui.allocate_exact_size(vec2(6.0, height), Sense::hover());
    ui.painter().rect_filled(bar, 1.0, color);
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
    // A tuner or a spectrum analyzer comes first: else the first EQ or filter.
    let open = |d: &&sounder_model::DeviceModel| {
        curves::has_curve(d.kind) && !curves::is_loudness(d.kind) && !d.bypass
    };
    let scope = devices
        .iter()
        .filter(open)
        .find(|d| curves::is_meter(d.kind))
        .or_else(|| devices.iter().find(open))
        .map(|d| d.id);
    let scope = super::large_view::scope(ui.ctx(), controller).or(scope);
    if scope != controller.scope() {
        actions.push(Action::Scope(scope));
    }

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

/// Show the map of the chain: one small box for each device with its power
/// state, its name and its meter. A click selects the device and scrolls the
/// chain to it. A drag moves the device, and a box takes dropped devices.
fn chain_strip(
    ui: &mut Ui,
    controller: &Controller,
    panel: &mut DevicePanelUi,
    target: ChannelTarget,
    devices: &[DeviceModel],
    actions: &mut Vec<Action>,
) {
    let chain = sounder_model::ChainRef::Channel(target);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (position, device) in devices.iter().enumerate() {
            let selected = panel.selected == Some(Selected::Device(device.id));
            let peak = controller.device_status(device.id).map_or(0.0, |s| s.peak);
            let name = controller.device_label(device.id);
            let rect = strip_box(ui, device, &name, selected, peak);
            let response = ui
                .interact(rect, Id::unique(("strip box", device.id.0)), Sense::click_and_drag())
                .hint_with(|| format!(
                    "{name}: click to show it in the chain, drag to move it. Ctrl at the drop makes a copy."
                ));
            if response.drag_started() {
                if controller.agent_changed_device(device.id) {
            super::agents::paint_mark(ui.painter(), response.rect.expand2(eframe::egui::vec2(10.0, 4.0)));
        }
        response.dnd_set_drag_payload(DeviceDrag(device.id));
            }
            if response.clicked() {
                panel.selected = Some(Selected::Device(device.id));
                panel.scroll = true;
            }
            super::dnd::device_target(ui, &response, controller, chain, Some(position), actions);
        }
    });
}

/// Show the box of a device with the name `name` in the chain strip. Give its rectangle.
fn strip_box(ui: &mut Ui, device: &DeviceModel, name: &str, selected: bool, peak: f32) -> Rect {
    let mut frame = Frame::group(ui.style()).inner_margin(vec2(4.0, 1.0));
    if selected {
        frame = frame.stroke(Stroke::new(2.0, ui.visuals().selection.stroke.color));
    }
    frame
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let power = if device.bypass { "○" } else { "●" };
                let mut text = RichText::new(format!("{power} {}", strip_name(name))).small();
                if device.bypass {
                    text = text.weak();
                }
                ui.add(eframe::egui::Label::new(text).selectable(false));
                sounder_ui::widgets::device_meter(ui, peak, STRIP_METER_WIDTH);
            });
        })
        .response
        .rect
}

/// Give the name of a device for the chain strip: at most
/// [`STRIP_NAME_CHARS`] characters, with "…" at the end of a longer name.
fn strip_name(name: &str) -> String {
    if name.chars().count() <= STRIP_NAME_CHARS {
        return name.to_owned();
    }
    let short: String = name.chars().take(STRIP_NAME_CHARS - 1).collect();
    format!("{short}…")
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

/// Do the keys of the selected device: Delete, Ctrl+D, Ctrl+C and Ctrl+V.
///
/// The panel takes the keys before the views, so a selected device gets them
/// and a selected clip or slot does not. A text field with the focus gets
/// the keys first.
fn selection_keys(
    ui: &Ui,
    controller: &Controller,
    panel: &DevicePanelUi,
    target: ChannelTarget,
    devices: &[DeviceModel],
    actions: &mut Vec<Action>,
) {
    let Some(selected) = panel.selected else {
        return;
    };
    // The keys of a patch graph or a picture under the pointer belong to them.
    let ctx = ui.ctx();
    if ctx.egui_wants_keyboard_input()
        || super::patch_editor::has_keys(ctx)
        || super::large_view::has_keys(ctx)
    {
        return;
    }
    let (delete, duplicate, copy, cut, paste, group) = ui.input_mut(|input| {
        (
            input.consume_key(Modifiers::NONE, Key::Delete)
                || input.consume_key(Modifiers::NONE, Key::Backspace),
            input.consume_key(Modifiers::COMMAND, Key::D),
            input.consume_key(Modifiers::COMMAND, Key::C),
            input.consume_key(Modifiers::COMMAND, Key::X),
            input.consume_key(Modifiers::COMMAND, Key::V),
            input.consume_key(Modifiers::COMMAND, Key::G),
        )
    });
    match selected {
        Selected::Device(id) => {
            if delete {
                actions.push(Action::RemoveDevice(id));
            }
            if duplicate {
                actions.push(Action::DuplicateDevice(id));
            }
            if group {
                actions.push(Action::GroupIntoRack(id));
            }
            if copy {
                actions.push(Action::CopyDevice(id));
            }
            if cut {
                actions.push(Action::CutDevice(id));
            }
            if paste && controller.has_copied_device() {
                let after = devices.iter().position(|d| d.id == id).map(|p| p + 1);
                actions.push(Action::PasteDevice(target, after));
            }
        }
        Selected::Instrument(track) => {
            if delete {
                actions.push(Action::SetInstrument(track, None));
            }
            if paste && controller.has_copied_device() {
                actions.push(Action::PasteDevice(target, None));
            }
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

/// Show the button that collapses box `key` to its title bar. Give `true` if
/// the box is collapsed. The project file keeps the state.
pub fn collapse_toggle(
    ui: &mut Ui,
    controller: &Controller,
    key: sounder_model::CollapsedBox,
    actions: &mut Vec<Action>,
) -> bool {
    let mut collapsed = controller.is_collapsed(key);
    let icon = if collapsed { "▸" } else { "▾" };
    let hover = if collapsed {
        "Show the controls"
    } else {
        "Show only the title bar"
    };
    if ui.add(Button::new(icon).frame(false)).hint(hover).clicked() {
        collapsed = !collapsed;
        actions.push(Action::SetCollapsed(key, collapsed));
    }
    collapsed
}

/// Accept a device or a browser item that the user drops on a track header:
/// it goes to the end of the chain of `target`.
///
/// Ctrl at the drop makes a copy of a device. The header shows a frame and
/// the label shows the result while an item is over it.
pub fn accept_device_drop(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    target: ChannelTarget,
    actions: &mut Vec<Action>,
) {
    let chain = sounder_model::ChainRef::Channel(target);
    super::dnd::device_target(ui, response, controller, chain, None, actions);
    let place = match target {
        ChannelTarget::Track(track) => Place::Track(track),
        other => Place::Chain(other, None),
    };
    browser::accept_drop(ui, response, controller, place, actions);
}

/// Accept a device or a browser item that the user drops on a device box: it
/// goes before the box (left half) or after it (right half). A line shows the
/// place, and the boxes move apart there in the next frame.
fn drop_target(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    panel: &mut DevicePanelUi,
    target: ChannelTarget,
    position: usize,
    actions: &mut Vec<Action>,
) {
    let dragging = DragAndDrop::has_payload_of_type::<DeviceDrag>(ui.ctx())
        || DragAndDrop::has_payload_of_type::<BrowserDrag>(ui.ctx());
    let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) else {
        return;
    };
    let after = pointer.x > response.rect.center().x;
    let at = position + usize::from(after);
    if dragging && response.contains_pointer() {
        let x = if after {
            response.rect.right()
        } else {
            response.rect.left()
        };
        ui.painter().rect_filled(
            Rect::from_min_max(
                pos2(x - DROP_LINE / 2.0, response.rect.top()),
                pos2(x + DROP_LINE / 2.0, response.rect.bottom()),
            ),
            1.0,
            ui.visuals().selection.stroke.color,
        );
        panel.gap = Some(at);
    }
    let chain = sounder_model::ChainRef::Channel(target);
    super::dnd::device_target(ui, response, controller, chain, Some(at), actions);
    super::dnd::item_target(
        ui,
        response,
        controller,
        Place::Chain(target, Some(at)),
        actions,
    );
}

/// Show the large "+" at the end of the chain: a click or a right-click opens
/// the effect menu, and a dropped device goes to the end of the chain.
fn add_target(
    ui: &mut Ui,
    controller: &Controller,
    target: ChannelTarget,
    empty: bool,
    actions: &mut Vec<Action>,
) {
    ui.vertical(|ui| {
        let button = ui
            .add_sized(ADD_SIZE, Button::new(RichText::new("+").size(26.0)))
            .hint(
                "Add an effect at the end of the chain. Drop a device here to move it to the end.",
            );
        if empty {
            ui.set_max_width(EMPTY_TEXT_WIDTH);
            ui.add(
                eframe::egui::Label::new(
                    RichText::new(
                        "← No effects yet. Drag an effect from the browser (Ctrl+Alt+B) \
                         here, or click +.",
                    )
                    .weak(),
                )
                .wrap(),
            );
        }
        accept_device_drop(ui, &button, controller, target, actions);
        let items = |ui: &mut Ui, actions: &mut Vec<Action>| {
            ui.label(RichText::new("Add an effect").strong());
            if controller.has_copied_device() && ui.button("Paste device (Ctrl+V)").clicked() {
                actions.push(Action::PasteDevice(target, None));
                ui.close();
            }
            menus::effect_items(
                ui,
                controller,
                menus::is_midi_track(controller, target),
                |choice| Action::InsertDevice(target, None, choice),
                actions,
            );
        };
        // One popup for both mouse buttons: `Popup::menu` and `context_menu` of one widget
        // have the same ID, and the second one closes the popup that the first one opens.
        let open = if button.secondary_clicked() {
            Some(SetOpenCommand::Bool(true))
        } else {
            button.clicked().then_some(SetOpenCommand::Toggle)
        };
        Popup::menu(&button)
            .open_memory(open)
            .show(|ui| items(ui, actions));
    });
}

/// Give the color of a channel: the track color, or the color of the text for others.
fn channel_color(project: &Project, target: ChannelTarget) -> eframe::egui::Color32 {
    match target {
        ChannelTarget::Track(id) => project
            .tracks()
            .iter()
            .position(|t| t.id == id)
            .map_or(eframe::egui::Color32::GRAY, |index| {
                menus::track_color(&project.tracks()[index], index)
            }),
        _ => eframe::egui::Color32::GRAY,
    }
}

/// Give the instrument of a MIDI track with its preset, for example "Drum
/// machine (Tight)", or `None` for the other tracks.
fn instrument_text(controller: &Controller, track: TrackId) -> Option<String> {
    let model = (controller.project().track(track)).filter(|t| t.is_midi())?;
    Some(model.instrument.as_ref().map_or_else(
        || "no instrument".to_owned(),
        |i| match controller.preset_name(Owner::Instrument(track)) {
            Some(preset) => format!("{} ({preset})", i.name()),
            None => i.name().to_owned(),
        },
    ))
}

/// Give the short description of a channel: the instrument (with the preset) and the effect count.
fn channel_summary(controller: &Controller, target: ChannelTarget) -> String {
    let project = controller.project();
    let effects = project.devices(target).map_or(0, |d| d.len());
    let effects = match effects {
        0 => "no effects".to_owned(),
        1 => "1 effect".to_owned(),
        n => format!("{n} effects"),
    };
    let instrument = match target {
        ChannelTarget::Track(id) => instrument_text(controller, id),
        _ => None,
    };
    match instrument {
        Some(instrument) => format!("· {instrument} · {effects}"),
        None => format!("· {effects}"),
    }
}

/// Give the channel to show when the selected channel is gone: the keys
/// track, an armed track, the first track or the master.
fn default_channel(controller: &Controller) -> ChannelTarget {
    let project = controller.project();
    controller
        .played_track()
        .or_else(|| project.tracks().first().map(|t| t.id))
        .map_or(ChannelTarget::Master, ChannelTarget::Track)
}

/// All channels, in the order of the mixer.
fn channels(project: &Project) -> Vec<ChannelTarget> {
    project
        .tracks()
        .iter()
        .map(|t| ChannelTarget::Track(t.id))
        .chain(
            project
                .returns()
                .iter()
                .map(|r| ChannelTarget::Return(r.id)),
        )
        .chain([ChannelTarget::Master])
        .collect()
}

/// Give the name of a channel for the menu, for example `3 Bass` or `FX (return)`.
pub(super) fn channel_name(project: &Project, target: ChannelTarget) -> String {
    match target {
        ChannelTarget::Track(id) => {
            let name = project.track(id).map_or("", |t| t.name.as_str());
            format!("{id} {name}")
        }
        ChannelTarget::Return(id) => {
            let name = project.return_track(id).map_or("", |r| r.name.as_str());
            format!("{name} (return)")
        }
        ChannelTarget::Master => "Master".to_owned(),
    }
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

/// Show one effect device: the title bar and, if the box is open, the knobs
/// (and the chains of a rack).
pub(crate) fn device_box(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    actions: &mut Vec<Action>,
) {
    let mut collapsed = false;
    ui.horizontal(|ui| {
        collapsed = collapse_toggle(
            ui,
            controller,
            sounder_model::CollapsedBox::Device(device.id),
            actions,
        );
        let on = !device.bypass;
        let power = RichText::new(super::fonts::POWER).color(if on {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().weak_text_color()
        });
        let button = ui.selectable_label(on, power);
        button.widget_info(|| WidgetInfo::selected(Role::Button, true, on, "⏻"));
        if button
            .hint(if on {
                "The device is on. Click to turn it off (bypass)."
            } else {
                "The device is off (bypass). Click to turn it on."
            })
            .clicked()
        {
            actions.push(Action::DeviceBypass(device.id, on));
        }
        let mut title = RichText::new(controller.device_label(device.id)).strong();
        if device.bypass {
            title = title.weak();
        }
        // One widget takes the click and the drag: a widget inside a drag source
        // gets no click in egui 0.38 (D17 in the plan).
        let response = ui
            .add(eframe::egui::Label::new(title).sense(Sense::click_and_drag()))
            .hint(
                "Click to fold the box to its title. Drag to move the device: in the chain, \
                 to the + or to a track header. Ctrl at the drop makes a copy. Right-click \
                 for more.",
            );
        response.dnd_set_drag_payload(DeviceDrag(device.id));
        if response.clicked() {
            collapsed = !collapsed;
            actions.push(Action::SetCollapsed(
                sounder_model::CollapsedBox::Device(device.id),
                collapsed,
            ));
        }
        if let Some(side) = device.sidechain
            && let Some(source) = controller.project().track(side.track)
        {
            ui.weak(format!("SC ← {}", source.name)).hint_with(|| {
                format!(
                    "Side-chain: the signal of track {} {} ({}) controls the device. \
                 Right-click → Side-chain to change it.",
                    source.id,
                    source.name,
                    side.tap.label()
                )
            });
        }
        if !collapsed {
            if device.plugin.is_some() {
                plugin_status(ui, controller, Owner::Device(device.id), actions);
            } else {
                preset_bar(ui, controller, Owner::Device(device.id), actions);
            }
        }
        let status = controller.device_status(device.id);
        let peak = status.map_or(0.0, |s| s.peak);
        if collapsed {
            // A narrow title bar: the collapsed chain fits more devices.
            sounder_ui::widgets::device_meter(ui, peak, METER_WIDTH);
        } else {
            browser::hot_swap_button(
                ui,
                Place::Replace(Owner::Device(device.id)),
                &device.name(),
                false,
                actions,
            );
            output_meter(ui, peak, status.map_or(0.0, |s| s.load));
        }
        if ui
            .add(Button::new("✕").frame(false))
            .hint("Remove the device (Delete)")
            .clicked()
        {
            actions.push(Action::RemoveDevice(device.id));
        }
    });
    let id = device.id;
    let favorites_of = device.plugin.as_ref().map(|_| Owner::Device(id));
    let favorites = device
        .plugin
        .as_ref()
        .map(sounder_model::PluginRef::favorite_indices)
        .unwrap_or_default();
    let target = ParamTarget {
        learn: |index| Some(LearnTarget::Device(id, index)),
        action: |index, value| Action::DeviceParam(id, index, value),
        favorites_of,
        favorites,
        mapping: controller
            .rack_of_device(id)
            .map(|owner| (owner, params::MacroSource::Device(id))),
    };
    if collapsed {
        // One row of the main knobs: the chain fits more devices.
        params::show_main(
            ui,
            controller,
            ("device", id.0),
            model_params(device),
            &device.params,
            layouts::main_params(device.kind),
            &target,
            actions,
        );
        return;
    }
    if is_dynamics(device.kind) {
        let reduction = controller
            .device_status(device.id)
            .map_or(0.0, |s| s.reduction);
        let (label, hint) = if device.kind == sounder_engine::DeviceKind::Clipper {
            (
                "Clip",
                "The part of the peaks that the clip cuts (0 to -24 dB)",
            )
        } else {
            ("GR", "The gain reduction of the device (0 to -24 dB)")
        };
        ui.horizontal(|ui| {
            ui.small(label);
            sounder_ui::widgets::gain_reduction_bar(ui, reduction, REDUCTION_WIDTH).hint(hint);
            // `-24.0 dB`.
            let text = format!("{reduction:.1} dB");
            sounder_ui::cell::small_value_text(ui, &text, 8);
        });
    }
    if device.kind == sounder_engine::DeviceKind::Eq {
        super::eq_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Distortion {
        super::distortion_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Reverb {
        super::reverb_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Delay {
        super::delay_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Convolution {
        super::convolution_panel::show(ui, controller, device, false, actions);
        return;
    }
    if super::compressor_panel::has_panel(device.kind) {
        super::compressor_panel::show(ui, controller, device, false, actions);
        return;
    }
    if super::level_panel::has_panel(device.kind) {
        super::level_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Saturator {
        super::saturator_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Redux {
        super::redux_panel::show(ui, controller, device, false, actions);
        return;
    }
    if super::filter_panel::has_panel(device.kind) {
        super::filter_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::GrainDelay {
        super::grain_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::FilterDelay {
        super::filter_delay_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::BeatRepeat {
        super::repeat_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::TimeShaper {
        super::shaper_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Vocoder {
        super::vocoder_panel::show(ui, controller, device, false, actions);
        return;
    }
    if super::lfo_panel::has_panel(device.kind) {
        super::lfo_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Multiband {
        super::multiband_panel::show(ui, controller, device, false, actions);
        return;
    }
    if curves::has_curve(device.kind) {
        curves::show(ui, controller, device, actions);
    }
    if device.kind == sounder_engine::DeviceKind::Patch {
        super::patch_editor::device(
            ui,
            controller,
            crate::controller::PatchOwner::Device(id),
            &device.params,
            &target,
            false,
            actions,
        );
        return;
    }
    let knobs = |ui: &mut Ui, actions: &mut Vec<Action>| {
        params::show_device(
            ui,
            controller,
            ("device", id.0),
            model_params(device),
            &device.params,
            layouts::device_layout(device.kind),
            &target,
            None,
            None,
            actions,
        );
    };
    if super::modulator_panel::has_panel(device.kind) {
        // The targets go to the right of the panel: the box stays low.
        sounder_ui::widgets::parts_row(ui, |ui, lines| {
            super::modulator_panel::show(ui, controller, device, false, actions);
            lines.next(ui);
            modulators::show(ui, controller, device, actions);
        });
        return;
    }
    match &device.rack {
        // The chains of a rack go to the right of its knobs: the box stays low.
        Some(rack) => {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| knobs(ui, actions));
                let midi = device.kind == sounder_engine::DeviceKind::MidiRack;
                ui.vertical(|ui| {
                    racks::show(
                        ui,
                        controller,
                        RackOwner::Device(id),
                        rack,
                        midi,
                        &[],
                        actions,
                    );
                });
            });
        }
        None => knobs(ui, actions),
    }
}

/// Show the output peak (a linear gain) and the CPU load (a part of the audio
/// time) of a device in its title bar.
pub fn output_meter(ui: &mut Ui, peak: f32, load: f32) {
    let db = sounder_core::level::gain_to_db(peak);
    let level = if peak > 0.0 {
        format!("{db:.1} dB")
    } else {
        "silence".to_owned()
    };
    let hover = format!("Output peak: {level}\nCPU load: {}", percent(load));
    sounder_ui::widgets::device_meter(ui, peak, METER_WIDTH).hint(&hover);
    sounder_ui::cell::small_value_text(ui, &percent(load), LOAD_CHARS).hint(hover);
}

/// Show the plugins of the catalog (effects, or `instruments`) as menu buttons, and a rescan button.
///
/// Only plugins whose name or vendor contains `filter` show. A click adds the
/// action that `action` makes from the plugin ID.
pub fn plugin_menu(
    ui: &mut Ui,
    controller: &Controller,
    instruments: bool,
    filter: &str,
    action: impl Fn(String) -> Action,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new("Plugins").weak());
    let catalog = controller.plugin_catalog();
    let plugins: Vec<_> = if instruments {
        catalog.instruments().collect()
    } else {
        catalog.effects().collect()
    };
    let plugins: Vec<_> = plugins
        .into_iter()
        .filter(|p| menus::matches(filter, &p.name) || menus::matches(filter, &p.vendor))
        .collect();
    if plugins.is_empty() {
        ui.weak("No plugins found.");
    }
    for plugin in plugins {
        let button = ui.button(&plugin.name).hint_with(|| {
            format!(
                "{} {}\n{}",
                plugin.vendor,
                plugin.version,
                plugin.path.display()
            )
        });
        if button.clicked() {
            actions.push(action(plugin.id.clone()));
            ui.close();
        }
    }
    ui.separator();
    let progress = controller
        .plugin_scan_progress()
        .map(|p| format!("Scanning… {} of {}", p.done + 1, p.total));
    let text = match (controller.plugin_scan_running(), &progress) {
        (true, Some(progress)) => progress.as_str(),
        (true, None) => "Scanning…",
        (false, _) => "Rescan plugins",
    };
    if ui
        .add_enabled(
            !controller.plugin_scan_running(),
            eframe::egui::Button::new(text),
        )
        .why("A plugin scan runs. Wait for it to end")
        .hint("Search the CLAP and VST3 folders again. Settings → Plugins lists the files that failed.")
        .clicked()
    {
        actions.push(Action::RescanPlugins);
    }
}

/// The parameter count from which a plugin box offers the "Parameters…" window.
const PARAMS_WINDOW_MIN: usize = 64;

/// The hint of a control that opens the window of a plugin. `open`: the window is open now.
pub fn window_hint(open: bool) -> &'static str {
    if open {
        "The window of the plugin is open. Click to bring it to the front"
    } else {
        "Open the window of the plugin with its own controls"
    }
}

/// Show the button "Open window" for a running plugin that has its own window.
/// While the window is open, the button is lit.
pub fn window_button(
    ui: &mut Ui,
    controller: &Controller,
    owner: Owner,
    actions: &mut Vec<Action>,
) {
    if !controller.plugin_can_open_window(owner) {
        return;
    }
    let open = controller.plugin_window_open(owner);
    if ui
        .add(eframe::egui::Button::new("Open window").selected(open))
        .hint(window_hint(open))
        .clicked()
    {
        actions.push(Action::OpenPluginWindow(owner));
    }
}

/// Show the state of a plugin: the window button, "missing" or "crashed" with
/// the reason, or the process mark.
pub fn plugin_status(
    ui: &mut Ui,
    controller: &Controller,
    owner: Owner,
    actions: &mut Vec<Action>,
) {
    window_button(ui, controller, owner, actions);
    if let Some(plugin) = controller.plugin_ref(owner) {
        let (badge, hint) = match plugin.format {
            PluginFormat::Clap => ("CLAP", "A CLAP plugin"),
            PluginFormat::Vst3 => ("VST3", "A VST3 plugin"),
        };
        ui.label(RichText::new(badge).small().weak()).hint(hint);
        if plugin.params.len() > PARAMS_WINDOW_MIN
            && ui
                .small_button("Parameters…")
                .hint("Show all parameters with a search field")
                .clicked()
        {
            actions.push(Action::OpenPluginParams(owner));
        }
    }
    let crashes = controller.plugin_crashes(owner);
    if crashes > 0 {
        ui.colored_label(ui.visuals().warn_fg_color, format!("⚠ {crashes}"))
            .hint_with(|| {
                format!(
                    "The plugin process stopped {crashes} {} since Sounder started.",
                    if crashes == 1 { "time" } else { "times" }
                )
            });
    }
    match controller.plugin_status(owner) {
        Some(PluginStatus::Missing(_)) if controller.plugin_scan_running() => {
            ui.weak("waiting for the scan").hint(
                "The plugin is not in the last plugin scan. It loads when the running scan \
                 finds it. The project keeps the plugin state.",
            );
        }
        Some(PluginStatus::Missing(reason)) => {
            ui.colored_label(ui.visuals().error_fg_color, "missing")
                .hint_with(|| format!(
                    "{reason}\nThe project keeps the plugin state. Install the plugin, or add its folder in Settings → Plugins."
                ));
        }
        Some(PluginStatus::Crashed(reason)) => {
            ui.colored_label(ui.visuals().error_fg_color, "crashed")
                .hint_with(|| format!("{reason}\nThe project keeps the last state of the plugin."));
            if ui
                .button("Restart")
                .hint("Start the plugin process again with the last state")
                .clicked()
            {
                actions.push(Action::RestartPlugin(owner));
            }
            if ui
                .button("Restart with defaults")
                .hint(
                    "Start the plugin again with the default values and without its state. \
                     Use this when the last values crash the plugin again.",
                )
                .clicked()
            {
                actions.push(Action::RestartPluginDefaults(owner));
            }
        }
        Some(PluginStatus::Running) => {
            if let Some(dropouts) = controller.plugin_dropouts(owner) {
                let text = if dropouts == 0 {
                    "own process".to_owned()
                } else {
                    format!("own process · {dropouts} dropouts")
                };
                ui.weak(text).hint(
                    "The plugin runs in its own process: a crash does not stop Sounder. \
                     A dropout is a block that came too late.",
                );
            }
            if !super::synth_header::has_header(controller, owner) {
                preset_bar(ui, controller, owner, actions);
            }
        }
        None => {}
    }
}

/// Show the preset menu of a device (a running plugin or a built-in device),
/// the previous and next buttons and "Save".
pub fn preset_bar(ui: &mut Ui, controller: &Controller, owner: Owner, actions: &mut Vec<Action>) {
    let current = controller.preset_name(owner).unwrap_or("Presets");
    ui.menu_button(current, |ui| {
        let list = controller.presets(owner);
        if list.is_empty() {
            ui.weak("No presets");
        }
        let mut user = false;
        for entry in list {
            if !entry.factory && !user {
                ui.separator();
                user = true;
            }
            if ui.button(&entry.name).clicked() {
                actions.push(Action::LoadPreset(owner, entry.path));
                ui.close();
            }
        }
    })
    .response
    .hint("Load a preset of the device");
    if ui.small_button("◀").hint("Previous preset").clicked() {
        actions.push(Action::StepPreset(owner, -1));
    }
    if ui.small_button("▶").hint("Next preset").clicked() {
        actions.push(Action::StepPreset(owner, 1));
    }
    if ui
        .small_button("Save…")
        .hint("Save the state of the device as a user preset")
        .clicked()
    {
        actions.push(Action::OpenSavePreset(owner));
    }
    if controller
        .plugin_ref(owner)
        .is_some_and(|p| p.format == PluginFormat::Vst3)
    {
        if ui
            .small_button("Load .vstpreset…")
            .hint("Load a VST3 preset file into the plugin (one undo step)")
            .clicked()
        {
            actions.push(Action::OpenVstPresetDialog(owner, false));
        }
        if ui
            .small_button("Save .vstpreset…")
            .hint("Save the state of the plugin as a VST3 preset file")
            .clicked()
        {
            actions.push(Action::OpenVstPresetDialog(owner, true));
        }
    }
    if controller.is_fm6(owner) {
        if ui
            .small_button("Import .syx…")
            .hint("Import a SysEx voice or a bank of 32 voices as user presets")
            .clicked()
        {
            actions.push(Action::OpenSysexDialog(owner, false));
        }
        if ui
            .small_button("Export .syx…")
            .hint("Save the current voice as a SysEx file")
            .clicked()
        {
            actions.push(Action::OpenSysexDialog(owner, true));
        }
    }
}

/// Tell if a device kind reduces the gain and shows a gain reduction bar.
fn is_dynamics(kind: sounder_engine::DeviceKind) -> bool {
    use sounder_engine::DeviceKind;
    matches!(
        kind,
        DeviceKind::Compressor
            | DeviceKind::Gate
            | DeviceKind::Glue
            | DeviceKind::Multiband
            | DeviceKind::Limiter
            | DeviceKind::Clipper
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_list_has_tracks_returns_and_master() {
        let mut project = Project::new();
        let track = project.add_track("Drums");
        let ret = project.add_return("FX");
        assert_eq!(
            channels(&project),
            [
                ChannelTarget::Track(track),
                ChannelTarget::Return(ret),
                ChannelTarget::Master
            ]
        );
        assert_eq!(
            channel_name(&project, ChannelTarget::Track(track)),
            "1 Drums"
        );
        assert_eq!(
            channel_name(&project, ChannelTarget::Return(ret)),
            "FX (return)"
        );
        assert_eq!(channel_name(&project, ChannelTarget::Master), "Master");
    }
}
