//! The mixer: one channel strip for each track, each return track and the master track.
//!
//! All strips have the same parts at the same heights ([`strip`]): the color, the
//! name, the instrument, the routing (one switch for all strips), the effects, the
//! sends, the pan, M, S and ●, the fader with the meter, and the values. The
//! [`Layout`] comes from the size of the area and from the project, so nothing is
//! measured and a scroll moves nothing.
//!
//! The user sets the width of the strips ([`StripSize`]). The tracks scroll at
//! the left: with the wheel, with the scroll bar, at the edges during a drag, and
//! to a channel that something out of the mixer selects. The return tracks and
//! the master stay at the right. A band with the name of a group is over its tracks.
//!
//! A click on a free place of a strip selects its channel, a double-click also
//! shows its devices. A click on a control does not select. A right-click on a
//! strip opens the menu of the channel, on the empty area it adds a track.

use std::cell::OnceCell;
use std::collections::HashMap;

use eframe::egui::containers::menu::{MenuButton, MenuConfig};
use eframe::egui::{Button, Key, PopupCloseBehavior, Ui};
use sounder_engine::{ChannelParam, ChannelTarget, ReturnId};
use sounder_model::{AutomationTarget, Project, ReturnModel};
use sounder_ui::level::{fader_to_gain, gain_to_fader};
use sounder_ui::widgets::MeterSide;

use super::actions::{Action, MixerAction, SelectAction};
use super::routing::PortNames;
use super::theme::Palette;
use crate::controller::{Controller, CpuLoad};
use crate::gui::info::Hint;
use crate::settings::{Settings, clamp_strip_width};
use areas::{area_titles, strips};
use layout::{Layout, Places, place_tracks};
use width::{Pointer, WHEEL_ZOOM};

mod areas;
mod bars;
mod drag;
mod layout;
mod routing_rows;
mod strip;
mod width;

pub(super) use bars::cut_text;
#[cfg(test)]
pub use drag::DRAG_HINT;
pub use drag::{TrackDrag, drag_handle};
pub use width::width_controls;

/// The step of the volume keys in dB, and the fine step with Shift.
const KEY_STEPS: [f32; 2] = [1.0, 0.1];

/// The meter display state of each channel.
pub type MeterDisplay = HashMap<ChannelTarget, [MeterSide; 2]>;

/// The width of the strips that the user wants.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StripSize {
    /// The width of a strip in points.
    pub width: f32,
    /// Tells if the strips get narrower until all channels fit.
    pub fit: bool,
}

impl StripSize {
    /// Give the width in the settings.
    pub fn of(settings: &Settings) -> Self {
        Self {
            width: settings.mixer_strip_width,
            fit: settings.mixer_fit_all,
        }
    }

    /// Keep the width in the settings.
    pub fn store(self, settings: &mut Settings) {
        settings.mixer_strip_width = self.width;
        settings.mixer_fit_all = self.fit;
    }
}

/// The state of the mixer.
#[derive(Debug)]
pub struct MixerUi {
    /// Tells if the strips show their routing rows. The window keeps it in the settings.
    pub routing: bool,
    /// The width of the strips. The window keeps it in the settings.
    pub strips: StripSize,
    /// The width of a strip in the last frame in points, or 0 before the first frame.
    shown_width: f32,
    /// The scroll of the tracks in the last frame in points.
    offset: f32,
    /// The selected channel of the last frame.
    selected: Option<ChannelTarget>,
    /// Tells if the user clicked in the mixer in the last frame.
    clicked: bool,
    /// The count of the return tracks in the last frame.
    returns: usize,
    /// The return track under the pointer in the last frame: its sends are marked.
    hovered: Option<ReturnId>,
    /// The channel whose strip scrolls into the view in this frame.
    reveal: Option<ChannelTarget>,
}

