//! The large view: the panel of a device in a window of its own.
//!
//! A device panel with a picture opens it with the button "Large" ([`button`]).
//! The window shows the same panel with a larger picture. The list of the open
//! windows is in the egui memory: it is not a part of the project.
//!
//! The keys of such a panel work while the pointer is on it ([`takes_keys`]).

use eframe::egui::{self, Context, Id, Ui, Window};
use sounder_engine::{DeviceId, DeviceKind};

use super::actions::Action;
use super::info::Hint;
use super::{
    analyzer_panel, compressor_panel, convolution_panel, delay_panel, distortion_panel, eq_panel,
    filter_delay_panel, filter_panel, grain_panel, level_panel, lfo_panel, loudness_panel,
    midi_panel, modulator_panel, multiband_panel, redux_panel, repeat_panel, reverb_panel,
    saturator_panel, shaper_panel, tuner_panel, utility_panel, vocoder_panel,
};
use crate::controller::Controller;

/// The least width of the window of a modulator in points: the LFO has more controls there.
const LARGE_MODULATOR: f32 = modulator_panel::WIDTH + 280.0;

/// Give the size of a new window and its smallest size in points.
fn sizes(kind: DeviceKind) -> ([f32; 2], [f32; 2]) {
    match kind {
        DeviceKind::Distortion => ([900.0, 520.0], [distortion_panel::WIDTH + 10.0, 360.0]),
        DeviceKind::Convolution => (
            [convolution_panel::ONE_ROW_WIDTH + 20.0, 520.0],
            [convolution_panel::WIDTH + 10.0, 360.0],
        ),
        DeviceKind::Compressor | DeviceKind::Glue => {
            ([900.0, 480.0], [compressor_panel::WIDTH + 10.0, 360.0])
        }
        DeviceKind::Gate | DeviceKind::Limiter | DeviceKind::Clipper => {
            ([900.0, 420.0], [level_panel::WIDTH + 10.0, 320.0])
        }
        DeviceKind::Saturator => ([900.0, 480.0], [saturator_panel::WIDTH + 10.0, 320.0]),
        DeviceKind::Redux => ([900.0, 480.0], [redux_panel::WIDTH + 10.0, 320.0]),
        DeviceKind::Filter => ([900.0, 420.0], [filter_panel::WIDTH + 10.0, 300.0]),
        DeviceKind::AutoFilter => ([1000.0, 440.0], [filter_panel::AUTO_WIDTH + 10.0, 300.0]),
        DeviceKind::Chorus | DeviceKind::Phaser | DeviceKind::AutoPan => {
            ([1000.0, 440.0], [lfo_panel::WIDTH + 10.0, 300.0])
        }
        kind if modulator_panel::has_panel(kind) => ([900.0, 480.0], [LARGE_MODULATOR, 340.0]),
        kind if midi_panel::has_panel(kind) => {
            ([1000.0, 440.0], [midi_panel::width(kind) + 10.0, 300.0])
        }
        DeviceKind::Multiband => ([900.0, 480.0], [multiband_panel::WIDTH + 10.0, 360.0]),
        DeviceKind::GrainDelay => ([1000.0, 460.0], [grain_panel::WIDTH + 10.0, 320.0]),
        DeviceKind::FilterDelay => ([1000.0, 460.0], [filter_delay_panel::WIDTH + 10.0, 320.0]),
        DeviceKind::BeatRepeat => ([1000.0, 440.0], [repeat_panel::WIDTH + 10.0, 300.0]),
        DeviceKind::TimeShaper => ([1000.0, 440.0], [shaper_panel::WIDTH + 10.0, 300.0]),
        DeviceKind::Vocoder => ([1000.0, 460.0], [vocoder_panel::WIDTH + 10.0, 320.0]),
        DeviceKind::Utility => ([900.0, 460.0], [utility_panel::WIDTH + 10.0, 300.0]),
        DeviceKind::Spectrum => ([1100.0, 640.0], [analyzer_panel::WIDTH + 10.0, 320.0]),
        DeviceKind::Tuner => ([800.0, 560.0], [tuner_panel::WIDTH + 10.0, 300.0]),
        DeviceKind::Loudness => ([1000.0, 460.0], [loudness_panel::WIDTH + 10.0, 320.0]),
        DeviceKind::Delay => ([900.0, 520.0], [delay_panel::WIDTH + 10.0, 360.0]),
        DeviceKind::Reverb => ([900.0, 520.0], [reverb_panel::WIDTH + 10.0, 360.0]),
        _ => ([900.0, 420.0], [eq_panel::WIDTH + 10.0, 300.0]),
    }
}

