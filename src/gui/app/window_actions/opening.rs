//! The actions that open or select something in the window.

use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{
    Action, AskNameAction, DialogAction, SelectAction, ShowAction, SlotAction, TrackAction,
};
use crate::gui::app::SounderApp;
use crate::gui::app::dialogs::DialogTarget;
use crate::gui::app::frame::FrameState;
use crate::gui::app::rename_window::RenameTarget;
use crate::gui::file::FileRequest;
use crate::gui::ui_driver;
use crate::settings::DetailTab;

impl SounderApp {
    /// Open a file dialog.
    pub(super) fn open_dialog(&mut self, frame: &mut FrameState, action: DialogAction) {
        let FrameState { ctx, .. } = frame;
        match action {
            DialogAction::Tracks => {
                self.dialog.open(ctx, DialogTarget::Tracks);
            }
            DialogAction::Slot(track, scene) => {
                self.dialog.open(ctx, DialogTarget::Slot(track, scene));
            }
            DialogAction::Sample(track, index) => {
                self.dialog.open(ctx, DialogTarget::Sample(track, index));
            }
            DialogAction::ChainSample(track, chain) => {
                self.dialog
                    .open(ctx, DialogTarget::ChainSample(track, chain));
            }
            DialogAction::PatchSample(owner, slot) => {
                self.dialog
                    .open(ctx, DialogTarget::PatchSample(owner, slot));
            }
            DialogAction::SampleFolder(track) => {
                self.dialog.open(ctx, DialogTarget::SampleFolder(track));
            }
            DialogAction::Impulse(device) => {
                self.dialog.open(ctx, DialogTarget::Impulse(device));
            }
            DialogAction::Kit(track, save) => {
                self.dialog.open(ctx, DialogTarget::Kit(track, save));
            }
            DialogAction::VstPreset(owner, save) => {
                self.dialog.open(ctx, DialogTarget::VstPreset(owner, save));
            }
            DialogAction::Sysex(owner, export) => {
                self.dialog.open(ctx, DialogTarget::Sysex(owner, export));
            }
            DialogAction::Wavetable(track, osc) => {
                self.dialog.open(ctx, DialogTarget::Wavetable(track, osc));
            }
            DialogAction::Zones(track, key) => {
                self.dialog.open(ctx, DialogTarget::Zones(track, key));
            }
            DialogAction::MidiExport(clip) => {
                self.dialog.open(ctx, DialogTarget::MidiExport(clip));
            }
        }
    }

    /// Show a window, a tab, a clip or a lane.
    pub(super) fn show_part(&mut self, frame: &mut FrameState, action: ShowAction) {
        let FrameState {
            ctx, controller, ..
        } = frame;
        match action {
            ShowAction::PluginParams(owner) => {
                self.plugin_params.open(owner);
            }
            ShowAction::WaveEditor(track, osc) => {
                self.wave_editor.open(track, osc);
            }
            ShowAction::Tab(tab) => {
                self.activate_tab(controller, tab);
            }
            ShowAction::ChooseAutomation(channel) => {
                self.choose_automation(controller, channel);
            }
            ShowAction::ChooseClipEnvelope(owner, anchor) => {
                self.automation.open_envelope(controller, owner, anchor);
            }
            ShowAction::ClipEnvelope(owner, target) => {
                self.editor.show_envelope_of(owner, target);
            }
            ShowAction::ChooseSound(goal) => {
                self.choose_sound(ctx, goal);
            }
            ShowAction::Automation(channel, target) => {
                self.show_automation(controller, channel, target);
            }
            ShowAction::Editor(clip) => {
                self.editor.open(clip);
                self.follow_clip_track(controller, clip);
                self.show_detail(DetailTab::Clip);
            }
            ShowAction::Clip(clip) => {
                self.editor.open(clip);
                self.follow_clip_track(controller, clip);
            }
            ShowAction::Detail(tab) => {
                self.show_detail(tab);
            }
            ShowAction::Notes(track) => {
                self.edit_notes(controller, track);
            }
            ShowAction::ChooseSampleFolder => {
                // The folders of the browser are settings: agents cannot change them.
                if !ui_driver::busy(ctx) {
                    self.settings.open = true;
                    self.settings.choose_folder(ctx);
                }
            }
            ShowAction::MakeSong => self.ask_make_song(controller),
            ShowAction::RecentProject(path) => {
                self.file_request(ctx, controller, FileRequest::OpenPath(path));
            }
        }
    }

    /// Open the window for a name.
    pub(super) fn ask_name(&mut self, frame: &mut FrameState, action: AskNameAction) {
        let FrameState { controller, .. } = frame;
        match action {
            AskNameAction::Track(track) => {
                if let Some(model) = controller.project().track(track) {
                    self.rename
                        .open(RenameTarget::Track(track), model.name.clone());
                }
            }
            AskNameAction::TrackPreset(track) => {
                if let Some(model) = controller.project().track(track) {
                    self.rename
                        .open(RenameTarget::TrackPreset(track), model.name.clone());
                }
            }
            AskNameAction::Preset(owner) => {
                let name = controller
                    .preset_name(owner)
                    .unwrap_or("New preset")
                    .to_owned();
                let tags = controller.preset_tags(owner).join(", ");
                self.rename.open_preset(owner, name, tags);
            }
            AskNameAction::Scene(scene) => {
                if let Some(model) = controller.project().scenes().get(scene) {
                    self.rename
                        .open(RenameTarget::Scene(scene), model.name.clone());
                }
            }
            AskNameAction::Clip(clip) => {
                if let ClipRef::Slot(track, scene) = clip
                    && let Some(slot) = controller.project().slot(track, scene)
                {
                    self.rename
                        .open(RenameTarget::Clip(clip), slot.name.clone());
                }
            }
        }
    }

    /// Select a track, a channel or a device.
    pub(super) fn select_object(&mut self, frame: &mut FrameState, action: SelectAction) {
        let FrameState { controller, .. } = frame;
        match action {
            SelectAction::Track(track) => {
                self.select_with_keys(controller, track);
            }
            SelectAction::Channel(target) => {
                self.select_channel(controller, target);
            }
            SelectAction::Instrument(track) => {
                self.select_with_keys(controller, track);
                self.devices.select_instrument(track);
                self.show_detail(DetailTab::Devices);
            }
            SelectAction::Device(target, device) => {
                self.select_channel(controller, target);
                self.devices.select_device(target, device);
                self.show_detail(DetailTab::Devices);
            }
        }
    }

    /// Give the keys to the track that `action` arms or records.
    pub(super) fn keys_for_recording(&mut self, controller: &mut Controller, action: &Action) {
        match *action {
            // The device panel shows the armed track.
            Action::Track(TrackAction::Arm(track, true))
            | Action::Track(TrackAction::ArmOnly(track)) => {
                self.select_with_keys(controller, track);
            }
            // A recording needs keys: the computer keyboard plays the notes. If the
            // keys have no track yet, they stay on this one after the end.
            Action::Slot(SlotAction::Record(track, _))
            | Action::Slot(SlotAction::RecordOpen(track, _)) => {
                self.keyboard.enabled = true;
                if controller.keys_track().is_none() {
                    self.select_with_keys(controller, track);
                }
            }
            // The notes of an overdub need the keys too.
            Action::Slot(SlotAction::Overdub(track, scene)) => {
                self.keyboard.enabled |= controller.clip_overdub() != Some((track, scene));
            }
            _ => {}
        }
    }
}
