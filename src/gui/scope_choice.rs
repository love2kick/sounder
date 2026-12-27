//! The choice of the device whose samples come to the window.
//!
//! The engine sends the samples of one device at a time. A spectrum analyzer and a tuner ask for
//! them in each frame in which their picture is visible ([`ask`]). The device panel tells the EQ or
//! the filter that takes them else ([`offer`]). At the end of a frame [`send`] tells the
//! controller the device. So a picture that nobody sees costs nothing in the engine.

use eframe::egui::{Context, Id};
use sounder_engine::{DeviceId, DeviceKind};

use super::actions::{Action, AnalyzerAction};
use super::large_view;
use crate::controller::Controller;

/// The devices of one frame.
#[derive(Clone, Default)]
struct Asked {
    /// The visible analyzers. The large ones have `true`.
    analyzers: Vec<(DeviceId, bool)>,
    /// The device with a spectrum behind its curve.
    other: Option<DeviceId>,
}

fn asked_id() -> Id {
    Id::unique("asked scope devices")
}

fn chosen_id() -> Id {
    Id::unique("chosen analyzer")
}

/// Ask for the samples of an analyzer whose picture is visible in this frame.
pub fn ask(ctx: &Context, device: DeviceId, is_large: bool) {
    ctx.data_mut(|d| {
        let asked = d.get_temp_mut_or_default::<Asked>(asked_id());
        asked.analyzers.push((device, is_large));
    });
}

/// Take the device that gets the samples while no analyzer is visible.
pub fn offer(ctx: &Context, device: Option<DeviceId>) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Asked>(asked_id()).other = device);
}

/// Give the samples to this analyzer while it is visible: the user clicked its picture.
pub fn choose(ctx: &Context, device: DeviceId) {
    ctx.data_mut(|d| d.insert_temp(chosen_id(), device));
}

/// Tell the controller the device of this frame, if it changed. A tuner that is not visible does
/// not mute. The window calls it one time in each frame, after all panels.
pub fn send(ctx: &Context, controller: &Controller, actions: &mut Vec<Action>) {
    let (asked, chosen) = ctx.data_mut(|d| {
        let asked = d.remove_temp::<Asked>(asked_id()).unwrap_or_default();
        (asked, d.get_temp::<DeviceId>(chosen_id()))
    });
    let list = &asked.analyzers;
    let find = |is_right: &dyn Fn(&(DeviceId, bool)) -> bool| {
        list.iter()
            .rev()
            .find(|item| is_right(item))
            .map(|(id, _)| *id)
    };
    let device = find(&|(id, _)| Some(*id) == chosen)
        .or_else(|| find(&|(_, is_large)| *is_large))
        .or_else(|| list.first().map(|(id, _)| *id))
        .or_else(|| large_view::scope(ctx, controller))
        .or(asked.other);
    if device != controller.scope() {
        actions.push(AnalyzerAction::Scope(device).into());
    }
    let muting = controller.side_listening().filter(|id| {
        let device = controller.project().device(*id);
        device.is_some_and(|device| device.kind == DeviceKind::Tuner)
    });
    if muting.is_some_and(|id| !list.iter().any(|(other, _)| *other == id)) {
        actions.push(AnalyzerAction::ListenSideChain(None).into());
    }
}
