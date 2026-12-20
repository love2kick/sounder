//! The mixer: one channel strip for each track, each return track and the master track.
//!
//! A click on a track strip selects the track. A right-click on it opens the
//! track menu. A right-click on the empty area adds a track.

use std::collections::HashMap;

use eframe::egui::{
    Button, Color32, DragValue, Frame, Id, Label, Rect, Response, RichText, ScrollArea, Sense,
    Slider, Ui, Vec2, vec2,
};
use sounder_core::time::TimeSignature;
use sounder_engine::{ChannelParam, ChannelTarget, ClipSource, ReturnId, TrackId};
use sounder_model::{
    AutomationOwner, AutomationTarget, ChannelModel, ReturnModel, TimelineContent, TrackModel,
};
use sounder_ui::format::{db_text, reduction_text};
use sounder_ui::widgets::{
    MeterSide, level_slider, pan_slider, reduction_meter, stereo_meter, volume_fader,
};

use super::actions::{Action, RoutingAction};
use super::menus;
use super::routing::{self, PortNames};
use crate::controller::{Controller, CpuLoad, LearnTarget, Place, percent};
use crate::gui::info::Hint;

/// The width of a channel strip in points.
const STRIP_WIDTH: f32 = 150.0;

/// The height of the volume fader and the meters in points.
const FADER_HEIGHT: f32 = 170.0;

/// The smallest height of the volume fader in points: a short mixer area
/// folds the strips before the fader gets smaller than this.
const MIN_FADER_HEIGHT: f32 = 120.0;

/// The room under the strips for the horizontal scroll bar, in points.
const SCROLL_BAR_ROOM: f32 = 14.0;

/// The width of a send slider in points.
const SEND_WIDTH: f32 = 45.0;

/// The meter display state of each channel.
pub type MeterDisplay = HashMap<ChannelTarget, [MeterSide; 2]>;

/// Show the mixer. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    meters: &MeterDisplay,
    limiter_gain: f32,
    selected: Option<TrackId>,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let signature = controller.settings().time_signature;
    let load = controller.cpu_load();
    // The port names only for a strip that shows its routing.
    let ports = std::cell::OnceCell::new();
    let layout = StripLayout::for_height(ui, ui.available_height());
    // Both directions: a strip with an open fold can be higher than the area.
    // Solid scroll bars show that more of the strips is below or to the right.
    ui.spacing_mut().scroll = eframe::egui::style::ScrollStyle::solid();
    ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // The background takes the right-clicks on the empty area. The strips are on top of it.
            let background = menus::clickable(ui, "mixer background", |ui| {
                ui.set_min_size(ui.available_size());
                ui.horizontal_top(|ui| {
                    // The size of the biggest strip of the last frame: a strip out of
                    // the visible part takes its place without its widgets.
                    let size_id = Id::unique("mixer strip size");
                    let last_size = ui.data(|d| d.get_temp::<Vec2>(size_id));
                    let mut size = Vec2::ZERO;
                    for (index, track) in project.tracks().iter().enumerate() {
                        if project.is_hidden(track.id) {
                            continue;
                        }
                        if let Some(last) = last_size
                            && !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, last))
                        {
                            ui.allocate_exact_size(last, Sense::hover());
                            continue;
                        }
                        let strip = menus::clickable(ui, ("track strip", track.id.0), |ui| {
                            let view = TrackView {
                                track,
                                color: menus::track_color(track, index),
                                selected: selected == Some(track.id),
                                activity: controller.midi_activity(track.id),
                            };
                            let context = StripContext {
                                controller,
                                project,
                                returns: project.returns(),
                                signature,
                                meters,
                                load,
                                ports: &ports,
                            };
                            track_strip(ui, &view, &context, layout, actions);
                        });
                        if strip.clicked() {
                            actions.push(Action::SelectTrack(track.id));
                        }
                        super::devices::accept_device_drop(
                            ui,
                            &strip,
                            controller,
                            ChannelTarget::Track(track.id),
                            actions,
                        );
                        accept_track_drop(ui, &strip, index, actions);
                        size = size.max(strip.rect.size());
                        strip.context_menu(|ui| menus::track_menu(ui, controller, track, actions));
                    }
                    if size != Vec2::ZERO {
                        ui.data_mut(|d| d.insert_temp(size_id, size));
                        layout.keep(ui, size.y);
                    }
                    if project.tracks().is_empty() {
                        empty_hint(ui);
                    }
                    for ret in project.returns() {
                        let response = ui
                            .push_id(("return", ret.id.0), |ui| {
                                return_strip(ui, controller, ret, meters, layout, actions);
                            })
                            .response;
                        let response = response.interact(Sense::click());
                        response
                            .context_menu(|ui| menus::bus_menu(ui, controller, Some(ret), actions));
                        super::devices::accept_device_drop(
                            ui,
                            &response,
                            controller,
                            ChannelTarget::Return(ret.id),
                            actions,
                        );
                    }
                    let response = ui
                        .scope(|ui| {
                            master_strip(ui, controller, meters, limiter_gain, layout, actions);
                        })
                        .response;
                    let response = response.interact(Sense::click());
                    response.context_menu(|ui| menus::bus_menu(ui, controller, None, actions));
                    super::devices::accept_device_drop(
                        ui,
                        &response,
                        controller,
                        ChannelTarget::Master,
                        actions,
                    );
                });
            });
            super::browser::accept_drop(ui, &background, controller, Place::NewTrack, actions);
            background.context_menu(|ui| menus::add_menu(ui, controller, actions));
        });
}