impl MixerUi {
    /// Make the state with the width of the strips in `settings`.
    pub fn new(settings: &Settings) -> Self {
        Self {
            routing: settings.mixer_routing,
            strips: StripSize::of(settings),
            shown_width: 0.0,
            offset: 0.0,
            selected: None,
            clicked: false,
            returns: 0,
            hovered: None,
            reveal: None,
        }
    }

    /// Give the width of a strip that shows, before the rounding to whole points.
    fn width(&self) -> f32 {
        if self.strips.fit && self.shown_width > 0.0 {
            self.shown_width
        } else {
            self.strips.width
        }
    }

    /// Set the width of the strips. "Fit all" ends.
    fn set_width(&mut self, width: f32) {
        self.strips = StripSize {
            width: clamp_strip_width(width),
            fit: false,
        };
    }

    /// Find the channel that scrolls into the view: a channel that something out
    /// of the mixer selected, or a new return track. A click in the mixer scrolls
    /// nothing: the strip is under the pointer.
    fn follow(&mut self, selected: Option<ChannelTarget>, returns: &[ReturnModel]) {
        if self.selected != selected && !self.clicked {
            self.reveal = self.reveal.or(selected);
        }
        self.selected = selected;
        if returns.len() > self.returns && self.shown_width > 0.0 {
            let last = returns.last().map(|r| ChannelTarget::Return(r.id));
            self.reveal = last.or(self.reveal);
        }
        self.returns = returns.len();
    }
}

/// Give the channels in the order of the mixer: the visible tracks, the return
/// tracks and the master.
fn channel_order(project: &Project) -> Vec<ChannelTarget> {
    let tracks = (project.tracks().iter())
        .filter(|t| !project.is_hidden(t.id))
        .map(|t| ChannelTarget::Track(t.id));
    let returns = project
        .returns()
        .iter()
        .map(|r| ChannelTarget::Return(r.id));
    tracks
        .chain(returns)
        .chain([ChannelTarget::Master])
        .collect()
}

/// The data that all strips use in a frame.
struct Context<'a> {
    controller: &'a Controller,
    project: &'a Project,
    returns: &'a [ReturnModel],
    meters: &'a MeterDisplay,
    limiter_gain: f32,
    load: &'a CpuLoad,
    /// The MIDI ports and tracks, read at the first use in a frame.
    ports: &'a OnceCell<PortNames>,
    layout: Layout,
    selected: Option<ChannelTarget>,
    /// The return track whose sends are marked: the selected one, or the one
    /// under the pointer.
    marked: Option<ReturnId>,
    palette: Palette,
}

/// What the mixer shows.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    /// The song and the engine.
    pub controller: &'a Controller,
    /// The meters of all channels.
    pub meters: &'a MeterDisplay,
    /// The gain of the limiter of the master in dB.
    pub limiter_gain: f32,
    /// The selected channel: its strip has a frame.
    pub selected: Option<ChannelTarget>,
    /// Tells if the mixer has the edit keys.
    pub keys: bool,
}

impl<'a> Context<'a> {
    /// Collect the data for the strips with the sizes `layout`.
    fn new(
        ui: &Ui,
        mixer: &MixerUi,
        shown: &Shown<'a>,
        layout: Layout,
        ports: &'a OnceCell<PortNames>,
    ) -> Self {
        let project = shown.controller.project();
        Self {
            controller: shown.controller,
            project,
            returns: project.returns(),
            meters: shown.meters,
            limiter_gain: shown.limiter_gain,
            load: shown.controller.cpu_load(),
            ports,
            layout,
            selected: shown.selected,
            marked: mixer.hovered.or(match shown.selected {
                Some(ChannelTarget::Return(id)) => Some(id),
                _ => None,
            }),
            palette: Palette::of_ui(ui),
        }
    }
}

