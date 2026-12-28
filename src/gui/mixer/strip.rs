//! A strip of the mixer. Tracks, return tracks and the master have the same
//! parts at the same heights: the color, the name, the instrument, the routing,
//! the effects, the sends, the pan, M, S and ●, the fader with the meter, and
//! the volume and the held peak.
//!
//! The parts draw at fixed places, so a value or a long name moves nothing.

use std::time::Instant;

use eframe::egui::{
    Align, Align2, Color32, FontId, Id, Layout, Rect, Response, RichText, Role, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use sounder_engine::{ChannelParam, ReturnId};
use sounder_model::{
    AutomationOwner, AutomationTarget, ChannelModel, ChannelTarget, DeviceModel, ReturnModel,
    TrackModel,
};
use sounder_plugin::Owner;
use sounder_ui::format::reduction_text;
use sounder_ui::level::gain_to_fader;
use sounder_ui::widgets::{meter_scale, stereo_meter, stereo_meter_width, volume_fader};

use super::super::menus;
use super::bars::{self, cut_text, level_text};
use super::{Context, MixerUi, drag_handle, routing_rows};
use crate::controller::{Controller, LearnTarget};
use crate::gui::actions::{Action, DeviceAction, MixerAction, PluginAction, SelectAction};
use crate::gui::devices;
use crate::gui::info::Hint;
use crate::gui::line_light;
use crate::gui::track_controls::{self, learn_menu};
use crate::gui::track_name;
use crate::gui::{View, agents, knob_link, label_font, small_font, small_mono, synth_skin};

/// The height of the color line in points.
const COLOR: f32 = 4.0;

/// The space at the top of the effects, the sends and the pan, and at the
/// bottom of the strip, in points.
const SPACE: f32 = 3.0;

/// The heights of the rows of a strip in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Rows {
    /// The grip and the name.
    name: f32,
    /// The badge and the instrument.
    instrument: f32,
    /// A line of the effects.
    pub effect: f32,
    /// A send.
    pub send: f32,
    /// The pan.
    pan: f32,
    /// M, S and ●.
    buttons: f32,
    /// The volume and the held peak.
    values: f32,
}

impl Rows {
    /// The rows with large targets for the pointer: 24 points for the buttons
    /// and 20 points for the bars.
    pub const HIGH: Self = Self {
        name: 24.0,
        instrument: 22.0,
        effect: 20.0,
        send: 22.0,
        pan: 24.0,
        buttons: 28.0,
        values: 22.0,
    };

    /// The rows for a low mixer area: the fader needs the room.
    pub const LOW: Self = Self {
        name: 20.0,
        instrument: 18.0,
        effect: 14.0,
        send: 18.0,
        pan: 20.0,
        buttons: 24.0,
        values: 18.0,
    };

    /// Give the height of a strip without the routing, the effects, the sends
    /// and the fader.
    pub fn fixed(&self) -> f32 {
        let rows = self.name + self.instrument + self.pan + self.buttons + self.values;
        COLOR + rows + 4.0 * SPACE
    }
}

/// The space at the left and the right of the parts in points.
const MARGIN: f32 = 4.0;

/// The width of the grip in points.
const GRIP: f32 = 12.0;

/// The width of a strip in points that has room for larger texts.
const ROOMY: f32 = 110.0;

/// The width of a strip in points that has room for the largest texts.
const WIDE: f32 = 150.0;

/// The width of the bypass dot of an effect in points.
const DOT: f32 = 14.0;

/// The width of the mark for a hidden routing in points.
const MARK: f32 = 11.0;

/// The width of the numbers of the meter scale in points.
const SCALE: f32 = 21.0;

/// The width of the fader at the smallest and at the largest strip in points.
const FADER: [f32; 2] = [18.0, 60.0];

/// The width of one bar of the meter, as [`FADER`].
const METER_BAR: [f32; 2] = [7.0, 24.0];