/// The data that all track strips use.
struct StripContext<'a> {
    controller: &'a Controller,
    project: &'a sounder_model::Project,
    returns: &'a [ReturnModel],
    signature: TimeSignature,
    meters: &'a MeterDisplay,
    load: &'a CpuLoad,
    /// The MIDI port and track names, read at the first use in a frame.
    ports: &'a std::cell::OnceCell<PortNames>,
}

/// A track strip with its display state.
struct TrackView<'a> {
    track: &'a TrackModel,
    /// The track color.
    color: Color32,
    /// Tells if the track is selected.
    selected: bool,
    /// Tells if a note started on the track a short time ago.
    activity: bool,
}

/// The layout of the strips for the height of the mixer area.
#[derive(Debug, Clone, Copy)]
struct StripLayout {
    /// Tells if the sends, the routing and the device list are in a closed fold.
    fold: bool,
    /// The height of the volume fader and the meters in points.
    fader: f32,
}

impl StripLayout {
    /// Give the layout for a mixer area of `height` points. The height of a
    /// strip without its fader comes from the last frame (a first guess before).
    fn for_height(ui: &Ui, height: f32) -> Self {
        let room = height - SCROLL_BAR_ROOM;
        let (full, folded) = ui.data(|d| {
            (
                d.get_temp::<f32>(Self::id(false)).unwrap_or(260.0),
                d.get_temp::<f32>(Self::id(true)).unwrap_or(150.0),
            )
        });
        let fold = room < full + MIN_FADER_HEIGHT;
        let rest = if fold { folded } else { full };
        Self {
            fold,
            fader: (room - rest).clamp(MIN_FADER_HEIGHT, FADER_HEIGHT),
        }
    }

    /// The memory key of the strip height without the fader, for each fold state.
    fn id(fold: bool) -> Id {
        Id::unique(("mixer strip rest", fold))
    }

    /// Keep the height of a strip without its fader for the next frame.
    fn keep(self, ui: &Ui, strip_height: f32) {
        ui.data_mut(|d| d.insert_temp(Self::id(self.fold), strip_height - self.fader));
    }
}

fn empty_hint(ui: &mut Ui) {
    Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(STRIP_WIDTH * 1.5);
        ui.set_min_height(FADER_HEIGHT);
        ui.vertical_centered(|ui| {
            ui.add_space(FADER_HEIGHT / 3.0);
            ui.label("No tracks.");
            ui.label("Drop audio files on the window,");
            ui.label("or right-click to add a track.");
        });
    });
}

