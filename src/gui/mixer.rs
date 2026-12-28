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
use eframe::egui::{
    Align2, Button, Key, PopupCloseBehavior, Rect, ScrollArea, Sense, Ui, UiBuilder, vec2,
};
use sounder_engine::{ChannelParam, ChannelTarget, ReturnId};
use sounder_model::{AutomationTarget, Project, ReturnModel};
use sounder_ui::level::{fader_to_gain, gain_to_fader};
use sounder_ui::widgets::MeterSide;

use super::actions::{Action, MixerAction, SelectAction};
use super::label_font;
use super::routing::PortNames;
use super::theme::Palette;
use crate::controller::{Controller, CpuLoad};
use crate::gui::info::Hint;
use crate::settings::{Settings, clamp_strip_width};
use areas::{area_titles, side_scroll, strip_place, strip_rect, tracks_area};
use layout::{
    Columns, GAP, HEADER, Layout, MIN_FADER, SCROLL_BAR_ROOM, place_tracks, track_row,
    zoomed_offset,
};
use width::{WHEEL_ZOOM, scrolls_itself, take_wheel};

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

/// Show the mixer. `keys` tells if the mixer has the edit keys. Add the
/// actions of the user to `actions`.
#[expect(clippy::too_many_arguments, reason = "the state of the window")]
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    mixer: &mut MixerUi,
    meters: &MeterDisplay,
    limiter_gain: f32,
    selected: Option<ChannelTarget>,
    keys: bool,
    actions: &mut Vec<Action>,
) {
    // A label takes the clicks and marks its text else: the strip must get them.
    ui.style_mut().interaction.selectable_labels = false;
    // Solid scroll bars show that more of the strips is below or to the right.
    ui.spacing_mut().scroll = eframe::egui::style::ScrollStyle::solid();
    if keys {
        channel_keys(ui, controller, mixer, selected, actions);
    }
    let project = controller.project();
    let returns = project.returns();
    let area = ui.available_rect_before_wrap();
    ui.advance_cursor_after_rect(area);
    let body = area.with_min_y(area.top() + HEADER);
    mixer.follow(selected, returns);
    let over = ui.rect_contains_pointer(area);
    let zoom = if over {
        ui.input(|i| i.zoom_delta())
    } else {
        1.0
    };
    if zoom != 1.0 {
        mixer.set_width(mixer.width() * zoom.powf(WHEEL_ZOOM));
    }

    // A click on a lane of the crossfader: its row is one of the routing rows.
    let wanted = super::knob_link::wanted(ui.ctx());
    mixer.routing |= wanted.is_some_and(|(_, target)| target == AutomationTarget::Crossfader);
    let mut row = track_row(project);
    let gaps = row.last().map_or(0.0, |last| last.left);
    let divide = |area: Rect| Columns::new(area, mixer.strips, (row.len(), gaps), returns.len());
    let mut columns = divide(area);
    let mut layout = Layout {
        width: columns.width,
        bands: row.iter().map(|t| t.groups.len()).max().unwrap_or(0),
        routing: mixer.routing,
        effect_lines: 1,
        rows: strip::Rows::HIGH,
        // The master shows its loudness in two rows and the cue volume in the third one.
        send_rows: returns
            .len()
            .max(2 + usize::from(controller.cue_db().is_some())),
        fader: MIN_FADER,
    }
    .fit(body.height() - columns.bar());
    // A low area scrolls: its scroll bar is at the right edge.
    let tall = layout.height() + columns.bar() > body.height();
    if tall {
        columns = divide(area.with_max_x(area.right() - SCROLL_BAR_ROOM));
        layout.width = columns.width;
    }
    let (width, bar) = (columns.width, columns.bar());
    let [tracks, buses, master] = columns.areas;
    let pointer = ui.input(|i| i.pointer.latest_pos()).filter(|_| over);
    let mut offset = (mixer.shown_width > 0.0 && mixer.shown_width != width)
        .then(|| zoomed_offset(&row, mixer, &columns, pointer.filter(|_| zoom != 1.0)));
    mixer.shown_width = width;
    if let Some(pointer) = pointer
        && !(body.contains(pointer) && scrolls_itself(&columns, pointer))
    {
        let way = take_wheel(ui, tall);
        if way != 0.0 {
            offset = Some(offset.unwrap_or(mixer.offset) - way);
        }
    }
    let offset = offset.map(|offset| offset.clamp(0.0, columns.max_offset()));
    place_tracks(&mut row, width);
    let context = Context {
        controller,
        project,
        returns,
        meters,
        limiter_gain,
        load: controller.cpu_load(),
        ports: &OnceCell::new(),
        layout,
        selected,
        marked: mixer.hovered.or(match selected {
            Some(ChannelTarget::Return(id)) => Some(id),
            _ => None,
        }),
        palette: Palette::of_ui(ui),
    };
    area_titles(ui, [tracks, buses, master], actions);

    mixer.hovered = None;
    let scroll = ScrollArea::vertical()
        .id_salt("mixer rows")
        .auto_shrink([false, false]);
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        scroll.show(ui, |ui| {
            let size = vec2(ui.available_width(), layout.height() + bar);
            let (content, _) = ui.allocate_exact_size(size, Sense::hover());
            let part = |rect: Rect| Rect::from_x_y_ranges(rect.x_range(), content.y_range());
            // Without a scroll up and down, the wheel scrolls to the side.
            ui.style_mut().always_scroll_the_only_direction = !tall;
            mixer.offset = side_scroll(ui, "mixer tracks", part(tracks), offset, |ui, view| {
                tracks_area(ui, mixer, &context, &row, view, actions);
            });
            side_scroll(ui, "mixer returns", part(buses), None, |ui, view| {
                let size = vec2(columns.contents[1].max(1.0), layout.height());
                let (place, _) = ui.allocate_exact_size(size, Sense::hover());
                if returns.is_empty() {
                    let room = Rect::from_min_size(place.min, vec2(view.width(), 60.0));
                    let text = "One effect for many tracks, for example a reverb. Add it with +";
                    let look = (label_font(ui.style()), context.palette.text);
                    bars::wrapped_text(ui, room, text, look, Align2::LEFT_TOP, 4);
                }
                for (index, ret) in returns.iter().enumerate() {
                    let left = place.left() + index as f32 * (width + GAP);
                    let channel = strip::Channel::of_return(&context, index, ret);
                    let rect = strip_rect(&context, place.top(), left);
                    strip_place(ui, mixer, &context, &channel, (rect, view), actions);
                }
            });
            let rect = strip_rect(&context, content.top(), master.left());
            let channel = strip::Channel::master(&context);
            strip_place(ui, mixer, &context, &channel, (rect, content), actions);
        });
    });
    mixer.reveal = None;
    mixer.clicked = over && ui.input(|i| i.pointer.any_click());
}

/// Give a menu button whose menu stays open for a click in it.
fn open_menu(button: Button<'_>) -> MenuButton<'_> {
    let stay = PopupCloseBehavior::CloseOnClickOutside;
    MenuButton::from_button(button).config(MenuConfig::new().close_behavior(stay))
}

/// Do the keys of the mixer: Left and Right select a channel, Up and Down
/// change the volume of the selected channel. A focused control gets its keys first.
fn channel_keys(
    ui: &Ui,
    controller: &Controller,
    mixer: &mut MixerUi,
    selected: Option<ChannelTarget>,
    actions: &mut Vec<Action>,
) {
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
    let project = controller.project();
    if steps != 0 {
        let order = channel_order(project);
        let now = selected.and_then(|target| order.iter().position(|t| *t == target));
        let next = now.map_or(0, |now| {
            now.saturating_add_signed(steps).min(order.len() - 1)
        });
        if now != Some(next) {
            mixer.reveal = Some(order[next]);
            actions.push(SelectAction::Channel(order[next]).into());
        }
    }
    if db != 0.0
        && let Some(target) = selected
        && let Some(channel) = project.channel(target)
    {
        let volume = strip::shown_volume(controller, target, channel);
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
