//! The file dialogs of the system.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui;
use sounder_engine::{DeviceId, TrackId};

use super::SounderApp;
use super::dialog_files::choose_files;
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{
    Action, DeviceAction, RackAction, SampleAction, SlotAction, SynthAction, TrackAction,
    WindowAction,
};
use crate::gui::file::Pending;
use crate::gui::monitor::MonitorAction;
use crate::project_io::{self, ExportRequest, PackRequest};

/// What a file dialog is for.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::gui) enum DialogTarget {
    /// New tracks.
    Tracks,
    /// A clip slot (track, scene index).
    Slot(TrackId, usize),
    /// The sample of a sampler track (index 0) or of a drum pad.
    Sample(TrackId, usize),
    /// The reference of the monitor. `true` also turns "Ref" on.
    Reference(bool),
    /// The sample of the sampler of a rack chain (track, chain index).
    ChainSample(TrackId, usize),
    /// A sample (from 0) of a Sounder Patch instrument.
    PatchSample(crate::controller::PatchOwner, usize),
    /// A folder of samples for the zones of a sampler.
    SampleFolder(TrackId),
    /// The impulse file of a convolution reverb.
    Impulse(DeviceId),
    /// A drum kit file to load (`false`) or to save (`true`).
    Kit(TrackId, bool),
    /// A project file to open.
    OpenProject,
    /// A new project file. With `collect`, the audio files go next to it.
    /// `then` is the action that waits for the save.
    SaveProject {
        /// Copy the audio files into the project folder.
        collect: bool,
        /// The action after the save.
        then: Option<Pending>,
    },
    /// The new file of a packed project.
    PackProject {
        /// The name of the project, for the name of the file.
        name: String,
        /// Pack the project without the missing audio files.
        skip_missing: bool,
    },
    /// A packed project to open.
    OpenPacked,
    /// The folder for the project of this packed project.
    PackedFolder(PathBuf),
    /// The WAV file of an export with these settings.
    Export(ExportRequest),
    /// A new file for a missing file.
    Relink(PathBuf),
    /// A MIDI file for the export of a MIDI clip.
    MidiExport(ClipRef),
    /// A MIDI file for the export of the arrangement.
    ArrangementMidi,
    /// A SysEx file to import into (`false`) or to export from (`true`) an FM6 plugin.
    Sysex(sounder_plugin::Owner, bool),
    /// A `.vstpreset` file to load into (`false`) or to save from (`true`) a VST3 plugin.
    VstPreset(sounder_plugin::Owner, bool),
    /// A WAV file for the user wavetable of an oscillator (from 0) of a Synth v2.
    Wavetable(TrackId, usize),
    /// WAV files for new sample zones of a Workstation, from a key.
    Zones(TrackId, u8),
}

/// The result of a file dialog: the files and the target.
pub(super) type DialogResult = (Option<Vec<PathBuf>>, DialogTarget);

/// The open file dialog of the system. There is one at most.
#[derive(Default)]
pub(super) struct FileDialog {
    /// Gets the result, or `None` while no dialog is open.
    result: Option<Receiver<DialogResult>>,
}

impl FileDialog {
    /// Open the dialog in a separate thread. The dialog blocks, the window must not.
    pub(super) fn open(&mut self, ctx: &egui::Context, target: DialogTarget) {
        if self.result.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let files = choose_files(&target);
            // The receiver is gone only when the window closed.
            let _ = tx.send((files, target));
            ctx.request_repaint();
        });
        self.result = Some(rx);
    }

    /// Tell if a dialog is open.
    pub(super) fn is_open(&self) -> bool {
        self.result.is_some()
    }

    /// Give the result of a closed file dialog, or `None` while it is open.
    pub(super) fn poll(&mut self) -> Option<DialogResult> {
        let result = self.result.as_ref()?.try_recv();
        match result {
            Ok(result) => {
                self.result = None;
                Some(result)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.result = None;
                None
            }
        }
    }
}