/// Show a frame with a fixed width for one channel strip.
fn strip(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    Frame::group(ui.style()).inner_margin(6.0).show(ui, |ui| {
        ui.set_width(STRIP_WIDTH);
        ui.vertical(add_contents);
    });
}

/// Show the name of a channel. The strip has no remove button: a click there
/// removed a track by mistake. The right-click menu has "Delete the track".
fn title(ui: &mut Ui, name: RichText, hover: &str) {
    ui.horizontal(|ui| {
        // A selectable label takes the clicks: the strip background must get them.
        ui.add(Label::new(name).truncate().selectable(false))
            .hint(hover);
    });
}

fn track_strip(
    ui: &mut Ui,
    view: &TrackView<'_>,
    context: &StripContext<'_>,
    layout: StripLayout,
    actions: &mut Vec<Action>,
) {
    let StripContext {
        controller,
        project,
        returns,
        signature,
        meters,
        load,
        ports,
    } = *context;
    let track = view.track;
    let target = ChannelTarget::Track(track.id);
    strip(ui, |ui| {
        let (bar, _) = ui.allocate_exact_size(vec2(STRIP_WIDTH, 4.0), Sense::hover());
        ui.painter().rect_filled(bar, 0.0, view.color);
        if controller.agent_changed_track(track.id) {
            let corner = bar.with_max_y(bar.top() + 10.0);
            super::agents::paint_mark(ui.painter(), corner);
        }
        let hover = track
            .file()
            .map_or_else(|| track.name.clone(), |f| f.display().to_string());
        let mut name = RichText::new(format!("{} {}", track.id, track.name)).strong();
        if view.selected {
            name = name.background_color(ui.visuals().selection.bg_fill);
        }
        ui.horizontal(|ui| {
            drag_handle(ui, controller, track, actions);
            let depth = project.group_depth(track.id);
            if depth > 0 {
                ui.add_space(6.0 * depth as f32);
            }
            if track.routing.group {
                let fold = if track.routing.folded { "▸" } else { "▾" };
                if ui
                    .small_button(fold)
                    .hint("Fold or unfold the tracks of the group")
                    .clicked()
                {
                    actions.push(Action::Routing(RoutingAction::Fold(
                        track.id,
                        !track.routing.folded,
                    )));
                }
            }
            title(ui, name, &hover);
        });
        let instrument = track.is_midi() || track.instrument.is_some();
        if instrument {
            instrument_line(ui, controller, view, track);
        } else {
            audio_controls(ui, track, actions);
        }
        cpu_line(ui, load.track(track.id), controller.is_frozen(track.id));
        // A short mixer area puts the routing, the devices and the sends into
        // a fold: the fader keeps its room.
        let details = |ui: &mut Ui, actions: &mut Vec<Action>| {
            routing_row(ui, project, track, actions);
            if instrument {
                let ports = ports.get_or_init(|| PortNames::of(controller));
                routing::show(ui, track, ports, STRIP_WIDTH, actions);
            }
            device_list(ui, track, actions);
            ui.weak(clips_text(track, signature));
            ui.separator();
            sends(ui, track, returns, actions);
        };
        if layout.fold {
            eframe::egui::CollapsingHeader::new("Routing and sends")
                .id_salt(("strip fold", track.id.0))
                .default_open(false)
                .show(ui, |ui| details(ui, actions))
                .header_response
                .hint("The output, the inputs, the devices and the sends of the track");
        } else {
            details(ui, actions);
        }
        channel_controls(
            ui,
            controller,
            target,
            &track.channel,
            meters,
            (layout.fader, true),
            actions,
        );
    });
}