/// The space between the fader and the meter, as [`FADER`].
const FADER_GAP: [f32; 2] = [4.0, 12.0];

/// What a strip shows.
#[derive(Debug, Clone, Copy)]
pub(super) enum Kind<'a> {
    /// A track.
    Track(&'a TrackModel),
    /// A return track.
    Return(&'a ReturnModel),
    /// The master.
    Master,
}

/// A channel with the data that its strip shows.
pub(super) struct Channel<'a> {
    /// The channel in the project.
    pub target: ChannelTarget,
    /// The kind of the channel.
    pub kind: Kind<'a>,
    /// The devices of the channel.
    pub devices: &'a [DeviceModel],
    model: &'a ChannelModel,
    color: Color32,
}

impl<'a> Channel<'a> {
    /// Give the channel of the track at `index` in the project.
    pub fn of_track(index: usize, track: &'a TrackModel) -> Self {
        Self {
            target: ChannelTarget::Track(track.id),
            kind: Kind::Track(track),
            devices: &track.devices,
            model: &track.channel,
            color: menus::track_color(track, index),
        }
    }

    /// Give the channel of the return track at `index`.
    pub fn of_return(context: &Context<'a>, index: usize, ret: &'a ReturnModel) -> Self {
        Self {
            target: ChannelTarget::Return(ret.id),
            kind: Kind::Return(ret),
            devices: &ret.devices,
            model: &ret.channel,
            color: context.palette.return_color(index),
        }
    }

    /// Give the channel of the master.
    pub fn master(context: &Context<'a>) -> Self {
        let target = ChannelTarget::Master;
        Self {
            target,
            kind: Kind::Master,
            devices: context.project.devices(target).unwrap_or_default(),
            model: context.project.master(),
            color: context.palette.text,
        }
    }

    /// Show the right-click menu of the channel.
    pub fn menu(&self, ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
        match self.kind {
            Kind::Track(track) => menus::track_menu(ui, controller, track, View::Mixer, actions),
            Kind::Return(ret) => menus::bus_menu(ui, controller, Some(ret), View::Mixer, actions),
            Kind::Master => menus::bus_menu(ui, controller, None, View::Mixer, actions),
        }
    }

    /// Give the name in the strip.
    fn name(&self) -> String {
        match self.kind {
            Kind::Track(track) => format!("{} {}", track.id, track.name),
            Kind::Return(ret) => format!("{} {}", ret.id, ret.name),
            Kind::Master => "Master".to_owned(),
        }
    }
}

/// Give the volume of a channel: the automation value while a lane plays.
pub(super) fn shown_volume(
    controller: &Controller,
    target: ChannelTarget,
    channel: &ChannelModel,
) -> f32 {
    controller
        .automated_value(
            AutomationOwner::of_channel(target),
            AutomationTarget::Volume,
        )
        .unwrap_or(channel.volume)
}

/// Show `contents` from the left in `rect`. `salt` is one name for each part.
pub(super) fn part<R>(
    ui: &mut Ui,
    salt: impl eframe::egui::AsIdSalt,
    rect: Rect,
    contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let builder = UiBuilder::new()
        .id_salt(salt)
        .max_rect(rect)
        .layout(Layout::left_to_right(Align::Center));
    let mut child = ui.new_child(builder);
    let spacing = child.spacing_mut();
    spacing.item_spacing.x = 2.0;
    spacing.button_padding.x = 2.0;
    spacing.interact_size.y = rect.height();
    contents(&mut child)
}

