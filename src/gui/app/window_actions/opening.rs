//! The actions that open or select something in the window.

use crate::controller::ClipRef;
use crate::gui::actions::Action;
use crate::gui::app::SounderApp;
use crate::gui::app::dialogs::DialogTarget;
use crate::gui::app::frame::FrameState;
use crate::gui::app::rename_window::RenameTarget;
use crate::gui::file::FileRequest;
use crate::gui::ui_driver;
use crate::settings::DetailTab;

impl SounderApp {
    /// Open a file dialog.
    /// Give an action of another kind back.
    pub(super) fn open_dialog(&mut self, frame: &mut FrameState, action: Action) -> Option<Action> {
        let FrameState { ctx, .. } = frame;
        match action {
            Action::OpenFileDialog => {
                self.dialog.open(ctx, DialogTarget::Tracks);
            }
            Action::OpenSlotDialog(track, scene) => {
                self.dialog.open(ctx, DialogTarget::Slot(track, scene));
            }
            Action::OpenSampleDialog(track, index) => {
                self.dialog.open(ctx, DialogTarget::Sample(track, index));
            }
            Action::OpenChainSampleDialog(track, chain) => {
                self.dialog
                    .open(ctx, DialogTarget::ChainSample(track, chain));
            }
            Action::OpenPatchSampleDialog(owner, slot) => {
                self.dialog
                    .open(ctx, DialogTarget::PatchSample(owner, slot));
            }
            Action::OpenSampleFolderDialog(track) => {
                self.dialog.open(ctx, DialogTarget::SampleFolder(track));
            }
            Action::OpenImpulseDialog(device) => {
                self.dialog.open(ctx, DialogTarget::Impulse(device));
            }
            Action::OpenKitDialog(track, save) => {
                self.dialog.open(ctx, DialogTarget::Kit(track, save));
            }
            Action::OpenVstPresetDialog(owner, save) => {
                self.dialog.open(ctx, DialogTarget::VstPreset(owner, save));
                return Some(action);
            }
            Action::OpenSysexDialog(owner, export) => {
                self.dialog.open(ctx, DialogTarget::Sysex(owner, export));
            }
            Action::OpenWavetableDialog(track, osc) => {
                self.dialog.open(ctx, DialogTarget::Wavetable(track, osc));
            }
            Action::OpenZoneDialog(track, key) => {
                self.dialog.open(ctx, DialogTarget::Zones(track, key));
            }
            Action::OpenMidiExportDialog(clip) => {
                self.dialog.open(ctx, DialogTarget::MidiExport(clip));
            }
            other => return Some(other),
        }
        None
    }

    /// Show a window, a tab, a clip or a lane.
    /// Give an action of another kind back.
    pub(super) fn open_part(&mut self, frame: &mut FrameState, action: Action) -> Option<Action> {
        let FrameState {
            ctx, controller, ..
        } = frame;
        match action {
            Action::OpenPluginParams(owner) => {
                self.plugin_params.open(owner);
                return Some(action);
            }
            Action::OpenWaveEditor(track, osc) => {
                self.wave_editor.open(track, osc);
                return Some(action);
            }
            Action::OpenTab(tab) => {
                self.activate_tab(controller, tab);
            }
            Action::ChooseAutomation(channel) => {
                self.choose_automation(controller, channel);
            }
            Action::ChooseClipEnvelope(owner, anchor) => {
                self.automation.open_envelope(controller, owner, anchor);
            }
            Action::ShowClipEnvelope(owner, target) => {
                self.editor.show_envelope_of(owner, target);
            }
            Action::ChooseSound(goal) => {
                self.choose_sound(ctx, goal);
            }
            Action::ShowAutomation(channel, target) => {
                self.show_automation(controller, channel, target);
            }
            Action::OpenEditor(clip) => {
                self.editor.open(clip);
                self.follow_clip_track(controller, clip);
                self.show_detail(DetailTab::Clip);
            }
            Action::SelectClip(clip) => {
                self.editor.open(clip);
                self.follow_clip_track(controller, clip);
            }
            Action::ShowDetail(tab) => {
                self.show_detail(tab);
            }
            Action::EditNotes(track) => {
                self.edit_notes(controller, track);
            }
            Action::ChooseSampleFolder => {
                // The folders of the browser are settings: agents cannot change them.
                if !ui_driver::busy(ctx) {
                    self.settings.open = true;
                    self.settings.choose_folder(ctx);
                }
            }
            Action::OpenRecentProject(path) => {
                self.file_request(ctx, controller, FileRequest::OpenPath(path));
            }
            other => return Some(other),
        }
        None
    }

    /// Open the window for a name.
    /// Give an action of another kind back.
    pub(super) fn open_rename(&mut self, frame: &mut FrameState, action: Action) -> Option<Action> {
        let FrameState { controller, .. } = frame;
        match action {
            Action::OpenRename(track) => {
                if let Some(model) = controller.project().track(track) {
                    self.rename
                        .open(RenameTarget::Track(track), model.name.clone());
                }
            }
            Action::OpenSaveTrackPreset(track) => {
                if let Some(model) = controller.project().track(track) {
                    self.rename
                        .open(RenameTarget::TrackPreset(track), model.name.clone());
                }
            }
            Action::OpenSavePreset(owner) => {
                let name = controller
                    .preset_name(owner)
                    .unwrap_or("New preset")
                    .to_owned();
                let tags = controller.preset_tags(owner).join(", ");
                self.rename.open_preset(owner, name, tags);
            }
            Action::OpenSceneRename(scene) => {
                if let Some(model) = controller.project().scenes().get(scene) {
                    self.rename
                        .open(RenameTarget::Scene(scene), model.name.clone());
                }
            }
            Action::OpenClipRename(clip) => {
                if let ClipRef::Slot(track, scene) = clip
                    && let Some(slot) = controller.project().slot(track, scene)
                {
                    self.rename
                        .open(RenameTarget::Clip(clip), slot.name.clone());
                }
            }
            other => return Some(other),
        }
        None
    }

    /// Select a track, a channel or a device, and give the keys to a recording.
    /// Give an action of another kind back.
    pub(super) fn select_object(
        &mut self,
        frame: &mut FrameState,
        action: Action,
    ) -> Option<Action> {
        let FrameState { controller, .. } = frame;
        match action {
            Action::SelectTrack(track) => {
                self.select_with_keys(controller, track);
            }
            Action::SelectChannel(target) => {
                self.select_channel(controller, target);
            }
            Action::OpenInstrument(track) => {
                self.select_with_keys(controller, track);
                self.devices.select_instrument(track);
                self.show_detail(DetailTab::Devices);
            }
            Action::SelectDevice(target, device) => {
                self.select_channel(controller, target);
                self.devices.select_device(target, device);
                self.show_detail(DetailTab::Devices);
            }
            // The device panel shows the armed track.
            Action::Arm(track, true) | Action::ArmOnly(track) => {
                self.select_with_keys(controller, track);
                return Some(action);
            }
            // A recording needs keys: the computer keyboard plays the notes. If the
            // keys have no track yet, they stay on this one after the end.
            Action::RecordSlot(track, _) | Action::RecordSlotOpen(track, _) => {
                self.keyboard.enabled = true;
                if controller.keys_track().is_none() {
                    self.select_with_keys(controller, track);
                }
                return Some(action);
            }
            // The notes of an overdub need the keys too.
            Action::OverdubClip(track, scene) => {
                self.keyboard.enabled |= controller.clip_overdub() != Some((track, scene));
                return Some(action);
            }
            other => return Some(other),
        }
        None
    }
}
