//! The track control kit: the arm (●), mute (M) and solo (S) buttons and the
//! small volume and pan sliders. The Session, Arrangement and Mixer views use
//! it, so the buttons have one hint text, one color set and one set of click
//! rules in all views:
//!
//! - A click on M or S turns the mute or the solo on or off.
//! - Ctrl+click on S solos this channel only.
//! - Ctrl+click on ● arms one more MIDI track.
//! - A right-click on M, S, the volume or the pan opens the MIDI learn menu.

use eframe::egui::{Button, Color32, Response, RichText, Ui, Vec2};
use sounder_engine::{ChannelParam, ChannelTarget};
use sounder_model::{AutomationOwner, AutomationTarget, ChannelModel, TrackModel};
use sounder_ui::widgets::{level_slider, pan_slider};

use super::actions::{Action, MixerAction};
use crate::controller::{Controller, LearnTarget};
use crate::gui::info::Hint;

/// The fill of an armed track.
const ARM_COLOR: Color32 = Color32::from_rgb(230, 60, 60);

/// The fill of a muted channel.
pub const MUTE_COLOR: Color32 = Color32::from_rgb(230, 170, 40);

/// The fill of a soloed channel.
pub const SOLO_COLOR: Color32 = Color32::from_rgb(70, 140, 230);

/// The hint of the mute button.
pub const MUTE_HINT: &str = "Mute: the channel is silent. Right-click for MIDI learn.";

/// The hint of the solo button.
const SOLO_HINT: &str = "Solo: only the soloed channels play. \
     Ctrl+click: solo this channel only. Right-click for MIDI learn.";

/// The hint of the solo button of a return track with "solo safe" on.
const SOLO_SAFE_HINT: &str = "Solo. Solo safe: plays while other return tracks are soloed. \
     Ctrl+click: solo this channel only. Right-click: solo safe, MIDI learn.";

/// The hint of the arm button of a MIDI track.
const ARM_MIDI_HINT: &str = "Arm: the track records its MIDI input, and the keys play it. The selection does not \
     arm a track. Ctrl+click arms more than one track.";

/// The hint of the arm button of an audio track.
const ARM_AUDIO_HINT: &str = "Arm: the arrangement recording records the audio input here";

