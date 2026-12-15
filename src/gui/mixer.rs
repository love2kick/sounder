//! The mixer: one channel strip for each track, each return track and the master track.
//!
//! A click on a track strip selects the track. A right-click on it opens the
//! track menu. A right-click on the empty area adds a track.

use std::collections::HashMap;

use eframe::egui::{
    Button, Color32, Frame, Label, Response, RichText, ScrollArea, Sense, Ui, vec2,
};
use sounder_core::time::TimeSignature;
use sounder_engine::{ChannelParam, ChannelTarget, ClipSource, TrackId};
use sounder_model::{ChannelModel, ReturnModel, TimelineContent, TrackModel};
use sounder_ui::format::{db_text, reduction_text};
use sounder_ui::widgets::{
    MeterSide, level_slider, pan_slider, reduction_meter, stereo_meter, volume_fader,
};

use super::actions::Action;
use super::menus;
use super::routing::{self, PortNames};
use crate::controller::{Controller, CpuLoad, LearnTarget, Place, percent};

/// The width of a channel strip in points.
const STRIP_WIDTH: f32 = 150.0;

/// The height of the volume fader and the meters in points.
const FADER_HEIGHT: f32 = 170.0;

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
    let ports = PortNames::of(controller);
    ScrollArea::horizontal()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // The background takes the right-clicks on the empty area. The strips are on top of it.
            let background = menus::clickable(ui, "mixer background", |ui| {
                ui.set_min_size(ui.available_size());
                ui.horizontal_top(|ui| {
                    for (index, track) in project.tracks().iter().enumerate() {
                        let strip = menus::clickable(ui, ("track strip", track.id.0), |ui| {
                            let view = TrackView {
                                track,
                                color: menus::track_color(track, index),
                                selected: selected == Some(track.id),
                                activity: controller.midi_activity(track.id),
                            };
                            let context = StripContext {
                                returns: project.returns(),
                                signature,
                                meters,
                                load,
                                ports: &ports,
                            };
                            track_strip(ui, &view, &context, actions);
                        });
                        if strip.clicked() {
                            actions.push(Action::SelectTrack(track.id));
                        }
                        super::devices::accept_device_drop(
                            ui,
                            &strip,
                            ChannelTarget::Track(track.id),
                            actions,
                        );
                        strip.context_menu(|ui| menus::track_menu(ui, controller, track, actions));
                    }
                    if project.tracks().is_empty() {
                        empty_hint(ui);
                    }
                    for ret in project.returns() {
                        let response = ui
                            .push_id(("return", ret.id.0), |ui| {
                                return_strip(ui, ret, meters, actions);
                            })
                            .response;
                        super::devices::accept_device_drop(
                            ui,
                            &response,
                            ChannelTarget::Return(ret.id),
                            actions,
                        );
                    }
                    let response = ui
                        .scope(|ui| {
                            master_strip(ui, project.master(), meters, limiter_gain, actions);
                        })
                        .response;
                    super::devices::accept_device_drop(
                        ui,
                        &response,
                        ChannelTarget::Master,
                        actions,
                    );
                });
            });
            super::browser::accept_drop(ui, &background, Place::NewTrack, actions);
            background.context_menu(|ui| menus::add_menu(ui, controller, actions));
        });
}

/// The data that all track strips use.
struct StripContext<'a> {
    returns: &'a [ReturnModel],
    signature: TimeSignature,
    meters: &'a MeterDisplay,
    load: &'a CpuLoad,
    ports: &'a PortNames,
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

/// Show the name of a channel and a remove button. Give `true` if the user clicked remove.
fn title(ui: &mut Ui, name: RichText, hover: &str, removable: bool) -> bool {
    let mut remove = false;
    ui.horizontal(|ui| {
        if removable {
            remove = ui.small_button("✕").on_hover_text("Remove").clicked();
        }
        // A selectable label takes the clicks: the strip background must get them.
        ui.add(Label::new(name).truncate().selectable(false))
            .on_hover_text(hover);
    });
    remove
}