/// The ID of the pass in which the pointer was on a panel with keys.
fn hover_id() -> Id {
    Id::unique("device panel keys")
}

/// Tell if the keys belong to the panel in `rect`: the pointer is on it and
/// the user does not type a text.
pub fn takes_keys(ui: &Ui, rect: egui::Rect) -> bool {
    if !ui.rect_contains_pointer(rect) {
        return false;
    }
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| d.insert_temp(hover_id(), pass));
    !ui.ctx().egui_wants_keyboard_input()
}

/// Tell if the pointer was on a panel with keys in the last frame: then Delete
/// and the arrow keys belong to its selection, not to the device or the view.
pub fn has_keys(ctx: &Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(hover_id()))
        .is_some_and(|last| last + 1 >= pass)
}

/// The ID of the list of the open windows in the egui memory.
fn list_id() -> Id {
    Id::unique("large device views")
}

/// Give the devices with a large view. The last one opened last.
fn open(ctx: &Context) -> Vec<DeviceId> {
    ctx.data(|d| d.get_temp(list_id())).unwrap_or_default()
}

/// Open the large view of a device.
pub fn open_device(ctx: &Context, id: DeviceId) {
    let mut list = open(ctx);
    list.retain(|other| *other != id);
    list.push(id);
    ctx.data_mut(|d| d.insert_temp(list_id(), list));
}

/// Show the button that opens or closes the large view of a device.
pub fn button(ui: &mut Ui, id: DeviceId) {
    let is_open = open(ui.ctx()).contains(&id);
    if ui
        .add(egui::Button::new("Large").selected(is_open))
        .hint("Open the device in a large window, or close the window")
        .clicked()
    {
        if is_open {
            let mut list = open(ui.ctx());
            list.retain(|other| *other != id);
            ui.data_mut(|d| d.insert_temp(list_id(), list));
        } else {
            open_device(ui.ctx(), id);
        }
    }
}

/// Give the device whose spectrum the large view needs: the one that opened
/// last. The pictures of the reverbs, of a delay, of the grain delay, of the compressors, of the gate, of
/// the limiter, of the clipper, of the saturator, of the chorus, of the auto pan, of the time
/// shaper, of the vocoder, of the utility, of the loudness meter, of the modulators and of the
/// MIDI effects have no spectrum. The spectrum analyzer and the tuner ask for it (see [`super::scope_choice`]).
pub fn scope(ctx: &Context, controller: &Controller) -> Option<DeviceId> {
    let on = |id: &DeviceId| {
        let device = controller.project().device(*id);
        let is_quiet = |kind| {
            matches!(
                kind,
                DeviceKind::Reverb
                    | DeviceKind::Convolution
                    | DeviceKind::Delay
                    | DeviceKind::GrainDelay
                    | DeviceKind::Saturator
                    | DeviceKind::Chorus
                    | DeviceKind::AutoPan
                    | DeviceKind::TimeShaper
                    | DeviceKind::Vocoder
                    | DeviceKind::Utility
                    | DeviceKind::Spectrum
                    | DeviceKind::Tuner
                    | DeviceKind::Loudness
            ) || compressor_panel::has_panel(kind)
                || level_panel::has_panel(kind)
                || modulator_panel::has_panel(kind)
                || midi_panel::has_panel(kind)
        };
        device.is_some_and(|d| !d.bypass && !is_quiet(d.kind))
    };
    open(ctx).into_iter().rfind(on)
}