/// Show the send sliders of a track to the return tracks.
fn sends(ui: &mut Ui, track: &TrackModel, returns: &[ReturnModel], actions: &mut Vec<Action>) {
    {
        for ret in returns {
            let send = track.sends.iter().find(|s| s.target == ret.id);
            let mut level = send.map_or(0.0, |s| s.level);
            let mut pre_fader = send.is_some_and(|s| s.pre_fader);
            ui.horizontal(|ui| {
                ui.label(ret.id.to_string())
                    .hint_with(|| format!("Send to {}", ret.name));
                let mut changed = level_slider(ui, &mut level, SEND_WIDTH).changed();
                changed |= ui
                    .checkbox(&mut pre_fader, "pre")
                    .hint("Pre-fader send")
                    .changed();
                if changed {
                    actions.push(Action::Send {
                        track: track.id,
                        target: ret.id,
                        level,
                        pre_fader,
                    });
                }
            });
        }
    }
}

/// Show the arm switch of an audio track.
fn audio_controls(ui: &mut Ui, track: &TrackModel, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Audio").italics());
        if ui
            .add(Button::new("● Arm").selected(track.armed))
            .hint("The arrangement recording puts the audio input on this track")
            .clicked()
        {
            actions.push(Action::Arm(track.id, !track.armed));
        }
    });
}

/// Give a short text about the timeline clips of a track: their number and storage.
fn clips_text(track: &TrackModel, _signature: TimeSignature) -> String {
    let mut misses = 0;
    let mut streams = 0;
    for clip in &track.clips {
        if let TimelineContent::Audio(audio) = &clip.content
            && let ClipSource::Stream(cache) = &audio.clip.source
        {
            streams += 1;
            misses += cache.misses();
        }
    }
    let count = match track.clips.len() {
        0 if !track.is_midi() => return "Loading...".to_owned(),
        1 => "1 clip".to_owned(),
        n => format!("{n} clips"),
    };
    match (streams, misses) {
        (0, _) => count,
        (_, 0) => format!("{count}, disk"),
        (_, misses) => format!("{count}, disk, {misses} missed"),
    }
}

/// Show the activity dot and the instrument name of a MIDI track.
fn instrument_line(ui: &mut Ui, controller: &Controller, view: &TrackView<'_>, track: &TrackModel) {
    ui.horizontal(|ui| {
        sounder_ui::widgets::activity_dot(ui, view.activity)
            .hint("MIDI activity: lights up when a note starts");
        super::synth_skin::show_badge(ui, track)
            .hint_with(|| menus::instrument_hover(controller, track));
        ui.label(RichText::new(menus::instrument_label(track)).italics())
            .hint_with(|| menus::instrument_hover(controller, track));
    });
}

fn return_strip(
    ui: &mut Ui,
    controller: &Controller,
    ret: &ReturnModel,
    meters: &MeterDisplay,
    layout: StripLayout,
    actions: &mut Vec<Action>,
) {
    let target = ChannelTarget::Return(ret.id);
    strip(ui, |ui| {
        let name = RichText::new(format!("{} {}", ret.id, ret.name)).strong();
        title(ui, name, "Return track. Right-click for its menu.");
        channel_controls(
            ui,
            controller,
            target,
            &ret.channel,
            meters,
            (layout.fader, true),
            actions,
        );
    });
}

