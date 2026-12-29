//! The dialog of the system for each kind of file. A dialog blocks its thread.

use std::path::{Path, PathBuf};

use sounder_model::PROJECT_EXTENSION;

use super::dialogs::DialogTarget;
use crate::gui::actions::AUDIO_EXTENSIONS;
use crate::project_io::{ExportContent, ExportRequest, PACKED_EXTENSION};

/// Show the dialog for `target` and wait. Give the files, or `None` after "Cancel".
pub(super) fn choose_files(target: &DialogTarget) -> Option<Vec<PathBuf>> {
    let file = match target {
        DialogTarget::Tracks => {
            return audio().set_title("Load audio and MIDI files").pick_files();
        }
        DialogTarget::Zones(..) => return zone_files(),
        DialogTarget::OpenProject => project().set_title("Open a project").pick_file(),
        DialogTarget::SaveProject { collect, .. } => new_project_file(*collect),
        DialogTarget::PackProject { name, .. } => packed()
            .set_title("Pack the project into one file")
            .set_file_name(format!("{name}.{PACKED_EXTENSION}"))
            .save_file(),
        DialogTarget::OpenPacked => packed().set_title("Open a packed project").pick_file(),
        DialogTarget::PackedFolder(file) => packed_folder(file),
        DialogTarget::Export(request) => export_file(request),
        DialogTarget::Relink(old) => audio()
            .set_title(format!("Find {}", old.display()))
            .pick_file(),
        DialogTarget::Slot(..) => audio()
            .set_title("Load an audio file or a MIDI file into the clip slot")
            .pick_file(),
        DialogTarget::Sample(..)
        | DialogTarget::ChainSample(..)
        | DialogTarget::PatchSample(..) => audio().set_title("Load a sample").pick_file(),
        DialogTarget::SampleFolder(_) => rfd::FileDialog::new()
            .set_title("Load a folder of samples: the file names give the notes (C3 or 60)")
            .pick_folder(),
        DialogTarget::Impulse(_) => audio().set_title("Load an impulse response").pick_file(),
        DialogTarget::Kit(_, save) => kit_file(*save),
        DialogTarget::Reference(_) => rfd::FileDialog::new()
            .add_filter("Songs", &["wav", "flac", "mp3"])
            .set_title("Choose a reference song")
            .pick_file(),
        DialogTarget::ArrangementMidi => {
            new_midi_file("Export the arrangement as a MIDI file", "song.mid")
        }
        DialogTarget::MidiExport(_) => new_midi_file("Export the clip as a MIDI file", "clip.mid"),
        DialogTarget::Sysex(_, export) => sysex_file(*export),
        DialogTarget::Wavetable(..) => wavetable_file(),
        DialogTarget::VstPreset(_, save) => vst_preset_file(*save),
    };
    file.map(|file| vec![file])
}

/// A dialog for project files.
fn project() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("Sounder project", &[PROJECT_EXTENSION])
}

/// A dialog for packed projects.
fn packed() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("Packed project", &[PACKED_EXTENSION])
}

/// Ask for the folder in which the project of the packed project `file` gets its own folder.
fn packed_folder(file: &Path) -> Option<PathBuf> {
    let dialog =
        rfd::FileDialog::new().set_title("Choose a place: the project gets a new folder there");
    match file.parent() {
        Some(folder) => dialog.set_directory(folder).pick_folder(),
        None => dialog.pick_folder(),
    }
}

/// A dialog for audio files.
fn audio() -> rfd::FileDialog {
    rfd::FileDialog::new()
        .add_filter("Audio files", AUDIO_EXTENSIONS)
        .add_filter("All files", &["*"])
}

/// Ask for the file of a project. With `collect`, the audio files go next to it.
fn new_project_file(collect: bool) -> Option<PathBuf> {
    project()
        .set_title(if collect {
            "Collect and save: the audio files go into the audio folder next to the project"
        } else {
            "Save the project"
        })
        .set_file_name(format!("song.{PROJECT_EXTENSION}"))
        .save_file()
}

/// Ask for the file of an export.
fn export_file(request: &ExportRequest) -> Option<PathBuf> {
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
}

/// Ask for a drum kit to load or to save.
fn kit_file(save: bool) -> Option<PathBuf> {
    let kit = rfd::FileDialog::new().add_filter("Drum kit", &[crate::kit::KIT_EXTENSION]);
    if save {
        kit.set_title("Save the drum kit")
            .set_file_name(format!("kit.{}", crate::kit::KIT_EXTENSION))
            .save_file()
    } else {
        kit.set_title("Load a drum kit").pick_file()
    }
}

/// Ask for a new MIDI file.
fn new_midi_file(title: &str, name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("MIDI file", &crate::midi_file::EXTENSIONS)
        .set_title(title)
        .set_file_name(name)
        .save_file()
}

/// Ask for a SysEx file to import or to export.
fn sysex_file(export: bool) -> Option<PathBuf> {
    let sysex = rfd::FileDialog::new().add_filter("SysEx file", &["syx"]);
    if export {
        sysex
            .set_title("Export the FM6 voice as a SysEx file")
            .set_file_name("voice.syx")
            .save_file()
    } else {
        sysex
            .set_title("Import a SysEx voice or bank as FM6 presets")
            .pick_file()
    }
}

/// Ask for the WAV file of a wavetable.
fn wavetable_file() -> Option<PathBuf> {
    let title = "Import a wavetable: frames of 256 to 4096 samples, one cycle or a sample";
    rfd::FileDialog::new()
        .add_filter("WAV wavetable", &["wav", "wave"])
        .set_title(title)
        .pick_file()
}

/// Ask for the WAV files of new zones.
fn zone_files() -> Option<Vec<PathBuf>> {
    let title = "Import samples as zones: one file spans an octave, more files get one key each";
    rfd::FileDialog::new()
        .add_filter("WAV sample", &["wav", "wave"])
        .set_title(title)
        .pick_files()
}

/// Ask for a `.vstpreset` file to load or to save.
fn vst_preset_file(save: bool) -> Option<PathBuf> {
    let preset = rfd::FileDialog::new().add_filter("VST3 preset", &["vstpreset"]);
    if save {
        preset
            .set_title("Save the plugin state as a .vstpreset file")
            .set_file_name("preset.vstpreset")
            .save_file()
    } else {
        preset.set_title("Load a .vstpreset file").pick_file()
    }
}
