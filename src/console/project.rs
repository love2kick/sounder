//! The project: save, open, templates, missing files and the export.

use std::path::PathBuf;

use sounder_engine::TrackId;

use super::args::{parse_number, parse_track, path_after, unquoted_path};
use super::export::parse_export;
use super::{Access, Line, Subject};
use crate::controller::Controller;
use crate::project_io::archive::find_version;
use crate::project_io::{ExportRequest, PackRequest, local_time_text};

/// The help lines of the templates.
pub(super) const HELP_TEMPLATES: &str = "  templates           Show the project templates.
  savetrack <TRACK> <NAME>  Save a track without its clips as a track preset (browser: Tracks).
  savetemplate <NAME> Save the project as a template. `Default` starts each new project.
  template <N>        Start a new project from template N.
";

/// The help lines of the project state.
pub(super) const HELP_FILE: &str = "\
Project (a project file has the extension .sounder):
  project             Show the project file and tell if there are unsaved changes.
";

/// The help lines of this subject.
pub(super) const HELP: &str = "  save [PATH]         Save the project, or save it to a new file.
  open <PATH>         Open a project file.
  new                 Start a new empty project.
  collect <PATH>      Copy all audio files into the `audio` folder next to PATH, then save to PATH.
  pack <PATH>         Write the project and all its audio files into one ZIP file.
  packanyway <PATH>   Do the same without the audio files that are missing.
  unpack <PATH>       Make a project folder from a packed project, next to its file.
";

/// The help lines of the missing files and the autosave.
pub(super) const HELP_MISSING: &str =
    "  missing             Show the audio files that the last load did not find.
  relink <N> <PATH>   Use another file for missing file N.
  skip                Forget the missing files. Their clips stay silent.
  versions [all]      Show the versions of this project, or of all projects.
  openversion <VERSION>  Open a version as a copy. The project file does not change.
  keepversion <NAME>  Write a version now. It stays until you delete it in the window.
  recover             Open the autosave after a crash.
  discard             Delete the autosave after a crash.
";

/// A command of the project file.
#[derive(Debug, Clone, PartialEq)]
pub enum ProjectCommand {
    /// Show the project file and the unsaved state.
    ProjectInfo,
    /// Save the project, to its file (`None`) or to a new file.
    Save(Option<PathBuf>),
    /// Open a project file.
    Open(PathBuf),
    /// Start a new empty project.
    New,
    /// Copy the audio files next to the project, then save to the path.
    Collect(PathBuf),
    /// Write the project and its audio files into one file. `true`: also if files are missing.
    Pack(PathBuf, bool),
    /// Make a project folder from a packed project.
    Unpack(PathBuf),
    /// Render the arrangement to WAV.
    Export(ExportRequest),
    /// Show the missing files.
    Missing,
    /// Use another file for a missing file (number from 1).
    Relink(usize, PathBuf),
    /// Forget the missing files.
    Skip,
    /// Show the versions of this project, or of all projects (`true`).
    Versions(bool),
    /// Open the version with this time as a copy.
    OpenVersion(String),
    /// Write a version with this name.
    KeepVersion(String),
    /// Open the autosave after a crash.
    Recover,
    /// Delete the autosave after a crash.
    Discard,
    /// Show the project templates.
    Templates,
    /// Save the project as a template.
    SaveTemplate(String),
    /// Save a track as a track preset with this name.
    SaveTrackPreset(TrackId, String),
    /// Start a new project from a template (index from 0).
    Template(usize),
}