fn master_strip(
    ui: &mut Ui,
    controller: &Controller,
    meters: &MeterDisplay,
    limiter_gain: f32,
    layout: StripLayout,
    actions: &mut Vec<Action>,
) {
    let master = controller.project().master();
    strip(ui, |ui| {
        title(ui, RichText::new("Master").strong(), "Master track");
        let automated =
            controller.automated_value(AutomationOwner::Master, AutomationTarget::Crossfader);
        let mut position = automated.unwrap_or_else(|| controller.crossfader());
        ui.horizontal(|ui| {
            ui.label("A");
            let slider = Slider::new(&mut position, -1.0..=1.0).show_value(false);
            let response =
                ui.add_sized([STRIP_WIDTH - 40.0, 18.0], slider)
                    .hint(if automated.is_some() {
                        "The crossfader. Automation moves it now"
                    } else {
                        "The crossfader. Double-click for the center. Right-click for MIDI learn"
                    });
            if response.double_clicked() {
                actions.push(Action::Routing(RoutingAction::Crossfader(0.0)));
            } else if response.changed() {
                actions.push(Action::Routing(RoutingAction::Crossfader(position)));
            }
            learn_menu(&response, controller, LearnTarget::Crossfader, actions);
            ui.label("B");
        });
        channel_controls(
            ui,
            controller,
            ChannelTarget::Master,
            master,
            meters,
            (layout.fader, false),
            actions,
        );
        ui.horizontal(|ui| {
            reduction_meter(ui, limiter_gain, 40.0);
            ui.label(format!("Limiter {}", reduction_text(limiter_gain)));
        });
        master_loudness(ui, controller, actions);
        cue_volume(ui, controller, actions);
    });
}

/// Show the volume of the cue output while it is on (see Settings → Cue output).
fn cue_volume(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let Some(mut db) = controller.cue_db() else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new("Cue").small());
        let response = ui
            .add(
                eframe::egui::DragValue::new(&mut db)
                    .range(-60.0..=12.0)
                    .speed(0.2)
                    .fixed_decimals(1)
                    .suffix(" dB"),
            )
            .hint(if controller.cue_active() {
                "The volume of the cue output: the browser preview on the outputs 3 and 4"
            } else {
                "The volume of the cue output. The output device has fewer than 4 channels: \
                 the preview plays in the master"
            });
        if response.changed() {
            actions.push(Action::CueVolume(db));
        }
    });
}

/// Show the integrated loudness and the true peak of the master output since
/// the last play start. A click starts the measure again.
fn master_loudness(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let values = controller.meters().master_loudness.unwrap_or_default();
    let text = format!(
        "{} LUFS  {} dBTP",
        super::curves::lufs_text(values.integrated),
        super::curves::lufs_text(values.true_peak)
    );
    let mut text = RichText::new(text).small();
    if values.true_peak > -1.0 {
        text = text.color(ui.visuals().warn_fg_color);
    }
    if ui
        .add(eframe::egui::Button::new(text).frame(false))
        .hint(
            "The integrated loudness and the true peak of the master since the play \
             start. Streaming services play at about -14 LUFS with the true peak under \
             -1 dBTP. Click to start the measure again.",
        )
        .clicked()
    {
        actions.push(Action::ResetLoudness(None));
    }
}

