//! The browser and the candidates.

use sounder_engine::{ChannelTarget, TrackId};

use super::args::{parse_list_number, parse_track, path_after};
use super::{Access, Line, Subject};
use crate::browser;
use crate::candidates::MAX_CANDIDATES;
use crate::controller::{Controller, Place};

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Browser (N is a number from `browse`):
  browse [WORDS]      Show the instruments, effects, plugins, presets, kits and samples that contain the words.
  additem <N> <TRACK>|new  Put entry N on a track (or on a new track): add, load or replace.
  previewitem <N>     Play a sample or the first sample of a kit once.
  stoppreview         Stop the preview.
  preview loudness on|off  Play all previews at one loudness, or each file with its own level.
  cand                Show the candidates: the entries that you put aside to compare them in the browser.
  cand add <N>|<KEY>  Add entry N, or the entry with a key (`sample:/kicks/a.wav`), to the candidates (at most 32).
  cand del <C>        Remove candidate C (its number in `cand`).
  cand clear          Remove all candidates.
";

/// A command of the browser and the candidates.
#[derive(Debug, Clone, PartialEq)]
pub enum BrowserCommand {
    /// Show the browser entries that contain all words of the text (all for an empty text).
    Browse(String),
    /// Put browser entry N (from 1) on a track, or on a new track (`None`).
    AddItem(usize, Option<TrackId>),
    /// Play browser entry N (from 1) once: a sample or a kit.
    PreviewItem(usize),
    /// Stop the preview.
    StopPreview,
    /// Play all previews at one loudness, or each file with its own level.
    PreviewLoudness(bool),
    /// Show the candidates.
    Candidates,
    /// Add a browser entry to the candidates: its number (from 1) or its key.
    AddCandidate(String),
    /// Remove candidate N (from 1).
    RemoveCandidate(usize),
    /// Remove all candidates.
    ClearCandidates,
}

impl Subject for BrowserCommand {
    const WORDS: &'static [&'static str] = &[
        "browse",
        "additem",
        "previewitem",
        "stoppreview",
        "preview",
        "cand",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        if let Some(key) = path_after(line.text, "cand add") {
            if key.is_empty() {
                return Err(
                    "Type `cand add <N>` with a number from `browse`, or `cand add <KEY>`.".into(),
                );
            }
            return Ok(Some(Self::AddCandidate(key)));
        }
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("browse", words) => Self::Browse(words.join(" ")),
            ("additem", [number, "new"]) => Self::AddItem(parse_list_number(number)?, None),
            ("additem", [number, track]) => {
                Self::AddItem(parse_list_number(number)?, Some(parse_track(track)?))
            }
            ("previewitem", [number]) => Self::PreviewItem(parse_list_number(number)?),
            ("stoppreview", []) => Self::StopPreview,
            ("preview", ["loudness", "on"]) => Self::PreviewLoudness(true),
            ("preview", ["loudness", "off"]) => Self::PreviewLoudness(false),
            ("cand", []) => Self::Candidates,
            ("cand", ["del", number]) => Self::RemoveCandidate(parse_list_number(number)?),
            ("cand", ["clear"]) => Self::ClearCandidates,
            // `cand` has no text for wrong arguments.
            ("cand", _) => return Err(line.unknown()),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Browse(query) => browse(controller, &query),
            Self::AddItem(number, track) => add_item(controller, number, track),
            Self::PreviewItem(number) => {
                browse_item(controller, number).and_then(|item| controller.preview(&item))
            }
            Self::StopPreview => {
                controller.stop_preview();
                Ok(())
            }
            Self::Candidates => show_candidates(controller),
            Self::AddCandidate(entry) => candidate_key(controller, &entry).and_then(|key| {
                controller.candidates_mut().add(vec![key.clone()])?;
                say!("{} is a candidate.", browser::key_name(&key));
                Ok(())
            }),
            Self::RemoveCandidate(number) => remove_candidate(controller, number),
            Self::ClearCandidates => controller
                .candidates_mut()
                .clear()
                .map(|old| say!("{} candidates removed.", old.len())),
            Self::PreviewLoudness(equal) => set_preview_loudness(controller, equal),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Browse(_)
            | Self::AddItem(..)
            | Self::PreviewItem(_)
            | Self::StopPreview
            | Self::PreviewLoudness(_)
            | Self::Candidates
            | Self::AddCandidate(_)
            | Self::RemoveCandidate(_)
            | Self::ClearCandidates => Access::Free,
        }
    }
}