/// Show the strip of `channel` in `rect`. `response` is the response of the strip.
pub(super) fn show(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    context: &Context<'_>,
    channel: &Channel<'_>,
    (rect, response): (Rect, &Response),
    actions: &mut Vec<Action>,
) {
    let palette = &context.palette;
    let layout = &context.layout;
    let selected = context.selected == Some(channel.target);
    let edge = line_light::stroke(ui);
    ui.painter().rect_filled(rect, 3.0, palette.panel);
    if selected || response.hovered() {
        let alpha = if selected { 12 } else { 6 };
        ui.painter().rect_filled(rect, 3.0, palette.ink(alpha));
    }
    ui.painter()
        .rect_stroke(rect, 3.0, edge, StrokeKind::Inside);

    let rows = &layout.rows;
    let mut top = rect.top();
    let inner = rect.shrink2(vec2(MARGIN, 0.0));
    let mut take = |height: f32| {
        let row = Rect::from_x_y_ranges(inner.x_range(), top..=top + height);
        top += height;
        row
    };
    let line = take(COLOR);
    let line = Rect::from_x_y_ranges(rect.x_range(), line.y_range());
    ui.painter().rect_filled(line, 2.0, channel.color);
    name_row(ui, context, channel, (take(rows.name), response), actions);
    instrument_row(ui, mixer, context, channel, take(rows.instrument), actions);
    if layout.routing {
        let place = take(routing_rows::HEIGHT);
        routing_rows::show(ui, context, channel, place, actions);
    }
    take(SPACE);
    effects(ui, context, channel, take(layout.effects()), actions);
    take(SPACE);
    let sends = take(layout.send_rows as f32 * rows.send);
    match channel.kind {
        Kind::Track(track) => {
            for (index, ret) in context.returns.iter().enumerate() {
                let bar = send_row(context, sends, index);
                bars::send_bar(ui, context, bar, track, (index, ret), actions);
            }
        }
        Kind::Return(ret) => sources(ui, context, ret.id, sends),
        Kind::Master => loudness(ui, context, sends, actions),
    }
    take(SPACE);
    let pan = take(rows.pan).shrink2(vec2(0.0, 2.0));
    bars::pan_bar(ui, context, pan, (channel.target, channel.model), actions);
    buttons(ui, context, channel, take(rows.buttons), actions);
    fader(ui, context, channel, take(layout.fader), actions);
    values(ui, context, channel, take(rows.values), actions);
    if selected {
        let stroke = Stroke::new(2.0, palette.selected);
        ui.painter()
            .rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
    }
}

/// Give `font` larger by the points that the width of the strips has room for,
/// and by `more` points in a strip with room.
pub(super) fn larger(mut font: FontId, context: &Context<'_>, more: f32) -> FontId {
    let extra = match context.layout.width {
        width if width < ROOMY => 0.0,
        width if width < WIDE => 1.0 + more,
        _ => 2.0 + more,
    };
    font.size += extra;
    font
}

/// Give the rectangle of the send at `index` in the rows `rect`.
fn send_row(context: &Context<'_>, rect: Rect, index: usize) -> Rect {
    let height = context.layout.rows.send;
    let top = rect.top() + index as f32 * height;
    Rect::from_x_y_ranges(rect.x_range(), top + 1.0..=top + height - 1.0)
}