/// Show the panel of a utility, a spectrum analyzer, a tuner or a loudness meter. Give `false` for
/// another device.
pub fn show_tool(
    ui: &mut Ui,
    controller: &Controller,
    device: &sounder_model::DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) -> bool {
    let show = match device.kind {
        DeviceKind::Utility => utility_panel::show,
        DeviceKind::Spectrum => analyzer_panel::show,
        DeviceKind::Tuner => tuner_panel::show,
        DeviceKind::Loudness => loudness_panel::show,
        _ => return false,
    };
    show(ui, controller, device, large, actions);
    true
}

/// Show the open windows. The window of a removed device closes.
pub fn show(ctx: &Context, controller: &Controller, actions: &mut Vec<Action>) {
    let mut list = open(ctx);
    if list.is_empty() {
        return;
    }
    list.retain(|id| {
        let Some(device) = controller.project().device(*id) else {
            return false;
        };
        let project = controller.project();
        let place = project
            .device_channel(*id)
            .map_or_else(String::new, |channel| {
                super::devices::channel_name(project, channel)
            });
        let (start, min) = sizes(device.kind);
        let mut open = true;
        Window::new(format!("{} · {place}", controller.device_label(*id)))
            .id(Id::unique(("large device view", id.0)))
            .open(&mut open)
            .collapsible(false)
            .default_size(start)
            .min_size(min)
            .show(ctx, |ui| match device.kind {
                DeviceKind::Eq => eq_panel::show(ui, controller, device, true, actions),
                DeviceKind::Distortion => {
                    distortion_panel::show(ui, controller, device, true, actions);
                }
                DeviceKind::Convolution => {
                    convolution_panel::show(ui, controller, device, true, actions);
                }
                DeviceKind::Compressor | DeviceKind::Glue => {
                    compressor_panel::show(ui, controller, device, true, actions);
                }
                DeviceKind::Gate | DeviceKind::Limiter | DeviceKind::Clipper => {
                    level_panel::show(ui, controller, device, true, actions);
                }
                DeviceKind::Saturator => {
                    saturator_panel::show(ui, controller, device, true, actions);
                }
                DeviceKind::Redux => redux_panel::show(ui, controller, device, true, actions),
                DeviceKind::Filter | DeviceKind::AutoFilter => {
                    filter_panel::show(ui, controller, device, true, actions);
                }
                DeviceKind::Chorus | DeviceKind::Phaser | DeviceKind::AutoPan => {
                    lfo_panel::show(ui, controller, device, true, actions);
                }
                DeviceKind::Multiband => {
                    multiband_panel::show(ui, controller, device, true, actions);
                }
                DeviceKind::GrainDelay => grain_panel::show(ui, controller, device, true, actions),
                DeviceKind::FilterDelay => {
                    filter_delay_panel::show(ui, controller, device, true, actions);
                }
                DeviceKind::BeatRepeat => repeat_panel::show(ui, controller, device, true, actions),
                DeviceKind::TimeShaper => shaper_panel::show(ui, controller, device, true, actions),
                DeviceKind::Vocoder => vocoder_panel::show(ui, controller, device, true, actions),
                DeviceKind::Delay => delay_panel::show(ui, controller, device, true, actions),
                DeviceKind::Reverb => reverb_panel::show(ui, controller, device, true, actions),
                kind if midi_panel::has_panel(kind) => {
                    midi_panel::show(ui, controller, device, true, actions);
                }
                kind if modulator_panel::has_panel(kind) => {
                    modulator_panel::show(ui, controller, device, true, actions);
                }
                _ => {
                    show_tool(ui, controller, device, true, actions);
                }
            });
        open
    });
    ctx.data_mut(|d| d.insert_temp(list_id(), list));
}
