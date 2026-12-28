//! The tracks: load a file, add, copy, rename and remove.

use std::path::PathBuf;

use sounder_engine::TrackId;

use super::args::{parse_after, parse_track, path_after};
use super::{Access, Line, Subject};
use crate::controller::{Controller, NewTrack};
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Tracks:
  load <PATH>         Load an audio file into a new track. The clip starts at bar 1.
  tracks              Show the tracks.
  audiotrack [after <TRACK>]
                      Add an empty audio track at the end, or next to a track in its group.
  duptrack <TRACK>    Put a copy of a track with its clips and devices after it.
  rename <TRACK> <NAME>    Give a track a new name.
  remove <TRACK>      Remove a track.
";

/// A command of the tracks.
#[derive(Debug, Clone, PartialEq)]
pub enum TrackCommand {
    /// Load an audio file into a new track.
    Load(PathBuf),
    /// Show the tracks.
    Tracks,
    /// Add an empty audio track.
    AudioTrack(Option<TrackId>),
    /// Put a copy of a track after it.
    DuplicateTrack(TrackId),
    /// Give a track a new name.
    Rename(TrackId, String),
    /// Remove a track.
    Remove(TrackId),
}

impl Subject for TrackCommand {
    const WORDS: &'static [&'static str] = &[
        "tracks",
        "remove",
        "audiotrack",
        "duptrack",
        "rename",
        "load",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        if let Some(path) = path_after(line.text, "load") {
            if path.is_empty() {
                return Err("`load` needs the path of an audio file.".into());
            }
            return Ok(Some(Self::Load(PathBuf::from(path))));
        }
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("tracks", []) => Self::Tracks,
            ("remove", [track]) => Self::Remove(parse_track(track)?),
            ("audiotrack", after) => Self::AudioTrack(parse_after(after)?),
            ("duptrack", [track]) => Self::DuplicateTrack(parse_track(track)?),
            ("rename", [track, name @ ..]) if !name.is_empty() => {
                Self::Rename(parse_track(track)?, name.join(" "))
            }
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Load(path) => {
                let text = format!("Loading {} ...", path.display());
                controller.load(path).map(|()| say!("{text}"))
            }
            Self::Tracks => {
                views::print_tracks(
                    controller.project(),
                    controller.settings().time_signature,
                    controller.pending_imports(),
                );
                Ok(())
            }
            Self::Remove(id) => controller.remove_track(id),
            Self::AudioTrack(after) => controller
                .add_track(NewTrack::Audio, after)
                .map(|id| say!("Track {id}: audio.")),
            Self::DuplicateTrack(id) => controller.duplicate_track(id).map(|copy| {
                let track = controller.project().track(copy);
                let name = track.map_or("", |t| t.name.as_str());
                say!("Track {copy}: {name}, a copy of track {id}.");
            }),
            Self::Rename(id, name) => controller.rename_track(id, &name),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Load(path) => Access::Paths(vec![path]),
            Self::Tracks
            | Self::AudioTrack(_)
            | Self::DuplicateTrack(_)
            | Self::Rename(..)
            | Self::Remove(_) => Access::Free,
        }
    }
}