/// Show the mixer. Add the actions of the user to `actions`.
pub fn show(ui: &mut Ui, mixer: &mut MixerUi, shown: &Shown<'_>, actions: &mut Vec<Action>) {
    // A label takes the clicks and marks its text else: the strip must get them.
    ui.style_mut().interaction.selectable_labels = false;
    // Solid scroll bars show that more of the strips is below or to the right.
    ui.spacing_mut().scroll = eframe::egui::style::ScrollStyle::solid();
    if shown.keys {
        channel_keys(ui, mixer, shown, actions);
    }
    let area = ui.available_rect_before_wrap();
    ui.advance_cursor_after_rect(area);
    mixer.follow(shown.selected, shown.controller.project().returns());
    let pointer = Pointer::new(ui, area);
    if pointer.zoom != 1.0 {
        mixer.set_width(mixer.width() * pointer.zoom.powf(WHEEL_ZOOM));
    }
    // A click on a lane of the crossfader: its row is one of the routing rows.
    let wanted = super::knob_link::wanted(ui.ctx());
    mixer.routing |= wanted.is_some_and(|(_, target)| target == AutomationTarget::Crossfader);

    let mut places = Places::new(area, mixer, shown.controller);
    let offset = mixer.take_scroll(ui, &places, &pointer);
    place_tracks(&mut places.row, places.layout.width);
    let ports = OnceCell::new();
    let context = Context::new(ui, mixer, shown, places.layout, &ports);
    area_titles(ui, places.columns.areas, actions);

    mixer.hovered = None;
    strips(ui, mixer, &context, (&places, offset), actions);
    mixer.reveal = None;
    mixer.clicked = pointer.over && ui.input(|i| i.pointer.any_click());
}

/// Give a menu button whose menu stays open for a click in it.
fn open_menu(button: Button<'_>) -> MenuButton<'_> {
    let stay = PopupCloseBehavior::CloseOnClickOutside;
    MenuButton::from_button(button).config(MenuConfig::new().close_behavior(stay))
}

/// Do the keys of the mixer: Left and Right select a channel, Up and Down
/// change the volume of the selected channel. A focused control gets its keys first.
fn channel_keys(ui: &Ui, mixer: &mut MixerUi, shown: &Shown<'_>, actions: &mut Vec<Action>) {
    if ui.ctx().egui_wants_keyboard_input() || eframe::egui::Popup::is_any_open(ui.ctx()) {
        return;
    }
    let (steps, db) = ui.input(|input| {
        let modifiers = input.modifiers;
        if modifiers.command || modifiers.alt {
            return (0, 0.0);
        }
        let count = |key: Key| input.num_presses(key) as f32;
        let step = KEY_STEPS[usize::from(modifiers.shift)];
        (
            (count(Key::ArrowRight) - count(Key::ArrowLeft)) as isize,
            (count(Key::ArrowUp) - count(Key::ArrowDown)) * step,
        )
    });
    let project = shown.controller.project();
    if steps != 0 {
        let order = channel_order(project);
        let now = shown
            .selected
            .and_then(|target| order.iter().position(|t| *t == target));
        let next = now.map_or(0, |now| {
            now.saturating_add_signed(steps).min(order.len() - 1)
        });
        if now != Some(next) {
            mixer.reveal = Some(order[next]);
            actions.push(SelectAction::Channel(order[next]).into());
        }
    }
    if db != 0.0
        && let Some(target) = shown.selected
        && let Some(channel) = project.channel(target)
    {
        let volume = strip::shown_volume(shown.controller, target, channel);
        // The rounding keeps the steps on whole tenths.
        let level = ((gain_to_fader(volume) + db) * 10.0).round() / 10.0;
        let volume = ChannelParam::Volume(fader_to_gain(level));
        actions.push(MixerAction::Channel(target, volume).into());
    }
}

/// Show the item that turns "solo safe" of a return track on or off.
pub fn solo_safe_item(ui: &mut Ui, id: ReturnId, safe: bool, actions: &mut Vec<Action>) {
    let mut checked = safe;
    if ui
        .checkbox(&mut checked, "Solo safe")
        .hint("The return track plays while other return tracks are soloed")
        .clicked()
    {
        actions.push(MixerAction::SoloSafe(id, checked).into());
        ui.close();
    }
}

#[cfg(test)]
mod tests;