impl SounderApp {
    /// Use the files of a closed file dialog: give actions, or call the controller for
    /// project files.
    pub(in crate::gui) fn dialog_done(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        (files, target): DialogResult,
        actions: &mut Vec<Action>,
    ) {
        let Some(mut files) = files.filter(|f| !f.is_empty()) else {
            return;
        };
        let first = files.swap_remove(0);
        // The controller works on some files at once. The others give an action.
        let result = match target {
            DialogTarget::Tracks => {
                files.insert(0, first);
                Ok(Some(Action::Track(TrackAction::LoadFiles(files))))
            }
            DialogTarget::Slot(track, scene) => {
                Ok(Some(Action::Slot(SlotAction::Load(first, track, scene))))
            }
            DialogTarget::Sample(track, index) => Ok(Some(Action::Sample(SampleAction::Load(
                first, track, index,
            )))),
            DialogTarget::Reference(hear) => {
                actions.push(Action::Window(WindowAction::Listen(MonitorAction::File(
                    first,
                ))));
                Ok(hear.then_some(Action::Window(WindowAction::Listen(
                    MonitorAction::Reference(true),
                ))))
            }
            DialogTarget::ChainSample(track, chain) => Ok(Some(Action::Rack(
                RackAction::ChainSample(track, chain, first),
            ))),
            DialogTarget::PatchSample(owner, slot) => Ok(Some(Action::Synth(
                SynthAction::PatchSample(owner, slot, first),
            ))),
            DialogTarget::SampleFolder(track) => {
                Ok(Some(Action::Sample(SampleAction::LoadFolder(track, first))))
            }
            DialogTarget::Impulse(device) => Ok(Some(Action::Device(DeviceAction::Impulse(
                device,
                Some(first),
            )))),
            DialogTarget::Kit(track, true) => {
                Ok(Some(Action::Sample(SampleAction::SaveKit(first, track))))
            }
            DialogTarget::Kit(track, false) => {
                Ok(Some(Action::Sample(SampleAction::LoadKit(first, track))))
            }
            DialogTarget::Wavetable(track, osc) => Ok(Some(Action::Synth(
                SynthAction::ImportWavetable(track, osc, first),
            ))),
            DialogTarget::Zones(track, key) => {
                files.insert(0, first);
                Ok(Some(Action::Synth(SynthAction::AddZoneFiles(
                    track, files, key,
                ))))
            }
            DialogTarget::OpenProject => controller.open_project(&first).map(|_| None),
            DialogTarget::SaveProject { collect, then } => self
                .save_project_to(ctx, controller, first, collect, then)
                .map(|()| None),
            DialogTarget::PackProject { skip_missing, .. } => {
                // The dialog asked about this file, but not about a name that gets the extension.
                let replace = project_io::has_packed_extension(&first);
                let request = PackRequest {
                    path: first,
                    skip_missing,
                    replace,
                };
                controller.start_pack(request).map(|()| None)
            }
            DialogTarget::OpenPacked => {
                self.dialog.open(ctx, DialogTarget::PackedFolder(first));
                Ok(None)
            }
            DialogTarget::PackedFolder(file) => controller.start_unpack(file, first).map(|()| None),
            DialogTarget::Export(request) => {
                let path = first.with_extension(request.file_type.extension());
                let request = ExportRequest { path, ..request };
                controller.start_export(request).map(|_| None)
            }
            DialogTarget::Relink(old) => controller.relink(&old, first).map(|_| None),
            DialogTarget::MidiExport(clip) => {
                controller.export_midi_clip(clip, &first).map(|_| None)
            }
            DialogTarget::ArrangementMidi => {
                controller.export_arrangement_midi(&first).map(|_| None)
            }
            DialogTarget::Sysex(owner, true) => {
                controller.export_sysex(owner, &first).map(|_| None)
            }
            DialogTarget::Sysex(owner, false) => {
                // The new user presets show in the browser.
                self.browser.rescan();
                controller.import_sysex(owner, &first).map(|_| None)
            }
            DialogTarget::VstPreset(owner, true) => controller
                .export_vstpreset(owner, &first.with_extension("vstpreset"))
                .map(|_| None),
            DialogTarget::VstPreset(owner, false) => {
                controller.import_vstpreset(owner, &first).map(|_| None)
            }
        };
        match result {
            Ok(action) => actions.extend(action),
            Err(text) => self.add_error(text),
        }
    }

    /// Save the project in a new file. Then do the action that waits for the save.
    fn save_project_to(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        file: PathBuf,
        collect: bool,
        then: Option<Pending>,
    ) -> Result<(), String> {
        if collect {
            controller.collect_and_save(file)?;
        } else {
            controller.save_project(Some(file))?;
        }
        if let Some(pending) = then {
            self.run_pending(ctx, controller, pending);
        }
        Ok(())
    }
}