fn track_strip(
    ui: &mut Ui,
    view: &TrackView<'_>,
    context: &StripContext<'_>,
    actions: &mut Vec<Action>,
) {
    let StripContext {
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
        let hover = track
            .file()
            .map_or_else(|| track.name.clone(), |f| f.display().to_string());
        let mut name = RichText::new(format!("{} {}", track.id, track.name)).strong();
        if view.selected {
            name = name.background_color(ui.visuals().selection.bg_fill);
        }
        if title(ui, name, &hover, true) {
            actions.push(Action::RemoveTrack(track.id));
        }
        match (&track.instrument, track.is_midi()) {
            (Some(instrument), _) => {
                midi_controls(ui, view, instrument.name(), ports, actions);
            }
            (None, true) => midi_controls(ui, view, "No instrument", ports, actions),
            (None, false) => audio_controls(ui, track, actions),
        }
        device_list(ui, track, actions);
        ui.weak(clips_text(track, signature));
        ui.weak(format!("CPU {}", percent(load.track(track.id))))
            .on_hover_text("The processing time of the track as a part of the audio time");
        ui.separator();
        for ret in returns {
            let send = track.sends.iter().find(|s| s.target == ret.id);
            let mut level = send.map_or(0.0, |s| s.level);
            let mut pre_fader = send.is_some_and(|s| s.pre_fader);
            ui.horizontal(|ui| {
                ui.label(ret.id.to_string())
                    .on_hover_text(format!("Send to {}", ret.name));
                let mut changed = level_slider(ui, &mut level, SEND_WIDTH).changed();
                changed |= ui
                    .checkbox(&mut pre_fader, "pre")
                    .on_hover_text("Pre-fader send")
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
        channel_controls(ui, target, &track.channel, true, meters, actions);
    });
}

/// Show the arm switch of an audio track.
fn audio_controls(ui: &mut Ui, track: &TrackModel, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Audio").italics());
        if ui
            .add(Button::new("● Arm").selected(track.armed))
            .on_hover_text("The arrangement recording puts the audio input on this track")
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

/// Show the instrument name, the arm, the monitor and the MIDI routes of a MIDI track.
fn midi_controls(
    ui: &mut Ui,
    view: &TrackView<'_>,
    name: &str,
    ports: &PortNames,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        sounder_ui::widgets::activity_dot(ui, view.activity)
            .on_hover_text("MIDI activity: lights up when a note starts");
        ui.label(RichText::new(name).italics());
    });
    routing::show(ui, view.track, ports, STRIP_WIDTH, actions);
}

fn return_strip(ui: &mut Ui, ret: &ReturnModel, meters: &MeterDisplay, actions: &mut Vec<Action>) {
    let target = ChannelTarget::Return(ret.id);
    strip(ui, |ui| {
        let name = RichText::new(format!("{} {}", ret.id, ret.name)).strong();
        if title(ui, name, "Return track", true) {
            actions.push(Action::RemoveReturn(ret.id));
        }
        channel_controls(ui, target, &ret.channel, true, meters, actions);
    });
}

fn master_strip(
    ui: &mut Ui,
    master: &ChannelModel,
    meters: &MeterDisplay,
    limiter_gain: f32,
    actions: &mut Vec<Action>,
) {
    strip(ui, |ui| {
        title(ui, RichText::new("Master").strong(), "Master track", false);
        channel_controls(ui, ChannelTarget::Master, master, false, meters, actions);
        ui.horizontal(|ui| {
            reduction_meter(ui, limiter_gain, 40.0);
            ui.label(format!("Limiter {}", reduction_text(limiter_gain)));
        });
    });
}

/// Show pan, mute, solo, the volume fader and the meter of a channel.
fn channel_controls(
    ui: &mut Ui,
    target: ChannelTarget,
    channel: &ChannelModel,
    has_solo: bool,
    meters: &MeterDisplay,
    actions: &mut Vec<Action>,
) {
    let mut pan = channel.pan;
    let response = pan_slider(ui, &mut pan, STRIP_WIDTH - 50.0);
    if response.changed() {
        actions.push(Action::Channel(target, ChannelParam::Pan(pan)));
    }
    learn_menu(&response, LearnTarget::Pan(target), actions);
    ui.horizontal(|ui| {
        let response = ui
            .add(Button::new("M").selected(channel.mute))
            .on_hover_text("Mute. Right-click for MIDI learn.");
        if response.clicked() {
            actions.push(Action::Channel(target, ChannelParam::Mute(!channel.mute)));
        }
        learn_menu(&response, LearnTarget::Mute(target), actions);
        if has_solo {
            let response = ui
                .add(Button::new("S").selected(channel.solo))
                .on_hover_text("Solo. Right-click for MIDI learn.");
            if response.clicked() {
                actions.push(Action::Channel(target, ChannelParam::Solo(!channel.solo)));
            }
            learn_menu(&response, LearnTarget::Solo(target), actions);
        }
    });
    ui.horizontal(|ui| {
        let mut volume = channel.volume;
        let response = volume_fader(ui, &mut volume, FADER_HEIGHT);
        if response.changed() {
            actions.push(Action::Channel(target, ChannelParam::Volume(volume)));
        }
        learn_menu(&response, LearnTarget::Volume(target), actions);
        let sides = meters.get(&target).copied().unwrap_or_default();
        stereo_meter(ui, &sides, FADER_HEIGHT);
    });
    ui.label(db_text(channel.volume));
}

/// Add a context menu with MIDI learn to a control.
fn learn_menu(response: &Response, target: LearnTarget, actions: &mut Vec<Action>) {
    response.context_menu(|ui| {
        if ui.button("MIDI learn").clicked() {
            actions.push(Action::Learn(target));
            ui.close();
        }
        if ui.button("Remove MIDI connection").clicked() {
            actions.push(Action::ForgetLearn(target));
            ui.close();
        }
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
            .on_hover_text("Click to show the device in the device panel")
            .clicked()
        {
            actions.push(Action::SelectDevice(
                ChannelTarget::Track(track.id),
                device.id,
            ));
        }
    }
}