impl Subject for ProjectCommand {
    const WORDS: &'static [&'static str] = &[
        "savetrack",
        "templates",
        "savetemplate",
        "template",
        "project",
        "new",
        "missing",
        "skip",
        "versions",
        "openversion",
        "keepversion",
        "recover",
        "discard",
        "save",
        "open",
        "collect",
        "pack",
        "packanyway",
        "unpack",
        "relink",
        "export",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        if let Some(path) = path_after(line.text, "save") {
            let path = (!path.is_empty()).then(|| PathBuf::from(path));
            return Ok(Some(Self::Save(path)));
        }
        if let Some(path) = path_after(line.text, "open") {
            if path.is_empty() {
                return Err("`open` needs a path.".into());
            }
            return Ok(Some(Self::Open(PathBuf::from(path))));
        }
        if let Some(path) = path_after(line.text, "collect") {
            if path.is_empty() {
                return Err("`collect` needs a path.".into());
            }
            return Ok(Some(Self::Collect(PathBuf::from(path))));
        }
        for (word, command) in [
            (
                "pack",
                (|path| Self::Pack(path, false)) as fn(PathBuf) -> Self,
            ),
            ("packanyway", |path| Self::Pack(path, true)),
            ("unpack", Self::Unpack),
        ] {
            match path_after(line.text, word) {
                Some(path) if path.is_empty() => return Err(format!("`{word}` needs a path.")),
                Some(path) => return Ok(Some(command(PathBuf::from(path)))),
                None => {}
            }
        }
        if let Some(rest) = path_after(line.text, "relink") {
            return parse_relink(&rest).map(Some);
        }
        if let Some(rest) = path_after(line.text, "export") {
            return parse_export(&rest).map(|request| Some(Self::Export(request)));
        }
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("savetrack", [track, name @ ..]) if !name.is_empty() => {
                Self::SaveTrackPreset(parse_track(track)?, name.join(" "))
            }
            ("templates", []) => Self::Templates,
            ("savetemplate", [_, ..]) => {
                Self::SaveTemplate(line.text.trim()["savetemplate".len()..].trim().to_owned())
            }
            ("template", [index]) => {
                let index: usize = parse_number(index)?;
                Self::Template(
                    index
                        .checked_sub(1)
                        .ok_or("Template numbers start at 1. Type `templates` to see them.")?,
                )
            }
            ("project", []) => Self::ProjectInfo,
            ("new", []) => Self::New,
            ("missing", []) => Self::Missing,
            ("skip", []) => Self::Skip,
            ("versions", []) => Self::Versions(false),
            ("versions", ["all"]) => Self::Versions(true),
            ("openversion", [version]) => Self::OpenVersion((*version).to_owned()),
            ("keepversion", name) if !name.is_empty() => Self::KeepVersion(name.join(" ")),
            ("recover", []) => Self::Recover,
            ("discard", []) => Self::Discard,
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Templates => show_templates(),
            Self::SaveTrackPreset(track, name) => {
                controller.save_track_preset(track, &name).map(|_| ())
            }
            Self::SaveTemplate(name) => controller.save_template(&name).map(|_| ()),
            Self::Template(index) => match crate::project_io::templates().get(index) {
                Some(path) => controller.new_from_template(path),
                None => Err("No such template. Type `templates` to see them.".into()),
            },
            Self::ProjectInfo => show_project(controller),
            Self::Save(path) => controller.save_project(path).map(|_| ()),
            Self::Open(path) => controller.open_project(&path),
            Self::New => {
                controller.new_default_project();
                say!("New project.");
                Ok(())
            }
            Self::Collect(path) => controller.collect_and_save(path).map(|_| ()),
            Self::Pack(path, skip_missing) => controller.start_pack(PackRequest {
                path,
                skip_missing,
                replace: false,
            }),
            Self::Unpack(path) => {
                let path = std::path::absolute(&path).unwrap_or(path);
                let folder = path.parent().map(Into::into).unwrap_or_default();
                controller.start_unpack(path, folder)
            }
            Self::Export(request) => controller.start_export(request),
            Self::Missing => show_missing(controller),
            Self::Relink(number, path) => relink(controller, number, path),
            Self::Skip => {
                controller.skip_missing();
                Ok(())
            }
            Self::Versions(all) => show_versions(controller, all),
            Self::OpenVersion(key) => {
                let own = controller.version_lister(false, false)().versions;
                let version = find_version(&own, &key).cloned().or_else(|_| {
                    let all = controller.version_lister(true, false)().versions;
                    find_version(&all, &key).cloned()
                })?;
                controller.open_version(&version)
            }
            Self::KeepVersion(name) => controller.name_version(&name).map(|path| {
                say!("Wrote the version {}.", path.display());
            }),
            Self::Recover => controller.recover(),
            Self::Discard => {
                controller.discard_recovery();
                Ok(())
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Open(path)
            | Self::Collect(path)
            | Self::Relink(_, path)
            | Self::Pack(path, _)
            | Self::Unpack(path) => Access::Paths(vec![path]),
            Self::Save(path) => path
                .as_mut()
                .map_or(Access::Free, |path| Access::Paths(vec![path])),
            Self::Export(request) => Access::Paths(vec![&mut request.path]),
            Self::Versions(_) | Self::OpenVersion(_) => {
                Access::Refused("Use the tools versions_list and version_open.")
            }
            Self::KeepVersion(_) => Access::Refused("Agents cannot name a version. Ask the user."),
            Self::ProjectInfo
            | Self::New
            | Self::Missing
            | Self::Skip
            | Self::Recover
            | Self::Discard
            | Self::Templates
            | Self::SaveTemplate(_)
            | Self::SaveTrackPreset(..)
            | Self::Template(_) => Access::Free,
        }
    }
}

