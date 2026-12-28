//! The title row of the detail area: the channel menu, the texts of the bars and the banner of
//! the map mode.

use eframe::egui::{ComboBox, Id, Rect, RichText, Sense, Ui, vec2};
use sounder_engine::{ChannelTarget, DeviceId, TrackId};

use super::channels::{channel_color, channel_name, channel_summary, channels, instrument_text};
use super::{DevicePanelUi, resolve_channel};
use crate::controller::Controller;
use crate::gui::actions::{Action, DeviceAction, ModulationAction, SelectAction};
use crate::gui::info::Hint;
use crate::gui::menus;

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
        actions.push(SelectAction::Channel(selected).into());
    }
    let summary = ui.label(channel_summary(controller, target)).rect;
    let add = ui.menu_button("+ Add effect", |ui| {
        menus::effect_items(
            ui,
            controller,
            menus::is_midi_track(controller, target),
            |choice| Action::Device(DeviceAction::Insert(target, None, choice)),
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
    let color = crate::gui::mod_colors::chain(ui.visuals(), controller, modulator);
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
        actions.push(ModulationAction::MapMode(None).into());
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

/// Show the color bar of a channel at the start of a title row.
pub fn color_bar(ui: &mut Ui, color: eframe::egui::Color32, height: f32) {
    let (bar, _) = ui.allocate_exact_size(vec2(6.0, height), Sense::hover());
    ui.painter().rect_filled(bar, 1.0, color);
}
