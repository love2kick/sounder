//! A packed project: the project file and all its audio files in one ZIP file, to send it to
//! another person or to keep it.
//!
//! ```text
//! Song/Song.sounder      the project, with relative paths
//! Song/audio/kick.wav    the audio files, byte for byte
//! ```
//!
//! - [`pack`] writes the file. It has no path of the computer that wrote it.
//! - [`unpack`] makes a project folder. The file can come from another person, so the open
//!   trusts nothing in it.
//!
//! Both run on a worker thread, with a progress that can cancel them. They write under a
//! temporary name, so a stop leaves no half file and no half project.

mod facts;
mod private_paths;
mod read;
mod write;

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use super::export::ExportProgress;

pub use facts::{PackFacts, PackSource};
pub use read::{Unpacked, unpack};
pub use write::{PackRequest, Packed, pack};

/// The file name extension of a packed project: each system opens a ZIP file.
pub const PACKED_EXTENSION: &str = "zip";

/// The error text of a pack or an open that the person stopped.
pub const PACK_CANCELLED: &str = "Cancelled. No file is left.";

/// The folder of the audio files next to the project file.
const AUDIO_FOLDER: &str = "audio";

/// The most files in a packed project.
const MAX_FILES: usize = 10_000;

/// The bytes that go from file to file at a time: a cancel comes after one part.
const PART: usize = 1 << 20;

/// Give `path` with the extension of a packed project. Another extension stays before it.
fn with_packed_extension(path: &Path) -> PathBuf {
    if has_packed_extension(path) {
        return path.to_owned();
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(PACKED_EXTENSION);
    name.into()
}

/// Tell if `path` has the extension of a packed project.
pub fn has_packed_extension(path: &Path) -> bool {
    let extension = path.extension();
    extension.is_some_and(|e| e.eq_ignore_ascii_case(PACKED_EXTENSION))
}

/// Give a file size for people, for example "1.4 MB".
pub fn size_text(bytes: u64) -> String {
    let bytes = bytes as f64;
    match bytes {
        ..999_500.0 => format!("{:.0} KB", (bytes / 1e3).ceil()),
        ..999_950_000.0 => format!("{:.1} MB", bytes / 1e6),
        _ => format!("{:.1} GB", bytes / 1e9),
    }
}

/// Why a copy of bytes stopped.
#[derive(Debug)]
enum CopyError {
    Cancelled,
    Read(io::Error),
    Write(io::Error),
}

/// Counts the bytes of the work for the progress.
struct Meter<'a> {
    progress: &'a ExportProgress,
    total: u64,
    done: u64,
}

impl<'a> Meter<'a> {
    fn new(progress: &'a ExportProgress, total: u64) -> Self {
        Self {
            progress,
            total: total.max(1),
            done: 0,
        }
    }

    /// Copy all bytes of `from` to `to`. Give their number.
    fn copy(&mut self, from: &mut impl Read, to: &mut impl Write) -> Result<u64, CopyError> {
        let mut part = vec![0; PART];
        let mut count = 0;
        loop {
            if self.progress.cancelled() {
                return Err(CopyError::Cancelled);
            }
            let read = match from.read(&mut part) {
                Ok(0) => return Ok(count),
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(CopyError::Read(error)),
            };
            to.write_all(&part[..read]).map_err(CopyError::Write)?;
            count += read as u64;
            self.done += read as u64;
            let fraction = self.done as f64 / self.total as f64;
            self.progress.set(fraction.min(1.0) as f32);
        }
    }
}

/// A file or a folder with a temporary name. It goes away if the work does not come to
/// [`Temporary::rename`].
struct Temporary(Option<PathBuf>);

impl Temporary {
    /// Give the temporary name next to `path`. Nothing with this name exists.
    fn beside(path: &Path) -> Result<Self, String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let temporary = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
        if fs::symlink_metadata(&temporary).is_ok() {
            let text = temporary.display();
            return Err(format!(
                "{text} is in the way: another task writes it, or a stop left it. Delete it if no \
                 other Sounder runs."
            ));
        }
        Ok(Self(Some(temporary)))
    }

    fn path(&self) -> &Path {
        self.0.as_deref().unwrap_or(Path::new(""))
    }

    /// Give the finished file or folder its name.
    fn rename(mut self, path: &Path) -> io::Result<()> {
        fs::rename(self.path(), path)?;
        self.0 = None;
        Ok(())
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let Some(path) = &self.0 else {
            return;
        };
        // Nothing is there if the work stopped before the first write.
        let _ = if path.is_dir() {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        };
    }
}

#[cfg(test)]
mod tests;
