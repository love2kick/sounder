//! Files and browser items that the user drops on the window.

use std::path::PathBuf;

use eframe::egui::{self, Color32, LayerId, Order};

use super::SounderApp;
use super::frame::FrameState;
use super::panels::Areas;
use super::tabs_view::View;
use crate::controller::{Controller, Notice, NoticeKind};
use crate::gui::actions::{Action, ClipAction, SampleAction, SlotAction, SynthAction, TrackAction};
use crate::gui::{browser, devices, dnd, drums, instrument, patch_samples, zones_page};

/// The files that the system dropped in this frame. The targets under the pointer take them in
/// a fixed order: a target gets the files that the targets before it left.
struct DroppedFiles {
    files: Vec<PathBuf>,
    /// The place of the pointer.
    position: Option<egui::Pos2>,
}

impl DroppedFiles {
    /// Read the files of this frame.
    fn read(ctx: &egui::Context) -> Self {
        ctx.input(|input| {
            let files = input.raw.dropped_files.iter();
            Self {
                files: files.map(|file| file.path().to_owned()).collect(),
                position: input.pointer.latest_pos(),
            }
        })
    }

    /// Take the first file for the target that `find` gives at the pointer.
    fn take_first<T>(&mut self, find: impl Fn(egui::Pos2) -> Option<T>) -> Option<(T, PathBuf)> {
        let target = self.position.and_then(find)?;
        (!self.files.is_empty()).then(|| (target, self.files.remove(0)))
    }
}

impl SounderApp {
    /// Finish the drags on the window: a browser item, a device or files of the system.
    pub(super) fn finish_drags(&mut self, frame: &mut FrameState, areas: &Areas) {
        self.finish_drag(frame, areas);
        let mut dropped = DroppedFiles::read(&frame.ctx);
        if !dropped.files.is_empty() {
            self.drop_on_timeline(frame, &mut dropped);
            drop_on_panels(frame, &mut dropped);
            self.drop_on_grid(frame, dropped);
        }
    }

    /// Show what a browser item or a device can do, and tell when no target took it.
    fn finish_drag(&mut self, frame: &mut FrameState, areas: &Areas) {
        let FrameState {
            ctx, controller, ..
        } = frame;
        // The label next to a dragged browser item or device.
        dnd::show_label(ctx, || drag_name(ctx, controller));

        // A browser item or a device that no target took: say where it can go.
        // A drop back on the browser cancels the drag without a message.
        let over_browser = ctx
            .pointer_interact_pos()
            .is_some_and(|position| areas.on_browser(position));
        if !over_browser && dnd::dropped_nowhere::<browser::BrowserDrag, devices::DeviceDrag>(ctx) {
            self.add_notice(Notice {
                kind: NoticeKind::Info,
                text: "Nothing takes the drop here. Drop the item on a track, a device chain, \
                   a slot or a pad."
                    .into(),
            });
        }
    }

    /// Give files to the track of the timeline under the pointer: audio files to an audio
    /// track, MIDI files to a MIDI track. The other files stay.
    fn drop_on_timeline(&self, frame: &mut FrameState, dropped: &mut DroppedFiles) {
        let FrameState {
            controller,
            actions,
            ..
        } = frame;
        let signature = controller.settings().time_signature;
        let timeline_drop = dropped
            .position
            .filter(|_| self.shown_view() == Some(View::Arrangement))
            .and_then(|position| self.arrangement.drop_target(position, signature))
            .and_then(|(track, at)| {
                let midi = controller.project().track(track)?.is_midi();
                Some((track, at, midi))
            });
        if let Some((track, at, midi)) = timeline_drop {
            let (fits, rest): (Vec<PathBuf>, Vec<PathBuf>) = dropped
                .files
                .drain(..)
                .partition(|path| crate::midi_file::is_midi_file(path) == midi);
            for path in fits {
                actions.push(ClipAction::AddFromFile(track, path, at).into());
            }
            dropped.files = rest;
        }
    }

    /// Put the first file into the slot under the pointer. The files that are left make new tracks.
    fn drop_on_grid(&self, frame: &mut FrameState, dropped: DroppedFiles) {
        let actions = &mut frame.actions;
        let slot = dropped
            .position
            .filter(|_| self.shown_view() == Some(View::Session))
            .and_then(|position| self.session.slot_at(position));
        let mut files = dropped.files;
        if let Some((track, scene)) = slot
            && !files.is_empty()
        {
            actions.push(SlotAction::Load(files.remove(0), track, scene).into());
        }
        if !files.is_empty() {
            actions.push(TrackAction::LoadFiles(files).into());
        }
    }
}

/// Give files to the targets of the panels under the pointer: a drum pad, a sample of a patch,
/// the zone map of a Workstation, a sampler.
fn drop_on_panels(frame: &mut FrameState, dropped: &mut DroppedFiles) {
    let FrameState { ctx, actions, .. } = frame;
    // A file dropped on a drum pad goes into the pad, on the sampler into the sampler.
    if let Some(((track, pad), file)) = dropped.take_first(|at| drums::pad_at(ctx, at)) {
        actions.push(SampleAction::Load(file, track, pad).into());
    }
    // A file dropped on a sample row of a Sounder Patch goes into this sample.
    if let Some(((owner, slot), file)) = dropped.take_first(|at| patch_samples::slot_at(ctx, at)) {
        actions.push(SynthAction::PatchSample(owner, slot, file).into());
    }
    // WAV files dropped on the zone map of a Workstation become zones.
    let map = dropped
        .position
        .and_then(|at| zones_page::zones_at(ctx, at));
    if let Some((track, key)) = map.filter(|_| !dropped.files.is_empty()) {
        let files = std::mem::take(&mut dropped.files);
        actions.push(SynthAction::AddZoneFiles(track, files, key).into());
    }
    if let Some((track, file)) = dropped.take_first(|at| instrument::sampler_at(ctx, at)) {
        // A folder gives the zones of the sampler, a file its one sample.
        actions.push(if file.is_dir() {
            Action::Sample(SampleAction::LoadFolder(track, file))
        } else {
            Action::Sample(SampleAction::Load(file, track, 0))
        });
    }
}

/// The label of a drag over no target: what moves and where it can go, or
/// `None` if no browser item or device moves.
pub(super) fn drag_name(ctx: &egui::Context, controller: &Controller) -> Option<String> {
    let name = if let Some(drag) = egui::DragAndDrop::payload::<browser::BrowserDrag>(ctx) {
        controller.item_name(&drag.0)
    } else {
        let drag = egui::DragAndDrop::payload::<devices::DeviceDrag>(ctx)?;
        controller.project().device(drag.0)?.name().into_owned()
    };
    Some(format!(
        "{name} · drop it on a track, a device chain, a slot or a pad"
    ))
}

/// Show a hint over the window while the user drags files over it.
pub(super) fn drop_overlay(ctx: &egui::Context) {
    let hovering = ctx.input(|input| !input.raw.hovered_files.is_empty());
    if !hovering {
        return;
    }
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, egui::Id::unique("drop")));
    let rect = ctx.content_rect();
    painter.rect_filled(rect, 0.0, Color32::from_black_alpha(180));
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "Drop audio files: on a clip slot, or anywhere for new tracks",
        egui::FontId::proportional(24.0),
        Color32::WHITE,
    );
}