/// Show the grip, the name and the mark of a heavy track. `strip` is the response
/// of the strip: a double-click on the name of a track renames it.
fn name_row(
    ui: &mut Ui,
    context: &Context<'_>,
    channel: &Channel<'_>,
    (rect, strip): (Rect, &Response),
    actions: &mut Vec<Action>,
) {
    let controller = context.controller;
    let palette = &context.palette;
    let mut place = rect;
    if let Kind::Track(track) = channel.kind {
        let grip = rect.with_max_x(rect.left() + GRIP);
        part(ui, (channel.target, "grip"), grip, |ui| {
            drag_handle(ui, controller, track, View::Mixer, actions);
        });
        place.min.x = grip.right();
        if context.load.is_heavy(track.id, Instant::now()) {
            place.max.x -= 10.0;
            let center = pos2(rect.right() - 4.0, rect.center().y);
            ui.painter().circle_filled(center, 4.0, palette.warning);
            let dot = Rect::from_center_size(center, vec2(10.0, rect.height()));
            let id = Id::unique(("mixer heavy", track.id));
            ui.interact(dot, id, Sense::hover())
                .hint_with(|| routing_rows::cpu_hint(context.load.track(track.id)));
        }
        if controller.agent_changed_track(track.id) {
            let corner = rect.translate(vec2(0.0, -COLOR));
            agents::paint_mark(ui.painter(), corner);
        }
    }
    let name = channel.name();
    let look = (larger(label_font(ui.style()), context, 1.0), palette.strong);
    cut_text(ui, place, &name, look.clone(), Align2::LEFT_CENTER);
    let response = ui.interact(
        place,
        Id::unique(("mixer name", channel.target)),
        Sense::hover(),
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
    response.hint_with(|| {
        let (file, act) = match channel.kind {
            Kind::Track(track) => (track.file(), "rename it"),
            _ => (None, "show its devices"),
        };
        let file = file.map(|f| format!(" ({})", f.display()));
        format!(
            "{name}{}. Click to select it, double-click to {act}, right-click for its menu",
            file.unwrap_or_default()
        )
    });
    if let Kind::Track(track) = channel.kind {
        let line = place.shrink2(vec2(0.0, 1.0));
        track_name::show(ui, strip, ("mixer name", line), track, look.0, actions);
    }
}

/// Show the instrument of a track, the kind of another channel or the limiter
/// of the master, and the mark for a routing that does not show.
fn instrument_row(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    context: &Context<'_>,
    channel: &Channel<'_>,
    mut rect: Rect,
    actions: &mut Vec<Action>,
) {
    let controller = context.controller;
    let palette = &context.palette;
    let font = larger(label_font(ui.style()), context, 0.0);
    if !context.layout.routing {
        let changes = routing_rows::changes(context, channel);
        if !changes.is_empty() {
            let (rest, mark) = rect.split_left_right_at_x(rect.right() - MARK);
            rect = rest;
            let id = Id::unique(("mixer routing mark", channel.target));
            let response = ui.interact(mark, id, Sense::click());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Routing is changed"));
            let color = palette.warning;
            let center = Align2::CENTER_CENTER;
            ui.painter()
                .text(mark.center(), center, "→", font.clone(), color);
            let response = response.hint_with(|| {
                format!(
                    "Routing: {}. Click to show the routing of all strips",
                    changes.join(". ")
                )
            });
            if response.clicked() {
                mixer.routing = true;
            }
        }
    }
    let label = |ui: &Ui, rect: Rect, text: &str| {
        cut_text(
            ui,
            rect,
            text,
            (font.clone(), palette.text),
            Align2::LEFT_CENTER,
        );
    };
    match channel.kind {
        Kind::Track(track) => {
            let id = Id::unique(("mixer instrument", track.id));
            let response = ui.interact(rect, id, Sense::hover());
            let mut text = rect;
            if track.is_midi() {
                let dot = rect.with_max_x(rect.left() + 10.0);
                part(ui, (channel.target, "activity"), dot, |ui| {
                    let on = controller.midi_activity(track.id);
                    sounder_ui::widgets::activity_dot(ui, on)
                        .hint("MIDI activity: lights up when a note starts");
                });
                let left = pos2(dot.right() + 1.0, rect.center().y);
                let badge = synth_skin::paint_badge(ui, left, track, synth_skin::BADGE_FONT);
                text.min.x = badge.right() + 3.0;
            }
            let name = if controller.is_frozen(track.id) {
                "Frozen"
            } else {
                menus::instrument_label(track)
            };
            label(ui, text, name);
            response.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
            let response = response.hint_with(|| {
                let hover = menus::instrument_hover(controller, track);
                if controller.is_frozen(track.id) {
                    format!(
                        "Frozen: the track plays its audio. Unfreeze it in the track menu to \
                         edit it. {hover}"
                    )
                } else {
                    hover
                }
            });
            drop(response);
            // On top of the strip: its clicks and drops act on the instrument.
            let spot = ("mixer instrument name", text);
            menus::instrument_spot(ui, controller, track, spot, actions);
        }
        Kind::Return(_) => label(ui, rect, "Return"),
        Kind::Master => {
            let value = reduction_text(context.limiter_gain);
            let id = Id::unique("mixer limiter");
            value_row(
                ui,
                context,
                rect,
                "Lim",
                value.trim_end_matches(" dB"),
                palette.text,
            );
            ui.interact(rect, id, Sense::hover())
                .hint("The limiter of the master: how much it lowers the level now, in dB");
        }
    }
}

/// Paint `name` at the left and `value` at the right of `rect`.
fn value_row(ui: &Ui, context: &Context<'_>, rect: Rect, name: &str, value: &str, color: Color32) {
    let font = larger(small_mono(ui.style()), context, 0.0);
    let painted = ui.painter().text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        value,
        font,
        color,
    );
    let look = (
        larger(label_font(ui.style()), context, 0.0),
        ui.visuals().text_color(),
    );
    let rest = rect.with_max_x(painted.left() - 2.0);
    cut_text(ui, rest, name, look, Align2::LEFT_CENTER);
}