/// Show the browser entries that contain all words of `query`.
fn browse(controller: &Controller, query: &str) -> Result<(), String> {
    let catalog = browse_catalog(controller);
    let mut found = 0;
    for (number, entry) in catalog.entries.iter().enumerate() {
        if entry.matches(query) {
            found += 1;
            let group = if entry.group.is_empty() {
                String::new()
            } else {
                format!("{} / ", entry.group)
            };
            say!(
                "{:>4}  {:<13} {group}{}",
                number + 1,
                category_name(&catalog, entry.category),
                entry.name
            );
        }
    }
    say!("{found} entries.");
    Ok(())
}

/// Put a browser entry on a track, or on a new track.
fn add_item(
    controller: &mut Controller,
    number: usize,
    track: Option<TrackId>,
) -> Result<(), String> {
    browse_item(controller, number).and_then(|item| {
        // The chain of the track: an instrument replaces the old one.
        let place = track.map_or(Place::NewTrack, |id| {
            Place::Chain(ChannelTarget::Track(id), None)
        });
        controller
            .use_item(&item, place)
            .map(|()| say!("Done: {}.", item.key()))
    })
}

/// Show the candidates.
fn show_candidates(controller: &Controller) -> Result<(), String> {
    let keys = controller.candidates().keys();
    for (number, key) in keys.iter().enumerate() {
        say!("{:>4}  {}  ({key})", number + 1, browser::key_name(key));
    }
    say!("{} of {MAX_CANDIDATES} candidates.", keys.len());
    Ok(())
}

/// Remove candidate `number` (from 1).
fn remove_candidate(controller: &mut Controller, number: usize) -> Result<(), String> {
    let keys = controller.candidates().keys();
    let key = keys.get(number - 1).cloned();
    key.ok_or_else(|| format!("There are {} candidates. `cand` shows them.", keys.len()))
        .and_then(|key| {
            controller.candidates_mut().remove(&key)?;
            say!("{} is not a candidate any more.", browser::key_name(&key));
            Ok(())
        })
}

/// Play all previews at one loudness, or each file with its own level.
fn set_preview_loudness(controller: &mut Controller, equal: bool) -> Result<(), String> {
    controller.set_preview_loudness(equal);
    if equal {
        say!("All previews play at one loudness.");
    } else {
        say!("Each preview plays with its own level.");
    }
    Ok(())
}

/// Make the browser catalog with the user folders of the settings file.
fn browse_catalog(controller: &Controller) -> browser::Catalog {
    let folders = crate::settings::settings_path()
        .and_then(|path| crate::settings::Settings::load(&path).ok())
        .map(|settings| settings.user_folders)
        .unwrap_or_default();
    browser::scan(&browser::ScanInput::new(controller, folders))
}

/// Give browser entry `number` (from 1) of the catalog.
fn browse_item(controller: &Controller, number: usize) -> Result<browser::BrowserItem, String> {
    let catalog = browse_catalog(controller);
    catalog
        .entries
        .get(number - 1)
        .map(|entry| entry.item.clone())
        .ok_or_else(|| format!("The browser has {} entries.", catalog.entries.len()))
}

/// Give the key of a browser entry from its number (from 1) or its key.
fn candidate_key(controller: &Controller, entry: &str) -> Result<String, String> {
    if let Ok(number @ 1..) = entry.parse() {
        return browse_item(controller, number).map(|item| item.key());
    }
    let catalog = browse_catalog(controller);
    let found = catalog.find(entry).map(|e| e.item.key());
    found.ok_or_else(|| format!("The browser has no entry with the key `{entry}`."))
}

/// The name of a browser category for the console: the folder name for a user folder.
fn category_name(catalog: &browser::Catalog, category: browser::Category) -> String {
    match category {
        browser::Category::Folder(index) => catalog.folders[index]
            .file_name()
            .map_or_else(|| "Folder".to_owned(), |n| n.to_string_lossy().into_owned()),
        other => other.title().to_owned(),
    }
}
