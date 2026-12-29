//! The archive: the versions of all projects, in one folder of the data folder.
//!
//! `<data folder>/archive/<project name> <project ID>/<UTC time>.sounder.gz`
//!
//! - A version is the text of a project file in the gzip form: each program for gzip files gives
//!   back a project file. The header of the file has a comment with the [`Facts`] of the
//!   version, so a list reads only the start of each file.
//! - The folder of a project has its [`ProjectId`](sounder_model::project_file::ProjectId): a
//!   project keeps its versions when a person renames, moves or copies its file.
//! - A write goes into a temporary file, which Sounder reads back and compares before it gets
//!   its name. Thus a cut file, a full disk or a kill leaves no wrong version.
//! - Old versions go away by their age (see [`thinning`]). A file that Sounder cannot read is
//!   never removed or written over.
//! - One worker thread makes the texts and writes the files (see [`writer`]).
//!
//! The copies of older Sounders ([`super::backups`]) stay where they are. The list has them too.

mod facts;
mod files;
mod list;
mod thinning;
mod writer;

pub use facts::{Facts, Reason, unix_now};
pub use files::Archive;
#[cfg(test)]
pub use files::read_version_text;
pub use list::{
    Listing, Source, Version, VersionCheck, Which, check_version, find_version, read_version,
    version_key,
};
pub use writer::{ArchiveWriter, Done, Order, Snapshot, TextMaker};

#[cfg(test)]
mod tests;