/// Show pan, mute, solo, the volume fader and the meter of a channel.
///
/// The pan and the volume show the automation value while a lane plays. The
/// fader is `fader_height` points high, and `has_solo` tells if the channel
/// has a solo button.
fn channel_controls(
    ui: &mut Ui,
    controller: &Controller,
    target: ChannelTarget,
    channel: &ChannelModel,
    meters: &MeterDisplay,
    (fader_height, has_solo): (f32, bool),
    actions: &mut Vec<Action>,
) {
    let owner = AutomationOwner::of_channel(target);
    let auto_pan = controller.automated_value(owner, AutomationTarget::Pan);
    let auto_volume = controller.automated_value(owner, AutomationTarget::Volume);
    let mut pan = auto_pan.unwrap_or(channel.pan);
    let response = pan_slider(ui, &mut pan, STRIP_WIDTH - 50.0);
    if response.changed() {
        actions.push(Action::Channel(target, ChannelParam::Pan(pan)));
    }
    learn_menu(&response, controller, LearnTarget::Pan(target), actions);
    ui.horizontal(|ui| {
        let response = ui
            .add(Button::new("M").selected(channel.mute))
            .hint("Mute. Right-click for MIDI learn.");
        if response.clicked() {
            actions.push(Action::Channel(target, ChannelParam::Mute(!channel.mute)));
        }
        learn_menu(&response, controller, LearnTarget::Mute(target), actions);
        if has_solo {
            let text = if channel.solo_safe { "S safe" } else { "S" };
            let response =
                ui.add(Button::new(text).selected(channel.solo))
                    .hint(if channel.solo_safe {
                        "Solo. Solo safe: plays while other return tracks are soloed. \
                     Ctrl+click: solo this channel only. Right-click: solo safe, MIDI learn."
                    } else {
                        "Solo. Ctrl+click: solo this channel only. Right-click for MIDI learn."
                    });
            if response.clicked() {
                actions.push(if ui.input(|i| i.modifiers.command) {
                    Action::SoloExclusive(target)
                } else {
                    Action::Channel(target, ChannelParam::Solo(!channel.solo))
                });
            }
            response.context_menu(|ui| {
                if let ChannelTarget::Return(id) = target {
                    solo_safe_item(ui, id, channel.solo_safe, actions);
                    ui.separator();
                }
                super::session::learn_items(
                    ui,
                    controller,
                    LearnTarget::Solo(target),
                    "MIDI learn",
                    actions,
                );
            });
        }
    });
    ui.horizontal(|ui| {
        let mut volume = auto_volume.unwrap_or(channel.volume);
        let response = volume_fader(ui, &mut volume, fader_height);
        if auto_volume.is_some() {
            ui.painter().rect_stroke(
                response.rect,
                2.0,
                eframe::egui::Stroke::new(1.0, Color32::from_rgb(230, 80, 80)),
                eframe::egui::StrokeKind::Outside,
            );
        }
        if response.changed() {
            actions.push(Action::Channel(target, ChannelParam::Volume(volume)));
        }
        learn_menu(&response, controller, LearnTarget::Volume(target), actions);
        let sides = meters.get(&target).copied().unwrap_or_default();
        stereo_meter(ui, &sides, fader_height);
    });
    ui.label(db_text(auto_volume.unwrap_or(channel.volume)));
}

/// Show the item that turns "solo safe" of a return track on or off.
pub fn solo_safe_item(ui: &mut Ui, id: ReturnId, safe: bool, actions: &mut Vec<Action>) {
    let mut checked = safe;
    if ui
        .checkbox(&mut checked, "Solo safe")
        .hint("The return track plays while other return tracks are soloed")
        .clicked()
    {
        actions.push(Action::SoloSafe(id, checked));
        ui.close();
    }
}

/// Add a context menu with MIDI learn and key mapping to a control.
fn learn_menu(
    response: &Response,
    controller: &Controller,
    target: LearnTarget,
    actions: &mut Vec<Action>,
) {
    response.context_menu(|ui| {
        super::session::learn_items(ui, controller, target, "MIDI learn", actions);
    });
}

/// Show the effects of a track as short lines with an on or off mark. A click
/// selects the device in the device panel.
fn device_list(ui: &mut Ui, track: &TrackModel, actions: &mut Vec<Action>) {
    if track.devices.is_empty() {
        ui.weak("No effects");
        return;
    }
    for device in &track.devices {
        let mark = if device.bypass { "○" } else { "●" };
        let mut text = RichText::new(format!("{mark} {}", device.name())).small();
        if device.bypass {
            text = text.weak();
        }
        if ui
            .add(
                eframe::egui::Label::new(text)
                    .truncate()
                    .sense(Sense::click()),
            )
            .hint("Click to show the device in the device panel")
            .clicked()
        {
            actions.push(Action::SelectDevice(
                ChannelTarget::Track(track.id),
                device.id,
            ));
        }
    }
}

/// The drag payload of a track: the user drags a track to a new position.
#[derive(Debug, Clone, Copy)]
pub struct TrackDrag(pub TrackId);

/// Show a handle that drags a track to a new position.
///
/// The handle also gives the track menu on a right-click, like the rest of
/// the header: without it the handle took the right-click and showed nothing.
pub fn drag_handle(
    ui: &mut Ui,
    controller: &Controller,
    track: &sounder_model::TrackModel,
    actions: &mut Vec<Action>,
) {
    ui.dnd_drag_source(
        Id::unique(("track drag", track.id.0)),
        TrackDrag(track.id),
        |ui| {
            ui.weak("⠿");
        },
    )
    .response
    .hint("Drag the track to a new position. Right-click for the track menu.")
    .context_menu(|ui| menus::track_menu(ui, controller, track, actions));
}