/// Show the effects of a channel: one line for each effect, or one line for
/// all effects in a low mixer area.
fn effects(
    ui: &mut Ui,
    context: &Context<'_>,
    channel: &Channel<'_>,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let lines = context.layout.effect_lines;
    let height = context.layout.rows.effect;
    let line = |index: usize| {
        let top = rect.top() + index as f32 * height;
        Rect::from_x_y_ranges(rect.x_range(), top..=top + height)
    };
    let target = channel.target;
    let count = channel.devices.len();
    if count == 0 {
        if let Kind::Return(_) = channel.kind {
            let text = RichText::new("+ Effect").small();
            part(ui, (target, "effects"), line(0), |ui| {
                ui.menu_button(text, |ui| {
                    menus::effect_items(
                        ui,
                        context.controller,
                        false,
                        |choice| Action::Device(DeviceAction::Insert(target, None, choice)),
                        actions,
                    );
                })
                .response
                .hint(
                    "The return track has no effect: add one, else it plays the sends as they are",
                );
            });
        } else {
            let look = (label_font(ui.style()), ui.visuals().weak_text_color());
            cut_text(ui, line(0), "No effects", look, Align2::LEFT_CENTER);
        }
        return;
    }
    let shown = if lines == 1 {
        0
    } else if count > lines {
        lines - 1
    } else {
        count
    };
    for (index, device) in channel.devices.iter().take(shown).enumerate() {
        effect_line(ui, context, channel, (index, device), line(index), actions);
    }
    if shown < count {
        let text = match (shown, count) {
            (0, 1) => "1 effect".to_owned(),
            (0, _) => format!("{count} effects"),
            _ => format!("+{} more", count - shown),
        };
        part(ui, (target, "effects"), line(shown), |ui| {
            let button = eframe::egui::Button::new(RichText::new(text).small());
            let size = ui.max_rect().size();
            let button = button.min_size(size).truncate();
            super::open_menu(button)
                .ui(ui, |ui| {
                    // The names in the list have more room than in the strip.
                    ui.set_min_width(140.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (index, device) in channel.devices.iter().enumerate() {
                        let size = vec2(ui.available_width(), 20.0);
                        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                        effect_line(ui, context, channel, (index, device), rect, actions);
                    }
                })
                .0
                .hint("The effects of the channel: click to see them");
        });
    }
}

/// Show the effect at `index` in `rect`: a click on the dot turns it on or
/// off, a click on the name shows it in the device panel.
fn effect_line(
    ui: &mut Ui,
    context: &Context<'_>,
    channel: &Channel<'_>,
    (index, device): (usize, &DeviceModel),
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let (dot, mut name) = rect.split_left_right_at_x(rect.left() + DOT);
    let palette = &context.palette;
    let text = &*device.name();
    let on = !device.bypass;

    let response = ui.interact(
        dot,
        ui.scope_id().with(("bypass", device.id)),
        Sense::click(),
    );
    response
        .widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{text} on or off")));
    let color = if response.hovered() {
        palette.strong
    } else {
        palette.text
    };
    if on {
        ui.painter().circle_filled(dot.center(), 3.5, color);
    } else {
        ui.painter()
            .circle_stroke(dot.center(), 3.0, Stroke::new(1.0, color));
    }
    if response
        .hint(if on {
            "The effect is on. Click to bypass it"
        } else {
            "The effect is bypassed. Click to turn it on"
        })
        .clicked()
    {
        actions.push(DeviceAction::Bypass(device.id, on).into());
    }

    let owner = Owner::Device(device.id);
    if context.controller.plugin_can_open_window(owner) {
        let icon;
        (name, icon) = name.split_left_right_at_x(name.right() - DOT);
        if window_icon(ui, context, owner, text, icon) {
            actions.push(PluginAction::OpenWindow(owner).into());
        }
    }

    let response = ui.interact(
        name,
        ui.scope_id().with(("effect", device.id)),
        Sense::click(),
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    if response.hovered() {
        ui.painter().rect_filled(name, 2.0, palette.ink(24));
    }
    let color = match (on, response.hovered()) {
        (true, true) => palette.strong,
        (true, false) => palette.text,
        (false, _) => ui.visuals().weak_text_color(),
    };
    let look = (larger(label_font(ui.style()), context, 0.0), color);
    cut_text(ui, name, text, look, Align2::LEFT_CENTER);
    let response = response.hint_with(|| {
        let state = if on { "" } else { " (bypassed)" };
        format!("{text}{state}. Click to show it in the device panel, right-click for its menu")
    });
    if response.clicked() {
        actions.push(SelectAction::Device(channel.target, device.id).into());
        ui.close();
    }
    let count = channel.devices.len();
    response.context_menu(|ui| {
        let controller = context.controller;
        menus::device_menu(
            ui,
            controller,
            channel.target,
            device,
            index,
            count,
            actions,
        );
    });
}

/// Show the icon that opens the window of the plugin `name` in `rect`. Tell if
/// the user clicked it. The icon of an open window is filled.
fn window_icon(ui: &Ui, context: &Context<'_>, owner: Owner, name: &str, rect: Rect) -> bool {
    let palette = &context.palette;
    let open = context.controller.plugin_window_open(owner);
    let response = ui.interact(rect, ui.scope_id().with(("window", owner)), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(Role::Button, true, open, format!("Open window of {name}"))
    });
    let color = if response.hovered() {
        palette.strong
    } else {
        palette.text
    };
    let frame = Rect::from_center_size(rect.center(), vec2(9.0, 8.0));
    let stroke = Stroke::new(1.0, color);
    let painter = ui.painter();
    if open {
        painter.rect_filled(frame, 1.0, color);
    } else {
        painter.rect_stroke(frame, 1.0, stroke, StrokeKind::Inside);
        painter.hline(frame.x_range(), frame.top() + 2.5, stroke);
    }
    response.hint(devices::window_hint(open)).clicked()
}

/// Show the tracks that send to the return track `ret`, or what to do if none does.
fn sources(ui: &mut Ui, context: &Context<'_>, ret: ReturnId, rect: Rect) {
    let names: Vec<&str> = (context.project.tracks().iter())
        .filter(|t| t.sends.iter().any(|s| s.target == ret && s.level > 0.0))
        .map(|t| t.name.as_str())
        .collect();
    let (text, color) = if names.is_empty() {
        ("No track sends here".to_owned(), context.palette.warning)
    } else {
        (format!("from {}", names.join(", ")), context.palette.text)
    };
    let font = small_font(ui.style());
    let rows = (rect.height() / (font.size + 3.0)).floor().max(1.0) as usize;
    bars::wrapped_text(ui, rect, &text, (font, color), Align2::LEFT_TOP, rows);
    let id = Id::unique(("mixer sources", ret));
    ui.interact(rect, id, Sense::hover()).hint_with(|| {
        if names.is_empty() {
            "No track sends to this return track: drag its send bar in the strip of a track"
                .to_owned()
        } else {
            format!(
                "These tracks send to the return track: {}",
                names.join(", ")
            )
        }
    });
}

/// Show the integrated loudness and the true peak of the master output since
/// the last play start, and the cue volume. A click starts the measure again.
fn loudness(ui: &mut Ui, context: &Context<'_>, rect: Rect, actions: &mut Vec<Action>) {
    let controller = context.controller;
    let values = controller.meters().master_loudness.unwrap_or_default();
    let palette = &context.palette;
    let text = |value: f32| crate::gui::curves::lufs_text(value);
    let peak = if values.true_peak > -1.0 {
        palette.warning
    } else {
        palette.strong
    };
    let area = send_row(context, rect, 0).union(send_row(context, rect, 1));
    let response = ui.interact(area, Id::unique("mixer loudness"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Loudness"));
    let integrated = text(values.integrated);
    value_row(
        ui,
        context,
        send_row(context, rect, 0),
        "LUFS",
        &integrated,
        palette.strong,
    );
    value_row(
        ui,
        context,
        send_row(context, rect, 1),
        "dBTP",
        &text(values.true_peak),
        peak,
    );
    if response
        .hint(
            "The integrated loudness and the true peak of the master since the play start. \
             Streaming services play at about -14 LUFS with the true peak under -1 dBTP. \
             Click to start the measure again.",
        )
        .clicked()
    {
        actions.push(MixerAction::ResetLoudness(None).into());
    }
    if let Some(db) = controller.cue_db() {
        routing_rows::cue_volume(ui, context, send_row(context, rect, 2), db, actions);
    }
}

/// Show M, S and ● in three columns. The master has only M, and only a track
/// that records has ●.
fn buttons(
    ui: &mut Ui,
    context: &Context<'_>,
    channel: &Channel<'_>,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let controller = context.controller;
    let (target, model) = (channel.target, channel.model);
    let rect = rect.shrink2(vec2(0.0, 2.0));
    part(ui, (target, "buttons"), rect, |ui| {
        let gap = ui.spacing().item_spacing.x;
        let size = vec2((rect.width() - 2.0 * gap) / 3.0, rect.height());
        ui.spacing_mut().button_padding.x = 0.0;
        let mute = track_controls::mute(ui, controller, target, model, size, actions);
        knob_link::mark(ui, mute.rect, LearnTarget::Mute(target));
        match channel.kind {
            Kind::Track(track) => {
                track_controls::solo(ui, controller, target, model, size, actions);
                if !track.routing.group {
                    track_controls::arm(ui, track, size, actions);
                }
            }
            Kind::Return(_) => {
                let size = vec2(2.0 * size.x + gap, size.y);
                track_controls::solo(ui, controller, target, model, size, actions);
            }
            Kind::Master => {}
        }
    });
}

/// Show the volume fader and the meter with its scale.
fn fader(
    ui: &mut Ui,
    context: &Context<'_>,
    channel: &Channel<'_>,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let (controller, target) = (context.controller, channel.target);
    let owner = AutomationOwner::of_channel(target);
    let automated = controller.automated_value(owner, AutomationTarget::Volume);
    let mut volume = automated.unwrap_or(channel.model.volume);
    let size = |[small, large]: [f32; 2]| {
        let part = context.layout.wideness();
        (small + part * (large - small)).round()
    };
    let (handle, bar, gap) = (size(FADER), size(METER_BAR), size(FADER_GAP));
    let width = handle + gap + stereo_meter_width(bar) + SCALE;
    let left = rect.center().x - width / 2.0;
    let place = Rect::from_min_size(pos2(left, rect.top()), vec2(handle, rect.height()));
    let response = part(ui, (target, "fader"), place, |ui| {
        volume_fader(ui, &mut volume, place.size())
    });
    let response = response.hint(if automated.is_some() {
        "The volume. Automation moves it now"
    } else {
        "The volume. The two marks at its sides are 0 dB. Double-click: 0 dB. Up and Down change \
         it by 1 dB, with Shift by 0.1 dB. Right-click for MIDI learn. The numbers belong to \
         the meter"
    });
    if automated.is_some() {
        let stroke = Stroke::new(1.0, context.palette.record);
        ui.painter()
            .rect_stroke(response.rect, 2.0, stroke, StrokeKind::Outside);
    }
    if response.changed() {
        actions.push(MixerAction::Channel(target, ChannelParam::Volume(volume)).into());
    }
    knob_link::mark(ui, response.rect, LearnTarget::Volume(target));
    learn_menu(&response, controller, LearnTarget::Volume(target), actions);

    // The fader and the meter have different scales: the numbers stand at the
    // other side of the meter, so they do not look like the scale of the fader.
    let left = place.right() + gap;
    let size = vec2(stereo_meter_width(bar), rect.height() - 6.0);
    let meter = Rect::from_min_size(pos2(left, rect.top() + 3.0), size);
    let sides = context.meters.get(&target).copied().unwrap_or_default();
    part(ui, (target, "meter"), meter, |ui| {
        stereo_meter(ui, &sides, bar, meter.height());
    });
    meter_scale(ui, meter, &small_font(ui.style()));
    if held_peak(controller, target) > 1.0 {
        // The clip mark: over the meter until the held peak is cleared.
        let mark = Rect::from_x_y_ranges(meter.x_range(), rect.top() - 1.0..=meter.top());
        ui.painter().rect_filled(mark, 1.0, context.palette.record);
    }
}

/// Give the highest peak of a channel since the last clear, as a linear gain.
fn held_peak(controller: &Controller, target: ChannelTarget) -> f32 {
    let hold = controller.meters().hold.get(&target);
    hold.map_or(0.0, |sides| sides[0].max(sides[1]))
}

/// Show the volume and the held peak in dB. A click on the peak clears it, a
/// double-click clears the peaks of all channels.
fn values(
    ui: &mut Ui,
    context: &Context<'_>,
    channel: &Channel<'_>,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let (controller, target) = (context.controller, channel.target);
    let palette = &context.palette;
    let (left, right) = rect.split_left_right_at_fraction(0.5);
    let mono = larger(small_mono(ui.style()), context, 1.0);
    let volume = level_text(gain_to_fader(shown_volume(
        controller,
        target,
        channel.model,
    )));
    let center = Align2::CENTER_CENTER;
    ui.painter()
        .text(left.center(), center, &volume, mono.clone(), palette.strong);
    let id = Id::unique(("mixer volume", target));
    let response = ui.interact(left, id, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &volume));
    response.hint("The volume of the channel in dB");

    let gain = held_peak(controller, target);
    let clipped = gain > 1.0;
    let peak = level_text(gain_to_fader(gain));
    let id = Id::unique(("mixer peak", target));
    let response = ui.interact(right, id, Sense::click());
    let color = if clipped { palette.error } else { palette.text };
    if response.hovered() {
        ui.painter().rect_filled(right, 2.0, palette.ink(24));
    }
    ui.painter()
        .text(right.center(), center, &peak, mono, color);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Held peak {peak}")));
    let response = response.hint(
        "The highest peak since the last clear, in dB. Red: over 0 dB. Click to clear it, \
         double-click to clear all channels",
    );
    if response.double_clicked() {
        actions.push(MixerAction::ResetPeaks(None).into());
    } else if response.clicked() {
        actions.push(MixerAction::ResetPeaks(Some(target)).into());
    }
}
