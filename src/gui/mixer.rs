//! The mixer: one channel strip for each track, each return track and the master track.

use std::collections::HashMap;

use eframe::egui::{Button, DragValue, Frame, Label, RichText, ScrollArea, Ui};
use sounder_core::time::TimeSignature;
use sounder_engine::{ChannelParam, ChannelTarget, ClipSource};
use sounder_model::{ChannelModel, ClipModel, Project, ReturnModel, TrackModel};
use sounder_ui::format::{db_text, duration_text, reduction_text};
use sounder_ui::widgets::{
    MeterSide, level_slider, pan_slider, reduction_meter, stereo_meter, volume_fader,
};

use super::actions::{Action, clip_loop_bars, clip_start_bar};

/// The width of a channel strip in points.
const STRIP_WIDTH: f32 = 150.0;

/// The height of the volume fader and the meters in points.
const FADER_HEIGHT: f32 = 170.0;

/// The width of a send slider in points.
const SEND_WIDTH: f32 = 45.0;

/// The highest bar for a clip start.
const MAX_BAR: u64 = 9_999;

/// The longest clip loop in bars.
const MAX_CLIP_LOOP_BARS: u64 = 256;

/// The meter display state of each channel.
pub type MeterDisplay = HashMap<ChannelTarget, [MeterSide; 2]>;

/// Show the mixer. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    project: &Project,
    signature: TimeSignature,
    meters: &MeterDisplay,
    limiter_gain: f32,
    actions: &mut Vec<Action>,
) {
    ScrollArea::horizontal()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for track in project.tracks() {
                    ui.push_id(("track", track.id.0), |ui| {
                        track_strip(ui, track, project.returns(), signature, meters, actions);
                    });
                }
                if project.tracks().is_empty() {
                    empty_hint(ui);
                }
                for ret in project.returns() {
                    ui.push_id(("return", ret.id.0), |ui| {
                        return_strip(ui, ret, meters, actions);
                    });
                }
                master_strip(ui, project.master(), meters, limiter_gain, actions);
            });
        });
}

fn empty_hint(ui: &mut Ui) {
    Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(STRIP_WIDTH * 1.5);
        ui.set_min_height(FADER_HEIGHT);
        ui.vertical_centered(|ui| {
            ui.add_space(FADER_HEIGHT / 3.0);
            ui.label("No tracks.");
            ui.label("Drop audio files on the window,");
            ui.label("or click \"Load files…\".");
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
fn title(ui: &mut Ui, name: &str, hover: &str, removable: bool) -> bool {
    let mut remove = false;
    ui.horizontal(|ui| {
        if removable {
            remove = ui.small_button("✕").on_hover_text("Remove").clicked();
        }
        ui.add(Label::new(RichText::new(name).strong()).truncate())
            .on_hover_text(hover);
    });
    remove
}

fn track_strip(
    ui: &mut Ui,
    track: &TrackModel,
    returns: &[ReturnModel],
    signature: TimeSignature,
    meters: &MeterDisplay,
    actions: &mut Vec<Action>,
) {
    let target = ChannelTarget::Track(track.id);
    strip(ui, |ui| {
        let hover = track
            .file
            .as_ref()
            .map_or_else(|| track.name.clone(), |f| f.display().to_string());
        if title(ui, &format!("{} {}", track.id, track.name), &hover, true) {
            actions.push(Action::RemoveTrack(track.id));
        }
        match &track.clip {
            Some(clip) => clip_controls(ui, track, clip, signature, actions),
            None => {
                ui.weak("Loading...");
            }
        }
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

fn clip_controls(
    ui: &mut Ui,
    track: &TrackModel,
    clip: &ClipModel,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let params = &clip.params;
    ui.horizontal(|ui| {
        ui.label("Bar");
        let mut bar = clip_start_bar(params, signature);
        if ui
            .add(DragValue::new(&mut bar).range(1..=MAX_BAR).speed(0.1))
            .on_hover_text("Clip start bar")
            .changed()
        {
            actions.push(Action::MoveClip(track.id, bar));
        }
    });
    ui.horizontal(|ui| {
        let mut looped = params.looped;
        let mut bars = clip_loop_bars(params, signature);
        let mut changed = ui
            .checkbox(&mut looped, "Loop")
            .on_hover_text("Repeat the clip content")
            .changed();
        changed |= ui
            .add_enabled(
                looped,
                DragValue::new(&mut bars)
                    .range(1..=MAX_CLIP_LOOP_BARS)
                    .speed(0.1)
                    .suffix(" bars"),
            )
            .changed();
        if changed {
            actions.push(Action::ClipLoop(track.id, looped.then_some(bars)));
        }
    });
    let seconds = params.content_frames() as f64 / f64::from(clip.sample_rate);
    let storage = match &clip.source {
        ClipSource::Memory(_) => "memory".to_owned(),
        ClipSource::Stream(cache) if cache.misses() > 0 => {
            format!("disk, {} missed", cache.misses())
        }
        ClipSource::Stream(_) => "disk".to_owned(),
    };
    ui.weak(format!("{}, {storage}", duration_text(seconds)));
}

fn return_strip(ui: &mut Ui, ret: &ReturnModel, meters: &MeterDisplay, actions: &mut Vec<Action>) {
    let target = ChannelTarget::Return(ret.id);
    strip(ui, |ui| {
        if title(
            ui,
            &format!("{} {}", ret.id, ret.name),
            "Return track",
            true,
        ) {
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
        title(ui, "Master", "Master track", false);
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
    if pan_slider(ui, &mut pan, STRIP_WIDTH - 50.0).changed() {
        actions.push(Action::Channel(target, ChannelParam::Pan(pan)));
    }
    ui.horizontal(|ui| {
        if ui
            .add(Button::new("M").selected(channel.mute))
            .on_hover_text("Mute")
            .clicked()
        {
            actions.push(Action::Channel(target, ChannelParam::Mute(!channel.mute)));
        }
        if has_solo
            && ui
                .add(Button::new("S").selected(channel.solo))
                .on_hover_text("Solo")
                .clicked()
        {
            actions.push(Action::Channel(target, ChannelParam::Solo(!channel.solo)));
        }
    });
    ui.horizontal(|ui| {
        let mut volume = channel.volume;
        if volume_fader(ui, &mut volume, FADER_HEIGHT).changed() {
            actions.push(Action::Channel(target, ChannelParam::Volume(volume)));
        }
        let sides = meters.get(&target).copied().unwrap_or_default();
        stereo_meter(ui, &sides, FADER_HEIGHT);
    });
    ui.label(db_text(channel.volume));
}
