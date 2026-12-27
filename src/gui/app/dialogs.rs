//! The file dialogs of the system.

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use eframe::egui;
use sounder_engine::{DeviceId, TrackId};
use sounder_model::PROJECT_EXTENSION;

use super::SounderApp;
use crate::controller::{ClipRef, Controller, Notice, NoticeKind};
use crate::gui::actions::{AUDIO_EXTENSIONS, Action};
use crate::gui::file::Pending;
use crate::gui::monitor::MonitorAction;
use crate::project_io::{ExportContent, ExportRequest};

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

impl SounderApp {
    /// Open the file dialog in a separate thread. The dialog blocks, the window must not.
    pub(super) fn open_file_dialog(&mut self, ctx: &egui::Context, target: DialogTarget) {
        if self.dialog.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let project =
                rfd::FileDialog::new().add_filter("Sounder project", &[PROJECT_EXTENSION]);
            let audio = rfd::FileDialog::new()
                .add_filter("Audio files", AUDIO_EXTENSIONS)
                .add_filter("All files", &["*"]);
            let dialog = audio.clone();
            let files = match &target {
                DialogTarget::OpenProject => project
                    .set_title("Open a project")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::SaveProject { collect, .. } => project
                    .set_title(if *collect {
                        "Collect and save: the audio files go into the audio folder next to the project"
                    } else {
                        "Save the project"
                    })
                    .set_file_name(format!("song.{PROJECT_EXTENSION}"))
                    .save_file()
                    .map(|file| vec![file]),
                DialogTarget::Export(request) => {
                    let extension = request.file_type.extension();
                    rfd::FileDialog::new()
                        .add_filter(request.file_type.to_string(), &[extension])
                        .set_title(match request.content {
                            ExportContent::Mix | ExportContent::Track => "Export the mix",
                            ExportContent::Stems => "Export stems: the files get the track names",
                            ExportContent::SessionClips => {
                                "Export the session clips: the files get the track and clip names"
                            }
                        })
                        .set_file_name(format!("export.{extension}"))
                        .save_file()
                        .map(|file| vec![file])
                }
                DialogTarget::Relink(old) => audio
                    .set_title(format!("Find {}", old.display()))
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::Slot(..) => dialog
                    .set_title("Load an audio file or a MIDI file into the clip slot")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::Sample(..)
                | DialogTarget::ChainSample(..)
                | DialogTarget::PatchSample(..) => dialog
                    .set_title("Load a sample")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::SampleFolder(_) => rfd::FileDialog::new()
                    .set_title("Load a folder of samples: the file names give the notes (C3 or 60)")
                    .pick_folder()
                    .map(|folder| vec![folder]),
                DialogTarget::Impulse(_) => dialog
                    .set_title("Load an impulse response")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::Kit(_, save) => {
                    let kit = rfd::FileDialog::new()
                        .add_filter("Drum kit", &[crate::kit::KIT_EXTENSION]);
                    if *save {
                        kit.set_title("Save the drum kit")
                            .set_file_name(format!("kit.{}", crate::kit::KIT_EXTENSION))
                            .save_file()
                    } else {
                        kit.set_title("Load a drum kit").pick_file()
                    }
                    .map(|file| vec![file])
                }
                DialogTarget::Reference(_) => rfd::FileDialog::new()
                    .add_filter("Songs", &["wav", "flac", "mp3"])
                    .set_title("Choose a reference song")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::Tracks => dialog.set_title("Load audio and MIDI files").pick_files(),
                DialogTarget::ArrangementMidi => rfd::FileDialog::new()
                    .add_filter("MIDI file", &crate::midi_file::EXTENSIONS)
                    .set_title("Export the arrangement as a MIDI file")
                    .set_file_name("song.mid")
                    .save_file()
                    .map(|file| vec![file]),
                DialogTarget::MidiExport(_) => rfd::FileDialog::new()
                    .add_filter("MIDI file", &crate::midi_file::EXTENSIONS)
                    .set_title("Export the clip as a MIDI file")
                    .set_file_name("clip.mid")
                    .save_file()
                    .map(|file| vec![file]),
                DialogTarget::Sysex(_, export) => {
                    let sysex = rfd::FileDialog::new().add_filter("SysEx file", &["syx"]);
                    if *export {
                        sysex
                            .set_title("Export the FM6 voice as a SysEx file")
                            .set_file_name("voice.syx")
                            .save_file()
                    } else {
                        sysex
                            .set_title("Import a SysEx voice or bank as FM6 presets")
                            .pick_file()
                    }
                    .map(|file| vec![file])
                }
                DialogTarget::Wavetable(..) => rfd::FileDialog::new()
                    .add_filter("WAV wavetable", &["wav", "wave"])
                    .set_title("Import a wavetable: frames of 256 to 4096 samples, one cycle or a sample")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::Zones(..) => rfd::FileDialog::new()
                    .add_filter("WAV sample", &["wav", "wave"])
                    .set_title("Import samples as zones: one file spans an octave, more files get one key each")
                    .pick_files(),
                DialogTarget::VstPreset(_, save) => {
                    let preset = rfd::FileDialog::new().add_filter("VST3 preset", &["vstpreset"]);
                    if *save {
                        preset
                            .set_title("Save the plugin state as a .vstpreset file")
                            .set_file_name("preset.vstpreset")
                            .save_file()
                    } else {
                        preset.set_title("Load a .vstpreset file").pick_file()
                    }
                    .map(|file| vec![file])
                }
            };
            // The receiver is gone only when the window closed.
            let _ = tx.send((files, target));
            ctx.request_repaint();
        });
        self.dialog = Some(rx);
    }

    /// Give the result of a closed file dialog, or `None` while it is open.
    pub(super) fn poll_file_dialog(&mut self) -> Option<DialogResult> {
        let result = self.dialog.as_ref()?.try_recv();
        match result {
            Ok(result) => {
                self.dialog = None;
                Some(result)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.dialog = None;
                None
            }
        }
    }

    /// Use the files of a closed file dialog: give actions, or call the controller for project files.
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
        let result = match target {
            DialogTarget::Tracks => {
                files.insert(0, first);
                actions.push(Action::Load(files));
                Ok(())
            }
            DialogTarget::Slot(track, scene) => {
                actions.push(Action::LoadSlot(first, track, scene));
                Ok(())
            }
            DialogTarget::Sample(track, index) => {
                actions.push(Action::LoadSample(first, track, index));
                Ok(())
            }
            DialogTarget::Reference(hear) => {
                actions.push(Action::Listen(MonitorAction::File(first)));
                if hear {
                    actions.push(Action::Listen(MonitorAction::Reference(true)));
                }
                Ok(())
            }
            DialogTarget::ChainSample(track, chain) => {
                actions.push(Action::ChainSample(track, chain, first));
                Ok(())
            }
            DialogTarget::PatchSample(owner, slot) => {
                actions.push(Action::PatchSample(owner, slot, first));
                Ok(())
            }
            DialogTarget::SampleFolder(track) => {
                actions.push(Action::LoadSampleFolder(track, first));
                Ok(())
            }
            DialogTarget::Impulse(device) => {
                actions.push(Action::Impulse(device, Some(first)));
                Ok(())
            }
            DialogTarget::Kit(track, save) => {
                actions.push(if save {
                    Action::SaveKit(first, track)
                } else {
                    Action::LoadKit(first, track)
                });
                Ok(())
            }
            DialogTarget::OpenProject => controller.open_project(&first),
            DialogTarget::SaveProject { collect, then } => {
                let saved = if collect {
                    controller.collect_and_save(first)
                } else {
                    controller.save_project(Some(first))
                };
                saved.map(|_| {
                    if let Some(pending) = then {
                        self.run_pending(ctx, controller, pending);
                    }
                })
            }
            DialogTarget::Export(request) => {
                let path = first.with_extension(request.file_type.extension());
                controller.start_export(ExportRequest { path, ..request })
            }
            DialogTarget::Relink(old) => controller.relink(&old, first),
            DialogTarget::MidiExport(clip) => controller.export_midi_clip(clip, &first).map(|_| ()),
            DialogTarget::ArrangementMidi => controller.export_arrangement_midi(&first).map(|_| ()),
            DialogTarget::Sysex(owner, true) => controller.export_sysex(owner, &first),
            DialogTarget::Sysex(owner, false) => {
                // The new user presets show in the browser.
                self.browser.rescan();
                controller.import_sysex(owner, &first).map(|_| ())
            }
            DialogTarget::VstPreset(owner, true) => {
                controller.export_vstpreset(owner, &first.with_extension("vstpreset"))
            }
            DialogTarget::VstPreset(owner, false) => controller.import_vstpreset(owner, &first),
            DialogTarget::Wavetable(track, osc) => {
                actions.push(Action::ImportWavetable(track, osc, first));
                Ok(())
            }
            DialogTarget::Zones(track, key) => {
                files.insert(0, first);
                actions.push(Action::AddZoneFiles(track, files, key));
                Ok(())
            }
        };
        if let Err(text) = result {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
    }
}