/// Give a button of the kit: `color` fills it while it is on. `size` is the
/// smallest size in points.
pub fn button(text: &'static str, on: bool, color: Color32, size: Vec2) -> Button<'static> {
    let button = if on {
        Button::new(RichText::new(text).color(Color32::BLACK)).fill(color)
    } else {
        Button::new(text)
    };
    button.selected(on).min_size(size)
}

/// Show the arm button of a track (●).
pub fn arm(ui: &mut Ui, track: &TrackModel, size: Vec2, actions: &mut Vec<Action>) -> Response {
    let hint = if track.is_midi() {
        ARM_MIDI_HINT
    } else {
        ARM_AUDIO_HINT
    };
    let response = ui.add(button("●", track.armed, ARM_COLOR, size)).hint(hint);
    if response.clicked() {
        actions.push(super::routing::arm_action(ui, track));
    }
    response
}

/// Show the mute button (M) of a channel, with the MIDI learn menu.
pub fn mute(
    ui: &mut Ui,
    controller: &Controller,
    target: ChannelTarget,
    channel: &ChannelModel,
    size: Vec2,
    actions: &mut Vec<Action>,
) -> Response {
    let response = ui
        .add(button("M", channel.mute, MUTE_COLOR, size))
        .hint(MUTE_HINT);
    if response.clicked() {
        actions.push(MixerAction::Channel(target, ChannelParam::Mute(!channel.mute)).into());
    }
    learn_menu(&response, controller, LearnTarget::Mute(target), actions);
    response
}

/// Show the solo button (S) of a channel. Ctrl+click solos this channel
/// only. The right-click menu has MIDI learn, and "solo safe" for a return track.
pub fn solo(
    ui: &mut Ui,
    controller: &Controller,
    target: ChannelTarget,
    channel: &ChannelModel,
    size: Vec2,
    actions: &mut Vec<Action>,
) -> Response {
    let text = if channel.solo_safe { "S safe" } else { "S" };
    let hint = if channel.solo_safe {
        SOLO_SAFE_HINT
    } else {
        SOLO_HINT
    };
    let response = ui
        .add(button(text, channel.solo, SOLO_COLOR, size))
        .hint(hint);
    if response.clicked() {
        actions.push(if ui.input(|i| i.modifiers.command) {
            Action::Mixer(MixerAction::SoloExclusive(target))
        } else {
            Action::Mixer(MixerAction::Channel(
                target,
                ChannelParam::Solo(!channel.solo),
            ))
        });
    }
    super::learn::mark(&response, controller, &[LearnTarget::Solo(target)]);
    response.context_menu(|ui| {
        if let ChannelTarget::Return(id) = target {
            super::mixer::solo_safe_item(ui, id, channel.solo_safe, actions);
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
    response
}

/// Show the arm (with `with_arm`), mute and solo buttons of a track in the
/// current layout.
pub fn buttons(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    with_arm: bool,
    size: Vec2,
    actions: &mut Vec<Action>,
) {
    let target = ChannelTarget::Track(track.id);
    if with_arm {
        arm(ui, track, size, actions);
    }
    mute(ui, controller, target, &track.channel, size, actions);
    solo(ui, controller, target, &track.channel, size, actions);
}

/// Show a small volume slider and a pan slider of a channel, one under the
/// other, `width` points wide with their value texts. They show the
/// automation value while a lane plays.
pub fn mix_sliders(
    ui: &mut Ui,
    controller: &Controller,
    target: ChannelTarget,
    channel: &ChannelModel,
    width: f32,
    actions: &mut Vec<Action>,
) {
    // The value box of the level slider is the wider one: the pan slider
    // takes the same width, so both sliders start and end in one column.
    let value = sounder_ui::cell::box_width(ui, sounder_ui::widgets::LEVEL_CHARS);
    let slider = (width - value - ui.spacing().item_spacing.x).max(20.0);
    let owner = AutomationOwner::of_channel(target);
    let mut volume = controller
        .automated_value(owner, AutomationTarget::Volume)
        .unwrap_or(channel.volume);
    let response = level_slider(ui, &mut volume, slider)
        .hint("Volume in dB. Double-click: 0 dB. Right-click for MIDI learn");
    if response.changed() {
        actions.push(MixerAction::Channel(target, ChannelParam::Volume(volume)).into());
    }
    super::knob_link::mark(ui, response.rect, LearnTarget::Volume(target));
    learn_menu(&response, controller, LearnTarget::Volume(target), actions);
    let mut pan = controller
        .automated_value(owner, AutomationTarget::Pan)
        .unwrap_or(channel.pan);
    let response = pan_slider(ui, &mut pan, slider)
        .hint("Pan. Double-click: center. Right-click for MIDI learn");
    if response.changed() {
        actions.push(MixerAction::Channel(target, ChannelParam::Pan(pan)).into());
    }
    super::knob_link::mark(ui, response.rect, LearnTarget::Pan(target));
    learn_menu(&response, controller, LearnTarget::Pan(target), actions);
}

/// Add a context menu with automation, MIDI learn and key mapping to a control, and its mark.
pub fn learn_menu(
    response: &Response,
    controller: &Controller,
    target: LearnTarget,
    actions: &mut Vec<Action>,
) {
    super::learn::mark(response, controller, &[target]);
    learn_menu_without_mark(response, controller, target, actions);
}

/// Add the menu of [`learn_menu`] to a control that shows the mark in its label.
pub fn learn_menu_without_mark(
    response: &Response,
    controller: &Controller,
    target: LearnTarget,
    actions: &mut Vec<Action>,
) {
    response.context_menu(|ui| {
        super::automation_chooser::menu_item(ui, controller, Some(target), actions);
        super::session::learn_items(ui, controller, target, "MIDI learn", actions);
    });
}