/// Accept a dropped track on the strip or header of the track at `index`:
/// the track goes before it (left or top half) or after it.
pub fn accept_track_drop(ui: &Ui, response: &Response, index: usize, actions: &mut Vec<Action>) {
    let Some(payload) = response.dnd_hover_payload::<TrackDrag>() else {
        return;
    };
    let pointer = ui.ctx().pointer_hover_pos().unwrap_or_default();
    let rect = response.rect;
    let after = if rect.width() > rect.height() {
        pointer.y > rect.center().y
    } else {
        pointer.x > rect.center().x
    };
    let x = if after { rect.right() } else { rect.left() };
    if rect.width() > rect.height() {
        let y = if after { rect.bottom() } else { rect.top() };
        ui.painter()
            .hline(rect.x_range(), y, ui.visuals().selection.stroke);
    } else {
        ui.painter()
            .vline(x, rect.y_range(), ui.visuals().selection.stroke);
    }
    if super::dnd::take::<TrackDrag>(response).is_some() {
        let index = if after { index + 1 } else { index };
        actions.push(Action::Routing(RoutingAction::MoveTrack(payload.0, index)));
    }
}

/// Show the output of a track, its track delay and its crossfader side.
fn routing_row(
    ui: &mut Ui,
    project: &sounder_model::Project,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    let output = track
        .routing
        .output
        .and_then(|id| project.track(id))
        .map_or_else(|| "Master".to_owned(), |t| t.name.clone());
    ui.weak(format!("→ {output}"))
        .hint("The output of the track. Right-click the strip → Routing → Output");
    if let Some(input) = track.routing.audio_input
        && let Some(source) = project.track(input.track)
    {
        ui.weak(format!("← {} ({})", source.name, input.tap.label()))
            .hint("The audio input from another track. It plays with monitor In or when armed");
    }
    ui.horizontal(|ui| {
        let mut delay = track.routing.delay_ms;
        let limit = sounder_model::MAX_TRACK_DELAY_MS;
        let response = ui
            .add(
                DragValue::new(&mut delay)
                    .range(-limit..=limit)
                    .speed(0.1)
                    .suffix(" ms"),
            )
            .hint("Track delay: a positive value plays later, a negative value earlier");
        if response.drag_stopped() || (response.changed() && !response.dragged()) {
            actions.push(Action::Routing(RoutingAction::Delay(track.id, delay)));
        }
        for side in [sounder_model::Crossfade::A, sounder_model::Crossfade::B] {
            let on = track.routing.crossfade == side;
            if ui
                .add(Button::new(side.label()).selected(on))
                .hint("Put the track on this side of the crossfader")
                .clicked()
            {
                let new = if on {
                    sounder_model::Crossfade::None
                } else {
                    side
                };
                actions.push(Action::Routing(RoutingAction::Crossfade(track.id, new)));
            }
        }
    });
}

/// A track load from which the CPU text of a strip has the warning color.
const HEAVY_TRACK: f32 = 0.10;

/// Show the CPU load of a track, in the warning color above [`HEAVY_TRACK`],
/// or "Frozen" for a frozen track.
fn cpu_line(ui: &mut Ui, load: f32, frozen: bool) {
    if frozen {
        ui.weak("Frozen · CPU low")
            .hint("The track plays its audio. Unfreeze it in the track menu to edit it");
        return;
    }
    let text = format!("CPU {}", percent(load));
    let label = if load >= HEAVY_TRACK {
        ui.colored_label(ui.visuals().warn_fg_color, text)
    } else {
        ui.weak(text)
    };
    label.hint(
        "The processing time of the track as a part of the audio time. \
         A heavy track: Freeze it in the track menu (right-click)",
    );
}