/// Show the project templates.
fn show_templates() -> Result<(), String> {
    let templates = crate::project_io::templates();
    if templates.is_empty() {
        say!("No templates. Use `savetemplate <NAME>`.");
    }
    for (index, path) in templates.iter().enumerate() {
        say!("{:>3}  {}", index + 1, path.display());
    }
    Ok(())
}

/// Show the name, the file and the state of the project.
fn show_project(controller: &mut Controller) -> Result<(), String> {
    let file = controller
        .project_path()
        .map_or_else(|| "no file".to_owned(), |p| p.display().to_string());
    let state = if controller.is_dirty() {
        "unsaved changes"
    } else {
        "saved"
    };
    say!("Project: {} ({file}), {state}.", controller.project_name());
    Ok(())
}

/// Show the versions of this project, or of `all` projects.
fn show_versions(controller: &Controller, all: bool) -> Result<(), String> {
    let versions = controller.version_lister(all, true)().versions;
    if versions.is_empty() {
        say!("No versions. Sounder writes them at a save and at a close.");
    }
    for version in &versions {
        let facts = version.facts.as_ref();
        let content = facts.map_or_else(
            || "cannot be read".to_owned(),
            |facts| format!("{} tracks, {:.1} BPM", facts.tracks, facts.tempo),
        );
        let name = match version.name() {
            "" => String::new(),
            name => format!(", \"{name}\""),
        };
        let (key, time) = (version.key(), local_time_text(version.time));
        let (project, reason) = (version.project(), version.reason());
        say!("{key}  {time}  {project}: {reason}{name}, {content}");
    }
    Ok(())
}

/// Show the missing files.
fn show_missing(controller: &mut Controller) -> Result<(), String> {
    let missing = controller.missing_files();
    if missing.is_empty() {
        say!("No missing files.");
    }
    for (index, file) in missing.iter().enumerate() {
        say!("{:>3}  {}", index + 1, file.display());
    }
    Ok(())
}

/// Use another file for missing file `number` (from 1).
fn relink(controller: &mut Controller, number: usize, path: PathBuf) -> Result<(), String> {
    match controller.missing_files().get(number - 1).cloned() {
        Some(old) => controller.relink(&old, path),
        None => Err(format!(
            "No missing file {number}. Type `missing` to see them."
        )),
    }
}

/// Read the words after `relink`: the number of the missing file and the new path.
fn parse_relink(rest: &str) -> Result<ProjectCommand, String> {
    let message = "Type `relink <N> <PATH>`. `missing` shows the numbers.";
    let (number, path) = rest.split_once(char::is_whitespace).ok_or(message)?;
    let number = number.parse::<usize>().ok().filter(|n| *n >= 1);
    match (number, unquoted_path(path)) {
        (Some(number), Some(path)) => Ok(ProjectCommand::Relink(number, path)),
        _ => Err(message.into()),
    }
}
